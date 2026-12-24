//! Opening descriptors by name and the file system by name (D105, D178):
//! `_open`, `_sopen_s` and their wide forms, `_fstat64`, `_stat64`,
//! `_futime64`, `_chsize_s`, `_unlink`, `remove`, `_access` and
//! `_fullpath`, over kernelbase's wide functions and `crt::fileinfo`.
//!
//! Narrow names are converted with the ANSI code page, or UTF-8 in a UTF-8
//! locale (D105, D177). An OS error is recorded in `_doserrno` and `errno`
//! with Windows' table. A NULL name, a bad descriptor or bad flags is an
//! invalid parameter, as UCRT's parameter validation describes. The
//! descriptor, wide-name and narrow-name functions have `_o_` twins over the
//! same cores, which report in the OS CRT state (D154, D887); a narrow-name
//! twin converts the name in the OS locale (D888, D890).

use core::sync::atomic::{AtomicI32, Ordering};
use nt_types::Ptr;

use crt::abi::{Stat32, Stat32i64, Stat64, Stat64i32, Utimbuf32, Utimbuf64};
use crt::fileinfo::{self, oflag, share, stat};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::{ByHandleFileInformation, FileTime, SecurityAttributes, Win32FileAttributeData};

use crate::errno::{self, EACCES, EINVAL, ENOENT, ERANGE, State};
use crate::imports::{
    CloseHandle, CreateFileW, DeleteFileW, GetCurrentDirectoryW, GetFileAttributesExW, GetFileAttributesW,
    GetFileInformationByHandle, GetFullPathNameW, GetLastError, SetEndOfFile, SetFilePointerEx, SetFileTime,
    WideCharToMultiByte,
};
use crate::lowio::{self, FAPPEND, FDEV, FPIPE, FTEXT};
use crate::{heap, invalid, stdio};

const INVALID_HANDLE: u64 = u64::MAX;
const INVALID_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
/// `MAX_PATH`, the size `_fullpath` allocates when given no buffer.
const MAX_PATH: u64 = 260;

/// `_umask`'s mask; `_open` clears these `pmode` bits.
static UMASK: AtomicI32 = AtomicI32::new(0);

/// Run `f` on the wide form of the narrow name `path`.
pub(crate) fn with_wide<T>(path: u64, fail: T, f: impl FnOnce(u64) -> T) -> T {
    with_wide_in(State::App, path, fail, f)
}

/// [`with_wide`] in CRT state `st`: the name widens with the file code page
/// of `st`'s locale, a failure recorded in `st` (D888, D890).
pub(crate) fn with_wide_in<T>(st: State, path: u64, fail: T, f: impl FnOnce(u64) -> T) -> T {
    let w = stdio::widen_in(st, path);
    if w == 0 {
        return fail;
    }
    let r = f(w);
    heap::release(w);
    r
}

/// 0 if the call succeeded, else -1 with the OS error recorded in `st`.
fn os(st: State, ok: u32) -> i32 {
    if ok != 0 {
        0
    } else {
        lowio::set_os_error_in(st, GetLastError());
        -1
    }
}

// ------------------------------------------------------------- opening

/// Open the wide name `path`: the new descriptor, or -1 with `errno`.
fn open_wide(path: u64, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    open_wide_in(State::App, path, oflags, shflag, pmode)
}

/// [`open_wide`] in `st` (D154): `st`'s `_fmode` (D888), the one `_umask`
/// (D888: shared), the errors in `st`.
fn open_wide_in(st: State, path: u64, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    if oflags & (oflag::WTEXT | oflag::U16TEXT | oflag::U8TEXT) != 0 {
        // Unicode text modes come when a program needs them (D105).
        errno::set_in(st, EINVAL);
        return -1;
    }
    let Some(args) = fileinfo::create_args(oflags, shflag, pmode & !UMASK.load(Ordering::Relaxed)) else {
        return invalid::fail_in(st, -1);
    };
    let mut sa = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(args.inherit),
        ..SecurityAttributes::default()
    };
    let h = CreateFileW(path, args.access, args.share, ptr::addr_of(&mut sa), args.disposition, args.attributes, 0);
    if h == INVALID_HANDLE {
        lowio::set_os_error_in(st, GetLastError());
        return -1;
    }
    let mut f = lowio::type_flags(h);
    if oflags & oflag::APPEND != 0 {
        f |= FAPPEND;
    }
    if !args.inherit {
        f |= lowio::FNOINHERIT;
    }
    if oflags & oflag::BINARY == 0 && (oflags & oflag::TEXT != 0 || crate::startup::fmode_in(st) & oflag::BINARY == 0) {
        f |= FTEXT;
    }
    let fd = lowio::allocate_in(st, h, f);
    if fd < 0 {
        CloseHandle(h);
    }
    fd
}

/// `int _open(const char *path, int oflag, ...)`: the optional `pmode` is
/// in its register either way (D103). Shared for reading and writing.
#[unsafe(no_mangle)]
pub extern "C" fn _open(path: Ptr, oflags: i32, pmode: i32) -> i32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return invalid::fail(-1);
    }
    with_wide(path, -1, |w| open_wide(w, oflags, share::DENYNO, pmode))
}

/// `int _wopen(const wchar_t *path, int oflag, ...)`
#[unsafe(no_mangle)]
pub extern "C" fn _wopen(path: Ptr, oflags: i32, pmode: i32) -> i32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return invalid::fail(-1);
    }
    open_wide(path, oflags, share::DENYNO, pmode)
}

