//! Low-level I/O: the descriptor table over HANDLEs (D105).
//!
//! At process attach the descriptors the creator passed in
//! `STARTUPINFO.lpReserved2` are installed (D674 item 7, D675 item 8), and
//! descriptors 0 to 2 that are still closed come from the standard handles.
//! In text mode (the default) writes turn LF into CR LF, and reads turn
//! CR LF into LF and stop at Ctrl+Z, which ends a file (a device passes
//! it on). A bad descriptor is an invalid parameter, then `EBADF`, as in
//! UCRT. The table is shared by both CRT states; each `_o_` twin reports
//! its errors in the OS state (D154, D887; r3 of `m9_crtproc_probe`).

use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use nt_types::{Ptr, SPtr};

use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::StartupInfoW;

use crate::errno::{self, EBADF, EINVAL, EMFILE, ENOSPC, State};
use crate::imports::ProcessHeap;
use crate::invalid;
use crate::old::{
    CloseHandle, FlushFileBuffers, GetFileType, GetLastError, GetStartupInfoW, GetStdHandle, ReadFile,
    SetFilePointerEx, WriteFile,
};

/// Most descriptors a process can have (`_NHANDLE_`).
pub const MAX_FDS: usize = 8192;

// Descriptor flags (the `_osfile` bits).
pub const FOPEN: u32 = 0x01;
pub const FEOFLAG: u32 = 0x02;
pub const FPIPE: u32 = 0x08;
/// Opened `_O_NOINHERIT` (`_pipe`, `_open`): a child's table passes it as
/// closed (D674 item 7, D675 item 8).
pub const FNOINHERIT: u32 = 0x10;
pub const FAPPEND: u32 = 0x20;
pub const FDEV: u32 = 0x40;
pub const FTEXT: u32 = 0x80;

// `_setmode`/`_open` mode bits.
pub const O_APPEND: i32 = 0x0008;
pub const O_NOINHERIT: i32 = 0x0080;
pub const O_TEXT: i32 = 0x4000;
pub const O_BINARY: i32 = 0x8000;
pub const O_WTEXT: i32 = 0x10000;
pub const O_U16TEXT: i32 = 0x20000;
pub const O_U8TEXT: i32 = 0x40000;

const INVALID_HANDLE: u64 = u64::MAX;
const FILE_TYPE_CHAR: u32 = 2;
const FILE_TYPE_PIPE: u32 = 3;
const CTRL_Z: u8 = 0x1a;
/// The bytes `read_raw` translates at a time in text mode, on the stack.
const TEXT_WINDOW: usize = 4096;

struct Fd {
    handle: AtomicU64,
    flags: AtomicU32,
    /// A byte read ahead from a pipe or device after a CR, plus 0x100.
    lookahead: AtomicU32,
}

static FDS: [Fd; MAX_FDS] =
    [const { Fd { handle: AtomicU64::new(0), flags: AtomicU32::new(0), lookahead: AtomicU32::new(0) } }; MAX_FDS];
/// Descriptors in use are below this.
static TOP: AtomicI32 = AtomicI32::new(3);

/// The `FDEV` or `FPIPE` bit for the kind of handle `h` is.
pub fn type_flags(h: u64) -> u32 {
    match GetFileType(h) {
        FILE_TYPE_CHAR => FDEV,
        FILE_TYPE_PIPE => FPIPE,
        _ => 0,
    }
}

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    inherit();
    for (fd, which) in [(0usize, -10i32), (1, -11), (2, -12)] {
        if FDS[fd].flags.load(Ordering::Relaxed) & FOPEN != 0 {
            continue;
        }
        let h = GetStdHandle(which as u32);
        if h != 0 && h != INVALID_HANDLE {
            FDS[fd].handle.store(h, Ordering::Relaxed);
            FDS[fd].flags.store(FOPEN | FTEXT | type_flags(h), Ordering::Relaxed);
        }
    }
}

