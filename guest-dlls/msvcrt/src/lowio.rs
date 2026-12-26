//! Low-level I/O: msvcrt's descriptors over HANDLEs (D105, D119).
//!
//! The descriptor table is the one Windows' msvcrt.dll exports,
//! [`__pioinfo`]: process-heap blocks of 32 `ioinfo` entries, one more when
//! they are all in use, up to 2048 descriptors (D1230). Programs read and
//! write it. Readers here take a snapshot of an entry under the table's lock
//! and do the I/O outside it. Descriptors 0 to 2 hold the standard
//! handles from process attach. A new descriptor is the lowest free one.
//!
//! In text mode (the default, `_fmode`) writes turn LF into CR LF, and
//! reads turn CR LF into LF and stop at Ctrl+Z, which ends a file (a
//! device passes it on). A bad descriptor is `EBADF` with `_doserrno` 0.
//! msvcrt reports bad arguments by `errno` and its return value; it does
//! not end the process.

use core::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};
use nt_types::{Ptr, SPtr, wide};

use crt::abi::Stat64;
use crt::fileinfo::{self, oflag, share, stat};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::{ByHandleFileInformation, SecurityAttributes, StartupInfoW};

use crate::errno::{self, EACCES, EBADF, EDEADLOCK, EINVAL, EMFILE, ENOSPC};
use crate::heap;
use crate::imports::{
    CloseHandle, CreateFileW, CreatePipe, DuplicateHandle, FlushFileBuffers, GetCurrentProcess,
    GetFileInformationByHandle, GetFileType, GetLastError, GetStartupInfoW, GetStdHandle, LockFile, ReadFile,
    RtlDeleteCriticalSection, RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection,
    SetEndOfFile, SetFilePointerEx, Sleep, UnlockFile, WriteFile,
};
use crate::stdio::Text;

// Descriptor flags (the `_osfile` bits).
pub const FOPEN: u32 = 0x01;
pub const FEOFLAG: u32 = 0x02;
pub const FPIPE: u32 = 0x08;
/// A child does not get it (`_O_NOINHERIT`).
pub const FNOINHERIT: u32 = 0x10;
pub const FAPPEND: u32 = 0x20;
pub const FDEV: u32 = 0x40;
pub const FTEXT: u32 = 0x80;

// `_open` flags.
pub const O_RDONLY: i32 = 0x0000;
pub const O_WRONLY: i32 = 0x0001;
pub const O_RDWR: i32 = 0x0002;
pub const O_APPEND: i32 = 0x0008;
pub const O_RANDOM: i32 = 0x0010;
pub const O_SEQUENTIAL: i32 = 0x0020;
pub const O_TEMPORARY: i32 = 0x0040;
pub const O_NOINHERIT: i32 = 0x0080;
pub const O_CREAT: i32 = 0x0100;
pub const O_TRUNC: i32 = 0x0200;
pub const O_EXCL: i32 = 0x0400;
pub const O_SHORT_LIVED: i32 = 0x1000;
pub const O_TEXT: i32 = 0x4000;
pub const O_BINARY: i32 = 0x8000;

// Permission bits of `_open`'s third argument and `_chmod`.
pub const S_IWRITE: i32 = 0x0080;

pub const INVALID_HANDLE: u64 = u64::MAX;
const FILE_TYPE_CHAR: u32 = 2;
const FILE_TYPE_PIPE: u32 = 3;
const CTRL_Z: u8 = 0x1a;
/// The bytes `read_raw` translates at a time in text mode, on the stack.
const TEXT_WINDOW: usize = 4096;
const ERROR_BROKEN_PIPE: u32 = 109;
const ERROR_ACCESS_DENIED: u32 = 5;

/// `_fmode` (`int`): the default translation of new descriptors and
/// streams, `_O_TEXT` as Microsoft documents (the pinned oracle agrees).
/// A program may write it.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _fmode: AtomicI32 = AtomicI32::new(O_TEXT);

/// `_umask`'s mask: permission bits `_open` and `_creat` clear.
static UMASK: AtomicI32 = AtomicI32::new(0);

nt_types::abi_struct! {
    #[layout(size = 56, x86 = 36)]
    /// `ioinfo`: a descriptor's entry in [`__pioinfo`], as programs that
    /// reach into it declare it (D1230).
    #[repr(C)]
    pub struct IoInfo {
        osfhnd: SPtr = 0 | 0,
        /// The `_osfile` bits.
        osfile: u8 = 8 | 4,
        /// A byte read ahead from a pipe or device after a CR; [`LF`] for
        /// none.
        pipech: u8 = 9 | 5,
        /// Whether `lock` is initialized: never, the table has one lock.
        lockinitflag: i32 = 12 | 8,
        /// A `CRITICAL_SECTION`.
        lock: [Ptr; nt_types::pick(5, 6)] = 16 | 12,
    }
}

/// `pipech` when there is no byte read ahead: a line feed never is one.
const LF: u8 = b'\n';
/// The entries of a block, and the blocks of the table.
const BLOCK: u32 = 32;
const BLOCKS: usize = 64;
/// The most descriptors there can be.
pub const MAX_DESCRIPTORS: usize = BLOCK as usize * BLOCKS;