/// `_sopen_s` and `_wsopen_s` in `st` (D154): the narrow name widens with
/// the file code page of `st`'s locale (D888, D890).
fn sopen_s(st: State, fd: u64, path: u64, oflags: i32, shflag: i32, pmode: i32, wide: bool) -> i32 {
    if fd == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_u32(fd, u32::MAX);
    if path == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let r = if wide {
        open_wide_in(st, path, oflags, shflag, pmode)
    } else {
        with_wide_in(st, path, -1, |w| open_wide_in(st, w, oflags, shflag, pmode))
    };
    ptr::write_u32(fd, r as u32);
    if r < 0 { errno::get_in(st) } else { 0 }
}

fn sopen_s_in(st: State, fd: u64, path: u64, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    sopen_s(st, fd, path, oflags, shflag, pmode, false)
}

twin! {
    /// `errno_t _sopen_s(int *pfh, const char *path, int oflag, int shflag,
    /// int pmode)`: the twin takes the OS state's `_fmode` and file code page
    /// (D888, D890).
    _sopen_s, _o__sopen_s => sopen_s_in(fd: Ptr, path: Ptr, oflags: i32, shflag: i32, pmode: i32) -> i32
}

fn wsopen_s_in(st: State, fd: u64, path: u64, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    sopen_s(st, fd, path, oflags, shflag, pmode, true)
}

twin! {
    /// `errno_t _wsopen_s(int *pfh, const wchar_t *path, int oflag, int
    /// shflag, int pmode)`: the twin takes the OS state's `_fmode` (D888).
    _wsopen_s, _o__wsopen_s => wsopen_s_in(fd: Ptr, path: Ptr, oflags: i32, shflag: i32, pmode: i32) -> i32
}

/// `_wsopen_dispatch` (D892): the function the SDK's inline `_wsopen` and
/// `_wopen` reach, `_wsopen_s` with the arguments in another order. Its
/// `secure` flag selects between the `_s` and the plain validation in
/// Microsoft's CRT; minwine's two validate alike, so it is not read.
fn wsopen_dispatch_in(st: State, path: u64, oflags: i32, shflag: i32, pmode: i32, fd: u64, _secure: i32) -> i32 {
    sopen_s(st, fd, path, oflags, shflag, pmode, true)
}

twin! {
    /// `errno_t _wsopen_dispatch(const wchar_t *path, int oflag, int shflag,
    /// int pmode, int *pfh, int secure)`: see [`wsopen_dispatch_in`]; the
    /// twin takes the OS state's `_fmode` (D888).
    _wsopen_dispatch, _o__wsopen_dispatch =>
        wsopen_dispatch_in(path: Ptr, oflags: i32, shflag: i32, pmode: i32, fd: Ptr, secure: i32) -> i32
}

/// `_creat` (D892): `_open(path, _O_CREAT | _O_TRUNC | _O_RDWR, pmode)`
/// (Learn "_creat, _wcreat"), the name converted as every narrow name is;
/// NULL is an invalid parameter.
fn creat_in(st: State, path: u64, pmode: i32) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    let oflags = oflag::CREAT | oflag::TRUNC | oflag::RDWR;
    with_wide_in(st, path, -1, |w| open_wide_in(st, w, oflags, share::DENYNO, pmode))
}

twin! {
    /// `int _creat(const char *path, int pmode)`: see [`creat_in`]; the twin
    /// takes the OS state's `_fmode` and file code page (D888, D890).
    _creat, _o__creat => creat_in(path: Ptr, pmode: i32) -> i32
}

/// `_wcreat` (D893): `_creat` with a wide name (Learn "_creat, _wcreat").
fn wcreat_in(st: State, path: u64, pmode: i32) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    open_wide_in(st, path, oflag::CREAT | oflag::TRUNC | oflag::RDWR, share::DENYNO, pmode)
}

twin! {
    /// `int _wcreat(const wchar_t *path, int pmode)`: see [`wcreat_in`]; the
    /// twin takes the OS state's `_fmode` (D888).
    _wcreat, _o__wcreat => wcreat_in(path: Ptr, pmode: i32) -> i32
}

/// `_sopen` (D893): `_open` with the sharing `shflag` (Learn "_sopen,
/// _wsopen"): the descriptor, or -1 with `errno`; a NULL name or a bad
/// flag is an invalid parameter. The name converts as every narrow name.
fn sopen_in(st: State, path: u64, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| open_wide_in(st, w, oflags, shflag, pmode))
}

twin! {
    /// `int _sopen(const char *path, int oflag, int shflag, ...)`: see
    /// [`sopen_in`]; the optional `pmode` is in its register either way
    /// (D103). The twin takes the OS state's `_fmode` and file code page.
    _sopen, _o__sopen => sopen_in(path: Ptr, oflags: i32, shflag: i32, pmode: i32) -> i32
}

/// `int _wsopen(const wchar_t *path, int oflag, int shflag, ...)` (D1161):
/// [`sopen_in`] with a wide name.
#[unsafe(no_mangle)]
pub extern "C" fn _wsopen(path: Ptr, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return invalid::fail_in(State::App, -1);
    }
    open_wide_in(State::App, path, oflags, shflag, pmode)
}

