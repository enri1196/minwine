//! Directories, searches, descriptor duplication and region locks (D182):
//! the corpus-required `_getdrive`, `_mkdir`, `_wmkdir`, `_wrmdir`,
//! `_wchmod`, `_wgetcwd`, `_wstat64i32`, `_findfirst64i32`,
//! `_findnext64i32`, `_findclose`, `_dup`, `_dup2` and `_locking`, over
//! kernelbase's wide functions. OS errors use Windows' table (`lowio`),
//! except where Learn names another `errno` for a function.

use crt::fileinfo;
use guest_common::ptr;

use crate::errno::{self, EACCES, EBADF, EINVAL, ENOENT, ENOMEM, ERANGE};
use crate::files::{stat_wide, wide_result, with_wide};
use crate::imports::{
    CreateDirectoryW, DuplicateHandle, FindClose, FindFirstFileW, FindNextFileW, GetCurrentDirectoryW,
    GetCurrentProcess, GetFileAttributesW, GetLastError, LockFile, RemoveDirectoryW, SetFileAttributesW, SetLastError,
    Sleep, UnlockFile, WideCharToMultiByte,
};
use crate::{heap, invalid, lowio};

const ENOTEMPTY: i32 = 41;
const EDEADLOCK: i32 = 36;
const EOVERFLOW: i32 = 132;
const INVALID_HANDLE: u64 = u64::MAX;
const INVALID_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const S_IWRITE: i32 = 0x0080;

/// 0, or -1 with the OS error recorded.
fn os(ok: u32) -> i32 {
    if ok != 0 {
        0
    } else {
        lowio::set_os_error(GetLastError());
        -1
    }
}

// ------------------------------------------------------------- directories

/// `int _getdrive(void)`: the current drive, A: = 1; 0 for a UNC directory.
#[unsafe(no_mangle)]
pub extern "C" fn _getdrive() -> i32 {
    let Some(cwd) = wide_result(GetCurrentDirectoryW) else { return 0 };
    let c = ptr::read_u16(cwd) as u8;
    let d = if ptr::read_u16(cwd + 2) == u16::from(b':') && c.is_ascii_alphabetic() {
        i32::from(c.to_ascii_uppercase() - b'A') + 1
    } else {
        0
    };
    heap::release(cwd);
    d
}

/// `int _wmkdir(const wchar_t *dirname)`: `EEXIST` or `ENOENT` on failure.
#[unsafe(no_mangle)]
pub extern "C" fn _wmkdir(path: u64) -> i32 {
    if path == 0 {
        return invalid::fail(-1);
    }
    os(CreateDirectoryW(path, 0))
}

/// `int _mkdir(const char *dirname)`
#[unsafe(no_mangle)]
pub extern "C" fn _mkdir(path: u64) -> i32 {
    if path == 0 {
        // D204 / run 42213276670: no invalid-parameter callback.
        SetLastError(3);
        lowio::set_os_error(3);
        return -1;
    }
    with_wide(path, -1, |w| os(CreateDirectoryW(w, 0)))
}

/// `int _wrmdir(const wchar_t *dirname)`: Learn's `ENOTEMPTY` covers a
/// directory that is not empty and a name that is not a directory.
#[unsafe(no_mangle)]
pub extern "C" fn _wrmdir(path: u64) -> i32 {
    if path == 0 {
        return invalid::fail(-1);
    }
    if RemoveDirectoryW(path) != 0 {
        return 0;
    }
    let e = GetLastError();
    lowio::set_os_error(e);
    if matches!(e, 145 | 267) {
        errno::set(ENOTEMPTY);
    }
    -1
}

/// `int _wchmod(const wchar_t *filename, int pmode)`: only `_S_IWRITE`
/// matters, as the read-only attribute.
#[unsafe(no_mangle)]
pub extern "C" fn _wchmod(path: u64, pmode: i32) -> i32 {
    if path == 0 {
        return invalid::fail(-1);
    }
    let a = GetFileAttributesW(path);
    if a == INVALID_ATTRIBUTES {
        lowio::set_os_error(GetLastError());
        return -1;
    }
    let a = if pmode & S_IWRITE != 0 { a & !FILE_ATTRIBUTE_READONLY } else { a | FILE_ATTRIBUTE_READONLY };
    os(SetFileAttributesW(path, a))
}

