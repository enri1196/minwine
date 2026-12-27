//! Directories, searches, descriptor duplication and region locks (D182):
//! the corpus-required `_getdrive`, `_mkdir`, `_wmkdir`, `_wrmdir`,
//! `_wchmod`, `_wgetcwd`, `_wstat64i32`, `_findfirst64i32`,
//! `_findnext64i32`, `_findclose`, `_dup`, `_dup2` and `_locking`, over
//! kernelbase's wide functions. OS errors use Windows' table (`lowio`),
//! except where Learn names another `errno` for a function. The wide-name
//! and descriptor functions have `_o_` twins over the same cores, which
//! report in the OS CRT state (D154, D887).

use crt::abi::Stat64;
use guest_common::ptr::{self};
use nt_types::{Ptr, SPtr};

use crate::errno::{self, EACCES, EBADF, State};
use crate::files::stat_wide;
use crate::imports::{
    CreateDirectoryW, DuplicateHandle, GetCurrentProcess, GetFileAttributesW, GetLastError, GetLogicalDrives, LockFile,
    RemoveDirectoryW, SetCurrentDirectoryW, SetFileAttributesW, SetLastError, Sleep, UnlockFile,
};
use crate::{invalid, lowio};
use crt_text::findfile::{Layout, find_first, find_next, findclose_in};
use crt_text::names::{
    chdrive_in, getcwd_in, getdcwd_in, getdiskfree_in, getdrive_in, os, wgetcwd_in, wgetdcwd_in, with_wide_in,
};
use crt_text::stat::{store_stat32, store_stat32i64, store_stat64i32};

const ENOTEMPTY: i32 = 41;
const EDEADLOCK: i32 = 36;
const INVALID_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const S_IWRITE: i32 = 0x0080;

// ------------------------------------------------------------- directories

twin! {
    /// `int _getdrive(void)`: the current drive, A: = 1; 0 for a UNC directory.
    _getdrive, _o__getdrive => getdrive_in() -> i32
}

twin! {
    /// `int _wmkdir(const wchar_t *dirname)`: `EEXIST` or `ENOENT` on failure.
    _wmkdir, _o__wmkdir => wmkdir_in(path: Ptr) -> i32
}

fn wmkdir_in(st: State, path: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    os(st, CreateDirectoryW(path, 0))
}

fn mkdir_in(st: State, path: u64) -> i32 {
    if path == 0 {
        // D204 / run 42213276670: no invalid-parameter callback.
        SetLastError(3);
        lowio::set_os_error_in(st, 3);
        return -1;
    }
    with_wide_in(st, path, -1, |w| os(st, CreateDirectoryW(w, 0)))
}

// The narrow-name calls below and their OS-mode twins (D888, D890): the
// twin converts the name in the OS locale and reports in the OS state.

twin! {
    /// `int _mkdir(const char *dirname)`
    _mkdir, _o__mkdir => mkdir_in(path: Ptr) -> i32
}

twin! {
    /// `int _wrmdir(const wchar_t *dirname)`: Learn's `ENOTEMPTY` covers a
    /// directory that is not empty and a name that is not a directory.
    _wrmdir, _o__wrmdir => wrmdir_in(path: Ptr) -> i32
}

fn wrmdir_in(st: State, path: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    if RemoveDirectoryW(path) != 0 {
        return 0;
    }
    let e = GetLastError();
    lowio::set_os_error_in(st, e);
    if matches!(e, 145 | 267) {
        errno::set_in(st, ENOTEMPTY);
    }
    -1
}

/// `_rmdir` (D893): `_wrmdir` of the name converted as every narrow name
/// is; NULL is an invalid parameter, as `_wrmdir`'s.
fn rmdir_in(st: State, path: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| wrmdir_in(st, w))
}

twin! {
    /// `int _rmdir(const char *dirname)`: see [`rmdir_in`]; the twin converts
    /// in the OS locale.
    _rmdir, _o__rmdir => rmdir_in(path: Ptr) -> i32
}

