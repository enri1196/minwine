//! The file system by name (D119): `_unlink`, `remove`, `rename`,
//! `_access`, `_chmod`, `_mkdir`, `_rmdir`, `_chdir`, `_getcwd`,
//! `_fullpath`, `_tempnam`, `_stat64` and `_utime64` with their wide forms and
//! the older structures (D1328), over kernelbase's wide functions. Narrow names are converted with the ANSI code page, as
//! msvcrt does. An OS error is reported through `_doserrno` and `errno`
//! (Windows' table); the result is -1, or NULL for the string functions.

use core::sync::atomic::{AtomicU32, Ordering};

use crt::abi::{Stat64, Utimbuf32, Utimbuf64};
use crt::fileinfo::{self, stat};
use crt_text::block::Block;
use crt_text::environ::with_value;
use crt_text::names::{dir_into, getcwd_in};
#[cfg(not(target_arch = "x86"))]
use crt_text::stat::store_stat64i32;
#[cfg(target_arch = "x86")]
use crt_text::stat::{store_stat32, store_stat32i64};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::Ptr;
use nt_types::abi::Win32FileAttributeData;

use crate::errno::{self, EINVAL, ENOENT, ERANGE};
use crate::heap;
use crate::imports::{
    CloseHandle, CreateDirectoryW, CreateFileW, DeleteFileW, GetCurrentDirectoryW, GetCurrentProcessId,
    GetEnvironmentVariableW, GetFileAttributesExW, GetFileAttributesW, GetFullPathNameW, GetLastError,
    GetSystemTimeAsFileTime, MoveFileExW, MultiByteToWideChar, RemoveDirectoryW, SetCurrentDirectoryW,
    SetFileAttributesW, SetFileTime, WideCharToMultiByte,
};
use crate::lowio::{self, S_IWRITE};
use crate::text::{Msvcrt, Vc};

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
    with_wide(path, |w| access(w, mode))
}

fn access(w: u64, mode: i32) -> i32 {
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
}

/// `int _chmod(const char *path, int mode)`: `_S_IWRITE` clears the
/// read-only attribute, its absence sets it.
#[unsafe(no_mangle)]
pub extern "C" fn _chmod(path: Ptr, mode: i32) -> i32 {
    let path = nt_types::wide(path);
    with_wide(path, |w| chmod(w, mode))
}

fn chmod(w: u64, mode: i32) -> i32 {
    let a = GetFileAttributesW(w);
    if a == INVALID_ATTRIBUTES {
        return os(0);
    }
    let a = if mode & S_IWRITE != 0 { a & !FILE_ATTRIBUTE_READONLY } else { a | FILE_ATTRIBUTE_READONLY };
    os(SetFileAttributesW(w, a))
}

/// Run `f` on the wide name `path`; -1 when it is NULL.
fn given(path: Ptr, f: impl FnOnce(u64) -> i32) -> i32 {
    if path == 0 {
        errno::set(EINVAL);
        return -1;
    }
    f(nt_types::wide(path))
}

/// Run `f` on the wide name `path`; for NULL, -1 with `ENOENT` (native run
/// 52106714478, D1418) and, inferred from it, `ERROR_PATH_NOT_FOUND`.
fn found(path: Ptr, f: impl FnOnce(u64) -> i32) -> i32 {
    if path == 0 {
        errno::set(errno::ENOENT);
        errno::set_doserrno(3);
        return -1;
    }
    f(nt_types::wide(path))
}

/// `int _wunlink(const wchar_t *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _wunlink(path: Ptr) -> i32 {
    found(path, |w| os(DeleteFileW(w)))
}

/// `int _wremove(const wchar_t *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _wremove(path: Ptr) -> i32 {
    _wunlink(path)
}

/// `int _wrename(const wchar_t *old, const wchar_t *new)`: [`rename`].
#[unsafe(no_mangle)]
pub extern "C" fn _wrename(old: Ptr, new: Ptr) -> i32 {
    given(old, |o| given(new, |n| os(MoveFileExW(o, n, MOVEFILE_COPY_ALLOWED))))
}

/// `int _wmkdir(const wchar_t *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _wmkdir(path: Ptr) -> i32 {
    found(path, |w| os(CreateDirectoryW(w, 0)))
}

/// `int _wrmdir(const wchar_t *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _wrmdir(path: Ptr) -> i32 {
    found(path, |w| os(RemoveDirectoryW(w)))
}