/// `_sopen_dispatch` (D893): the narrow [`wsopen_dispatch_in`], what the
/// SDK's inline `_sopen` and `_open` reach; `secure` is not read, as there.
fn sopen_dispatch_in(st: State, path: u64, oflags: i32, shflag: i32, pmode: i32, fd: u64, _secure: i32) -> i32 {
    sopen_s(st, fd, path, oflags, shflag, pmode, false)
}

twin! {
    /// `errno_t _sopen_dispatch(const char *path, int oflag, int shflag, int
    /// pmode, int *pfh, int secure)`: see [`sopen_dispatch_in`].
    _sopen_dispatch, _o__sopen_dispatch =>
        sopen_dispatch_in(path: Ptr, oflags: i32, shflag: i32, pmode: i32, fd: Ptr, secure: i32) -> i32
}

/// `int _umask(int pmode)`: the previous mask.
#[unsafe(no_mangle)]
pub extern "C" fn _umask(mode: i32) -> i32 {
    UMASK.swap(mode & (fileinfo::S_IREAD | fileinfo::S_IWRITE), Ordering::Relaxed)
}

/// `_umask_s` (D893, Learn's error table): a NULL `pOldMode` or a mode with
/// bits other than `_S_IREAD` and `_S_IWRITE` is an invalid parameter
/// (`EINVAL`), the mask unchanged; else the old mask in `*pOldMode`. The
/// mask is the one both states share (D888).
fn umask_s_in(st: State, mode: i32, old: u64) -> i32 {
    if old == 0 || mode & !(fileinfo::S_IREAD | fileinfo::S_IWRITE) != 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_u32(old, _umask(mode) as u32);
    0
}

twin! {
    /// `errno_t _umask_s(int mode, int *pOldMode)`: see [`umask_s_in`].
    _umask_s, _o__umask_s => umask_s_in(mode: i32, old: Ptr) -> i32
}

// ------------------------------------------------------------- stat

/// A `FILETIME` as `time_t`.
fn unix(t: FileTime) -> i64 {
    fileinfo::unix_time(t.ticks())
}

/// A size kernelbase gives as high and low halves.
fn size(high: u32, low: u32) -> i64 {
    (u64::from(low) | (u64::from(high) << 32)) as i64
}

twin! {
    /// `int _fstat64(int fd, struct _stat64 *buffer)`: a device or pipe has
    /// the descriptor as `st_dev` and `st_rdev`, a disk file 0.
    _fstat64, _o__fstat64 => fstat64_in(fd: i32, buffer: Ptr) -> i32
}

fn fstat64_in(st: State, fd: i32, buffer: u64) -> i32 {
    let Some(f) = lowio::check_in(st, fd) else { return -1 };
    if buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    // Zeroed before the query, so a failed call leaves it zero; then
    // field by field, as before.
    let b = GuestPtr::<Stat64>::new(buffer);
    b.write(Stat64::default());
    let rw = stat::S_IREAD | stat::S_IWRITE;
    let rw = rw | (rw >> 3) | (rw >> 6);
    if f & (FDEV | FPIPE) != 0 {
        let kind = if f & FDEV != 0 { stat::S_IFCHR } else { stat::S_IFIFO };
        field!(b, Stat64.mode).write(kind | rw);
        field!(b, Stat64.nlink).write(1);
        field!(b, Stat64.dev).write(fd as u32);
        field!(b, Stat64.rdev).write(fd as u32);
        return 0;
    }
    let mut info = ByHandleFileInformation::default();
    if GetFileInformationByHandle(lowio::handle(fd), ptr::addr_of(&mut info)) == 0 {
        lowio::set_os_error_in(st, GetLastError());
        return -1;
    }
    let a = info.file_attributes;
    let mode = if a & FILE_ATTRIBUTE_DIRECTORY != 0 { fileinfo::mode(a, b"") } else { fileinfo::mode(a, b"txt") };
    field!(b, Stat64.mode).write(mode);
    field!(b, Stat64.nlink).write(info.number_of_links as i16);
    field!(b, Stat64.size).write(size(info.file_size_high, info.file_size_low));
    field!(b, Stat64.ctime).write(unix(info.creation_time));
    field!(b, Stat64.atime).write(unix(info.last_access_time));
    field!(b, Stat64.mtime).write(unix(info.last_write_time));
    0
}

/// `_fstat64i32` (D892): `_fstat64` with a 32-bit `st_size`; a size above
/// 2 GiB - 1 is `EOVERFLOW`, as `_wstat64i32` (unverified choice). The
/// checks come in `_fstat64`'s order.
fn fstat64i32_in(st: State, fd: i32, buffer: u64) -> i32 {
    if buffer == 0 {
        return fstat64_in(st, fd, 0);
    }
    let mut full = Stat64::default();
    if fstat64_in(st, fd, ptr::addr_of(&mut full)) != 0 {
        return -1;
    }
    if full.size as u64 > i32::MAX as u64 {
        errno::set_in(st, EOVERFLOW);
        return -1;
    }
    GuestPtr::<Stat64i32>::new(buffer).write(Stat64i32 {
        dev: full.dev,
        ino: full.ino,
        mode: full.mode,
        nlink: full.nlink,
        uid: full.uid,
        gid: full.gid,
        _pad0: full._pad0,
        rdev: full.rdev,
        size: full.size as i32,
        atime: full.atime,
        mtime: full.mtime,
        ctime: full.ctime,
    });
    0
}

/// `EOVERFLOW` (`errno.h`).
const EOVERFLOW: i32 = 132;