/// `_chdir` and `_wchdir` (D893, Learn "_chdir, _wchdir"): 0, or -1 with
/// the OS error through Windows' table (a missing directory `ENOENT`); NULL
/// is an invalid parameter. The current directory is the process's, one
/// for both CRT states.
fn wchdir_in(st: State, path: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    os(st, SetCurrentDirectoryW(path))
}

fn chdir_in(st: State, path: u64) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| os(st, SetCurrentDirectoryW(w)))
}

twin! {
    /// `int _chdir(const char *dirname)`: see [`wchdir_in`]; the twin converts
    /// in the OS locale.
    _chdir, _o__chdir => chdir_in(path: Ptr) -> i32
}

twin! {
    /// `int _wchdir(const wchar_t *dirname)`: see [`wchdir_in`].
    _wchdir, _o__wchdir => wchdir_in(path: Ptr) -> i32
}

twin! {
    /// `int _chdrive(int drive)`: see [`chdrive_in`].
    _chdrive, _o__chdrive => chdrive_in(drive: i32) -> i32
}

twin! {
    /// `unsigned _getdiskfree(unsigned drive, struct _diskfree_t *driveinfo)`:
    /// see [`getdiskfree_in`].
    _getdiskfree, _o__getdiskfree => getdiskfree_in(drive: u32, out: Ptr) -> u32
}

/// `unsigned long _getdrives(void)` (D893): `GetLogicalDrives`, A: in bit
/// 0; 0 on failure with the error for `GetLastError` (Learn). No CRT
/// state, so its twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn _getdrives() -> u32 {
    GetLogicalDrives()
}

twin! {
    /// `int _wchmod(const wchar_t *filename, int pmode)`: only `_S_IWRITE`
    /// matters, as the read-only attribute.
    _wchmod, _o__wchmod => wchmod_in(path: Ptr, pmode: i32) -> i32
}

fn wchmod_in(st: State, path: u64, pmode: i32) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    let a = GetFileAttributesW(path);
    if a == INVALID_ATTRIBUTES {
        lowio::set_os_error_in(st, GetLastError());
        return -1;
    }
    let a = if pmode & S_IWRITE != 0 { a & !FILE_ATTRIBUTE_READONLY } else { a | FILE_ATTRIBUTE_READONLY };
    os(st, SetFileAttributesW(path, a))
}

/// `int _chmod(const char *filename, int pmode)` (D796): `_wchmod` of the
/// name converted as every narrow name is; NULL is an invalid parameter
/// (Learn "_chmod, _wchmod": -1 with `EINVAL`).
fn chmod_in(st: State, path: u64, pmode: i32) -> i32 {
    if path == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| wchmod_in(st, w, pmode))
}

twin! {
    /// `int _chmod(const char *filename, int pmode)`: see [`chmod_in`].
    _chmod, _o__chmod => chmod_in(path: Ptr, pmode: i32) -> i32
}

twin! {
    /// `wchar_t *_wgetcwd(wchar_t *buffer, int maxlen)`: see [`wgetcwd_in`].
    _wgetcwd, _o__wgetcwd => wgetcwd_in(buffer: Ptr, maxlen: i32) -> u64
}

twin! {
    /// `char *_getcwd(char *buffer, int maxlen)`: see [`getcwd_in`]; the twin
    /// converts in the OS locale.
    _getcwd, _o__getcwd => getcwd_in(buffer: Ptr, maxlen: i32) -> u64
}

twin! {
    /// `char *_getdcwd(int drive, char *buffer, int maxlen)`: see
    /// [`getdcwd_in`]; the twin converts in the OS locale.
    _getdcwd, _o__getdcwd => getdcwd_in(drive: i32, buffer: Ptr, maxlen: i32) -> u64
}

twin! {
    /// `wchar_t *_wgetdcwd(int drive, wchar_t *buffer, int maxlen)`: see
    /// [`wgetdcwd_in`].
    _wgetdcwd, _o__wgetdcwd => wgetdcwd_in(drive: i32, buffer: Ptr, maxlen: i32) -> u64
}