/// `ioinfo *__pioinfo[64]`: the blocks of the descriptor table, NULL for
/// one not there yet.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __pioinfo: [AtomicUsize; BLOCKS] = [const { AtomicUsize::new(0) }; BLOCKS];

/// `ioinfo __badioinfo`: what programs take for the entry of descriptor -1.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __badioinfo: IoInfo = IoInfo { osfhnd: SPtr::MAX, osfile: 0, pipech: LF, lockinitflag: 0, lock: [0; _] };

/// The descriptors [`__pioinfo`] has entries for.
static CAPACITY: AtomicU32 = AtomicU32::new(0);
/// `CRITICAL_SECTION` guarding the table.
static LOCK: CriticalSectionStorage = CriticalSectionStorage::new();

const R: Ordering = Ordering::Relaxed;

fn lock() {
    RtlEnterCriticalSection(LOCK.addr());
}

fn unlock() {
    RtlLeaveCriticalSection(LOCK.addr());
}

/// Entry `fd`, below [`CAPACITY`].
fn entry(fd: u32) -> GuestPtr<IoInfo> {
    let block = __pioinfo[(fd / BLOCK) as usize].load(R);
    GuestPtr::<IoInfo>::new(block as u64).add((fd % BLOCK) as usize)
}

/// Run `f` on `fd`'s entry, under the lock; `None` past the table.
fn with_entry<T>(fd: i32, f: impl FnOnce(GuestPtr<IoInfo>) -> T) -> Option<T> {
    lock();
    let r = (fd >= 0 && (fd as u32) < CAPACITY.load(R)).then(|| f(entry(fd as u32)));
    unlock();
    r
}

fn type_flags(h: u64) -> u32 {
    match GetFileType(h) {
        FILE_TYPE_CHAR => FDEV,
        FILE_TYPE_PIPE => FPIPE,
        _ => 0,
    }
}

/// Called from `DLL_PROCESS_ATTACH`: the table with the descriptors the
/// creator passed and 0 to 2, or false.
pub fn init() -> bool {
    if !grow(BLOCK) {
        return false;
    }
    RtlInitializeCriticalSection(LOCK.addr());
    inherit();
    for (fd, which) in [(0i32, -10i32), (1, -11), (2, -12)] {
        if info(fd).is_some() {
            continue;
        }
        let h = GetStdHandle(which as u32);
        if h != 0 && h != INVALID_HANDLE {
            fill(fd, h, FTEXT | type_flags(h));
        }
    }
    true
}

/// Install the descriptors that the creator passed in `lpReserved2`
/// (`crt::fdinherit`), by ucrtbase's rules (D674 item 7): Learn says that a
/// child of `_spawn` inherits the open files, and native run r1 (51923981536)
/// shows msvcrt.dll reading the same table. Those past [`MAX_DESCRIPTORS`], or past what
/// the heap has room for, stay closed.
fn inherit() {
    use crt::fdinherit::Table;
    let mut si = StartupInfoW::default();
    GetStartupInfoW(ptr::addr_of(&mut si));
    let (cb, lp) = (si.cb_reserved2, si.reserved2);
    if cb == 0 || lp == 0 {
        return;
    }
    // A copy: the bytes are the program's (D688 rule 7).
    let copy = heap::alloc(u64::from(cb), false);
    if copy == 0 {
        return;
    }
    ptr::copy(copy, wide(lp), u64::from(cb));
    if let Some(table) = Table::parse(ptr::bytes(copy, usize::from(cb))) {
        install(&table);
    }
    heap::release(copy);
}

fn install(table: &crt::fdinherit::Table) {
    for fd in 0..table.count().min(MAX_DESCRIPTORS) {
        if let Some(e) = table.get(fd, |h| GetFileType(h) != 0)
            && grow(fd as u32 + 1)
        {
            fill(fd as i32, e.handle, u32::from(e.flags));
        }
    }
}

/// One more than the highest descriptor in use.
pub fn top() -> usize {
    let mut top = CAPACITY.load(R);
    while top > 0 && info(top as i32 - 1).is_none() {
        top -= 1;
    }
    top as usize
}

/// Descriptor `fd` as a child gets it: open and not `_O_NOINHERIT`.
pub fn inherited(fd: usize) -> Option<crt::fdinherit::Entry> {
    let (handle, flags) = info(i32::try_from(fd).ok()?)?;
    (flags & FNOINHERIT == 0).then_some(crt::fdinherit::Entry { flags: flags as u8, handle })
}

/// Undo [`init`] when a later part of the attach fails.
pub fn rollback() {
    RtlDeleteCriticalSection(LOCK.addr());
    CAPACITY.store(0, R);
    for block in &__pioinfo {
        heap::release(block.swap(0, R) as u64);
    }
}

