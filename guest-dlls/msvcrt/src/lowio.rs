//! Low-level I/O: msvcrt's table of descriptors over handles (D105, D119). What the
//! functions do is [`crt_text::lowio`].
//!
//! The table is the one Windows' msvcrt.dll exports,
//! [`__pioinfo`]: process-heap blocks of 32 `ioinfo` entries, one more when
//! they are all in use, up to 2048 descriptors (D1230). Programs read and
//! write it. At process attach the descriptors that the creator passed in
//! `STARTUPINFO.lpReserved2` are installed, and 0 to 2 that are still closed come from
//! the standard handles.
//!
//! Each descriptor has a lock, which a function holds while it uses the file, and the
//! table has one, [`OSFHND_LOCK`], for giving descriptors out. A thread that holds the
//! table never waits for a descriptor (D1464).

use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use crt::fdinherit::{Entry, Table};
use crt_text::files::*;
use crt_text::lock::{Held, hold_at};
use crt_text::lowio::*;
use crt_text::pipes::pipe_in;
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::handle::{FileHandle, Handle};
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::abi::{RtlCriticalSection, StartupInfoW};

use crate::imports::{
    GetFileType, GetStartupInfoW, HeapBlock, ProcessHeap, RtlDeleteCriticalSection, RtlInitializeCriticalSection,
};
use crate::lock::{self, OSFHND_LOCK};
use crate::text::{Msvcrt, Vc};

/// `_fmode` (`int`): the default translation of new descriptors and
/// streams, text while it is 0 (native run C11).
/// A program may write it.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _fmode: AtomicI32 = AtomicI32::new(0);

nt_types::abi_struct! {
    #[layout(size = 56, x86 = 36)]
    /// `ioinfo`: a descriptor's entry in [`__pioinfo`], as programs that
    /// reach into it declare it (D1230).
    #[repr(C)]
    pub struct IoInfo {
        /// `INVALID_HANDLE_VALUE` when it is free.
        osfhnd: Handle = 0 | 0,
        /// `osfile`, `pipech` and two bytes of padding: a [`Status`].
        status: u32 = 8 | 4,
        /// Whether `lock` is initialized: from the first file on.
        lockinitflag: i32 = 12 | 8,
        lock: [usize; size_of::<RtlCriticalSection>() / size_of::<usize>()] = 16 | 12,
    }
}

/// The two bytes of an entry that belong together: a new file's are the last that a
/// descriptor gets, in one store.
#[derive(Clone, Copy)]
struct Status {
    flags: Flags,
    /// A byte read ahead from a pipe or a device after a CR; [`LF`] for none.
    ahead: u8,
}

/// `pipech` when there is no byte read ahead: a line feed never is one.
const LF: u8 = b'\n';

impl Status {
    const FREE: Status = Status { flags: Flags::from_bits(0), ahead: LF };

    fn of(word: u32) -> Status {
        let [flags, ahead, ..] = word.to_le_bytes();
        Status { flags: Flags::from_bits(flags), ahead }
    }

    /// Descriptor -1's (native run C32).
    const NONE: Status = Status { flags: Flags::TEXT, ahead: LF };

    const fn word(self) -> u32 {
        u32::from_le_bytes([self.flags.bits(), self.ahead, 0, 0])
    }
}

/// The entries of a block, and the blocks of the table.
const BLOCK: usize = 32;
const BLOCKS: usize = 64;
/// The most descriptors there can be.
pub const MAX_DESCRIPTORS: usize = BLOCK * BLOCKS;

/// `ioinfo *__pioinfo[64]`: the blocks of the descriptor table, NULL for
/// one not there yet.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __pioinfo: [Atomic<GuestPtr<IoInfo>>; BLOCKS] = [const { Atomic::zero() }; BLOCKS];

/// `ioinfo __badioinfo`: what programs take for the entry of descriptor -1.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __badioinfo: IoInfo =
    IoInfo { osfhnd: Handle::from_wide(u64::MAX), status: Status::NONE.word(), lockinitflag: 0, lock: [0; _] };

/// The descriptors [`__pioinfo`] has entries for. It never becomes less.
static CAPACITY: AtomicU32 = AtomicU32::new(0);

/// An entry of the table.
#[derive(Clone, Copy)]
struct Slot(GuestPtr<IoInfo>);