/// `int _wchdir(const wchar_t *path)`
#[unsafe(no_mangle)]
pub extern "C" fn _wchdir(path: Ptr) -> i32 {
    given(path, |w| os(SetCurrentDirectoryW(w)))
}

/// `int _waccess(const wchar_t *path, int mode)`: [`_access`].
#[unsafe(no_mangle)]
pub extern "C" fn _waccess(path: Ptr, mode: i32) -> i32 {
    given(path, |w| access(w, mode))
}

/// `int _wchmod(const wchar_t *path, int mode)`: [`_chmod`].
#[unsafe(no_mangle)]
pub extern "C" fn _wchmod(path: Ptr, mode: i32) -> i32 {
    given(path, |w| chmod(w, mode))
}

/// `char *_tempnam(const char *dir, const char *prefix)`: see [`tempnam`]. The
/// caller frees the block.
#[unsafe(no_mangle)]
pub extern "C" fn _tempnam(dir: Ptr, prefix: Ptr) -> u64 {
    // A name that cannot be widened is no directory.
    let w = |s: u64| if s == 0 { 0 } else { widen(s).unwrap_or(0) };
    // Another thread may change the variable once this returns.
    let tmp = with_value::<u8, _>(Vc, b"TMP", |value| w(value.map_or(0, GuestPtr::addr)));
    let [dir, prefix] = [dir, prefix].map(|s| w(nt_types::wide(s)));
    let name = tempnam([tmp, dir], prefix);
    for p in [tmp, dir, prefix] {
        heap::release(p);
    }
    if name == 0 {
        return 0;
    }
    let r = narrow_out(name, 0, 0);
    heap::release(name);
    r
}

/// `wchar_t *_wtempnam(const wchar_t *dir, const wchar_t *prefix)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtempnam(dir: Ptr, prefix: Ptr) -> u64 {
    let tmp = variable(ptr::start_of(crate::wide!(b"TMP")));
    // `tmp` is read until the name is made.
    tempnam([tmp.as_ref().map_or(0, |v| v.ptr().addr()), nt_types::wide(dir)], nt_types::wide(prefix))
}

/// The value of the environment variable `name`; `None` when it is not defined.
/// The process's, which `_putenv` keeps in step with msvcrt's own table.
pub fn variable(name: GuestPtr<u16>) -> Option<Block<Msvcrt, u16>> {
    let mut size = 0;
    loop {
        let value = if size == 0 { None } else { Some(Block::new(Vc, size as usize)?) };
        let at = value.as_ref().map_or(GuestPtr::null(), Block::ptr);
        let n = GetEnvironmentVariableW(name.addr(), at.addr(), size);
        if n == 0 {
            return None;
        }
        if n < size {
            return value;
        }
        // One more, so that a value that fits is always shorter.
        size = n + 1;
    }
}