/// `fd`'s handle and flags if it is open.
pub fn info(fd: i32) -> Option<(u64, u32)> {
    with_entry(fd, |e| (nt_types::wide_s(field!(e, IoInfo.osfhnd).read()), u32::from(field!(e, IoInfo.osfile).read())))
        .filter(|&(_, f)| f & FOPEN != 0)
}

/// [`info`], or `EBADF` with `_doserrno` 0.
pub fn check(fd: i32) -> Option<(u64, u32)> {
    let r = info(fd);
    if r.is_none() {
        errno::set(EBADF);
        errno::set_doserrno(0);
    }
    r
}

/// The flags of `fd`, 0 if it is not open.
pub fn flags(fd: i32) -> u32 {
    info(fd).map_or(0, |(_, f)| f)
}

fn update_flags(fd: i32, set: u32, clear: u32) {
    with_entry(fd, |e| {
        let flags = field!(e, IoInfo.osfile);
        flags.write((flags.read() & !clear as u8) | set as u8);
    });
}

/// Clear `fd`'s end-of-file flag (`clearerr`, a seek).
pub fn clear_eof(fd: i32) {
    update_flags(fd, 0, FEOFLAG);
}

/// Give the table entries for at least `want` descriptors; false past
/// [`BLOCKS`] or if the heap has no block. The caller holds the lock.
fn grow(want: u32) -> bool {
    while CAPACITY.load(R) < want {
        let cap = CAPACITY.load(R);
        let Some(slot) = __pioinfo.get((cap / BLOCK) as usize) else { return false };
        let block = heap::alloc(size_of::<IoInfo>() as u64 * u64::from(BLOCK), true);
        if block == 0 {
            return false;
        }
        for i in 0..BLOCK as usize {
            clear(GuestPtr::<IoInfo>::new(block).add(i));
        }
        slot.store(block as usize, R);
        CAPACITY.store(cap + BLOCK, R);
    }
    true
}

/// Make `e` the entry of a descriptor that is not open.
fn clear(e: GuestPtr<IoInfo>) {
    field!(e, IoInfo.osfhnd).write(SPtr::MAX);
    field!(e, IoInfo.osfile).write(0);
    field!(e, IoInfo.pipech).write(LF);
}

fn fill(fd: i32, h: u64, f: u32) {
    let e = entry(fd as u32);
    field!(e, IoInfo.osfhnd).write(nt_types::narrow(h));
    field!(e, IoInfo.pipech).write(LF);
    field!(e, IoInfo.osfile).write((FOPEN | f) as u8);
}

/// The lowest free descriptor, now holding `h` with flags `f`; or -1
/// with `EMFILE`.
pub fn allocate(h: u64, f: u32) -> i32 {
    lock();
    let cap = CAPACITY.load(R);
    let free = (0..cap).find(|&i| u32::from(field!(entry(i), IoInfo.osfile).read()) & FOPEN == 0);
    let fd = match free {
        Some(i) => Some(i),
        None if grow(cap + 1) => Some(cap),
        None => None,
    };
    if let Some(fd) = fd {
        fill(fd as i32, h, f);
    }
    unlock();
    match fd {
        Some(fd) => fd as i32,
        None => {
            errno::set(EMFILE);
            errno::set_doserrno(0);
            -1
        }
    }
}

/// Mark `fd` free.
fn release(fd: i32) {
    with_entry(fd, clear);
}

/// The descriptor flags for a new descriptor over `h` with `_open` flags
/// `oflag`: the device kind, append, and text unless binary.
fn new_flags(h: u64, oflag: i32) -> u32 {
    let mut f = type_flags(h);
    if oflag & O_APPEND != 0 {
        f |= FAPPEND;
    }
    if oflag & O_NOINHERIT != 0 {
        f |= FNOINHERIT;
    }
    if oflag & O_BINARY == 0 && (oflag & O_TEXT != 0 || _fmode.load(R) & O_BINARY == 0) {
        f |= FTEXT;
    }
    f
}

/// `WriteFile` of all `n` bytes at `buf`. Returns the bytes written, or
/// `None` after recording the OS error.
fn write_all(h: u64, buf: u64, n: u64) -> Option<u64> {
    let mut done = 0;
    while done < n {
        let chunk = (n - done).min(u64::from(u32::MAX >> 1)) as u32;
        let mut written: u32 = 0;
        if WriteFile(h, buf + done, chunk, ptr::addr_of(&mut written), 0) == 0 {
            if done > 0 {
                return Some(done);
            }
            let e = GetLastError();
            errno::set_os_error(e);
            if e == ERROR_ACCESS_DENIED {
                // Not open for writing (Learn, "_write").
                errno::set(EBADF);
            }
            return None;
        }
        if written == 0 {
            break;
        }
        done += u64::from(written);
    }
    Some(done)
}