impl Slot {
    /// `fd`'s, if the table has that many.
    fn of(fd: i32) -> Option<Slot> {
        let fd = usize::try_from(fd).ok().filter(|&fd| fd < capacity())?;
        Some(Slot(__pioinfo[fd / BLOCK].load().add(fd % BLOCK)))
    }

    fn handle(self) -> FileHandle {
        FileHandle::of(field!(self.0, IoInfo.osfhnd).load())
    }

    fn set_handle(self, file: FileHandle) {
        field!(self.0, IoInfo.osfhnd).store(file.into());
    }

    fn status(self) -> Status {
        Status::of(field!(self.0, IoInfo.status).load())
    }

    fn set_status(self, status: Status) {
        field!(self.0, IoInfo.status).store(status.word());
    }

    fn is_open(self) -> bool {
        self.status().flags.any(Flags::OPEN)
    }

    /// Its lock, initialized by the first who asks: a program may have filled the entry.
    fn section(self) -> GuestPtr<RtlCriticalSection> {
        let section = field!(self.0, IoInfo.lock).cast();
        let ready = field!(self.0, IoInfo.lockinitflag);
        if ready.load() == 0 {
            let _table = lock::hold(OSFHND_LOCK);
            if ready.load() == 0 {
                RtlInitializeCriticalSection(section);
                ready.store(1);
            }
        }
        section
    }

    /// Give the free descriptor `file`. The table is held.
    fn publish(self, file: FileHandle, flags: Flags) {
        self.section();
        self.fill(file, flags);
    }

    fn fill(self, file: FileHandle, flags: Flags) {
        self.set_handle(file);
        self.set_status(Status { flags: flags.with(Flags::OPEN), ahead: LF });
    }

    /// Free it.
    fn clear(self) {
        self.set_handle(FileHandle::INVALID);
        self.set_status(Status::FREE);
    }
}

fn capacity() -> usize {
    CAPACITY.load(Ordering::Acquire) as usize
}

/// Give the table entries for `want` descriptors: false past
/// [`BLOCKS`] or if the heap has no block.
fn grow(want: usize) -> bool {
    let _table = lock::hold(OSFHND_LOCK);
    while capacity() < want {
        let Some(slot) = __pioinfo.get(capacity() / BLOCK) else { return false };
        let Some(block) = HeapBlock::new_zeroed((BLOCK * size_of::<IoInfo>()) as u64) else { return false };
        let first = block.into_ptr::<IoInfo>();
        (0..BLOCK).for_each(|i| Slot(first.add(i)).clear());
        slot.store(first);
        CAPACITY.fetch_add(BLOCK as u32, Ordering::AcqRel);
    }
    true
}

/// An open descriptor, held until this goes.
pub struct OpenFile {
    slot: Slot,
    _held: Held,
}

impl Open for OpenFile {
    fn handle(&self) -> FileHandle {
        self.slot.handle()
    }

    fn flags(&self) -> Flags {
        self.slot.status().flags
    }

    fn set_flags(&self, flags: Flags) {
        self.slot.set_status(Status { flags, ..self.slot.status() });
    }

    fn take_ahead(&self) -> Option<u8> {
        let status = self.slot.status();
        self.slot.set_status(Status { ahead: LF, ..status });
        (status.ahead != LF).then_some(status.ahead)
    }

    fn keep_ahead(&self, byte: u8) {
        self.slot.set_status(Status { ahead: byte, ..self.slot.status() });
    }

    fn exchange(&self, file: FileHandle, flags: Flags) -> FileHandle {
        let old = self.handle();
        self.slot.fill(file, flags);
        old
    }

    fn vacate(self) -> FileHandle {
        let old = self.handle();
        self.slot.clear();
        old
    }
}

impl Files for Msvcrt {
    type Open = OpenFile;

    fn hold(self, fd: i32) -> Option<OpenFile> {
        let slot = Slot::of(fd).filter(|slot| slot.is_open())?;
        let open = OpenFile { slot, _held: hold_at(slot.section()) };
        // It may have been closed meanwhile.
        slot.is_open().then_some(open)
    }

    fn peek(self, fd: i32) -> Option<(FileHandle, Flags)> {
        let slot = Slot::of(fd)?;
        loop {
            let flags = slot.status().flags;
            if !flags.any(Flags::OPEN) {
                return None;
            }
            let file = slot.handle();
            // Both again: a new file may have the same flags.
            if slot.status().flags == flags && slot.handle() == file {
                return Some((file, flags));
            }
        }
    }

