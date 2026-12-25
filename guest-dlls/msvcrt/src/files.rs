//! The file system by name (D119): `_unlink`, `remove`, `rename`,
//! `_access`, `_chmod`, `_mkdir`, `_rmdir`, `_chdir`, `_getcwd`,
//! `_fullpath`, `_tempnam`, `_stat64` and `_utime64`, over kernelbase's wide
//! functions. Narrow names are converted with the ANSI code page, as
//! msvcrt does. An OS error is reported through `_doserrno` and `errno`
//! (Windows' table); the result is -1, or NULL for the string functions.

use core::sync::atomic::{AtomicU32, Ordering};

use crt::abi::{Stat64, Utimbuf64};
use crt::fileinfo::{self, stat};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::Ptr;
use nt_types::abi::Win32FileAttributeData;

use crate::errno::{self, EINVAL, ENOENT, ERANGE};
use crate::heap;
use crate::imports::{
    CloseHandle, CreateDirectoryW, CreateFileW, DeleteFileW, GetCurrentDirectoryW, GetCurrentProcessId,
    GetFileAttributesExW, GetFileAttributesW, GetFullPathNameW, GetLastError, GetSystemTimeAsFileTime, MoveFileExW,
    MultiByteToWideChar, RemoveDirectoryW, SetCurrentDirectoryW, SetFileAttributesW, SetFileTime, WideCharToMultiByte,
};
use crate::lowio::{self, S_IWRITE};

const INVALID_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
/// `MAX_PATH`, the size `_fullpath` allocates when given no buffer.
const MAX_PATH: u64 = 260;

/// The narrow string at `path` in UTF-16, in a heap block the caller
/// frees; `None` after recording the error.
pub fn widen(path: u64) -> Option<u64> {
    let n = MultiByteToWideChar(crate::locale::file_codepage(), 0, path, -1, 0, 0);
    if n <= 0 {
        errno::set_os_error(GetLastError());
        return None;
    }
    let w = heap::alloc(2 * n as u64, false);
    if w == 0 {
        errno::set(errno::ENOMEM);
        return None;
    }
    MultiByteToWideChar(crate::locale::file_codepage(), 0, path, -1, w, n);
    Some(w)
}

/// Run `f` on the wide form of `path` (a narrow name); -1 when `path` is
/// NULL or cannot be converted.
fn with_wide(path: u64, f: impl FnOnce(u64) -> i32) -> i32 {
    if path == 0 {
        errno::set(EINVAL);
        return -1;
    }
    let Some(w) = widen(path) else { return -1 };
    let r = f(w);
    heap::release(w);
    r
}

/// 0 if the call succeeded, else -1 with the OS error recorded.
fn os(ok: u32) -> i32 {
    if ok != 0 {
        0
    } else {
        errno::set_os_error(GetLastError());
        -1
    }
}

/// `int _unlink(const char *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _unlink(path: Ptr) -> i32 {
    let path = nt_types::wide(path);
    with_wide(path, |w| os(DeleteFileW(w)))
}

/// `int remove(const char *path)`
#[unsafe(no_mangle)]
pub extern "C" fn remove(path: Ptr) -> i32 {
    let path = nt_types::wide(path);
    _unlink(nt_types::narrow(path))
}

const MOVEFILE_COPY_ALLOWED: u32 = 2;

/// `int rename(const char *old, const char *new)`: a file may move to
/// another volume; an existing target is an error.
#[unsafe(no_mangle)]
pub extern "C" fn rename(old: Ptr, new: Ptr) -> i32 {
    let old = nt_types::wide(old);
    let new = nt_types::wide(new);
    with_wide(old, |wo| with_wide(new, |wn| os(MoveFileExW(wo, wn, MOVEFILE_COPY_ALLOWED))))
}

/// `int _mkdir(const char *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _mkdir(path: Ptr) -> i32 {
    let path = nt_types::wide(path);
    with_wide(path, |w| os(CreateDirectoryW(w, 0)))
}