/// `_write` after the descriptor check. Returns the source bytes
/// written, or -1.
pub fn write_raw(fd: i32, buf: u64, n: u64) -> i64 {
    if n == 0 {
        return 0;
    }
    let Some((h, f)) = check(fd) else { return -1 };
    if f & FAPPEND != 0 {
        SetFilePointerEx(h, 0, 0, 2);
    }
    if f & FTEXT == 0 {
        return match write_all(h, buf, n) {
            Some(0) => {
                // Nothing written and no error: a full disk, unless a
                // device swallowed a Ctrl+Z.
                if f & FDEV != 0 && ptr::read_u8(buf) == CTRL_Z {
                    return 0;
                }
                errno::set(ENOSPC);
                errno::set_doserrno(0);
                -1
            }
            Some(k) => k as i64,
            None => -1,
        };
    }
    // Text mode: LF becomes CR LF, through a local buffer.
    let mut out = [0u8; 1026];
    let src = ptr::bytes(buf, n as usize);
    let mut done = 0usize;
    while done < src.len() {
        let mut k = 0;
        let start = done;
        while done < src.len() && k < 1024 {
            let c = src[done];
            if c == b'\n' {
                out[k] = b'\r';
                k += 1;
            }
            out[k] = c;
            k += 1;
            done += 1;
        }
        match write_all(h, ptr::addr_of(&mut out), k as u64) {
            Some(w) if w as usize == k => {}
            // A short write: count the source bytes that went out before.
            _ => return if start == 0 { -1 } else { start as i64 },
        }
    }
    n as i64
}

/// `int _write(int fd, const void *buffer, unsigned count)`
#[unsafe(no_mangle)]
pub extern "C" fn _write(fd: i32, buffer: Ptr, count: u32) -> i32 {
    let buffer = nt_types::wide(buffer);
    if check(fd).is_none() {
        return -1;
    }
    if count > 0 && buffer == 0 {
        errno::set(EINVAL);
        return -1;
    }
    write_raw(fd, buffer, u64::from(count)) as i32
}

/// `ReadFile` into `buf`; `Some(0)` at the end (a broken pipe ends a pipe).
fn read_some(h: u64, buf: u64, n: u32) -> Option<u32> {
    let mut got: u32 = 0;
    if ReadFile(h, buf, n, ptr::addr_of(&mut got), 0) == 0 {
        let e = GetLastError();
        if e == ERROR_BROKEN_PIPE {
            return Some(0);
        }
        if e == ERROR_ACCESS_DENIED {
            // A descriptor not opened for reading.
            errno::set(EBADF);
            errno::set_doserrno(e);
            return None;
        }
        errno::set_os_error(e);
        return None;
    }
    Some(got)
}

/// `_read` after the argument checks. Returns the bytes stored, 0 at the
/// end, or -1.
pub fn read_raw(fd: i32, buf: u64, n: u32) -> i32 {
    let Some((h, f)) = check(fd) else { return -1 };
    if n == 0 || f & FEOFLAG != 0 {
        return 0;
    }
    let mut have = 0u32;
    let la = with_entry(fd, |e| {
        let pipech = field!(e, IoInfo.pipech);
        let v = pipech.read();
        pipech.write(LF);
        v
    })
    .unwrap_or(LF);
    if la != LF {
        ptr::write_u8(buf, la);
        have = 1;
    }
    if have < n {
        match read_some(h, buf + u64::from(have), n - have) {
            Some(k) => have += k,
            None => return -1,
        }
    }
    if f & FTEXT == 0 || have == 0 {
        return have as i32;
    }
    // Text mode: CR LF becomes LF, Ctrl+Z ends the data. The bytes are
    // translated a window at a time (D688 rule 7): copied in, compacted in
    // the copy, and copied back to where the output has reached, which is
    // never past the next byte to read; a CR LF across two windows is
    // seen by reading the next window's first byte.
    let data = GuestPtr::<u8>::new(buf);
    let have = have as usize;
    let mut window = [0u8; TEXT_WINDOW];
    let (mut r, mut w) = (0usize, 0usize);
    while r < have {
        let len = (have - r).min(TEXT_WINDOW);
        let win = &mut window[..len];
        ptr::read_bytes_into(data.add(r), win);
        // `i` reads and `k` writes in the window (`k <= i`); `i` passes its
        // end when a CR LF takes the next window's first byte.
        let (mut i, mut k) = (0usize, 0usize);
        let mut end = false;
        while i < len {
            let c = win[i];
            if c == CTRL_Z {
                if f & FDEV == 0 {
                    update_flags(fd, FEOFLAG, 0);
                } else {
                    win[k] = c;
                    k += 1;
                }
                end = true;
                break;
            }
            if c != b'\r' {
                win[k] = c;
                k += 1;
                i += 1;
                continue;
            }
            if r + i + 1 < have {
                let next = if i + 1 < len { win[i + 1] } else { data.add(r + i + 1).read() };
                if next == b'\n' {
                    win[k] = b'\n';
                    i += 2;
                } else {
                    win[k] = b'\r';
                    i += 1;
                }
                k += 1;
                continue;
            }
            // A CR at the end of the data: look at the next byte.
            i += 1;
            let mut next: u8 = 0;
            match read_some(h, ptr::addr_of(&mut next), 1) {
                Some(1) if next == b'\n' => win[k] = b'\n',
                Some(1) => {
                    win[k] = b'\r';
                    if f & (FDEV | FPIPE) != 0 {
                        with_entry(fd, |e| field!(e, IoInfo.pipech).write(next));
                    } else {
                        SetFilePointerEx(h, -1, 0, 1);
                    }
                }
                _ => win[k] = b'\r',
            }
            k += 1;
        }
        ptr::write_bytes(data.add(w), &win[..k]);
        w += k;
        r += i;
        if end {
            break;
        }
    }
    w as i32
}

