//! The file system by name (D119, D1328, D1464): `_unlink`, `rename`, `_stat`,
//! `_fullpath`, `_tempnam` and the others, over [`crt_text::files`] and
//! [`crt_text::names`]. Narrow names are converted with the ANSI code page. An OS error
//! is reported through `_doserrno` and `errno`.

use crt::abi::{Stat64, Utimbuf32, Utimbuf64};
use crt_text::files::*;
use crt_text::lowio::fstat_in;
use crt_text::names::{getcwd_in, tempnam_in};
use guest_common::ptr::GuestPtr;

use crate::text::Vc;

text! {
    /// `int _unlink(const char *path)`
    _unlink => unlink_in(path: GuestPtr<u8>) -> i32;
    /// `int _wunlink(const wchar_t *path)`
    _wunlink => unlink_in(path: GuestPtr<u16>) -> i32;
    /// `int remove(const char *path)`
    remove => unlink_in(path: GuestPtr<u8>) -> i32;
    /// `int _wremove(const wchar_t *path)`
    _wremove => unlink_in(path: GuestPtr<u16>) -> i32;
    /// `int rename(const char *old, const char *new)`: a file may move to
    /// another volume; an existing target is an error.
    rename => rename_in(old: GuestPtr<u8>, new: GuestPtr<u8>) -> i32;
    /// `int _wrename(const wchar_t *old, const wchar_t *new)`
    _wrename => rename_in(old: GuestPtr<u16>, new: GuestPtr<u16>) -> i32;
    /// `int _mkdir(const char *path)`
    _mkdir => mkdir_in(path: GuestPtr<u8>) -> i32;
    /// `int _wmkdir(const wchar_t *path)`
    _wmkdir => mkdir_in(path: GuestPtr<u16>) -> i32;
    /// `int _rmdir(const char *path)`
    _rmdir => rmdir_in(path: GuestPtr<u8>) -> i32;
    /// `int _wrmdir(const wchar_t *path)`
    _wrmdir => rmdir_in(path: GuestPtr<u16>) -> i32;
    /// `int _chdir(const char *path)`
    _chdir => chdir_in(path: GuestPtr<u8>) -> i32;
    /// `int _wchdir(const wchar_t *path)`
    _wchdir => chdir_in(path: GuestPtr<u16>) -> i32;
    /// `int _access(const char *path, int mode)`: 0 if the file exists and,
    /// with bit 2 of `mode`, is writable (a read-only file is `EACCES`;
    /// directories are always writable).
    _access => access_in(path: GuestPtr<u8>, mode: i32) -> i32;
    /// `int _waccess(const wchar_t *path, int mode)`
    _waccess => access_in(path: GuestPtr<u16>, mode: i32) -> i32;
    /// `int _chmod(const char *path, int mode)`: `_S_IWRITE` clears the
    /// read-only attribute, its absence sets it.
    _chmod => chmod_in(path: GuestPtr<u8>, mode: i32) -> i32;
    /// `int _wchmod(const wchar_t *path, int mode)`
    _wchmod => chmod_in(path: GuestPtr<u16>, mode: i32) -> i32;
    /// `char *_getcwd(char *buffer, int maxlen)`: with a NULL buffer, a new
    /// block of at least `maxlen` bytes the caller frees.
    _getcwd => getcwd_in(buffer: GuestPtr<u8>, maxlen: i32) -> GuestPtr<u8>;
    /// `char *_fullpath(char *absPath, const char *relPath, size_t maxLength)`:
    /// with a NULL buffer, a new block of `_MAX_PATH` bytes or more; an empty
    /// or NULL `relPath` is the current directory.
    _fullpath => fullpath_in(buffer: GuestPtr<u8>, path: GuestPtr<u8>, max: usize) -> GuestPtr<u8>;
    /// `wchar_t *_wfullpath(wchar_t *absPath, const wchar_t *relPath, size_t maxLength)`
    _wfullpath => fullpath_in(buffer: GuestPtr<u16>, path: GuestPtr<u16>, max: usize) -> GuestPtr<u16>;
}

/// `struct _stat`, `struct _stati64` and `struct _utimbuf`, as old programs have them:
/// with 64-bit times and on x64, as the SDK's headers declare them without
/// `_USE_32BIT_TIME_T`; with 32-bit times on x86, where msvcrt.dll's plain
/// names keep their first meaning (D1328).
#[cfg(not(target_arch = "x86"))]
mod plain {
    pub use crt::abi::{Stat64 as Stati64, Stat64i32 as Stat, Utimbuf64 as Utimbuf};
}
#[cfg(target_arch = "x86")]
mod plain {
    pub use crt::abi::{Stat32 as Stat, Stat32i64 as Stati64, Utimbuf32 as Utimbuf};
}

macro_rules! stats {
    ($($name:ident, $wname:ident, $fname:ident, $data:ty;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(const char *path, buffer)`: see [`stat_in`].")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(path: GuestPtr<u8>, buffer: GuestPtr<$data>) -> i32 {
            stat_in(Vc, path, buffer)
        }

        #[doc = concat!("`int ", stringify!($wname), "(const wchar_t *path, buffer)`: see [`stat_in`].")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $wname(path: GuestPtr<u16>, buffer: GuestPtr<$data>) -> i32 {
            stat_in(Vc, path, buffer)
        }

        #[doc = concat!("`int ", stringify!($fname), "(int fd, buffer)`: see [`fstat_in`].")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $fname(fd: i32, buffer: GuestPtr<$data>) -> i32 {
            fstat_in(Vc, fd, buffer)
        }
    )*};
}

stats! {
    _stat, _wstat, _fstat, plain::Stat;
    _stati64, _wstati64, _fstati64, plain::Stati64;
    _stat64, _wstat64, _fstat64, Stat64;
}

macro_rules! utimes {
    ($($name:ident, $wname:ident, $fname:ident, $data:ty;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(const char *path, times)`: see [`utime_in`].")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(path: GuestPtr<u8>, times: GuestPtr<$data>) -> i32 {
            utime_in(Vc, path, times)
        }

        #[doc = concat!("`int ", stringify!($wname), "(const wchar_t *path, times)`: see [`utime_in`].")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $wname(path: GuestPtr<u16>, times: GuestPtr<$data>) -> i32 {
            utime_in(Vc, path, times)
        }

        #[doc = concat!("`int ", stringify!($fname), "(int fd, times)`: the file must be open for writing.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $fname(fd: i32, times: GuestPtr<$data>) -> i32 {
            futime_in(Vc, fd, times)
        }
    )*};
}

utimes! {
    _utime, _wutime, _futime, plain::Utimbuf;
    _utime32, _wutime32, _futime32, Utimbuf32;
    _utime64, _wutime64, _futime64, Utimbuf64;
}

// ---------------------------------------------------------------- _tempnam

text! {
    /// `char *_tempnam(const char *dir, const char *prefix)`: see [`tempnam_in`]. The
    /// caller frees the block.
    _tempnam => tempnam_in(dir: GuestPtr<u8>, prefix: GuestPtr<u8>) -> GuestPtr<u8>;
    /// `wchar_t *_wtempnam(const wchar_t *dir, const wchar_t *prefix)`
    _wtempnam => tempnam_in(dir: GuestPtr<u16>, prefix: GuestPtr<u16>) -> GuestPtr<u16>;
}
