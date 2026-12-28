//! Low-level I/O: the table of descriptors over handles (D105). What the functions do
//! is [`crt_text::lowio`].
//!
//! At process attach the descriptors the creator passed in
//! `STARTUPINFO.lpReserved2` are installed (D674 item 7, D675 item 8), and
//! descriptors 0 to 2 that are still closed come from the standard handles
//! ([`open_standard`]).
//! Both CRT states share the table; each `_o_` twin reports its errors in the OS
//! state (D154, D887; r3 of `m9_crtproc_probe`).
//!
//! Each descriptor has a lock, which a function holds while it uses the file, and the
//! table has one for giving descriptors out. A thread that holds a descriptor never
//! waits for the table (D1463).

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering};

use crt::fdinherit::{Entry, Table};
use crt_text::lock::{Held, hold};
use crt_text::lowio::*;
use guest_common::atomic::Atomic;
use guest_common::handle::{FileHandle, Handle};
use guest_common::ptr::{GuestPtr, GuestSlice};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::StartupInfoW;

use crate::errno::State;
use crate::imports::{GetFileType, GetStartupInfoW, ProcessHeap, RtlInitializeCriticalSection};

/// Most descriptors a process can have (`_NHANDLE_`).
const MAX_FDS: usize = 8192;
/// What Windows' table grows by, which `_isatty` shows: it refuses only a number that
/// the table does not have yet (native run C11).
const GROWTH: u32 = 64;

/// A descriptor of the table.
struct Slot {
    handle: Atomic<Handle>,
    /// [`Flags`]: 0 for a free one. They are the last that a new file's descriptor
    /// gets and the last that a closed one loses.
    flags: AtomicU8,
    /// The byte read ahead from a pipe or a device after a CR, with [`AHEAD`].
    ahead: AtomicU32,
    lock: CriticalSectionStorage,
    /// Whether `lock` is initialized: from the first file on.
    ready: AtomicBool,
}

const AHEAD: u32 = 0x100;

static SLOTS: [Slot; MAX_FDS] = [const {
    Slot {
        handle: Atomic::zero(),
        flags: AtomicU8::new(0),
        ahead: AtomicU32::new(0),
        lock: CriticalSectionStorage::new(),
        ready: AtomicBool::new(false),
    }
}; MAX_FDS];
/// Descriptors in use are below this.
static TOP: AtomicI32 = AtomicI32::new(3);
/// Held to give a descriptor out.
static TABLE: CriticalSectionStorage = CriticalSectionStorage::new();

impl Slot {
    fn of(fd: i32) -> Option<&'static Slot> {
        SLOTS.get(usize::try_from(fd).ok()?)
    }

    fn flags(&self) -> Flags {
        Flags::from_bits(self.flags.load(Ordering::Acquire))
    }

    fn is_open(&self) -> bool {
        self.flags().any(Flags::OPEN)
    }

    fn set_flags(&self, flags: Flags) {
        self.flags.store(flags.bits(), Ordering::Release);
    }

    /// The handle and the flags at one moment, if it is open.
    fn peek(&self) -> Option<(FileHandle, Flags)> {
        loop {
            let flags = self.flags();
            if !flags.any(Flags::OPEN) {
                return None;
            }
            let handle = self.handle.load();
            // Both again: a new file may have the same flags.
            if self.flags() == flags && self.handle.load() == handle {
                return Some((FileHandle::of(handle), flags));
            }
        }
    }

    /// Give the free descriptor `file`. [`TABLE`] is held.
    fn publish(&self, file: FileHandle, flags: Flags) {
        if !self.ready.swap(true, Ordering::Relaxed) {
            RtlInitializeCriticalSection(self.lock.ptr());
        }
        self.handle.store(file.into());
        self.ahead.store(0, Ordering::Relaxed);
        self.set_flags(flags.with(Flags::OPEN));
    }
}

/// An open descriptor, held until this goes.
pub struct OpenFile {
    slot: &'static Slot,
    _held: Held,
}

impl Open for OpenFile {
    fn handle(&self) -> FileHandle {
        FileHandle::of(self.slot.handle.load())
    }

    fn flags(&self) -> Flags {
        self.slot.flags()
    }

    fn set_flags(&self, flags: Flags) {
        self.slot.set_flags(flags);
    }