/// `int _read(int fd, void *buffer, unsigned count)`
#[unsafe(no_mangle)]
pub extern "C" fn _read(fd: i32, buffer: Ptr, count: u32) -> i32 {
    let buffer = nt_types::wide(buffer);
    if check(fd).is_none() {
        return -1;
    }
    if count > i32::MAX as u32 || (count > 0 && buffer == 0) {
        errno::set(EINVAL);
        return -1;
    }
    read_raw(fd, buffer, count)
}

/// `__int64 _lseeki64(int fd, __int64 offset, int origin)`
#[unsafe(no_mangle)]
pub extern "C" fn _lseeki64(fd: i32, offset: i64, origin: i32) -> i64 {
    let Some((h, _)) = check(fd) else { return -1 };
    if !(0..=2).contains(&origin) {
        errno::set(EINVAL);
        return -1;
    }
    let mut pos: i64 = 0;
    if SetFilePointerEx(h, offset, ptr::addr_of(&mut pos), origin as u32) == 0 {
        errno::set_os_error(GetLastError());
        return -1;
    }
    with_entry(fd, |e| {
        let flags = field!(e, IoInfo.osfile);
        flags.write(flags.read() & !FEOFLAG as u8);
        field!(e, IoInfo.pipech).write(LF);
    });
    pos
}

/// `__int64 _telli64(int fd)`
#[unsafe(no_mangle)]
pub extern "C" fn _telli64(fd: i32) -> i64 {
    _lseeki64(fd, 0, 1)
}

/// `__int64 _filelengthi64(int fd)`: the end's offset; the position is
/// kept.
#[unsafe(no_mangle)]
pub extern "C" fn _filelengthi64(fd: i32) -> i64 {
    let here = _lseeki64(fd, 0, 1);
    if here < 0 {
        return -1;
    }
    let end = _lseeki64(fd, 0, 2);
    _lseeki64(fd, here, 0);
    end
}

/// `int _close(int fd)`: stdout and stderr sharing one handle leave it
/// open for the other.
#[unsafe(no_mangle)]
pub extern "C" fn _close(fd: i32) -> i32 {
    let Some((h, _)) = check(fd) else { return -1 };
    let other = match fd {
        1 => 2,
        2 => 1,
        _ => -1,
    };
    let shared = info(other).is_some_and(|(o, _)| o == h);
    let ok = shared || CloseHandle(h) != 0;
    let e = GetLastError();
    release(fd);
    if !ok {
        errno::set_os_error(e);
        return -1;
    }
    0
}

/// `intptr_t _get_osfhandle(int fd)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_osfhandle(fd: i32) -> u64 {
    check(fd).map_or(INVALID_HANDLE, |(h, _)| h)
}

/// `int _open_osfhandle(intptr_t handle, int flags)`: `_O_APPEND`,
/// `_O_TEXT` and `_O_BINARY` count; the handle now belongs to the
/// descriptor.
#[unsafe(no_mangle)]
pub extern "C" fn _open_osfhandle(h: Ptr, oflag: i32) -> i32 {
    let h = nt_types::wide(h);
    allocate(h, new_flags(h, oflag))
}

/// `int _isatty(int fd)`: nonzero (the device bit) for a character device.
#[unsafe(no_mangle)]
pub extern "C" fn _isatty(fd: i32) -> i32 {
    match check(fd) {
        Some((_, f)) => (f & FDEV) as i32,
        None => 0,
    }
}

/// `int _setmode(int fd, int mode)`: `_O_TEXT` or `_O_BINARY`; returns the
/// previous one.
#[unsafe(no_mangle)]
pub extern "C" fn _setmode(fd: i32, mode: i32) -> i32 {
    let Some((_, f)) = check(fd) else { return -1 };
    if mode != O_TEXT && mode != O_BINARY {
        errno::set(EINVAL);
        return -1;
    }
    if mode == O_TEXT {
        update_flags(fd, FTEXT, 0)
    } else {
        update_flags(fd, 0, FTEXT)
    }
    if f & FTEXT != 0 { O_TEXT } else { O_BINARY }
}

/// `int _umask(int mode)`: the previous mask.
#[unsafe(no_mangle)]
pub extern "C" fn _umask(mode: i32) -> i32 {
    UMASK.swap(mode & 0x180, R)
}

const DUPLICATE_SAME_ACCESS: u32 = 2;

fn duplicate(h: u64) -> Option<u64> {
    let me = GetCurrentProcess();
    let mut new = 0u64;
    if DuplicateHandle(me, h, me, ptr::addr_of(&mut new), 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
        errno::set_os_error(GetLastError());
        return None;
    }
    Some(new)
}