/// A name nothing has yet, in the directory `TMP` names, else the caller's,
/// whichever of `dirs` is there first (Learn, "_tempnam"), else `P_tmpdir` (the
/// root of the current drive); when both are named and neither is there, it
/// fails (Learn), with `EINVAL` as ucrtbase's (D1272, inferred). The number after the prefix counts from
/// the process id (inferred). All are wide, 0 for none; the name is a block
/// the caller frees.
fn tempnam(dirs: [u64; 2], prefix: u64) -> u64 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let empty = [0u16; 1].as_ptr() as u64;
    let is_dir = |p: &u64| {
        let a = if *p == 0 { INVALID_ATTRIBUTES } else { GetFileAttributesW(*p) };
        a != INVALID_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY != 0
    };
    let found = dirs.into_iter().find(is_dir);
    if found.is_none() && !dirs.contains(&0) {
        errno::set(EINVAL);
        return 0;
    }
    let dir = found.unwrap_or(empty);
    let prefix = if prefix == 0 { empty } else { prefix };
    let mut n = ptr::wcslen(dir);
    if n > 0 && GuestPtr::<u16>::new(dir).add(n - 1).read() == u16::from(b'\\') {
        n -= 1;
    }
    let p = ptr::wcslen(prefix);
    // The backslash, ten digits and the terminator.
    let name = GuestPtr::<u16>::new(heap::alloc(2 * (n + p + 12) as u64, false));
    if name.is_null() {
        errno::set(errno::ENOMEM);
        return 0;
    }
    ptr::copy(name.addr(), dir, 2 * n as u64);
    name.add(n).write(u16::from(b'\\'));
    ptr::copy(name.add(n + 1).addr(), prefix, 2 * p as u64);
    let digits = name.add(n + 1 + p);
    let first = GetCurrentProcessId();
    loop {
        let v = first.wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed));
        let len = v.checked_ilog10().unwrap_or(0) as usize + 1;
        for i in 0..len {
            digits.add(i).write(u16::from(b'0') + (v / 10u32.pow((len - 1 - i) as u32) % 10) as u16);
        }
        digits.add(len).write(0);
        if GetFileAttributesW(name.addr()) == INVALID_ATTRIBUTES {
            return name.addr();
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

/// `wchar_t *_wfullpath(wchar_t *absPath, const wchar_t *relPath, size_t
/// maxLength)`: [`_fullpath`].
#[unsafe(no_mangle)]
pub extern "C" fn _wfullpath(abs: GuestPtr<u16>, rel: GuestPtr<u16>, max: usize) -> GuestPtr<u16> {
    let max = if abs.is_null() { MAX_PATH as i32 } else { i32::try_from(max).unwrap_or(i32::MAX) };
    if rel.is_null() || rel.read() == 0 {
        return getcwd_in(Vc, abs, max);
    }
    dir_into(Vc, abs, max, crt_text::names::wide_result(Vc, |n, b| GetFullPathNameW(rel.addr(), n, b.addr(), 0)))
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

/// What `_stat` and its forms say of the wide name `w`, or `None`: a name with
/// wildcards does not exist; a failure sets `errno` (`ENOENT`) and leaves
/// `_doserrno` alone.
fn status(w: u64) -> Option<Stat64> {
    let n = ptr::wcslen(w);
    let wild = GuestSlice::new(GuestPtr::<u16>::new(w), n).iter().any(|c| matches!(c, 0x2a | 0x3f));
    let mut data = Win32FileAttributeData::default();
    if wild || GetFileAttributesExW(w, 0, ptr::addr_of(&mut data)) == 0 {
        // Only errno, as msvcrt's _stat does (the oracle agrees).
        errno::set(ENOENT);
        return None;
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
    Some(Stat64 {
        dev: drive,
        rdev: drive,
        mode: kind | lowio::spread(owner),
        nlink: 1,
        size: if dir { 0 } else { lowio::file_size(data.file_size_high, data.file_size_low) },
        ctime: fileinfo::unix_time(data.creation_time.ticks()),
        atime: fileinfo::unix_time(data.last_access_time.ticks()),
        mtime: fileinfo::unix_time(data.last_write_time.ticks()),
        ..Stat64::default()
    })
}

/// How a `_stat*` structure is stored.
type Store = fn(&Stat64, u64) -> i32;

/// All 56 bytes, the holes zero.
fn store64(s: &Stat64, buffer: u64) -> i32 {
    GuestPtr::<Stat64>::new(buffer).write(*s);
    0
}

/// `struct _stat` and `struct _stati64`, as old programs have them: with 64-bit
/// times and on x64, as the SDK's headers declare them without
/// `_USE_32BIT_TIME_T`; with 32-bit times on x86, where msvcrt.dll's plain
/// names keep their first meaning (D1328).
#[cfg(not(target_arch = "x86"))]
const PLAIN: (Store, Store) = (|s, at| store_stat64i32(Vc, s, GuestPtr::new(at)), store64);
#[cfg(target_arch = "x86")]
const PLAIN: (Store, Store) =
    (|s, at| store_stat32(Vc, s, GuestPtr::new(at)), |s, at| store_stat32i64(Vc, s, GuestPtr::new(at)));

/// A `_stat*` on a narrow (`wide` false) or wide name.
fn stat_into(path: Ptr, buffer: Ptr, wide: bool, store: Store) -> i32 {
    if buffer == 0 {
        errno::set(EINVAL);
        return -1;
    }
    let f = |w| status(w).map_or(-1, |s| store(&s, nt_types::wide(buffer)));
    if wide { given(path, f) } else { with_wide(nt_types::wide(path), f) }
}

macro_rules! stats {
    ($($name:ident, $wname:ident, $fname:ident, $ty:literal, $store:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(const char *path, struct ", $ty, " *buffer)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(path: Ptr, buffer: Ptr) -> i32 {
            stat_into(path, buffer, false, $store)
        }

        #[doc = concat!("`int ", stringify!($wname), "(const wchar_t *path, struct ", $ty, " *buffer)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $wname(path: Ptr, buffer: Ptr) -> i32 {
            stat_into(path, buffer, true, $store)
        }

        #[doc = concat!("`int ", stringify!($fname), "(int fd, struct ", $ty, " *buffer)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $fname(fd: i32, buffer: Ptr) -> i32 {
            let mut s = Stat64::default();
            if buffer == 0 {
                errno::set(EINVAL);
                return -1;
            }
            if lowio::fstat(fd, &mut s) != 0 {
                return -1;
            }
            $store(&s, nt_types::wide(buffer))
        }
    )*};
}

stats! {
    _stat, _wstat, _fstat, "_stat", PLAIN.0;
    _stati64, _wstati64, _fstati64, "_stati64", PLAIN.1;
}

/// `int _stat64(const char *path, struct _stat64 *buffer)`: see [`status`].
#[unsafe(no_mangle)]
pub extern "C" fn _stat64(path: Ptr, buffer: Ptr) -> i32 {
    stat_into(path, buffer, false, store64)
}

/// `int _wstat64(const wchar_t *path, struct _stat64 *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _wstat64(path: Ptr, buffer: Ptr) -> i32 {
    stat_into(path, buffer, true, store64)
}