/// `wchar_t *_wgetcwd(wchar_t *buffer, int maxlen)`: with a NULL buffer, a
/// new block of at least `maxlen` units the caller frees; `ERANGE` when the
/// directory does not fit.
#[unsafe(no_mangle)]
pub extern "C" fn _wgetcwd(buffer: u64, maxlen: i32) -> u64 {
    if buffer != 0 && maxlen <= 0 {
        return invalid::fail(0);
    }
    let Some(cwd) = wide_result(GetCurrentDirectoryW) else { return 0 };
    let n = ptr::wcslen(cwd) as u64 + 1;
    let r = if buffer == 0 {
        let size = n.max(maxlen.max(0) as u64);
        let p = heap::alloc(2 * size, false);
        if p == 0 {
            errno::set(ENOMEM);
        } else {
            ptr::copy(p, cwd, 2 * n);
        }
        p
    } else if n > maxlen as u64 {
        errno::set(ERANGE);
        0
    } else {
        ptr::copy(buffer, cwd, 2 * n);
        buffer
    };
    heap::release(cwd);
    r
}

// `struct _stat64i32`: `_stat64`'s fields with a 32-bit `st_size`.
const S32_SIZE: u64 = 20;
const S32_ATIME: u64 = 24;
const S32_LEN: u64 = 48;

/// `int _wstat64i32(const wchar_t *path, struct _stat64i32 *buffer)`: a
/// size above 2 GiB - 1 is `EOVERFLOW` (unverified choice).
#[unsafe(no_mangle)]
pub extern "C" fn _wstat64i32(path: u64, buffer: u64) -> i32 {
    if path == 0 || buffer == 0 {
        return invalid::fail(-1);
    }
    let mut full = [0u8; fileinfo::stat::LEN as usize];
    let at = ptr::addr_of(&mut full);
    if stat_wide(path, at) != 0 {
        return -1;
    }
    let size = ptr::read_u64(at + fileinfo::stat::SIZE);
    if size > i32::MAX as u64 {
        errno::set(EOVERFLOW);
        return -1;
    }
    ptr::fill(buffer, S32_LEN, 0);
    ptr::copy(buffer, at, 20);
    ptr::write_u32(buffer + S32_SIZE, size as u32);
    ptr::copy(buffer + S32_ATIME, at + fileinfo::stat::ATIME, 24);
    0
}

// ------------------------------------------------------------- searches

/// `WIN32_FIND_DATAW`: attributes, three `FILETIME`s, size (high, low), two
/// reserved words, then the name.
const FIND_LEN: usize = 592;
const FIND_NAME: u64 = 44;
// `struct _finddata64i32_t`.
const FD_CREATE: u64 = 8;
const FD_ACCESS: u64 = 16;
const FD_WRITE: u64 = 24;
const FD_SIZE: u64 = 32;
const FD_NAME: u64 = 36;
const FD_NAME_LEN: i32 = 260;