twin! {
    /// `int _wstat64i32(const wchar_t *path, struct _stat64i32 *buffer)`: a
    /// size above 2 GiB - 1 is `EOVERFLOW` (unverified choice).
    _wstat64i32, _o__wstat64i32 => wstat64i32_in(path: Ptr, buffer: Ptr) -> i32
}

fn wstat64i32_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    stat64i32_wide(st, path, buffer)
}

/// `_stat64` of the wide name `w` into a `_stat64i32` at `buffer`.
fn stat64i32_wide(st: State, w: u64, buffer: u64) -> i32 {
    let mut full = Stat64::default();
    if stat_wide(st, w, ptr::addr_of(&mut full)) != 0 {
        return -1;
    }
    store_stat64i32(st, &full, buffer)
}

/// `_stat64i32` and `_stat32i64` (D892): the narrow name converted as every
/// narrow name is, in the state's locale (D888, D890); NULL is an invalid
/// parameter.
fn stat64i32_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    with_wide_in(st, path, -1, |w| stat64i32_wide(st, w, buffer))
}

twin! {
    /// `int _stat64i32(const char *path, struct _stat64i32 *buffer)`: see
    /// [`stat64i32_in`]; a size above 2 GiB - 1 is `EOVERFLOW`, as
    /// `_wstat64i32`.
    _stat64i32, _o__stat64i32 => stat64i32_in(path: Ptr, buffer: Ptr) -> i32
}

fn stat32i64_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    let mut full = Stat64::default();
    if with_wide_in(st, path, -1, |w| stat_wide(st, w, ptr::addr_of(&mut full))) != 0 {
        return -1;
    }
    // A time that does not fit in 32 bits is -1 (D892, inferred: the same
    // "no time" value `_findfirst` gives).
    store_stat32i64(st, &full, buffer)
}

/// `_wstat32i64` (D893): `_wstat64` with 32-bit times.
fn wstat32i64_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    let mut full = Stat64::default();
    if stat_wide(st, path, ptr::addr_of(&mut full)) != 0 {
        return -1;
    }
    store_stat32i64(st, &full, buffer)
}

twin! {
    /// `int _wstat32i64(const wchar_t *path, struct _stat32i64 *buffer)`: see
    /// [`wstat32i64_in`].
    _wstat32i64, _o__wstat32i64 => wstat32i64_in(path: Ptr, buffer: Ptr) -> i32
}

/// `_stat32` (D893): `_stat64` into a `_stat32` (a size above 2 GiB - 1
/// `EOVERFLOW`, as `_stat64i32`; a time past 2038 -1); the narrow name as
/// every narrow name.
fn stat32_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    let mut full = Stat64::default();
    if with_wide_in(st, path, -1, |w| stat_wide(st, w, ptr::addr_of(&mut full))) != 0 {
        return -1;
    }
    store_stat32(st, &full, buffer)
}

twin! {
    /// `int _stat32(const char *path, struct _stat32 *buffer)`: see
    /// [`stat32_in`]; the twin converts in the OS locale.
    _stat32, _o__stat32 => stat32_in(path: Ptr, buffer: Ptr) -> i32
}

fn wstat32_in(st: State, path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail_in(st, -1);
    }
    let mut full = Stat64::default();
    if stat_wide(st, path, ptr::addr_of(&mut full)) != 0 {
        return -1;
    }
    store_stat32(st, &full, buffer)
}

twin! {
    /// `int _wstat32(const wchar_t *path, struct _stat32 *buffer)`: see
    /// [`stat32_in`].
    _wstat32, _o__wstat32 => wstat32_in(path: Ptr, buffer: Ptr) -> i32
}

twin! {
    /// `int _stat32i64(const char *path, struct _stat32i64 *buffer)` (D892):
    /// `_stat64` with 32-bit times (see [`time32`]); the narrow name as
    /// [`stat64i32_in`]'s.
    _stat32i64, _o__stat32i64 => stat32i64_in(path: Ptr, buffer: Ptr) -> i32
}

// ------------------------------------------------------------- searches

fn findfirst64i32_in(st: State, spec: u64, out: u64) -> i64 {
    find_first(st, spec, out, Layout::F64i32)
}