/// `int _rmdir(const char *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _rmdir(path: Ptr) -> i32 {
    let path = nt_types::wide(path);
    with_wide(path, |w| os(RemoveDirectoryW(w)))
}

/// `int _chdir(const char *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _chdir(path: Ptr) -> i32 {
    let path = nt_types::wide(path);
    with_wide(path, |w| os(SetCurrentDirectoryW(w)))
}

/// `int _access(const char *path, int mode)`: 0 if the file exists and,
/// with bit 2 of `mode`, is writable (a read-only file is `EACCES`;
/// directories are always writable).
#[unsafe(no_mangle)]
pub extern "C" fn _access(path: Ptr, mode: i32) -> i32 {
    let path = nt_types::wide(path);
    with_wide(path, |w| {
        let a = GetFileAttributesW(w);
        if a == INVALID_ATTRIBUTES {
            return os(0);
        }
        if mode & 2 != 0 && a & FILE_ATTRIBUTE_READONLY != 0 && a & FILE_ATTRIBUTE_DIRECTORY == 0 {
            errno::set(errno::EACCES);
            errno::set_doserrno(5);
            return -1;
        }
        0
    })
}

/// `int _chmod(const char *path, int mode)`: `_S_IWRITE` clears the
/// read-only attribute, its absence sets it.
#[unsafe(no_mangle)]
pub extern "C" fn _chmod(path: Ptr, mode: i32) -> i32 {
    let path = nt_types::wide(path);
    with_wide(path, |w| {
        let a = GetFileAttributesW(w);
        if a == INVALID_ATTRIBUTES {
            return os(0);
        }
        let a = if mode & S_IWRITE != 0 { a & !FILE_ATTRIBUTE_READONLY } else { a | FILE_ATTRIBUTE_READONLY };
        os(SetFileAttributesW(w, a))
    })
}

/// The attributes of the file named by the narrow string `path`;
/// `INVALID_ATTRIBUTES` when there is none.
fn attributes(path: u64) -> u32 {
    let Some(w) = widen(path) else { return INVALID_ATTRIBUTES };
    let a = GetFileAttributesW(w);
    heap::release(w);
    a
}

/// `char *_tempnam(const char *dir, const char *prefix)`: a name nothing has
/// yet, in the directory `TMP` names, else `dir`, else `P_tmpdir` (the root of
/// the current drive), whichever is there first (Learn). The number after the
/// prefix counts from the process id (inferred). The caller frees the block.
#[unsafe(no_mangle)]
pub extern "C" fn _tempnam(dir: Ptr, prefix: Ptr) -> u64 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let is_dir = |p: &u64| {
        let a = if *p == 0 { INVALID_ATTRIBUTES } else { attributes(*p) };
        a != INVALID_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY != 0
    };
    let tmp = crate::startup::getenv(nt_types::narrow(c"TMP".as_ptr() as u64));
    let dir = [tmp, nt_types::wide(dir)].into_iter().find(is_dir).unwrap_or(c"".as_ptr() as u64);
    let prefix = if prefix == 0 { c"".as_ptr() as u64 } else { nt_types::wide(prefix) };
    let mut n = ptr::strlen(dir) as u64;
    if n > 0 && GuestPtr::<u8>::new(dir + n - 1).read() == b'\\' {
        n -= 1;
    }
    let p = ptr::strlen(prefix) as u64;
    // The backslash, ten digits and the terminator.
    let name = heap::alloc(n + p + 12, false);
    if name == 0 {
        errno::set(errno::ENOMEM);
        return 0;
    }
    ptr::copy(name, dir, n);
    GuestPtr::<u8>::new(name + n).write(b'\\');
    ptr::copy(name + n + 1, prefix, p);
    let digits = GuestPtr::<u8>::new(name + n + 1 + p);
    let first = GetCurrentProcessId();
    loop {
        let v = first.wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed));
        let len = v.checked_ilog10().unwrap_or(0) as usize + 1;
        for i in 0..len {
            digits.add(i).write(b'0' + (v / 10u32.pow((len - 1 - i) as u32) % 10) as u8);
        }
        digits.add(len).write(0);
        if attributes(name) == INVALID_ATTRIBUTES {
            return name;
        }
    }
}