fn word(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// A `FILETIME` as `time_t`; -1 when the file system has none.
fn time_of(b: &[u8], o: usize) -> i64 {
    let ft = u64::from(word(b, o)) | (u64::from(word(b, o + 4)) << 32);
    if ft == 0 { -1 } else { fileinfo::unix_time(ft) }
}

/// Fill a `_finddata64i32_t` from a `WIN32_FIND_DATAW`; the name in the
/// file-name code page (ANSI, or UTF-8 in a UTF-8 locale).
fn fill(out: u64, data: &[u8; FIND_LEN]) -> bool {
    let a = word(data, 0);
    ptr::write_u32(out, if a == FILE_ATTRIBUTE_NORMAL { 0 } else { a });
    ptr::write_u64(out + FD_CREATE, time_of(data, 4) as u64);
    ptr::write_u64(out + FD_ACCESS, time_of(data, 12) as u64);
    ptr::write_u64(out + FD_WRITE, time_of(data, 20) as u64);
    ptr::write_u32(out + FD_SIZE, word(data, 32));
    let name = data.as_ptr() as u64 + FIND_NAME;
    let cp = crate::locale::file_codepage();
    WideCharToMultiByte(cp, 0, name, -1, out + FD_NAME, FD_NAME_LEN, 0, 0) > 0
}

/// Learn's `errno` for a failed search: no match is `ENOENT`.
fn search_error() {
    let e = GetLastError();
    lowio::set_os_error(e);
    errno::set(match e {
        2 | 3 | 18 => ENOENT,
        8 => ENOMEM,
        _ => EINVAL,
    });
}

/// `intptr_t _findfirst64i32(const char *filespec, struct _finddata64i32_t *fileinfo)`
#[unsafe(no_mangle)]
pub extern "C" fn _findfirst64i32(spec: u64, out: u64) -> i64 {
    if spec == 0 || out == 0 {
        return invalid::fail(-1);
    }
    let mut data = [0u8; FIND_LEN];
    let h = with_wide(spec, INVALID_HANDLE, |w| FindFirstFileW(w, ptr::addr_of(&mut data)));
    if h == INVALID_HANDLE {
        search_error();
        return -1;
    }
    if !fill(out, &data) {
        FindClose(h);
        errno::set(EINVAL);
        return -1;
    }
    h as i64
}

/// `int _findnext64i32(intptr_t handle, struct _finddata64i32_t *fileinfo)`
#[unsafe(no_mangle)]
pub extern "C" fn _findnext64i32(handle: i64, out: u64) -> i32 {
    if out == 0 || handle == -1 {
        return invalid::fail(-1);
    }
    let mut data = [0u8; FIND_LEN];
    if FindNextFileW(handle as u64, ptr::addr_of(&mut data)) == 0 {
        search_error();
        return -1;
    }
    if !fill(out, &data) {
        errno::set(EINVAL);
        return -1;
    }
    0
}

/// `int _findclose(intptr_t handle)`: `ENOENT` when it is no search.
#[unsafe(no_mangle)]
pub extern "C" fn _findclose(handle: i64) -> i32 {
    if FindClose(handle as u64) == 0 {
        lowio::set_os_error(GetLastError());
        errno::set(ENOENT);
        return -1;
    }
    0
}

// ------------------------------------------------------------- descriptors

const DUPLICATE_SAME_ACCESS: u32 = 2;

/// A duplicate of `fd`'s handle, inheritable as UCRT's descriptors are.
fn duplicate(fd: i32) -> Option<u64> {
    let mut h = 0u64;
    let me = GetCurrentProcess();
    if DuplicateHandle(me, lowio::handle(fd), me, ptr::addr_of(&mut h), 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
        lowio::set_os_error(GetLastError());
        return None;
    }
    Some(h)
}

/// The flags a duplicate keeps: the mode, device and pipe bits.
fn kept(f: u32) -> u32 {
    f & (lowio::FAPPEND | lowio::FDEV | lowio::FPIPE | lowio::FTEXT)
}

/// `int _dup(int fd)`: a new descriptor for the same file.
#[unsafe(no_mangle)]
pub extern "C" fn _dup(fd: i32) -> i32 {
    let Some(f) = lowio::check(fd) else { return -1 };
    let Some(h) = duplicate(fd) else { return -1 };
    let new = lowio::allocate(h, kept(f));
    if new < 0 {
        crate::imports::CloseHandle(h);
    }
    new
}

/// `int _dup2(int fd1, int fd2)`: `fd2` (closed first if open) becomes a
/// second descriptor for `fd1`'s file. The standard handles are not
/// changed for `fd2` 0 to 2 (partial).
#[unsafe(no_mangle)]
pub extern "C" fn _dup2(fd1: i32, fd2: i32) -> i32 {
    let Some(f) = lowio::check(fd1) else { return -1 };
    if fd2 < 0 || fd2 as usize >= lowio::MAX_FDS {
        invalid::parameter();
        errno::set(EBADF);
        return -1;
    }
    if fd1 == fd2 {
        return 0;
    }
    let Some(h) = duplicate(fd1) else { return -1 };
    if lowio::flags(fd2) & lowio::FOPEN != 0 {
        lowio::_close(fd2);
    }
    if !lowio::install(fd2, h, kept(f)) {
        crate::imports::CloseHandle(h);
        errno::set(EBADF);
        return -1;
    }
    0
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
#[unsafe(no_mangle)]
pub extern "C" fn _locking(fd: i32, mode: i32, nbytes: i32) -> i32 {
    if lowio::check(fd).is_none() {
        return -1;
    }
    if nbytes < 0 || !matches!(mode, LK_UNLCK | LK_LOCK | LK_NBLCK | LK_RLCK | LK_NBRLCK) {
        return invalid::fail(-1);
    }
    let pos = lowio::_lseeki64(fd, 0, 1);
    if pos < 0 {
        return -1;
    }
    let (low, high, n) = (pos as u32, (pos as u64 >> 32) as u32, nbytes as u32);
    let h = lowio::handle(fd);
    if mode == LK_UNLCK {
        if UnlockFile(h, low, high, n, 0) == 0 {
            lowio::set_os_error(GetLastError());
            errno::set(EACCES);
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
    lowio::set_os_error(GetLastError());
    errno::set(if tries == 10 { EDEADLOCK } else { EACCES });
    -1
}