twin! {
    /// `intptr_t _findfirst64i32(const char *filespec, struct _finddata64i32_t *fileinfo)`:
    /// the twin converts the pattern and the names in the OS locale (D890).
    _findfirst64i32, _o__findfirst64i32 => findfirst64i32_in(spec: Ptr, out: Ptr) -> i64
}

fn findnext64i32_in(st: State, handle: u64, out: u64) -> i32 {
    find_next(st, handle, out, Layout::F64i32)
}

twin! {
    /// `int _findnext64i32(intptr_t handle, struct _finddata64i32_t *fileinfo)`
    _findnext64i32, _o__findnext64i32 => findnext64i32_in(handle: SPtr, out: Ptr) -> i32
}

/// The other `_findfirst*`/`_findnext*` pairs (D893): [`find_first`] and
/// [`find_next`] over their layout (Learn "_findfirst, ...": 32-bit or
/// 64-bit times and size, narrow or wide names). The narrow twins convert
/// in the OS locale (D890), the wide ones report in the OS state.
macro_rules! find_pair {
    ($first:ident, $o_first:ident, $first_in:ident, $next:ident, $o_next:ident, $next_in:ident, $layout:expr) => {
        fn $first_in(st: State, spec: u64, out: u64) -> i64 {
            find_first(st, spec, out, $layout)
        }

        twin! {
            #[doc = concat!("`intptr_t ", stringify!($first), "(filespec, fileinfo)`: see [`find_first`].")]
            $first, $o_first => $first_in(spec: Ptr, out: Ptr) -> i64
        }

        fn $next_in(st: State, handle: u64, out: u64) -> i32 {
            find_next(st, handle, out, $layout)
        }

        twin! {
            #[doc = concat!("`int ", stringify!($next), "(handle, fileinfo)`: see [`find_next`].")]
            $next, $o_next => $next_in(handle: SPtr, out: Ptr) -> i32
        }
    };
}

find_pair!(_findfirst32, _o__findfirst32, findfirst32_in, _findnext32, _o__findnext32, findnext32_in, Layout::F32);
find_pair!(
    _findfirst32i64,
    _o__findfirst32i64,
    findfirst32i64_in,
    _findnext32i64,
    _o__findnext32i64,
    findnext32i64_in,
    Layout::F32i64
);
find_pair!(_findfirst64, _o__findfirst64, findfirst64_in, _findnext64, _o__findnext64, findnext64_in, Layout::F64);
find_pair!(
    _wfindfirst32,
    _o__wfindfirst32,
    wfindfirst32_in,
    _wfindnext32,
    _o__wfindnext32,
    wfindnext32_in,
    Layout::W32
);
find_pair!(
    _wfindfirst32i64,
    _o__wfindfirst32i64,
    wfindfirst32i64_in,
    _wfindnext32i64,
    _o__wfindnext32i64,
    wfindnext32i64_in,
    Layout::W32i64
);
find_pair!(
    _wfindfirst64,
    _o__wfindfirst64,
    wfindfirst64_in,
    _wfindnext64,
    _o__wfindnext64,
    wfindnext64_in,
    Layout::W64
);
find_pair!(
    _wfindfirst64i32,
    _o__wfindfirst64i32,
    wfindfirst64i32_in,
    _wfindnext64i32,
    _o__wfindnext64i32,
    wfindnext64i32_in,
    Layout::W64i32
);

twin! {
    /// `int _findclose(intptr_t handle)`: `ENOENT` when it is no search.
    _findclose, _o__findclose => findclose_in(handle: SPtr) -> i32
}

// ------------------------------------------------------------- descriptors

const DUPLICATE_SAME_ACCESS: u32 = 2;

/// A duplicate of `fd`'s handle, inheritable as UCRT's descriptors are; a
/// failure is recorded in `st`.
fn duplicate(st: State, fd: i32) -> Option<u64> {
    let mut h = 0u64;
    let me = GetCurrentProcess();
    if DuplicateHandle(me, lowio::handle(fd), me, ptr::addr_of(&mut h), 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
        lowio::set_os_error_in(st, GetLastError());
        return None;
    }
    Some(h)
}