/// Copy the wide string `w` to `buf` of `size` bytes in the ANSI code
/// page, or to a new block of at least `size` bytes when `buf` is NULL.
/// NULL with `ERANGE` when it does not fit.
fn narrow_out(w: u64, buf: u64, size: u64) -> u64 {
    let need = WideCharToMultiByte(crate::locale::file_codepage(), 0, w, -1, 0, 0, 0, 0);
    if need <= 0 {
        errno::set_os_error(GetLastError());
        return 0;
    }
    let need = need as u64;
    let out = if buf == 0 {
        let b = heap::alloc(need.max(size), false);
        if b == 0 {
            errno::set(errno::ENOMEM);
            return 0;
        }
        b
    } else if need > size {
        errno::set(ERANGE);
        return 0;
    } else {
        buf
    };
    WideCharToMultiByte(crate::locale::file_codepage(), 0, w, -1, out, need as i32, 0, 0);
    out
}

/// A wide string from `get(n, buffer)`, a Win32 "fill this buffer or say
/// how big it must be" call, in a heap block the caller frees.
pub(crate) fn wide_result(get: impl Fn(u32, u64) -> u32) -> Option<u64> {
    let mut size = MAX_PATH as u32;
    loop {
        let w = heap::alloc(2 * u64::from(size), false);
        if w == 0 {
            errno::set(errno::ENOMEM);
            return None;
        }
        let n = get(size, w);
        if n == 0 {
            heap::release(w);
            errno::set_os_error(GetLastError());
            return None;
        }
        if n < size {
            return Some(w);
        }
        heap::release(w);
        size = n + 1;
    }
}

/// `char *_getcwd(char *buffer, int maxlen)`: with a NULL buffer, a new
/// block of at least `maxlen` bytes the caller frees.
#[unsafe(no_mangle)]
pub extern "C" fn _getcwd(buffer: Ptr, maxlen: i32) -> u64 {
    let buffer = nt_types::wide(buffer);
    if buffer != 0 && maxlen <= 0 {
        errno::set(EINVAL);
        return 0;
    }
    let Some(w) = wide_result(GetCurrentDirectoryW) else { return 0 };
    let r = narrow_out(w, buffer, maxlen.max(0) as u64);
    heap::release(w);
    r
}

/// `char *_fullpath(char *absPath, const char *relPath, size_t maxLength)`:
/// with a NULL buffer, a new block of `MAX_PATH` bytes or more; an empty
/// or NULL `relPath` is the current directory.
#[unsafe(no_mangle)]
pub extern "C" fn _fullpath(abs: Ptr, rel: Ptr, max: Ptr) -> u64 {
    let abs = nt_types::wide(abs);
    let rel = nt_types::wide(rel);
    let max = nt_types::wide(max);
    if rel == 0 || ptr::read_u8(rel) == 0 {
        return _getcwd(
            nt_types::narrow(abs),
            if abs == 0 { MAX_PATH as i32 } else { max.min(i32::MAX as u64) as i32 },
        );
    }
    let Some(wrel) = widen(rel) else { return 0 };
    let full = wide_result(|n, b| GetFullPathNameW(wrel, n, b, 0));
    heap::release(wrel);
    let Some(w) = full else { return 0 };
    let r = narrow_out(w, abs, if abs == 0 { MAX_PATH } else { max });
    heap::release(w);
    r
}

/// Whether the name at `w` ends in an extension Windows runs.
fn executable(w: u64) -> bool {
    let (units, n) = (GuestPtr::<u16>::new(w), ptr::wcslen(w));
    if n < 4 || units.add(n - 4).read() != u16::from(b'.') {
        return false;
    }
    let ext: [u8; 3] = core::array::from_fn(|i| (units.add(n - 3 + i).read() as u8).to_ascii_lowercase());
    matches!(&ext, b"exe" | b"com" | b"bat" | b"cmd")
}