    fn take_ahead(&self) -> Option<u8> {
        let ahead = self.slot.ahead.swap(0, Ordering::Relaxed);
        (ahead != 0).then_some(ahead as u8)
    }

    fn keep_ahead(&self, byte: u8) {
        self.slot.ahead.store(AHEAD | u32::from(byte), Ordering::Relaxed);
    }

    fn exchange(&self, file: FileHandle, flags: Flags) -> FileHandle {
        let old = self.handle();
        self.slot.handle.store(file.into());
        self.slot.ahead.store(0, Ordering::Relaxed);
        self.slot.set_flags(flags.with(Flags::OPEN));
        old
    }

    fn vacate(self) -> FileHandle {
        // The handle stays: `peek` may be between the flags and it.
        self.slot.set_flags(Flags::default());
        self.handle()
    }
}

impl Files for State {
    type Open = OpenFile;

    fn hold(self, fd: i32) -> Option<OpenFile> {
        let slot = Slot::of(fd).filter(|slot| slot.is_open())?;
        let open = OpenFile { slot, _held: hold(&slot.lock) };
        // It may have been closed meanwhile.
        slot.is_open().then_some(open)
    }

    fn peek(self, fd: i32) -> Option<(FileHandle, Flags)> {
        Slot::of(fd)?.peek()
    }

    fn in_table(self, fd: i32) -> bool {
        (0..(TOP.load(Ordering::Acquire) as u32).next_multiple_of(GROWTH)).contains(&(fd as u32))
    }

    fn possible(self, fd: i32) -> bool {
        Slot::of(fd).is_some()
    }

    fn allocate(self, file: FileHandle, flags: Flags) -> Option<i32> {
        let _table = hold(&TABLE);
        let fd = SLOTS.iter().position(|slot| !slot.is_open())?;
        SLOTS[fd].publish(file, flags);
        TOP.fetch_max(fd as i32 + 1, Ordering::AcqRel);
        Some(fd as i32)
    }

    fn install(self, fd: i32, file: FileHandle, flags: Flags) -> bool {
        let _table = hold(&TABLE);
        let Some(slot) = Slot::of(fd).filter(|slot| !slot.is_open()) else { return false };
        slot.publish(file, flags);
        TOP.fetch_max(fd + 1, Ordering::AcqRel);
        true
    }

    fn fmode(self) -> i32 {
        crate::startup::fmode_in(self)
    }

    fn is_console_program(self) -> bool {
        crate::startup::is_console_program()
    }
}

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    RtlInitializeCriticalSection(TABLE.ptr());
    inherit();
    open_standard(State::App);
}

/// Install the descriptors the creator passed (D674 item 7): the table in
/// `STARTUPINFO.cbReserved2` bytes at `lpReserved2` (`crt::fdinherit`),
/// what is missing being zero. Each open entry with a handle of a known file
/// type, or a pipe's, is installed at its index with its flags (`crt::fdinherit::KEPT`:
/// `FCRLF` and `FNOINHERIT` are dropped, so an installed descriptor is
/// inheritable again, as its handle is); the rest stay closed. Indices
/// past the table's capacity are not read.
fn inherit() {
    let mut info = StartupInfoW::default();
    GetStartupInfoW(GuestPtr::of(&mut info));
    let passed = GuestPtr::<u8>::new(nt_types::wide(info.reserved2)); // raw-address: a plain field of STARTUPINFOW
    if info.cb_reserved2 == 0 || passed.is_null() {
        return;
    }
    // A copy of the program's bytes, at most 64 KiB once at attach (D688
    // rule 7); without memory nothing is inherited.
    let bytes = GuestSlice::new(passed, usize::from(info.cb_reserved2));
    let Some(copy) = guest_common::to_vec_in!(bytes, ProcessHeap::new()) else { return };
    let Some(table) = Table::parse(&copy) else { return };
    for fd in 0..table.count().min(MAX_FDS) {
        if let Some(entry) = table.get(fd, |h| GetFileType(FileHandle::from_wide(h)) != 0) {
            State::App.install(fd as i32, FileHandle::from_wide(entry.handle), Flags::from_bits(entry.flags));
        }
    }
}