/// `int _dup(int fd)`: a new descriptor for a duplicate of `fd`'s handle,
/// with its flags.
#[unsafe(no_mangle)]
pub extern "C" fn _dup(fd: i32) -> i32 {
    let Some((h, f)) = check(fd) else { return -1 };
    let Some(new) = duplicate(h) else { return -1 };
    let r = allocate(new, f & !(FOPEN | FEOFLAG | FNOINHERIT));
    if r < 0 {
        CloseHandle(new);
    }
    r
}

/// `int _dup2(int fd1, int fd2)`: `fd2` becomes a duplicate of `fd1`,
/// closed first if it was open; 0 or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _dup2(fd1: i32, fd2: i32) -> i32 {
    let Some((h, f)) = check(fd1) else { return -1 };
    if fd2 < 0 {
        errno::set(EBADF);
        errno::set_doserrno(0);
        return -1;
    }
    if fd1 == fd2 {
        return 0;
    }
    let Some(new) = duplicate(h) else { return -1 };
    if info(fd2).is_some() {
        _close(fd2);
    }
    lock();
    let ok = grow(fd2 as u32 + 1);
    if ok {
        fill(fd2, new, f & !(FOPEN | FEOFLAG | FNOINHERIT));
    }
    unlock();
    if !ok {
        CloseHandle(new);
        errno::set(EMFILE);
        return -1;
    }
    0
}

const FILE_ATTRIBUTE_READONLY: u32 = 0x1;

/// [`open_shared`], shared for reading and writing.
pub fn open_wide(path: u64, oflag: i32, pmode: i32) -> i32 {
    open_shared(path, oflag, share::DENYNO, pmode)
}

/// Open the wide path `path` with `_open` flags `oflag`, share flag `shflag`
/// (`_SH_*`) and permission `pmode` (used with `_O_CREAT`). Returns the
/// descriptor or -1. The handle is inheritable without `_O_NOINHERIT`
/// (Learn, "_open"). There are no Unicode text modes: `EINVAL` (D1328).
pub fn open_shared(path: u64, oflag: i32, shflag: i32, pmode: i32) -> i32 {
    let args = fileinfo::create_args(oflag, shflag, pmode & !UMASK.load(R))
        .filter(|_| oflag & (oflag::WTEXT | oflag::U16TEXT | oflag::U8TEXT) == 0);
    let Some(args) = args else {
        errno::set(EINVAL);
        return -1;
    };
    let mut sa = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(args.inherit),
        ..SecurityAttributes::default()
    };
    let h = CreateFileW(path, args.access, args.share, ptr::addr_of(&mut sa), args.disposition, args.attributes, 0);
    if h == INVALID_HANDLE {
        errno::set_os_error(GetLastError());
        return -1;
    }
    let fd = allocate(h, new_flags(h, oflag));
    if fd < 0 {
        CloseHandle(h);
    }
    fd
}

/// `int _open(const char *path, int oflag, ...)`: the optional `pmode` is
/// in its register either way (D103).
#[unsafe(no_mangle)]
pub extern "C" fn _open(path: Ptr, oflag: i32, pmode: i32) -> i32 {
    let path = nt_types::wide(path);
    if path == 0 {
        errno::set(EINVAL);
        return -1;
    }
    let Some(w) = crate::files::widen(path) else { return -1 };
    let fd = open_wide(w, oflag, pmode);
    heap::release(w);
    fd
}

/// `int _creat(const char *path, int pmode)`: create or truncate, for
/// reading and writing.
#[unsafe(no_mangle)]
pub extern "C" fn _creat(path: Ptr, pmode: i32) -> i32 {
    let path = nt_types::wide(path);
    _open(nt_types::narrow(path), O_CREAT | O_TRUNC | O_RDWR, pmode)
}

/// Flush `fd`'s data to the disk, for `_commit` and streams in commit mode
/// (`_IOCOMMIT`).
pub fn commit(fd: i32) -> bool {
    let Some((h, _)) = check(fd) else { return false };
    if FlushFileBuffers(h) == 0 {
        errno::set_doserrno(GetLastError());
        errno::set(EBADF);
        return false;
    }
    true
}

// ------------------------------------------------- 32-bit offsets, locks (D1328)

/// `int _commit(int fd)`: 0, or -1 with `EBADF`.
#[unsafe(no_mangle)]
pub extern "C" fn _commit(fd: i32) -> i32 {
    if commit(fd) { 0 } else { -1 }
}

/// `at`, an offset, as a `long`: -1 with `EINVAL` when it does not fit
/// (inferred: Learn says to use the 64-bit function).
fn long(at: i64) -> i32 {
    i32::try_from(at).unwrap_or_else(|_| {
        errno::set(EINVAL);
        -1
    })
}

/// `long _lseek(int fd, long offset, int origin)`
#[unsafe(no_mangle)]
pub extern "C" fn _lseek(fd: i32, offset: i32, origin: i32) -> i32 {
    long(_lseeki64(fd, i64::from(offset), origin))
}