/// The flags a duplicate keeps: the mode, device and pipe bits.
fn kept(f: u32) -> u32 {
    f & (lowio::FAPPEND | lowio::FDEV | lowio::FPIPE | lowio::FTEXT)
}

twin! {
    /// `int _dup(int fd)`: a new descriptor for the same file.
    _dup, _o__dup => dup_in(fd: i32) -> i32
}

fn dup_in(st: State, fd: i32) -> i32 {
    let Some(f) = lowio::check_in(st, fd) else { return -1 };
    let Some(h) = duplicate(st, fd) else { return -1 };
    let new = lowio::allocate_in(st, h, kept(f));
    if new < 0 {
        crate::imports::CloseHandle(h);
    }
    new
}

/// `int _dup2(int fd1, int fd2)`: `fd2` (closed first if open) becomes a
/// second descriptor for `fd1`'s file. The standard handles are not
/// changed for `fd2` 0 to 2 (partial).
fn dup2_in(st: State, fd1: i32, fd2: i32) -> i32 {
    let Some(f) = lowio::check_in(st, fd1) else { return -1 };
    if fd2 < 0 || fd2 as usize >= lowio::MAX_FDS {
        invalid::parameter_for(st);
        errno::set_in(st, EBADF);
        return -1;
    }
    if fd1 == fd2 {
        return 0;
    }
    let Some(h) = duplicate(st, fd1) else { return -1 };
    if lowio::flags(fd2) & lowio::FOPEN != 0 {
        lowio::close_in(st, fd2);
    }
    if !lowio::install(fd2, h, kept(f)) {
        crate::imports::CloseHandle(h);
        errno::set_in(st, EBADF);
        return -1;
    }
    0
}

twin! {
    /// `int _dup2(int fd1, int fd2)`: see [`dup2_in`].
    _dup2, _o__dup2 => dup2_in(fd1: i32, fd2: i32) -> i32
}

const LK_UNLCK: i32 = 0;
const LK_LOCK: i32 = 1;
const LK_NBLCK: i32 = 2;
const LK_RLCK: i32 = 3;
const LK_NBRLCK: i32 = 4;

/// `int _locking(int fd, int mode, long nbytes)`: the `nbytes` bytes from
/// the current position. `LK_LOCK`/`LK_RLCK` retry once a second, ten
/// times, then fail with `EDEADLOCK`; the others fail with `EACCES`.
/// Read locks are exclusive, as Learn says they are treated.
fn locking_in(st: State, fd: i32, mode: i32, nbytes: i32) -> i32 {
    if lowio::check_in(st, fd).is_none() {
        return -1;
    }
    if nbytes < 0 || !matches!(mode, LK_UNLCK | LK_LOCK | LK_NBLCK | LK_RLCK | LK_NBRLCK) {
        return invalid::fail_in(st, -1);
    }
    let pos = lowio::lseeki64_in(st, fd, 0, 1);
    if pos < 0 {
        return -1;
    }
    let (low, high, n) = (pos as u32, (pos as u64 >> 32) as u32, nbytes as u32);
    let h = lowio::handle(fd);
    if mode == LK_UNLCK {
        if UnlockFile(h, low, high, n, 0) == 0 {
            lowio::set_os_error_in(st, GetLastError());
            errno::set_in(st, EACCES);
            return -1;
        }
        return 0;
    }
    let tries = if matches!(mode, LK_LOCK | LK_RLCK) { 10 } else { 1 };
    for i in 0..tries {
        if LockFile(h, low, high, n, 0) != 0 {
            return 0;
        }
        if i + 1 < tries {
            Sleep(1000);
        }
    }
    lowio::set_os_error_in(st, GetLastError());
    errno::set_in(st, if tries == 10 { EDEADLOCK } else { EACCES });
    -1
}

twin! {
    /// `int _locking(int fd, int mode, long nbytes)`: see [`locking_in`].
    _locking, _o__locking => locking_in(fd: i32, mode: i32, nbytes: i32) -> i32
}