twin! {
    /// `int _fstat64i32(int fd, struct _stat64i32 *buffer)`: see
    /// [`fstat64i32_in`].
    _fstat64i32, _o__fstat64i32 => fstat64i32_in(fd: i32, buffer: Ptr) -> i32
}

/// `full` as a `_stat32i64`: each time past 2038 -1 (D892's rule).
pub(crate) fn to_stat32i64(full: &Stat64) -> Stat32i64 {
    use crate::time::time32;
    Stat32i64 {
        dev: full.dev,
        ino: full.ino,
        mode: full.mode,
        nlink: full.nlink,
        uid: full.uid,
        gid: full.gid,
        _pad0: 0,
        rdev: full.rdev,
        _pad1: 0,
        size: full.size,
        atime: time32(full.atime),
        mtime: time32(full.mtime),
        ctime: time32(full.ctime),
        _pad2: 0,
    }
}

/// `full` as a `_stat32i64` at `buffer`, 0: a time that does not fit in 32
/// bits is -1 and sets `EINVAL` in `st` without the handler, the call still
/// succeeding (D897, r3 `misc-stat32i64 result=0 errno=22 iph=0/0
/// ... mtime=0xffffffff` for `_stat32i64`; the wide and descriptor forms
/// inferred the same).
pub(crate) fn store_stat32i64(st: State, full: &Stat64, buffer: u64) -> i32 {
    if [full.atime, full.mtime, full.ctime].iter().any(|&t| i32::try_from(t).is_err()) {
        errno::set_in(st, EINVAL);
    }
    GuestPtr::<Stat32i64>::new(buffer).write(to_stat32i64(full));
    0
}

/// `full` as a `_stat32` at `buffer` (D893): a size above 2 GiB - 1 is
/// `EOVERFLOW` in `st`, as `_stat64i32`'s; each time past 2038 -1.
pub(crate) fn store_stat32(st: State, full: &Stat64, buffer: u64) -> i32 {
    use crate::time::time32;
    if full.size as u64 > i32::MAX as u64 {
        errno::set_in(st, EOVERFLOW);
        return -1;
    }
    GuestPtr::<Stat32>::new(buffer).write(Stat32 {
        dev: full.dev,
        ino: full.ino,
        mode: full.mode,
        nlink: full.nlink,
        uid: full.uid,
        gid: full.gid,
        _pad0: 0,
        rdev: full.rdev,
        size: full.size as i32,
        atime: time32(full.atime),
        mtime: time32(full.mtime),
        ctime: time32(full.ctime),
    });
    0
}

/// `_fstat32` (D893): `_fstat64` into a `_stat32`, the checks in
/// `_fstat64`'s order (Learn "_fstat, ...": a bad descriptor `EBADF`, a
/// NULL buffer `EINVAL`, both through the handler).
fn fstat32_in(st: State, fd: i32, buffer: u64) -> i32 {
    if buffer == 0 {
        return fstat64_in(st, fd, 0);
    }
    let mut full = Stat64::default();
    if fstat64_in(st, fd, ptr::addr_of(&mut full)) != 0 {
        return -1;
    }
    store_stat32(st, &full, buffer)
}

twin! {
    /// `int _fstat32(int fd, struct _stat32 *buffer)`: see [`fstat32_in`].
    _fstat32, _o__fstat32 => fstat32_in(fd: i32, buffer: Ptr) -> i32
}

/// `_fstat32i64` (D893): `_fstat64` with 32-bit times.
fn fstat32i64_in(st: State, fd: i32, buffer: u64) -> i32 {
    if buffer == 0 {
        return fstat64_in(st, fd, 0);
    }
    let mut full = Stat64::default();
    if fstat64_in(st, fd, ptr::addr_of(&mut full)) != 0 {
        return -1;
    }
    store_stat32i64(st, &full, buffer)
}

twin! {
    /// `int _fstat32i64(int fd, struct _stat32i64 *buffer)`: see
    /// [`fstat32i64_in`].
    _fstat32i64, _o__fstat32i64 => fstat32i64_in(fd: i32, buffer: Ptr) -> i32
}

/// The drive number (A: is 0) a wide path names, or the current drive's;
/// a failure to read the current directory is recorded in `st`.
pub(crate) fn drive_of(st: State, w: u64) -> u32 {
    let letter = |c: u16| {
        let c = (c as u8).to_ascii_uppercase();
        c.is_ascii_uppercase().then(|| u32::from(c - b'A'))
    };
    if GuestPtr::<u16>::new(w).add(1).read() == u16::from(b':')
        && let Some(d) = letter(ptr::read_u16(w))
    {
        return d;
    }
    match wide_result(st, GetCurrentDirectoryW) {
        Some(cwd) => {
            let d = if GuestPtr::<u16>::new(cwd).add(1).read() == u16::from(b':') {
                letter(ptr::read_u16(cwd))
            } else {
                None
            };
            heap::release(cwd);
            d.unwrap_or(0)
        }
        None => 0,
    }
}

/// The lowercase extension of the wide name at `w`, up to three letters.
fn extension(w: u64, out: &mut [u8; 3]) -> usize {
    let units = GuestPtr::<u16>::new(w);
    let n = ptr::wcslen(w);
    for k in 1..=3usize.min(n.saturating_sub(1)) {
        if units.add(n - k - 1).read() == u16::from(b'.') {
            for (i, o) in out.iter_mut().enumerate().take(k) {
                *o = (units.add(n - k + i).read() as u8).to_ascii_lowercase();
            }
            return k;
        }
    }
    0
}

