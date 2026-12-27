//! Opening files, and the file system by name (D105, D178): the exports over
//! [`crt_text::files`], [`crt_text::lowio`] and [`crt_text::names`].
//!
//! Narrow names are converted with the ANSI code page, or UTF-8 in a UTF-8
//! locale (D105, D177). An OS error is recorded in `_doserrno` and `errno`
//! with Windows' table. Nearly all have `_o_` twins over the same cores, which
//! report in the OS CRT state (D154, D887); a narrow-name twin converts the name in
//! the OS locale and takes the OS state's `_fmode` (D888, D890).

use crt::abi::{Stat32, Stat32i64, Stat64, Stat64i32, Utimbuf32, Utimbuf64};
use crt_text::files::*;
use crt_text::lowio::fstat_in;
use crt_text::names::{mktemp_at, mktemp_plain};
use guest_common::ptr::GuestPtr;

use crate::errno::State;

// ------------------------------------------------------------- opening

/// `int _open(const char *path, int oflag, ...)`: the optional `pmode` is
/// in its register either way (D103). Shared for reading and writing.
#[unsafe(no_mangle)]
pub extern "C" fn _open(path: GuestPtr<u8>, oflags: i32, pmode: i32) -> i32 {
    open_in(State::App, path, oflags, pmode)
}

/// `int _wopen(const wchar_t *path, int oflag, ...)`
#[unsafe(no_mangle)]
pub extern "C" fn _wopen(path: GuestPtr<u16>, oflags: i32, pmode: i32) -> i32 {
    open_in(State::App, path, oflags, pmode)
}

twin! {
    /// `errno_t _sopen_s(int *pfh, const char *path, int oflag, int shflag,
    /// int pmode)`
    _sopen_s, _o__sopen_s =>
        sopen_s_in(fd: GuestPtr<i32>, path: GuestPtr<u8>, oflags: i32, shflag: i32, pmode: i32) -> i32
}

twin! {
    /// `errno_t _wsopen_s(int *pfh, const wchar_t *path, int oflag, int
    /// shflag, int pmode)`
    _wsopen_s, _o__wsopen_s =>
        sopen_s_in(fd: GuestPtr<i32>, path: GuestPtr<u16>, oflags: i32, shflag: i32, pmode: i32) -> i32
}

twin! {
    /// `errno_t _sopen_dispatch(const char *path, int oflag, int shflag, int
    /// pmode, int *pfh, int secure)`
    _sopen_dispatch, _o__sopen_dispatch => sopen_dispatch_in(
        path: GuestPtr<u8>, oflags: i32, shflag: i32, pmode: i32, fd: GuestPtr<i32>, secure: i32
    ) -> i32
}

twin! {
    /// `errno_t _wsopen_dispatch(const wchar_t *path, int oflag, int shflag,
    /// int pmode, int *pfh, int secure)`
    _wsopen_dispatch, _o__wsopen_dispatch => sopen_dispatch_in(
        path: GuestPtr<u16>, oflags: i32, shflag: i32, pmode: i32, fd: GuestPtr<i32>, secure: i32
    ) -> i32
}

twin! {
    /// `int _creat(const char *path, int pmode)`
    _creat, _o__creat => creat_in(path: GuestPtr<u8>, pmode: i32) -> i32
}

twin! {
    /// `int _wcreat(const wchar_t *path, int pmode)`
    _wcreat, _o__wcreat => creat_in(path: GuestPtr<u16>, pmode: i32) -> i32
}

twin! {
    /// `int _sopen(const char *path, int oflag, int shflag, ...)`
    _sopen, _o__sopen => sopen_in(path: GuestPtr<u8>, oflags: i32, shflag: i32, pmode: i32) -> i32
}

/// `int _wsopen(const wchar_t *path, int oflag, int shflag, ...)` (D1271)
#[unsafe(no_mangle)]
pub extern "C" fn _wsopen(path: GuestPtr<u16>, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    sopen_in(State::App, path, oflags, shflag, pmode)
}

/// `int _umask(int pmode)`: the previous mask.
#[unsafe(no_mangle)]
pub extern "C" fn _umask(mode: i32) -> i32 {
    umask(mode)
}

twin! {
    /// `errno_t _umask_s(int mode, int *pOldMode)`
    _umask_s, _o__umask_s => umask_s_in(mode: i32, old: GuestPtr<i32>) -> i32
}

// ------------------------------------------------------- stat and times

/// `_stat*`, `_wstat*` and `_fstat*` with one structure.
macro_rules! stats {
    ($name:ident, $o_name:ident, $wname:ident, $o_wname:ident, $fname:ident, $o_fname:ident, $data:ty) => {
        twin! {
            #[doc = concat!("`int ", stringify!($name), "(const char *path, buffer)`: see [`stat_in`].")]
            $name, $o_name => stat_in(path: GuestPtr<u8>, buffer: GuestPtr<$data>) -> i32
        }

        twin! {
            #[doc = concat!("`int ", stringify!($wname), "(const wchar_t *path, buffer)`: see [`stat_in`].")]
            $wname, $o_wname => stat_in(path: GuestPtr<u16>, buffer: GuestPtr<$data>) -> i32
        }

        twin! {
            #[doc = concat!("`int ", stringify!($fname), "(int fd, buffer)`: see [`fstat_in`].")]
            $fname, $o_fname => fstat_in(fd: i32, buffer: GuestPtr<$data>) -> i32
        }
    };
}