/// Install the descriptors the creator passed (D674 item 7): the table in
/// `STARTUPINFO.cbReserved2` bytes at `lpReserved2` (`crt::fdinherit`),
/// what is missing being zero. Each open entry with a handle of a known file
/// type, or a pipe's, is installed at its index with its flags (`crt::fdinherit::KEPT`:
/// `FCRLF` and `FNOINHERIT` are dropped, so an installed descriptor is
/// inheritable again, as its handle is); the rest stay closed. Indices
/// past the table's capacity are not read.
fn inherit() {
    use crt::fdinherit::Table;
    let mut si = StartupInfoW::default();
    GetStartupInfoW(ptr::addr_of(&mut si));
    let (cb, lp) = (si.cb_reserved2, si.reserved2);
    if cb == 0 || lp == 0 {
        return;
    }
    // A copy of the program's bytes, at most 64 KiB once at attach (D688
    // rule 7); without memory nothing is inherited.
    let bytes = GuestSlice::new(GuestPtr::<u8>::new(nt_types::wide(lp)), usize::from(cb));
    let Some(copy) = guest_common::to_vec_in!(bytes, ProcessHeap::new()) else { return };
    let Some(table) = Table::parse(&copy) else { return };
    for fd in 0..table.count().min(MAX_FDS) {
        if let Some(e) = table.get(fd, |h| GetFileType(h) != 0) {
            install(fd as i32, e.handle, u32::from(e.flags));
        }
    }
}

/// Windows' `errno` for an OS error (`crt::dosmap`, one table for I/O and
/// the process functions).
pub fn errno_of(os: u32) -> i32 {
    crt::dosmap::errno_of(os)
}

/// Record an OS error in `_doserrno` and `errno`.
pub fn set_os_error(os: u32) {
    set_os_error_in(errno::State::App, os);
}

/// Record an OS error in `state`'s `_doserrno` and `errno` (D154).
pub fn set_os_error_in(state: errno::State, os: u32) {
    state.doserrno().write(os);
    errno::set_in(state, errno_of(os));
}

/// The flags of `fd` if it is open; otherwise reports an invalid
/// parameter and sets `EBADF`.
pub fn check(fd: i32) -> Option<u32> {
    check_in(State::App, fd)
}

/// [`check`] reporting in `st` (D154).
pub fn check_in(st: State, fd: i32) -> Option<u32> {
    if fd < 0 || fd as usize >= MAX_FDS {
        invalid::parameter_for(st);
        errno::set_in(st, EBADF);
        return None;
    }
    let f = FDS[fd as usize].flags.load(Ordering::Acquire);
    if f & FOPEN == 0 {
        invalid::parameter_for(st);
        errno::set_in(st, EBADF);
        return None;
    }
    Some(f)
}

pub fn handle(fd: i32) -> u64 {
    FDS[fd as usize].handle.load(Ordering::Acquire)
}

pub fn flags(fd: i32) -> u32 {
    if fd < 0 || fd as usize >= MAX_FDS { 0 } else { FDS[fd as usize].flags.load(Ordering::Acquire) }
}

fn set_flags(fd: i32, f: u32) {
    FDS[fd as usize].flags.store(f, Ordering::Release);
}

/// Put `h` with flags `f` in the closed descriptor `fd` (`_dup2`, D182).
/// False if another thread took it first.
pub fn install(fd: i32, h: u64, f: u32) -> bool {
    let slot = &FDS[fd as usize];
    if slot.flags.compare_exchange(0, FOPEN, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return false;
    }
    slot.handle.store(h, Ordering::Release);
    slot.lookahead.store(0, Ordering::Relaxed);
    slot.flags.store(FOPEN | f, Ordering::Release);
    TOP.fetch_max(fd + 1, Ordering::AcqRel);
    true
}

/// A new descriptor for `h`, or -1 with `EMFILE`.
pub fn allocate(h: u64, f: u32) -> i32 {
    allocate_in(errno::State::App, h, f)
}

/// A new descriptor for `h`, or -1 with `EMFILE` in `state` (D154).
pub fn allocate_in(state: errno::State, h: u64, f: u32) -> i32 {
    for (i, slot) in FDS.iter().enumerate() {
        if slot.flags.compare_exchange(0, FOPEN, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            slot.handle.store(h, Ordering::Release);
            slot.lookahead.store(0, Ordering::Relaxed);
            slot.flags.store(FOPEN | f, Ordering::Release);
            TOP.fetch_max(i as i32 + 1, Ordering::AcqRel);
            return i as i32;
        }
    }
    errno::set_in(state, EMFILE);
    -1
}

/// The descriptors in use are below this.
pub fn top() -> usize {
    TOP.load(Ordering::Acquire).max(0) as usize
}

/// What a child's table passes for `fd` (D674 item 7, D677 item 6): its
/// flags and handle when it is open and inheritable, else `None` (flag 0,
/// handle -1).
pub fn inherited(fd: usize) -> Option<crt::fdinherit::Entry> {
    let f = FDS.get(fd)?.flags.load(Ordering::Acquire);
    if f & FOPEN == 0 || f & FNOINHERIT != 0 {
        return None;
    }
    Some(crt::fdinherit::Entry { flags: (f & 0xFF) as u8, handle: FDS[fd].handle.load(Ordering::Acquire) })
}