/// `_wstat64` on the wide name `w`, errors recorded in `st`.
pub(crate) fn stat_wide(st: State, w: u64, buffer: u64) -> i32 {
    let n = ptr::wcslen(w);
    if GuestSlice::new(GuestPtr::<u16>::new(w), n).iter().any(|c| matches!(c, 0x2a | 0x3f)) {
        // A name with wildcards names no file.
        errno::set_in(st, ENOENT);
        return -1;
    }
    let mut data = Win32FileAttributeData::default();
    if GetFileAttributesExW(w, 0, ptr::addr_of(&mut data)) == 0 {
        lowio::set_os_error_in(st, GetLastError());
        return -1;
    }
    let a = data.file_attributes;
    let mut ext = [0u8; 3];
    let k = extension(w, &mut ext);
    let drive = drive_of(st, w);
    // All 56 bytes, the holes zero, as the zero fill and field stores
    // before it wrote them.
    GuestPtr::<Stat64>::new(buffer).write(Stat64 {
        dev: drive,
        rdev: drive,
        mode: fileinfo::mode(a, &ext[..k]),
        nlink: 1,
        size: if a & FILE_ATTRIBUTE_DIRECTORY == 0 { size(data.file_size_high, data.file_size_low) } else { 0 },
        ctime: unix(data.creation_time),
        atime: unix(data.last_access_time),
        mtime: unix(data.last_write_time),
        ..Stat64::default()
    });
    0
}

fn stat64_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| stat_wide(st, w, buffer))
}

// The narrow-name calls below and their OS-mode twins (D888, D890): the
// twin converts the name in the OS locale and reports in the OS state.

twin! {
    /// `int _stat64(const char *path, struct _stat64 *buffer)`
    _stat64, _o__stat64 => stat64_in(path: Ptr, buffer: Ptr) -> i32
}

twin! {
    /// `int _wstat64(const wchar_t *path, struct _stat64 *buffer)`
    _wstat64, _o__wstat64 => wstat64_in(path: Ptr, buffer: Ptr) -> i32
}

fn wstat64_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    stat_wide(st, path, buffer)
}

twin! {
    /// `int _futime64(int fd, struct __utimbuf64 *times)`: the access and
    /// modification times (`actime`, `modtime`), or now when `times` is NULL.
    /// A time before 1970 or past year 3000 is `EINVAL`.
    _futime64, _o__futime64 => futime64_in(fd: i32, times: Ptr) -> i32
}

fn futime64_in(st: State, fd: i32, times: u64) -> i32 {
    futime_at(st, fd, times, false)
}

/// `_futime64`, or with `t32` `_futime32` (D893: a `__utimbuf32`, a time
/// past 23:59:59 January 18, 2038, UTC refused as one before 1970 is).
fn futime_at(st: State, fd: i32, times: u64, t32: bool) -> i32 {
    if lowio::check_in(st, fd).is_none() {
        return -1;
    }
    let (mut access, mut write) = if times == 0 {
        let mut now = 0u64;
        crate::imports::GetSystemTimeAsFileTime(ptr::addr_of(&mut now));
        (now, now)
    } else {
        let (a, m) = if t32 {
            let t = GuestPtr::<Utimbuf32>::new(times);
            (i64::from(field!(t, Utimbuf32.actime).read()), i64::from(field!(t, Utimbuf32.modtime).read()))
        } else {
            let t = GuestPtr::<Utimbuf64>::new(times);
            (field!(t, Utimbuf64.actime).read(), field!(t, Utimbuf64.modtime).read())
        };
        let time = |v: i64| if t32 && v > crate::time::MAX_TIME32 { None } else { fileinfo::filetime(v) };
        match (time(a), time(m)) {
            (Some(a), Some(m)) => (a, m),
            _ => return invalid::fail_in(st, -1),
        }
    };
    if SetFileTime(lowio::handle(fd), 0, ptr::addr_of(&mut access), ptr::addr_of(&mut write)) == 0 {
        errno::set_in(st, EINVAL);
        return -1;
    }
    0
}

/// `int _utime64(const char *filename, struct __utimbuf64 *times)` (D796):
/// Learn "_utime, ...": "`_utime` is identical to `_futime` except that
/// the filename argument ... is a filename", and the process "must have
/// write access to the file". So the name is opened for reading and
/// writing (a directory or a read-only file is `EACCES`, a missing one
/// `ENOENT`, no descriptor left `EMFILE`), then `_futime64` sets the times
/// (`EINVAL` for a time it refuses) and the descriptor is closed. NULL is
/// an invalid parameter.
fn utime64_in(st: State, path: u64, times: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| utime_wide(st, w, times, false))
}

/// `_utime64`'s body on the wide name `w`; with `t32` the times are a
/// `__utimbuf32` (D893, as [`futime_at`]).
fn utime_wide(st: State, w: u64, times: u64, t32: bool) -> i32 {
    let fd = open_wide_in(st, w, oflag::RDWR | oflag::BINARY, share::DENYNO, 0);
    if fd < 0 {
        return -1;
    }
    let r = futime_at(st, fd, times, t32);
    let e = errno::get_in(st);
    lowio::close_in(st, fd);
    errno::set_in(st, e);
    r
}

fn utime32_in(st: State, path: u64, times: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| utime_wide(st, w, times, true))
}

fn wutime64_in(st: State, path: u64, times: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    utime_wide(st, path, times, false)
}

