//! The file system by name (D119, D1328, D1464): `_unlink`, `rename`, `_stat`,
//! `_fullpath`, `_tempnam` and the others, over [`crt_text::files`] and
//! [`crt_text::names`]. Narrow names are converted with the ANSI code page. An OS error
//! is reported through `_doserrno` and `errno`.

use core::sync::atomic::{AtomicU32, Ordering};

use crt::abi::{Stat64, Utimbuf32, Utimbuf64};
use crt_text::block::Block;
use crt_text::environ::{own_text, with_value};
use crt_text::files::*;
use crt_text::lowio::fstat_in;
use crt_text::names::{getcwd_in, narrow_text, widen_in};
use crt_text::unit::{Unit, copy_units};
use guest_common::ptr::{GuestPtr, start_of};

use crate::errno::{self, EINVAL};
use crate::imports::{GetCurrentProcessId, GetEnvironmentVariableW, GetFileAttributesW};
use crate::text::{Msvcrt, Vc};

const INVALID_ATTRIBUTES: u32 = u32::MAX;
const DIRECTORY: u32 = 0x10;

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

type Name = Block<Msvcrt, u16>;

/// `char *_tempnam(const char *dir, const char *prefix)`: see [`tempnam`]. The
/// caller frees the block.
#[unsafe(no_mangle)]
pub extern "C" fn _tempnam(dir: GuestPtr<u8>, prefix: GuestPtr<u8>) -> GuestPtr<u8> {
    // A name that cannot be widened is no directory.
    let widen = |text: GuestPtr<u8>| if text.is_null() { None } else { widen_in(Vc, text) };
    // A copy: another thread may change the variable once this returns.
    let tmp = with_value::<u8, _>(Vc, b"TMP", |value| value.and_then(|value| own_text(Vc, value)));
    let tmp = tmp.and_then(|tmp| widen_in(Vc, tmp.ptr()));
    let (dir, prefix) = (widen(dir), widen(prefix));
    let at = |text: &Option<Name>| text.as_ref().map_or(GuestPtr::null(), Block::ptr);
    tempnam([at(&tmp), at(&dir)], at(&prefix))
        .and_then(|name| narrow_text(Vc, crate::locale::file_codepage(), name.ptr()))
        .map_or(GuestPtr::null(), Block::into_raw)
}

/// `wchar_t *_wtempnam(const wchar_t *dir, const wchar_t *prefix)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtempnam(dir: GuestPtr<u16>, prefix: GuestPtr<u16>) -> GuestPtr<u16> {
    let tmp = variable(start_of(crate::wide!(b"TMP")));
    // The program's own texts are copied, for they may change before the name is made.
    let own = |text: GuestPtr<u16>| if text.is_null() { None } else { own_text(Vc, text) };
    let (dir, prefix) = (own(dir), own(prefix));
    let at = |text: &Option<Name>| text.as_ref().map_or(GuestPtr::null(), Block::ptr);
    tempnam([at(&tmp), at(&dir)], at(&prefix)).map_or(GuestPtr::null(), Block::into_raw)
}

/// The value of the environment variable `name`; `None` when it is not defined.
/// The process's, which `_putenv` keeps in step with msvcrt's own table.
pub fn variable(name: GuestPtr<u16>) -> Option<Name> {
    let mut size = 0;
    loop {
        let value = if size == 0 { None } else { Some(Name::new(Vc, size as usize)?) };
        let at = value.as_ref().map_or(GuestPtr::null(), Block::ptr);
        let n = GetEnvironmentVariableW(name, at, size);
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
/// fails (Learn), with `EINVAL` as ucrtbase's (D1272, inferred). The number after the
/// prefix counts from the process id (inferred). All are NULL for none.
fn tempnam(dirs: [GuestPtr<u16>; 2], prefix: GuestPtr<u16>) -> Option<Name> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    static NOTHING: [u16; 1] = [0];
    let is_directory = |path: &GuestPtr<u16>| {
        let attributes = if path.is_null() { INVALID_ATTRIBUTES } else { GetFileAttributesW(*path) };
        attributes != INVALID_ATTRIBUTES && attributes & DIRECTORY != 0
    };
    let found = dirs.into_iter().find(is_directory);
    if found.is_none() && dirs.iter().all(|dir| !dir.is_null()) {
        errno::set(EINVAL);
        return None;
    }
    let dir = found.unwrap_or(start_of(&NOTHING));
    let prefix = if prefix.is_null() { start_of(&NOTHING) } else { prefix };
    let (mut d, p) = (u16::length(dir), u16::length(prefix));
    if d > 0 && dir.add(d - 1).read() == u16::from(b'\\') {
        d -= 1;
    }
    // The backslash, ten digits and the terminator.
    let name = Name::new(Vc, d + p + 12)?;
    let out = name.ptr();
    copy_units(out, dir, d);
    out.add(d).write(b'\\'.into());
    copy_units(out.add(d + 1), prefix, p);
    let number = out.add(d + 1 + p);
    let first = GetCurrentProcessId();
    loop {
        let (digits, from) = crt::fileinfo::decimal(first.wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed)));
        for (i, &c) in digits[from..].iter().enumerate() {
            number.add(i).write(c.into());
        }
        number.add(digits.len() - from).write(0);
        if GetFileAttributesW(out) == INVALID_ATTRIBUTES {
            return Some(name);
        }
    }
}