/// `long _tell(int fd)`
#[unsafe(no_mangle)]
pub extern "C" fn _tell(fd: i32) -> i32 {
    long(_telli64(fd))
}

/// `long _filelength(int fd)`
#[unsafe(no_mangle)]
pub extern "C" fn _filelength(fd: i32) -> i32 {
    long(_filelengthi64(fd))
}

/// The offset of `h` moved by `offset` from `origin`, or `None` after
/// recording the error. Unlike `_lseeki64` it leaves the descriptor's flags.
fn seek(h: u64, offset: i64, origin: u32) -> Option<i64> {
    let mut at = 0i64;
    if SetFilePointerEx(h, offset, ptr::addr_of(&mut at), origin) == 0 {
        errno::set_os_error(GetLastError());
        return None;
    }
    Some(at)
}

/// `int _eof(int fd)`: 1 at the end of the file, 0 before it, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _eof(fd: i32) -> i32 {
    let Some((h, _)) = check(fd) else { return -1 };
    let Some(here) = seek(h, 0, 1) else { return -1 };
    let Some(end) = seek(h, 0, 2) else { return -1 };
    seek(h, here, 0);
    i32::from(here == end)
}

/// `int _chsize(int fd, long size)`: the file grows (with zeros) or is cut;
/// the position is kept.
#[unsafe(no_mangle)]
pub extern "C" fn _chsize(fd: i32, size: i32) -> i32 {
    let Some((h, _)) = check(fd) else { return -1 };
    if size < 0 {
        errno::set(EINVAL);
        return -1;
    }
    let Some(here) = seek(h, 0, 1) else { return -1 };
    if seek(h, i64::from(size), 0).is_none() {
        return -1;
    }
    let ok = SetEndOfFile(h) != 0;
    let e = GetLastError();
    seek(h, here, 0);
    if !ok {
        errno::set_os_error(e);
        return -1;
    }
    0
}

// `_locking`'s modes (`sys/locking.h`).
const LK_UNLCK: i32 = 0;
const LK_LOCK: i32 = 1;
const LK_RLCK: i32 = 3;
const LK_NBRLCK: i32 = 4;

/// `int _locking(int fd, int mode, long nbytes)`: lock or unlock the `nbytes`
/// bytes from the position. `_LK_LOCK` and `_LK_RLCK` try ten times, a second
/// apart, then fail with `EDEADLOCK`; the others fail at once with `EACCES`
/// (Learn, "_locking").
#[unsafe(no_mangle)]
pub extern "C" fn _locking(fd: i32, mode: i32, nbytes: i32) -> i32 {
    let Some((h, _)) = check(fd) else { return -1 };
    if nbytes < 0 || !(LK_UNLCK..=LK_NBRLCK).contains(&mode) {
        errno::set(EINVAL);
        return -1;
    }
    let Some(at) = seek(h, 0, 1) else { return -1 };
    let (low, high, n) = (at as u32, (at >> 32) as u32, nbytes as u32);
    if mode == LK_UNLCK {
        if UnlockFile(h, low, high, n, 0) != 0 {
            return 0;
        }
        errno::set_os_error(GetLastError());
        errno::set(EACCES);
        return -1;
    }
    let (tries, error) = match mode {
        LK_LOCK | LK_RLCK => (10, EDEADLOCK),
        // _LK_NBLCK and _LK_NBRLCK.
        _ => (1, EACCES),
    };
    for i in 1..=tries {
        if LockFile(h, low, high, n, 0) != 0 {
            return 0;
        }
        if i < tries {
            Sleep(1000);
        }
    }
    errno::set_os_error(GetLastError());
    errno::set(error);
    -1
}

/// `int _pipe(int *pfds, unsigned size, int textmode)`: the reading and the
/// writing descriptor of a new pipe. `textmode` is `_O_TEXT` or `_O_BINARY`,
/// `_fmode` without one, and `_O_NOINHERIT` (Learn, "_pipe").
#[unsafe(no_mangle)]
pub extern "C" fn _pipe(pfds: Ptr, size: u32, textmode: i32) -> i32 {
    let out = GuestPtr::<i32>::new(nt_types::wide(pfds));
    if out.is_null() || textmode & !(O_NOINHERIT | O_BINARY | O_TEXT) != 0 {
        errno::set(EINVAL);
        return -1;
    }
    let mut sa = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(textmode & O_NOINHERIT == 0),
        ..SecurityAttributes::default()
    };
    let (mut read, mut write) = (0u64, 0u64);
    if CreatePipe(ptr::addr_of(&mut read), ptr::addr_of(&mut write), ptr::addr_of(&mut sa), size) == 0 {
        errno::set_os_error(GetLastError());
        return -1;
    }
    let r = allocate(read, new_flags(read, textmode));
    let w = if r < 0 { -1 } else { allocate(write, new_flags(write, textmode)) };
    if w < 0 {
        if r >= 0 {
            release(r);
        }
        CloseHandle(read);
        CloseHandle(write);
        return -1;
    }
    out.write(r);
    out.add(1).write(w);
    0
}