fn wutime32_in(st: State, path: u64, times: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    utime_wide(st, path, times, true)
}

fn futime32_in(st: State, fd: i32, times: u64) -> i32 {
    futime_at(st, fd, times, true)
}

twin! {
    /// `int _utime32(const char *filename, struct __utimbuf32 *times)` (D893):
    /// `_utime64` with 32-bit times; the twin converts in the OS locale.
    _utime32, _o__utime32 => utime32_in(path: Ptr, times: Ptr) -> i32
}

twin! {
    /// `int _wutime64(const wchar_t *filename, struct __utimbuf64 *times)`
    /// (D893): `_utime64` with a wide name.
    _wutime64, _o__wutime64 => wutime64_in(path: Ptr, times: Ptr) -> i32
}

twin! {
    /// `int _wutime32(const wchar_t *filename, struct __utimbuf32 *times)`
    _wutime32, _o__wutime32 => wutime32_in(path: Ptr, times: Ptr) -> i32
}

twin! {
    /// `int _futime32(int fd, struct __utimbuf32 *times)` (D893): see
    /// [`futime_at`].
    _futime32, _o__futime32 => futime32_in(fd: i32, times: Ptr) -> i32
}

twin! {
    /// `int _utime64(const char *filename, struct __utimbuf64 *times)`: see
    /// [`utime64_in`].
    _utime64, _o__utime64 => utime64_in(path: Ptr, times: Ptr) -> i32
}

/// `EEXIST`.
const EEXIST: i32 = 17;

/// `errno_t _mktemp_s(char *nameTemplate, size_t sizeInChars)` (D796),
/// Learn "_mktemp_s, _wmktemp_s": the template `baseXXXXXX` (checked by
/// `crt::fileinfo::mktemp_template`) becomes `base`, a letter from `a`,
/// and five digits of the calling thread's id; the letter advances while a
/// file of that name exists. A NULL template is `EINVAL`; a wrong form or
/// a size at or below the `X`s is `EINVAL` with an empty string; both
/// through the invalid-parameter handler. When `a` to `z` all exist the
/// result is `EEXIST` with an empty string, without the handler
/// (inferred: Learn says only that 26 names are the most). The probe's
/// errors do not change `errno`. Lead bytes are not told apart from a
/// trailing `X` (unobserved for DBCS pages, which minwine's locales do
/// not use).
fn mktemp_s_in(st: State, template: u64, size: u64) -> i32 {
    mktemp_at(st, template, size, false)
}

/// [`mktemp_s_in`] on a narrow or (`wide`) UTF-16 template, `size` in its
/// units (D893: `_wmktemp_s`, Learn "_mktemp_s, _wmktemp_s").
fn mktemp_at(st: State, template: u64, size: u64, wide: bool) -> i32 {
    if template == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let unit = |i: usize| -> u16 {
        if wide {
            GuestPtr::<u16>::new(template).add(i).read()
        } else {
            u16::from(GuestPtr::<u8>::new(template).add(i).read())
        }
    };
    let put = |i: usize, c: u8| {
        if wide {
            GuestPtr::<u16>::new(template).add(i).write(u16::from(c));
        } else {
            GuestPtr::<u8>::new(template).add(i).write(c);
        }
    };
    let mut len = 0u64;
    while len < size && unit(len as usize) != 0 {
        len += 1;
    }
    let tail = len.saturating_sub(fileinfo::MKTEMP_XS as u64) as usize;
    let xs = (tail..len as usize).filter(|&i| unit(i) == u16::from(b'X')).count();
    let Some(at) = fileinfo::mktemp_template(len, size, xs) else {
        if size != 0 {
            put(0, 0);
        }
        return invalid::fail_in(st, EINVAL);
    };
    for (i, d) in fileinfo::mktemp_digits(crate::imports::GetCurrentThreadId()).into_iter().enumerate() {
        put(at + 1 + i, d);
    }
    let saved = errno::get_in(st);
    for letter in b'a'..=b'z' {
        put(at, letter);
        let taken = if wide {
            GetFileAttributesW(template) != INVALID_ATTRIBUTES
        } else {
            with_wide_in(st, template, false, |w| GetFileAttributesW(w) != INVALID_ATTRIBUTES)
        };
        if !taken {
            errno::set_in(st, saved);
            return 0;
        }
    }
    put(0, 0);
    errno::set_in(st, EEXIST);
    EEXIST
}

fn wmktemp_s_in(st: State, template: u64, size: u64) -> i32 {
    mktemp_at(st, template, size, true)
}

twin! {
    /// `errno_t _wmktemp_s(wchar_t *nameTemplate, size_t sizeInChars)`
    /// (D893): see [`mktemp_at`].
    _wmktemp_s, _o__wmktemp_s => wmktemp_s_in(template: Ptr, size: Ptr) -> i32
}

/// `_mktemp` and `_wmktemp` (D893, Learn "_mktemp, _wmktemp"): the `_s`
/// form over the template's own length; the template, or NULL (a bad form
/// `EINVAL`, all 26 names taken `EEXIST` with an empty template). The
/// invalid-parameter handler runs where the `_s` form runs it (inferred:
/// Learn names no handler).
fn mktemp_plain(st: State, template: u64, wide: bool) -> u64 {
    let size = match template {
        0 => 0,
        t if wide => ptr::wcslen(t) as u64 + 1,
        t => ptr::strlen(t) as u64 + 1,
    };
    if mktemp_at(st, template, size, wide) == 0 { template } else { 0 }
}