/// `WriteFile` of all `n` bytes at `buf`. Returns the bytes written, or
/// `None` after recording the OS error in `st`.
fn write_all(st: State, h: u64, buf: u64, n: u64) -> Option<u64> {
    let mut done = 0;
    while done < n {
        let chunk = (n - done).min(u64::from(u32::MAX >> 1)) as u32;
        let mut written: u32 = 0;
        if WriteFile(h, buf + done, chunk, ptr::addr_of(&mut written), 0) == 0 {
            if done > 0 {
                return Some(done);
            }
            set_os_error_in(st, GetLastError());
            return None;
        }
        if written == 0 {
            break;
        }
        done += u64::from(written);
    }
    Some(done)
}

/// `_write` without the descriptor check. Returns the source bytes
/// written, or -1 with the error in `st`.
pub fn write_raw(st: State, fd: i32, buf: u64, n: u64) -> i64 {
    if n == 0 {
        return 0;
    }
    let f = flags(fd);
    let h = handle(fd);
    if f & FAPPEND != 0 {
        SetFilePointerEx(h, 0, 0, 2);
    }
    if f & FTEXT == 0 {
        return match write_all(st, h, buf, n) {
            Some(0) => {
                // Nothing written and no error: a full disk, unless a
                // device swallowed a Ctrl+Z.
                if f & FDEV != 0 && ptr::read_u8(buf) == CTRL_Z {
                    return 0;
                }
                errno::set_in(st, ENOSPC);
                st.doserrno().write(0);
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
        match write_all(st, h, ptr::addr_of(&mut out), k as u64) {
            Some(w) if w as usize == k => {}
            Some(_) => {
                // A short write: count the source bytes that went out.
                return if start == 0 { -1 } else { start as i64 };
            }
            None => return if start == 0 { -1 } else { start as i64 },
        }
    }
    n as i64
}

twin! {
    /// `int _write(int fd, const void *buffer, unsigned count)`
    _write, _o__write => write_in(fd: i32, buffer: Ptr, count: u32) -> i32
}

fn write_in(st: State, fd: i32, buffer: u64, count: u32) -> i32 {
    if check_in(st, fd).is_none() {
        return -1;
    }
    if count > 0 && buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    write_raw(st, fd, buffer, u64::from(count)) as i32
}

/// `ReadFile` into `buf`; `Some(0)` at the end (a broken pipe ends a pipe).
/// An error is recorded in `st`.
fn read_some(st: State, fd: i32, buf: u64, n: u32) -> Option<u32> {
    let mut got: u32 = 0;
    if ReadFile(handle(fd), buf, n, ptr::addr_of(&mut got), 0) == 0 {
        let e = GetLastError();
        if e == 109 {
            return Some(0);
        }
        if e == 5 {
            errno::set_in(st, EBADF);
            st.doserrno().write(e);
            return None;
        }
        set_os_error_in(st, e);
        return None;
    }
    Some(got)
}

/// `_read` without the descriptor check. Returns the bytes stored, 0 at
/// the end, or -1 with the error in `st`.
pub fn read_raw(st: State, fd: i32, buf: u64, n: u32) -> i32 {
    if n == 0 {
        return 0;
    }
    let f = flags(fd);
    if f & FEOFLAG != 0 {
        return 0;
    }
    let slot = &FDS[fd as usize];
    let mut have = 0u32;
    let la = slot.lookahead.swap(0, Ordering::AcqRel);
    if la != 0 {
        ptr::write_u8(buf, la as u8);
        have = 1;
    }
    if have < n {
        match read_some(st, fd, buf + u64::from(have), n - have) {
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
                    set_flags(fd, flags(fd) | FEOFLAG);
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
            match read_some(st, fd, ptr::addr_of(&mut next), 1) {
                Some(1) if next == b'\n' => win[k] = b'\n',
                Some(1) => {
                    win[k] = b'\r';
                    if f & (FDEV | FPIPE) != 0 {
                        slot.lookahead.store(0x100 | u32::from(next), Ordering::Release);
                    } else {
                        SetFilePointerEx(handle(fd), -1, 0, 1);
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

twin! {
    /// `int _read(int fd, void *buffer, unsigned count)`
    _read, _o__read => read_in(fd: i32, buffer: Ptr, count: u32) -> i32
}

fn read_in(st: State, fd: i32, buffer: u64, count: u32) -> i32 {
    if check_in(st, fd).is_none() {
        return -1;
    }
    if count > i32::MAX as u32 || (count > 0 && buffer == 0) {
        return invalid::fail_in(st, -1);
    }
    read_raw(st, fd, buffer, count)
}

twin! {
    /// `__int64 _lseeki64(int fd, __int64 offset, int origin)`
    _lseeki64, _o__lseeki64 => lseeki64_in(fd: i32, offset: i64, origin: i32) -> i64
}

/// [`_lseeki64`] reporting in `st` (D154).
pub fn lseeki64_in(st: State, fd: i32, offset: i64, origin: i32) -> i64 {
    if check_in(st, fd).is_none() {
        return -1;
    }
    if !(0..=2).contains(&origin) {
        return invalid::fail_in(st, -1);
    }
    let mut pos: i64 = 0;
    if SetFilePointerEx(handle(fd), offset, ptr::addr_of(&mut pos), origin as u32) == 0 {
        set_os_error_in(st, GetLastError());
        return -1;
    }
    set_flags(fd, flags(fd) & !FEOFLAG);
    FDS[fd as usize].lookahead.store(0, Ordering::Release);
    pos
}

/// `__int64 _telli64(int fd)` (D796): `_lseeki64(fd, 0, SEEK_CUR)` (Learn
/// "_tell, _telli64": the position, or -1 with `EBADF` for a bad
/// descriptor after the invalid-parameter handler).
fn telli64_in(st: State, fd: i32) -> i64 {
    lseeki64_in(st, fd, 0, 1)
}

twin! {
    /// `__int64 _telli64(int fd)`: see [`telli64_in`].
    _telli64, _o__telli64 => telli64_in(fd: i32) -> i64
}

/// `__int64 _filelengthi64(int fd)` (D796): the end's offset, the position
/// put back (Learn "_filelength, _filelengthi64": a bad descriptor is an
/// invalid parameter, -1 with `EBADF`).
fn filelengthi64_in(st: State, fd: i32) -> i64 {
    let here = lseeki64_in(st, fd, 0, 1);
    if here < 0 {
        return -1;
    }
    let end = lseeki64_in(st, fd, 0, 2);
    if end != here {
        lseeki64_in(st, fd, here, 0);
    }
    end
}

twin! {
    /// `__int64 _filelengthi64(int fd)`: see [`filelengthi64_in`].
    _filelengthi64, _o__filelengthi64 => filelengthi64_in(fd: i32) -> i64
}

/// `long _filelength(int fd)` (D893): [`filelengthi64_in`]; a length
/// above `LONG_MAX` is -1 with `EINVAL` (inferred, as `_lseek`'s result).
fn filelength_in(st: State, fd: i32) -> i32 {
    let r = filelengthi64_in(st, fd);
    if r > i64::from(i32::MAX) {
        errno::set_in(st, EINVAL);
        return -1;
    }
    r as i32
}

twin! {
    /// `long _filelength(int fd)`: see [`filelength_in`].
    _filelength, _o__filelength => filelength_in(fd: i32) -> i32
}

/// `long _tell(int fd)` (D893): `_lseek(fd, 0, SEEK_CUR)` (Learn "_tell,
/// _telli64").
fn tell_in(st: State, fd: i32) -> i32 {
    lseek_in(st, fd, 0, 1)
}

twin! {
    /// `long _tell(int fd)`: see [`tell_in`].
    _tell, _o__tell => tell_in(fd: i32) -> i32
}

/// `int _eof(int fd)` (D893, Learn "_eof"): 1 when the position is the
/// end of the file, 0 when it is not, -1 on an error; a bad descriptor is
/// an invalid parameter with `EBADF`. The position is put back, and the
/// descriptor's flags are not touched.
fn eof_in(st: State, fd: i32) -> i32 {
    if check_in(st, fd).is_none() {
        return -1;
    }
    let h = handle(fd);
    let (mut here, mut end) = (0i64, 0i64);
    if SetFilePointerEx(h, 0, ptr::addr_of(&mut here), 1) == 0 || SetFilePointerEx(h, 0, ptr::addr_of(&mut end), 2) == 0
    {
        set_os_error_in(st, GetLastError());
        return -1;
    }
    SetFilePointerEx(h, here, 0, 0);
    i32::from(here == end)
}

twin! {
    /// `int _eof(int fd)`: see [`eof_in`].
    _eof, _o__eof => eof_in(fd: i32) -> i32
}

fn lseek_in(st: State, fd: i32, offset: i32, origin: i32) -> i32 {
    let r = lseeki64_in(st, fd, i64::from(offset), origin);
    if r > i64::from(i32::MAX) {
        errno::set_in(st, EINVAL);
        return -1;
    }
    r as i32
}

twin! {
    /// `long _lseek(int fd, long offset, int origin)`
    _lseek, _o__lseek => lseek_in(fd: i32, offset: i32, origin: i32) -> i32
}

twin! {
    /// `int _close(int fd)`: stdout and stderr sharing one handle leave it
    /// open for the other.
    _close, _o__close => close_in(fd: i32) -> i32
}

/// [`_close`] reporting in `st` (D154).
pub fn close_in(st: State, fd: i32) -> i32 {
    if check_in(st, fd).is_none() {
        return -1;
    }
    let h = handle(fd);
    let other = match fd {
        1 => 2,
        2 => 1,
        _ => -1,
    };
    let shared = other >= 0 && flags(other) & FOPEN != 0 && handle(other) == h;
    let ok = shared || CloseHandle(h) != 0;
    let e = GetLastError();
    FDS[fd as usize].handle.store(0, Ordering::Release);
    set_flags(fd, 0);
    if !ok {
        set_os_error_in(st, e);
        return -1;
    }
    0
}

fn get_osfhandle_in(st: State, fd: i32) -> u64 {
    if check_in(st, fd).is_none() {
        return INVALID_HANDLE;
    }
    handle(fd)
}

twin! {
    /// `intptr_t _get_osfhandle(int fd)`
    _get_osfhandle, _o__get_osfhandle => get_osfhandle_in(fd: i32) -> u64
}

fn open_osfhandle_in(st: State, h: u64, oflags: i32) -> i32 {
    let kind = type_flags(h);
    let mut f = kind;
    if oflags & O_APPEND != 0 {
        f |= FAPPEND;
    }
    if oflags & O_NOINHERIT != 0 {
        f |= FNOINHERIT;
    }
    if oflags & O_BINARY == 0 && (oflags & O_TEXT != 0 || crate::startup::fmode_in(st) & O_BINARY == 0) {
        f |= FTEXT;
    }
    allocate_in(st, h, f)
}

twin! {
    /// `int _open_osfhandle(intptr_t handle, int flags)`: neither text nor
    /// binary asked for takes the state's `_fmode`, the twin the OS
    /// state's own (D888); `EMFILE` in the state.
    _open_osfhandle, _o__open_osfhandle => open_osfhandle_in(h: SPtr, oflags: i32) -> i32
}

fn isatty_in(st: State, fd: i32) -> i32 {
    if fd < 0 || fd as usize >= MAX_FDS {
        invalid::parameter_for(st);
        errno::set_in(st, EBADF);
        return 0;
    }
    (flags(fd) & FOPEN != 0 && flags(fd) & FDEV != 0) as i32 * FDEV as i32
}

twin! {
    /// `int _isatty(int fd)`: the device bit (0x40) for a character device.
    _isatty, _o__isatty => isatty_in(fd: i32) -> i32
}

twin! {
    /// `int _setmode(int fd, int mode)`: returns the previous mode.
    _setmode, _o__setmode => setmode_in(fd: i32, mode: i32) -> i32
}

fn setmode_in(st: State, fd: i32, mode: i32) -> i32 {
    let Some(f) = check_in(st, fd) else { return -1 };
    if ![O_TEXT, O_BINARY, O_WTEXT, O_U8TEXT, O_U16TEXT].contains(&mode) {
        return invalid::fail_in(st, -1);
    }
    if mode & (O_WTEXT | O_U8TEXT | O_U16TEXT) != 0 {
        // Unicode text modes come when a program needs them (D105).
        errno::set_in(st, EINVAL);
        return -1;
    }
    let old = if f & FTEXT != 0 { O_TEXT } else { O_BINARY };
    set_flags(fd, if mode == O_TEXT { f | FTEXT } else { f & !FTEXT });
    old
}

twin! {
    /// `int _commit(int fd)`
    _commit, _o__commit => commit_in(fd: i32) -> i32
}

fn commit_in(st: State, fd: i32) -> i32 {
    if check_in(st, fd).is_none() {
        return -1;
    }
    if FlushFileBuffers(handle(fd)) == 0 {
        let e = GetLastError();
        st.doserrno().write(e);
        errno::set_in(st, EBADF);
        return -1;
    }
    0
}