/// `_sopen`, `_wopen` and their kin: open the narrow or wide `path`.
fn open_text(path: Text, oflag: i32, shflag: i32, pmode: i32) -> i32 {
    if path.addr == 0 {
        errno::set(EINVAL);
        return -1;
    }
    if path.wide {
        return open_shared(path.addr, oflag, shflag, pmode);
    }
    let Some(w) = crate::files::widen(path.addr) else { return -1 };
    let fd = open_shared(w, oflag, shflag, pmode);
    heap::release(w);
    fd
}

/// `int _sopen(const char *path, int oflag, int shflag, ...)`: `pmode` is in
/// its register or slot either way (D103).
#[unsafe(no_mangle)]
pub extern "C" fn _sopen(path: Ptr, oflag: i32, shflag: i32, pmode: i32) -> i32 {
    open_text(Text::narrow(nt_types::wide(path)), oflag, shflag, pmode)
}

/// `int _wsopen(const wchar_t *path, int oflag, int shflag, ...)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsopen(path: Ptr, oflag: i32, shflag: i32, pmode: i32) -> i32 {
    open_text(Text::wide(nt_types::wide(path)), oflag, shflag, pmode)
}

/// `int _wopen(const wchar_t *path, int oflag, ...)`
#[unsafe(no_mangle)]
pub extern "C" fn _wopen(path: Ptr, oflag: i32, pmode: i32) -> i32 {
    open_text(Text::wide(nt_types::wide(path)), oflag, share::DENYNO, pmode)
}

/// `int _wcreat(const wchar_t *path, int pmode)`: [`_creat`].
#[unsafe(no_mangle)]
pub extern "C" fn _wcreat(path: Ptr, pmode: i32) -> i32 {
    open_text(Text::wide(nt_types::wide(path)), O_CREAT | O_TRUNC | O_RDWR, share::DENYNO, pmode)
}

/// `errno_t _wsopen_s(int *pfh, const wchar_t *path, int oflag, int shflag,
/// int pmode)`: the descriptor, or -1, in `*pfh`.
#[unsafe(no_mangle)]
pub extern "C" fn _wsopen_s(pfh: Ptr, path: Ptr, oflag: i32, shflag: i32, pmode: i32) -> i32 {
    let out = GuestPtr::<i32>::new(nt_types::wide(pfh));
    if out.is_null() {
        errno::set(EINVAL);
        return EINVAL;
    }
    out.write(-1);
    let fd = open_text(Text::wide(nt_types::wide(path)), oflag, shflag, pmode);
    out.write(fd);
    if fd < 0 { errno::get() } else { 0 }
}

// ------------------------------------------------------------------ stat

/// The owner's `st_mode` permission bits copied to group and other.
pub fn spread(owner: u16) -> u16 {
    owner | (owner >> 3) | (owner >> 6)
}

/// A size kernelbase gives as high and low halves.
pub fn file_size(high: u32, low: u32) -> i64 {
    (u64::from(low) | (u64::from(high) << 32)) as i64
}

/// `int _fstat64(int fd, struct _stat64 *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _fstat64(fd: i32, buffer: Ptr) -> i32 {
    let buffer = nt_types::wide(buffer);
    if check(fd).is_none() {
        return -1;
    }
    if buffer == 0 {
        errno::set(EINVAL);
        return -1;
    }
    // Zero after a failed call.
    let mut s = Stat64::default();
    let r = fstat(fd, &mut s);
    GuestPtr::<Stat64>::new(buffer).write(s);
    r
}

/// What `_fstat` and its forms say of `fd`: 0, or -1 with `s` left alone.
pub fn fstat(fd: i32, s: &mut Stat64) -> i32 {
    let Some((h, f)) = check(fd) else { return -1 };
    let rw = spread(stat::S_IREAD | stat::S_IWRITE);
    if f & (FDEV | FPIPE) != 0 {
        let kind = if f & FDEV != 0 { stat::S_IFCHR } else { stat::S_IFIFO };
        *s = Stat64 { mode: kind | rw, nlink: 1, dev: fd as u32, rdev: fd as u32, ..Stat64::default() };
        return 0;
    }
    let mut info = ByHandleFileInformation::default();
    if GetFileInformationByHandle(h, ptr::addr_of(&mut info)) == 0 {
        errno::set_os_error(GetLastError());
        return -1;
    }
    let readonly = info.file_attributes & FILE_ATTRIBUTE_READONLY != 0;
    let perm = if readonly { spread(stat::S_IREAD) } else { rw };
    *s = Stat64 {
        mode: stat::S_IFREG | perm,
        nlink: info.number_of_links as i16,
        size: file_size(info.file_size_high, info.file_size_low),
        ctime: fileinfo::unix_time(info.creation_time.ticks()),
        atime: fileinfo::unix_time(info.last_access_time.ticks()),
        mtime: fileinfo::unix_time(info.last_write_time.ticks()),
        ..Stat64::default()
    };
    0
}