    fn in_table(self, fd: i32) -> bool {
        Slot::of(fd).is_some()
    }

    /// The table has it from here on, so that only a file in it can refuse
    /// [`install`](Files::install).
    fn possible(self, fd: i32) -> bool {
        usize::try_from(fd).is_ok_and(|fd| fd < MAX_DESCRIPTORS && grow(fd + 1))
    }

    fn allocate(self, file: FileHandle, flags: Flags) -> Option<i32> {
        let _table = lock::hold(OSFHND_LOCK);
        let now = capacity() as i32;
        let free = (0..now).find(|&fd| Slot::of(fd).is_some_and(|slot| !slot.is_open()));
        let fd = free.or_else(|| self.possible(now).then_some(now))?;
        Slot::of(fd)?.publish(file, flags);
        Some(fd)
    }

    fn install(self, fd: i32, file: FileHandle, flags: Flags) -> bool {
        let _table = lock::hold(OSFHND_LOCK);
        let Some(slot) = Slot::of(fd).filter(|slot| !slot.is_open()) else { return false };
        slot.publish(file, flags);
        true
    }

    fn fmode(self) -> i32 {
        _fmode.load(Ordering::Relaxed)
    }

    fn is_console_program(self) -> bool {
        crate::startup::app_type() != 0
    }
}

/// Called from `DLL_PROCESS_ATTACH`: the table with the descriptors the
/// creator passed and 0 to 2, or false.
pub fn init() -> bool {
    if !grow(BLOCK) {
        return false;
    }
    inherit();
    open_standard(Vc);
    true
}

/// Install the descriptors that the creator passed in `lpReserved2`
/// (`crt::fdinherit`), by ucrtbase's rules (D674 item 7): Learn says that a
/// child of `_spawn` inherits the open files, and native run r1 (51923981536)
/// shows msvcrt.dll reading the same table. Those past [`MAX_DESCRIPTORS`], or past what
/// the heap has room for, stay closed.
fn inherit() {
    let mut info = StartupInfoW::default();
    GetStartupInfoW(GuestPtr::of(&mut info));
    let passed = GuestPtr::<u8>::new(nt_types::wide(info.reserved2)); // raw-address: a plain field of STARTUPINFOW
    if info.cb_reserved2 == 0 || passed.is_null() {
        return;
    }
    // A copy: the bytes are the program's (D688 rule 7).
    let bytes = GuestSlice::new(passed, usize::from(info.cb_reserved2));
    let Some(copy) = guest_common::to_vec_in!(bytes, ProcessHeap::new()) else { return };
    let Some(table) = Table::parse(&copy) else { return };
    for fd in 0..table.count().min(MAX_DESCRIPTORS) {
        if let Some(entry) = table.get(fd, |h| GetFileType(FileHandle::from_wide(h)) != 0)
            && Vc.possible(fd as i32)
        {
            Vc.install(fd as i32, FileHandle::from_wide(entry.handle), Flags::from_bits(entry.flags));
        }
    }
}

/// One more than the highest descriptor in use.
pub fn top() -> usize {
    (0..capacity()).rev().find(|&fd| Slot::of(fd as i32).is_some_and(Slot::is_open)).map_or(0, |fd| fd + 1)
}

/// Descriptor `fd` as a child gets it: open and not `_O_NOINHERIT`.
pub fn inherited(fd: usize) -> Option<Entry> {
    let (handle, flags) = Vc.peek(i32::try_from(fd).ok()?)?;
    (!flags.any(Flags::PRIVATE)).then(|| Entry { flags: flags.bits(), handle: handle.wide() })
}

/// Undo [`init`] when a later part of the attach fails.
pub fn rollback() {
    for fd in 0..capacity() as i32 {
        if let Some(Slot(entry)) = Slot::of(fd)
            && field!(entry, IoInfo.lockinitflag).load() != 0
        {
            RtlDeleteCriticalSection(field!(entry, IoInfo.lock).cast());
        }
    }
    CAPACITY.store(0, Ordering::Release);
    for block in &__pioinfo {
        drop(HeapBlock::from_ptr(block.swap(GuestPtr::null())));
    }
}