const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
const SHARE_READ_WRITE: u32 = 0x3;
const OPEN_EXISTING: u32 = 3;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

/// A `FILETIME` value of `t` seconds since 1970.
fn filetime(t: i64) -> u64 {
    (t.saturating_mul(10_000_000) + 116_444_736_000_000_000) as u64
}

/// The access and modification times at `times`, a `__utimbuf64` or
/// (`short`) a `__utimbuf32`, as `FILETIME`s; now when it is NULL, `None` with
/// `EINVAL` for a time before 1970.
fn times(times: Ptr, short: bool) -> Option<[u64; 2]> {
    let times = nt_types::wide(times);
    if times == 0 {
        let mut now = 0u64;
        GetSystemTimeAsFileTime(ptr::addr_of(&mut now));
        return Some([now, now]);
    }
    let [a, m] = if short {
        let t = GuestPtr::<Utimbuf32>::new(times);
        [field!(t, Utimbuf32.actime).read(), field!(t, Utimbuf32.modtime).read()].map(i64::from)
    } else {
        let t = GuestPtr::<Utimbuf64>::new(times);
        [field!(t, Utimbuf64.actime).read(), field!(t, Utimbuf64.modtime).read()]
    };
    if a < 0 || m < 0 {
        errno::set(EINVAL);
        return None;
    }
    Some([filetime(a), filetime(m)])
}

/// Every failure is `EINVAL`, that of a descriptor not open for writing too (native
/// run 52106714478, D1418).
fn set_times(h: u64, [mut access, mut write]: [u64; 2]) -> i32 {
    let r = os(SetFileTime(h, 0, ptr::addr_of(&mut access), ptr::addr_of(&mut write)));
    if r != 0 {
        errno::set(EINVAL);
    }
    r
}

/// `_utime64` on the wide name `w`.
fn touch(w: u64, t: [u64; 2]) -> i32 {
    let h = CreateFileW(w, FILE_WRITE_ATTRIBUTES, SHARE_READ_WRITE, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
    if h == lowio::INVALID_HANDLE {
        return os(0);
    }
    let r = set_times(h, t);
    CloseHandle(h);
    r
}

/// Whether the plain `_utime`, `_wutime` and `_futime` take 32-bit times: on
/// x86, as [`PLAIN`].
const SHORT: bool = cfg!(target_arch = "x86");

macro_rules! utimes {
    ($($name:ident, $wname:ident, $fname:ident, $short:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(const char *path, times)`: the access and modification times, or now if")]
        /// `times` is NULL.
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(path: Ptr, at: Ptr) -> i32 {
            let Some(t) = times(at, $short) else { return -1 };
            with_wide(nt_types::wide(path), |w| touch(w, t))
        }

        #[doc = concat!("`int ", stringify!($wname), "(const wchar_t *path, times)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $wname(path: Ptr, at: Ptr) -> i32 {
            let Some(t) = times(at, $short) else { return -1 };
            given(path, |w| touch(w, t))
        }

        #[doc = concat!("`int ", stringify!($fname), "(int fd, times)`: the file must be open for writing.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $fname(fd: i32, at: Ptr) -> i32 {
            let Some((h, _)) = lowio::check(fd) else { return -1 };
            let Some(t) = times(at, $short) else { return -1 };
            set_times(h, t)
        }
    )*};
}

utimes! {
    _utime, _wutime, _futime, SHORT;
    _utime32, _wutime32, _futime32, true;
    _utime64, _wutime64, _futime64, false;
}