/// The descriptors in use are below this.
pub fn top() -> usize {
    TOP.load(Ordering::Acquire).max(0) as usize
}

/// What a child's table passes for `fd` (D674 item 7, D677 item 6): its
/// flags and handle when it is open and inheritable, else `None` (flag 0,
/// handle -1).
pub fn inherited(fd: usize) -> Option<Entry> {
    let (handle, flags) = SLOTS.get(fd)?.peek()?;
    (!flags.any(Flags::PRIVATE)).then(|| Entry { flags: flags.bits(), handle: handle.wide() })
}

twin! {
    /// `int _write(int fd, const void *buffer, unsigned count)`
    _write, _o__write => write_in(fd: i32, buffer: GuestPtr<u8>, count: u32) -> i32
}

twin! {
    /// `int _read(int fd, void *buffer, unsigned count)`
    _read, _o__read => read_in(fd: i32, buffer: GuestPtr<u8>, count: u32) -> i32
}

twin! {
    /// `__int64 _lseeki64(int fd, __int64 offset, int origin)`
    _lseeki64, _o__lseeki64 => lseeki64_in(fd: i32, offset: i64, origin: i32) -> i64
}

twin! {
    /// `long _lseek(int fd, long offset, int origin)`
    _lseek, _o__lseek => lseek_in(fd: i32, offset: i32, origin: i32) -> i32
}

twin! {
    /// `__int64 _telli64(int fd)` (D796)
    _telli64, _o__telli64 => telli64_in(fd: i32) -> i64
}

twin! {
    /// `long _tell(int fd)` (D893)
    _tell, _o__tell => tell_in(fd: i32) -> i32
}

twin! {
    /// `__int64 _filelengthi64(int fd)` (D796)
    _filelengthi64, _o__filelengthi64 => filelengthi64_in(fd: i32) -> i64
}

twin! {
    /// `long _filelength(int fd)` (D893): a length above `LONG_MAX` is -1 with
    /// `EINVAL` (inferred, as `_lseek`'s result).
    _filelength, _o__filelength => filelength_in(fd: i32) -> i32
}

twin! {
    /// `int _eof(int fd)` (D893)
    _eof, _o__eof => eof_in(fd: i32) -> i32
}

twin! {
    /// `errno_t _chsize_s(int fd, __int64 size)`
    _chsize_s, _o__chsize_s => chsize_s_in(fd: i32, size: i64) -> i32
}

twin! {
    /// `int _chsize(int fd, long size)` (D892)
    _chsize, _o__chsize => chsize_in(fd: i32, size: i32) -> i32
}

twin! {
    /// `int _locking(int fd, int mode, long nbytes)`
    _locking, _o__locking => locking_in(fd: i32, mode: i32, nbytes: i32) -> i32
}

twin! {
    /// `int _close(int fd)`: stdout and stderr sharing one handle leave it
    /// open for the other.
    _close, _o__close => close_in(fd: i32) -> i32
}

twin! {
    /// `int _dup(int fd)`: a new descriptor for the same file.
    _dup, _o__dup => dup_in(fd: i32) -> i32
}

twin! {
    /// `int _dup2(int fd1, int fd2)`
    _dup2, _o__dup2 => dup2_in(from: i32, to: i32) -> i32
}

twin! {
    /// `intptr_t _get_osfhandle(int fd)`
    _get_osfhandle, _o__get_osfhandle => get_osfhandle_in(fd: i32) -> FileHandle
}

twin! {
    /// `int _open_osfhandle(intptr_t handle, int flags)`: neither text nor
    /// binary asked for takes the state's `_fmode`, the twin the OS
    /// state's own (D888); `EMFILE` in the state.
    _open_osfhandle, _o__open_osfhandle => open_osfhandle_in(file: FileHandle, oflags: i32) -> i32
}

twin! {
    /// `int _isatty(int fd)`: the device bit (0x40) for a character device.
    _isatty, _o__isatty => isatty_in(fd: i32) -> i32
}

twin! {
    /// `int _setmode(int fd, int mode)`: returns the previous mode.
    _setmode, _o__setmode => setmode_in(fd: i32, mode: i32) -> i32
}

twin! {
    /// `int _commit(int fd)`
    _commit, _o__commit => commit_in(fd: i32) -> i32
}