text! {
    /// `int _write(int fd, const void *buffer, unsigned count)`
    _write => write_in(fd: i32, buffer: GuestPtr<u8>, count: u32) -> i32;
    /// `int _read(int fd, void *buffer, unsigned count)`
    _read => read_in(fd: i32, buffer: GuestPtr<u8>, count: u32) -> i32;
    /// `long _lseek(int fd, long offset, int origin)`
    _lseek => lseek_in(fd: i32, offset: i32, origin: i32) -> i32;
    /// `__int64 _lseeki64(int fd, __int64 offset, int origin)`
    _lseeki64 => lseeki64_in(fd: i32, offset: i64, origin: i32) -> i64;
    /// `long _tell(int fd)`
    _tell => tell_in(fd: i32) -> i32;
    /// `__int64 _telli64(int fd)`
    _telli64 => telli64_in(fd: i32) -> i64;
    /// `long _filelength(int fd)`
    _filelength => filelength_in(fd: i32) -> i32;
    /// `__int64 _filelengthi64(int fd)`
    _filelengthi64 => filelengthi64_in(fd: i32) -> i64;
    /// `int _eof(int fd)`: 1 at the end of the file, else 0.
    _eof => eof_in(fd: i32) -> i32;
    /// `int _chsize(int fd, long size)`
    _chsize => chsize_in(fd: i32, size: i32) -> i32;
    /// `int _locking(int fd, int mode, long nbytes)`
    _locking => locking_in(fd: i32, mode: i32, nbytes: i32) -> i32;
    /// `int _close(int fd)`
    _close => close_in(fd: i32) -> i32;
    /// `int _dup(int fd)`: the lowest free descriptor for the same file.
    _dup => dup_in(fd: i32) -> i32;
    /// `int _dup2(int fd1, int fd2)`
    _dup2 => dup2_in(from: i32, to: i32) -> i32;
    /// `intptr_t _get_osfhandle(int fd)`
    _get_osfhandle => get_osfhandle_in(fd: i32) -> FileHandle;
    /// `int _open_osfhandle(intptr_t handle, int flags)`
    _open_osfhandle => open_osfhandle_in(file: FileHandle, oflags: i32) -> i32;
    /// `int _isatty(int fd)`: nonzero for a character device.
    _isatty => isatty_in(fd: i32) -> i32;
    /// `int _setmode(int fd, int mode)`: the previous mode.
    _setmode => setmode_in(fd: i32, mode: i32) -> i32;
    /// `int _commit(int fd)`
    _commit => commit_in(fd: i32) -> i32;
    /// `int _pipe(int *pfds, unsigned int psize, int textmode)`
    _pipe => pipe_in(fds: GuestPtr<i32>, size: u32, mode: i32) -> i32;
    /// `int _creat(const char *filename, int pmode)`
    _creat => creat_in(path: GuestPtr<u8>, pmode: i32) -> i32;
    /// `int _wcreat(const wchar_t *filename, int pmode)`
    _wcreat => creat_in(path: GuestPtr<u16>, pmode: i32) -> i32;
    /// `int _sopen(const char *filename, int oflag, int shflag, ...)`
    _sopen => sopen_in(path: GuestPtr<u8>, oflags: i32, shflag: i32, pmode: i32) -> i32;
    /// `int _wsopen(const wchar_t *filename, int oflag, int shflag, ...)`
    _wsopen => sopen_in(path: GuestPtr<u16>, oflags: i32, shflag: i32, pmode: i32) -> i32;
    /// `errno_t _wsopen_s(int *pfh, const wchar_t *filename, int oflag, int shflag, int pmode)`
    _wsopen_s => sopen_s_in(fd: GuestPtr<i32>, path: GuestPtr<u16>, oflags: i32, shflag: i32, pmode: i32) -> i32;
    /// `int _open(const char *filename, int oflag, ...)`. The permission
    /// argument is read as a fixed third one (Win64 passes it in R8, the 32-bit
    /// convention on the stack), and ignored without `_O_CREAT`.
    _open => open_in(path: GuestPtr<u8>, oflags: i32, pmode: i32) -> i32;
    /// `int _wopen(const wchar_t *filename, int oflag, ...)`
    _wopen => open_in(path: GuestPtr<u16>, oflags: i32, pmode: i32) -> i32;
}

/// `int _umask(int pmode)`: the previous mask.
#[unsafe(no_mangle)]
pub extern "C" fn _umask(pmode: i32) -> i32 {
    umask(pmode)
}