/// The drive number (A: is 0) a wide path names, or the current drive's.
fn drive_of(w: u64) -> u32 {
    let letter = |c: u16| {
        let c = (c as u8).to_ascii_uppercase();
        c.is_ascii_uppercase().then(|| u32::from(c - b'A'))
    };
    if GuestPtr::<u16>::new(w).add(1).read() == u16::from(b':')
        && let Some(d) = letter(ptr::read_u16(w))
    {
        return d;
    }
    match wide_result(GetCurrentDirectoryW) {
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

/// `int _stat64(const char *path, struct _stat64 *buffer)`: a name with
/// wildcards does not exist; a failure sets `errno` (`ENOENT`) and leaves
/// `_doserrno` alone.
#[unsafe(no_mangle)]
pub extern "C" fn _stat64(path: Ptr, buffer: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let buffer = nt_types::wide(buffer);
    if buffer == 0 {
        errno::set(EINVAL);
        return -1;
    }
    with_wide(path, |w| {
        let n = ptr::wcslen(w);
        if GuestSlice::new(GuestPtr::<u16>::new(w), n).iter().any(|c| matches!(c, 0x2a | 0x3f)) {
            errno::set(ENOENT);
            return -1;
        }
        let mut data = Win32FileAttributeData::default();
        if GetFileAttributesExW(w, 0, ptr::addr_of(&mut data)) == 0 {
            // Only errno, as msvcrt's _stat does (the oracle agrees).
            errno::set(ENOENT);
            return -1;
        }
        let a = data.file_attributes;
        let dir = a & FILE_ATTRIBUTE_DIRECTORY != 0;
        let mut owner = stat::S_IREAD;
        if a & FILE_ATTRIBUTE_READONLY == 0 {
            owner |= stat::S_IWRITE;
        }
        if dir || executable(w) {
            owner |= stat::S_IEXEC;
        }
        let kind = if dir { stat::S_IFDIR } else { stat::S_IFREG };
        let drive = drive_of(w);
        // All 56 bytes, the holes zero, as the zero fill and field stores
        // before it wrote them.
        GuestPtr::<Stat64>::new(buffer).write(Stat64 {
            dev: drive,
            rdev: drive,
            mode: kind | lowio::spread(owner),
            nlink: 1,
            size: if dir { 0 } else { lowio::file_size(data.file_size_high, data.file_size_low) },
            ctime: fileinfo::unix_time(data.creation_time.ticks()),
            atime: fileinfo::unix_time(data.last_access_time.ticks()),
            mtime: fileinfo::unix_time(data.last_write_time.ticks()),
            ..Stat64::default()
        });
        0
    })
}

const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
const SHARE_READ_WRITE: u32 = 0x3;
const OPEN_EXISTING: u32 = 3;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

/// A `FILETIME` value of `t` seconds since 1970.
fn filetime(t: i64) -> u64 {
    (t.saturating_mul(10_000_000) + 116_444_736_000_000_000) as u64
}

/// `int _utime64(const char *path, struct __utimbuf64 *times)`: the access
/// and modification times (`actime`, `modtime`), or now if `times` is
/// NULL.
#[unsafe(no_mangle)]
pub extern "C" fn _utime64(path: Ptr, times: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let times = nt_types::wide(times);
    let (mut access, mut write) = if times == 0 {
        let mut now = 0u64;
        GetSystemTimeAsFileTime(ptr::addr_of(&mut now));
        (now, now)
    } else {
        let t = GuestPtr::<Utimbuf64>::new(times);
        let (a, m) = (field!(t, Utimbuf64.actime).read(), field!(t, Utimbuf64.modtime).read());
        if a < 0 || m < 0 {
            errno::set(EINVAL);
            return -1;
        }
        (filetime(a), filetime(m))
    };
    with_wide(path, |w| {
        let h =
            CreateFileW(w, FILE_WRITE_ATTRIBUTES, SHARE_READ_WRITE, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
        if h == lowio::INVALID_HANDLE {
            return os(0);
        }
        let r = os(SetFileTime(h, 0, ptr::addr_of(&mut access), ptr::addr_of(&mut write)));
        CloseHandle(h);
        r
    })
}