fn mktemp_in(st: State, template: u64) -> u64 {
    mktemp_plain(st, template, false)
}

fn wmktemp_in(st: State, template: u64) -> u64 {
    mktemp_plain(st, template, true)
}

twin! {
    /// `char *_mktemp(char *nameTemplate)`: see [`mktemp_plain`]; the twin
    /// converts the name in the OS locale.
    _mktemp, _o__mktemp => mktemp_in(template: Ptr) -> u64
}

twin! {
    /// `wchar_t *_wmktemp(wchar_t *nameTemplate)`: see [`mktemp_plain`].
    _wmktemp, _o__wmktemp => wmktemp_in(template: Ptr) -> u64
}

twin! {
    /// `errno_t _mktemp_s(char *nameTemplate, size_t sizeInChars)`: see
    /// [`mktemp_s_in`].
    _mktemp_s, _o__mktemp_s => mktemp_s_in(template: Ptr, size: Ptr) -> i32
}

twin! {
    /// `errno_t _chsize_s(int fd, __int64 size)`: the file grows (with zeros)
    /// or shrinks to `size`; the file position is unchanged.
    _chsize_s, _o__chsize_s => chsize_s_in(fd: i32, size: i64) -> i32
}

fn chsize_s_in(st: State, fd: i32, size: i64) -> i32 {
    if lowio::check_in(st, fd).is_none() {
        return errno::get_in(st);
    }
    if size < 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let h = lowio::handle(fd);
    let mut here: i64 = 0;
    if SetFilePointerEx(h, 0, ptr::addr_of(&mut here), 1) == 0 || SetFilePointerEx(h, size, 0, 0) == 0 {
        lowio::set_os_error_in(st, GetLastError());
        return errno::get_in(st);
    }
    let ok = SetEndOfFile(h);
    let e = GetLastError();
    SetFilePointerEx(h, here, 0, 0);
    if ok == 0 {
        lowio::set_os_error_in(st, e);
        return errno::get_in(st);
    }
    0
}

/// `_chsize` (D892): `_chsize_s` with a `long` size, 0 or -1 with `errno`
/// (Learn "_chsize": `EBADF`, `ENOSPC`, `EINVAL`, the handler for a bad
/// descriptor or a negative size, as `_chsize_s`).
fn chsize_in(st: State, fd: i32, size: i32) -> i32 {
    if chsize_s_in(st, fd, i64::from(size)) == 0 { 0 } else { -1 }
}

twin! {
    /// `int _chsize(int fd, long size)`: see [`chsize_in`].
    _chsize, _o__chsize => chsize_in(fd: i32, size: i32) -> i32
}

// ------------------------------------------------------------- names

fn unlink_in(st: State, path: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| os(st, DeleteFileW(w)))
}

twin! {
    /// `int _unlink(const char *path)`
    _unlink, _o__unlink => unlink_in(path: Ptr) -> i32
}

fn wunlink_in(st: State, path: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    os(st, DeleteFileW(path))
}

twin! {
    /// `int _wunlink(const wchar_t *path)`
    _wunlink, _o__wunlink => wunlink_in(path: Ptr) -> i32
}

twin! {
    /// `int remove(const char *path)`: `_unlink`.
    remove, _o_remove => unlink_in(path: Ptr) -> i32
}

twin! {
    /// `int _wremove(const wchar_t *path)`
    _wremove, _o__wremove => wunlink_in(path: Ptr) -> i32
}

/// `MoveFileExW`'s `MOVEFILE_COPY_ALLOWED`.
const MOVEFILE_COPY_ALLOWED: u32 = 2;

/// `int _wrename(const wchar_t *oldname, const wchar_t *newname)` (D435): as
/// UCRT, `MoveFileExW` with `MOVEFILE_COPY_ALLOWED` (a move to another
/// volume copies), never replacing an existing file; an OS error goes
/// through Windows' table to `errno` and `_doserrno`.
fn wrename_in(st: State, old: u64, new: u64) -> i32 {
    os(st, crate::imports::MoveFileExW(old, new, MOVEFILE_COPY_ALLOWED))
}

twin! {
    /// `int _wrename(const wchar_t *oldname, const wchar_t *newname)`: see
    /// [`wrename_in`].
    _wrename, _o__wrename => wrename_in(old: Ptr, new: Ptr) -> i32
}

/// `rename` (D892): `_wrename` of the two names converted as every narrow
/// name is. A NULL name is checked no more than `_wrename` checks it: the
/// conversion fails with the OS error (`EINVAL`), no handler.
fn rename_in(st: State, old: u64, new: u64) -> i32 {
    with_wide_in(st, old, -1, |o| with_wide_in(st, new, -1, |n| wrename_in(st, o, n)))
}

twin! {
    /// `int rename(const char *oldname, const char *newname)`: see
    /// [`rename_in`]; the twin converts in the OS locale.
    rename, _o_rename => rename_in(old: Ptr, new: Ptr) -> i32
}

fn access_wide(st: State, w: u64, mode: i32) -> i32 {
    if mode & !6 != 0 {
        return invalid::fail_in(st, -1);
    }
    let a = GetFileAttributesW(w);
    if a == INVALID_ATTRIBUTES {
        return os(st, 0);
    }
    if mode & 2 != 0 && a & FILE_ATTRIBUTE_READONLY != 0 && a & FILE_ATTRIBUTE_DIRECTORY == 0 {
        errno::set_in(st, EACCES);
        st.doserrno().write(5);
        return -1;
    }
    0
}