stats!(_stat64, _o__stat64, _wstat64, _o__wstat64, _fstat64, _o__fstat64, Stat64);
stats!(_stat64i32, _o__stat64i32, _wstat64i32, _o__wstat64i32, _fstat64i32, _o__fstat64i32, Stat64i32);
stats!(_stat32, _o__stat32, _wstat32, _o__wstat32, _fstat32, _o__fstat32, Stat32);
stats!(_stat32i64, _o__stat32i64, _wstat32i64, _o__wstat32i64, _fstat32i64, _o__fstat32i64, Stat32i64);

/// `_utime*`, `_wutime*` and `_futime*` with one structure.
macro_rules! utimes {
    ($name:ident, $o_name:ident, $wname:ident, $o_wname:ident, $fname:ident, $o_fname:ident, $data:ty) => {
        twin! {
            #[doc = concat!("`int ", stringify!($name), "(const char *path, times)`: see [`utime_in`].")]
            $name, $o_name => utime_in(path: GuestPtr<u8>, times: GuestPtr<$data>) -> i32
        }

        twin! {
            #[doc = concat!("`int ", stringify!($wname), "(const wchar_t *path, times)`: see [`utime_in`].")]
            $wname, $o_wname => utime_in(path: GuestPtr<u16>, times: GuestPtr<$data>) -> i32
        }

        twin! {
            #[doc = concat!("`int ", stringify!($fname), "(int fd, times)`: see [`futime_in`].")]
            $fname, $o_fname => futime_in(fd: i32, times: GuestPtr<$data>) -> i32
        }
    };
}

utimes!(_utime64, _o__utime64, _wutime64, _o__wutime64, _futime64, _o__futime64, Utimbuf64);
utimes!(_utime32, _o__utime32, _wutime32, _o__wutime32, _futime32, _o__futime32, Utimbuf32);

// --------------------------------------------------------------- names

twin! {
    /// `char *_mktemp(char *nameTemplate)`: see [`mktemp_plain`]; the twin
    /// converts the name in the OS locale.
    _mktemp, _o__mktemp => mktemp_plain(template: GuestPtr<u8>) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_wmktemp(wchar_t *nameTemplate)`: see [`mktemp_plain`].
    _wmktemp, _o__wmktemp => mktemp_plain(template: GuestPtr<u16>) -> GuestPtr<u16>
}

twin! {
    /// `errno_t _wmktemp_s(wchar_t *nameTemplate, size_t sizeInChars)`
    /// (D893): see [`mktemp_at`].
    _wmktemp_s, _o__wmktemp_s => mktemp_at(template: GuestPtr<u16>, size: usize) -> i32
}

twin! {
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
    _mktemp_s, _o__mktemp_s => mktemp_at(template: GuestPtr<u8>, size: usize) -> i32
}

twin! {
    /// `int _unlink(const char *path)`
    _unlink, _o__unlink => unlink_in(path: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wunlink(const wchar_t *path)`
    _wunlink, _o__wunlink => unlink_in(path: GuestPtr<u16>) -> i32
}

twin! {
    /// `int remove(const char *path)`: `_unlink`.
    remove, _o_remove => unlink_in(path: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wremove(const wchar_t *path)`
    _wremove, _o__wremove => unlink_in(path: GuestPtr<u16>) -> i32
}

twin! {
    /// `int rename(const char *oldname, const char *newname)`
    rename, _o_rename => rename_in(old: GuestPtr<u8>, new: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wrename(const wchar_t *oldname, const wchar_t *newname)`
    _wrename, _o__wrename => rename_in(old: GuestPtr<u16>, new: GuestPtr<u16>) -> i32
}

twin! {
    /// `int _access(const char *path, int mode)`
    _access, _o__access => access_in(path: GuestPtr<u8>, mode: i32) -> i32
}

twin! {
    /// `int _waccess(const wchar_t *path, int mode)`
    _waccess, _o__waccess => access_in(path: GuestPtr<u16>, mode: i32) -> i32
}

twin! {
    /// `errno_t _access_s(const char *path, int mode)`
    _access_s, _o__access_s => access_s_in(path: GuestPtr<u8>, mode: i32) -> i32
}

twin! {
    /// `errno_t _waccess_s(const wchar_t *path, int mode)`
    _waccess_s, _o__waccess_s => access_s_in(path: GuestPtr<u16>, mode: i32) -> i32
}

twin! {
    /// `int _chmod(const char *filename, int pmode)` (D796)
    _chmod, _o__chmod => chmod_in(path: GuestPtr<u8>, pmode: i32) -> i32
}

twin! {
    /// `int _wchmod(const wchar_t *filename, int pmode)`
    _wchmod, _o__wchmod => chmod_in(path: GuestPtr<u16>, pmode: i32) -> i32
}

twin! {
    /// `char *_fullpath(char *absPath, const char *relPath, size_t
    /// maxLength)`
    _fullpath, _o__fullpath => fullpath_in(abs: GuestPtr<u8>, rel: GuestPtr<u8>, max: usize) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_wfullpath(wchar_t *absPath, const wchar_t *relPath, size_t
    /// maxLength)`: `maxLength` counts wide characters.
    _wfullpath, _o__wfullpath => fullpath_in(abs: GuestPtr<u16>, rel: GuestPtr<u16>, max: usize) -> GuestPtr<u16>
}