fn access_in(st: State, path: u64, mode: i32) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| access_wide(st, w, mode))
}

twin! {
    /// `int _access(const char *path, int mode)`: 0 (existence), 2 (write), 4
    /// (read) or 6; a read-only file is not writable, a directory always is.
    _access, _o__access => access_in(path: Ptr, mode: i32) -> i32
}

fn waccess_in(st: State, path: u64, mode: i32) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    access_wide(st, path, mode)
}

twin! {
    /// `int _waccess(const wchar_t *path, int mode)`
    _waccess, _o__waccess => waccess_in(path: Ptr, mode: i32) -> i32
}

/// `_access_s` and `_waccess_s` (D893, Learn "_access_s, _waccess_s"): 0,
/// or the `errno` value `_access` sets (`EACCES`, `ENOENT`, `EINVAL`); a
/// NULL name or a bad mode is an invalid parameter.
fn access_s_in(st: State, path: u64, mode: i32) -> i32 {
    if access_in(st, path, mode) == 0 { 0 } else { errno::get_in(st) }
}

fn waccess_s_in(st: State, path: u64, mode: i32) -> i32 {
    if waccess_in(st, path, mode) == 0 { 0 } else { errno::get_in(st) }
}

twin! {
    /// `errno_t _access_s(const char *path, int mode)`: see [`access_s_in`];
    /// the twin converts in the OS locale.
    _access_s, _o__access_s => access_s_in(path: Ptr, mode: i32) -> i32
}

twin! {
    /// `errno_t _waccess_s(const wchar_t *path, int mode)`
    _waccess_s, _o__waccess_s => waccess_s_in(path: Ptr, mode: i32) -> i32
}

/// A wide string from `get(n, buffer)`, a Win32 "fill this buffer or say
/// how big it must be" call, in a heap block the caller frees; a failure is
/// recorded in `st`.
pub(crate) fn wide_result(st: State, get: impl Fn(u32, u64) -> u32) -> Option<u64> {
    let mut size = MAX_PATH as u32;
    loop {
        let w = heap::alloc_in(st, 2 * u64::from(size), false);
        if w == 0 {
            return None;
        }
        let n = get(size, w);
        if n == 0 {
            heap::release(w);
            lowio::set_os_error_in(st, GetLastError());
            return None;
        }
        if n < size {
            return Some(w);
        }
        heap::release(w);
        size = n + 1;
    }
}

/// `char *_fullpath(char *absPath, const char *relPath, size_t maxLength)`:
/// with a NULL buffer, a new block of at least `MAX_PATH` bytes the caller
/// frees; an empty or NULL `relPath` is the current directory. NULL with
/// `ERANGE` when the result does not fit.
fn fullpath_in(st: State, abs: u64, rel: u64, max: u64) -> u64 {
    let full = if rel == 0 || ptr::read_u8(rel) == 0 {
        wide_result(st, GetCurrentDirectoryW)
    } else {
        with_wide_in(st, rel, None, |w| wide_result(st, |n, b| GetFullPathNameW(w, n, b, 0)))
    };
    let Some(w) = full else { return 0 };
    let cp = crate::locale::file_codepage_in(st);
    let need = WideCharToMultiByte(cp, 0, w, -1, 0, 0, 0, 0);
    let out = if need <= 0 {
        lowio::set_os_error_in(st, GetLastError());
        0
    } else if abs == 0 {
        let b = heap::alloc_in(st, (need as u64).max(MAX_PATH), false);
        if b != 0 {
            WideCharToMultiByte(cp, 0, w, -1, b, need, 0, 0);
        }
        b
    } else if need as u64 > max {
        errno::set_in(st, ERANGE);
        0
    } else {
        WideCharToMultiByte(cp, 0, w, -1, abs, need, 0, 0);
        abs
    };
    heap::release(w);
    out
}

twin! {
    /// `char *_fullpath(char *absPath, const char *relPath, size_t
    /// maxLength)`: see [`fullpath_in`].
    _fullpath, _o__fullpath => fullpath_in(abs: Ptr, rel: Ptr, max: Ptr) -> u64
}

twin! {
    /// `wchar_t *_wfullpath(wchar_t *absPath, const wchar_t *relPath, size_t
    /// maxLength)`: `maxLength` counts wide characters.
    _wfullpath, _o__wfullpath => wfullpath_in(abs: Ptr, rel: Ptr, max: Ptr) -> u64
}

fn wfullpath_in(st: State, abs: u64, rel: u64, max: u64) -> u64 {
    let full = if rel == 0 || ptr::read_u16(rel) == 0 {
        wide_result(st, GetCurrentDirectoryW)
    } else {
        wide_result(st, |n, b| GetFullPathNameW(rel, n, b, 0))
    };
    let Some(w) = full else { return 0 };
    let len = ptr::wcslen(w) as u64 + 1;
    if abs == 0 {
        if len >= MAX_PATH {
            return w;
        }
        let b = heap::alloc_in(st, 2 * MAX_PATH, false);
        if b != 0 {
            ptr::copy(b, w, 2 * len);
        }
        heap::release(w);
        return b;
    }
    let out = if len > max {
        errno::set_in(st, ERANGE);
        0
    } else {
        ptr::copy(abs, w, 2 * len);
        abs
    };
    heap::release(w);
    out
}
