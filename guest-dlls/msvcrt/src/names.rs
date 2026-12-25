//! msvcrt's directories, drives, paths, searches and temporary names (D1328):
//! the cores ucrtbase uses (`crt_text::names`, `search`, `splitpath`) over
//! msvcrt's own state.

use core::cell::Cell;

use crt_text::names::*;
use crt_text::search::{Layout, find_first, find_next, findclose_in};
use crt_text::splitpath::{makepath_s_at, split_s, split_unbounded};
use guest_common::field;
use nt_types::{Ptr, SPtr, wide};

use crate::errno::{self, Ptd};
use crate::text::{Vc, exports};

exports! {
    _chdrive => chdrive_in(drive: i32) -> i32;
    _getdrive => getdrive_in() -> i32;
    _getdiskfree => getdiskfree_in(drive: u32, out: Ptr) -> u32;
    _wgetcwd => wgetcwd_in(buffer: Ptr, maxlen: i32) -> u64;
    _getdcwd => getdcwd_in(drive: i32, buffer: Ptr, maxlen: i32) -> u64;
    _wgetdcwd => wgetdcwd_in(drive: i32, buffer: Ptr, maxlen: i32) -> u64;
}

// --------------------------------------------------------------- searches

/// What the plain `_findfirst` and `_findfirsti64` fill, narrow and wide: the
/// `_finddata_t` and `_finddatai64_t` of the SDK's headers on x64; the ones
/// with 32-bit times on x86, where msvcrt.dll's plain names keep their first
/// meaning.
#[cfg(not(target_arch = "x86"))]
const PLAIN: [Layout; 4] = [Layout::F64i32, Layout::F64, Layout::W64i32, Layout::W64];
#[cfg(target_arch = "x86")]
const PLAIN: [Layout; 4] = [Layout::F32, Layout::F32i64, Layout::W32, Layout::W32i64];

macro_rules! searches {
    ($($first:ident, $next:ident, $layout:expr;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($first), "(filespec, fileinfo)`: a handle, or -1.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $first(spec: Ptr, out: Ptr) -> i64 {
            find_first(Vc, wide(spec), wide(out), $layout)
        }

        #[doc = concat!("`int ", stringify!($next), "(intptr_t handle, fileinfo)`: 0, or -1 with `ENOENT` after the last.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $next(handle: SPtr, out: Ptr) -> i32 {
            find_next(Vc, nt_types::wide_s(handle), wide(out), $layout)
        }
    )*};
}

searches! {
    _findfirst, _findnext, PLAIN[0];
    _findfirsti64, _findnexti64, PLAIN[1];
    _findfirst64, _findnext64, Layout::F64;
    _wfindfirst, _wfindnext, PLAIN[2];
    _wfindfirsti64, _wfindnexti64, PLAIN[3];
    _wfindfirst64, _wfindnext64, Layout::W64;
}

/// `int _findclose(intptr_t handle)`
#[unsafe(no_mangle)]
pub extern "C" fn _findclose(handle: SPtr) -> i32 {
    findclose_in(Vc, nt_types::wide_s(handle))
}

// ------------------------------------------------------------------ paths

macro_rules! splits {
    ($($name:ident, $name_s:ident, $make:ident, $make_s:ident, $unit:literal;)*) => {$(
        #[doc = concat!("`void ", stringify!($name), "(path, drive, dir, fname, ext)`: each buffer may be NULL.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(path: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) {
            split_unbounded(Vc, wide(path), [drive, dir, fname, ext].map(wide), $unit)
        }

        #[doc = concat!("`errno_t ", stringify!($name_s), "(path, drive, size, dir, size, fname, size, ext, size)`: a buffer")]
        /// too small clears them all and is `ERANGE` (Learn).
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "C" fn $name_s(
            path: Ptr,
            drive: Ptr,
            drive_size: Ptr,
            dir: Ptr,
            dir_size: Ptr,
            fname: Ptr,
            fname_size: Ptr,
            ext: Ptr,
            ext_size: Ptr,
        ) -> i32 {
            let bufs = [(drive, drive_size), (dir, dir_size), (fname, fname_size), (ext, ext_size)];
            split_s(Vc, wide(path), bufs.map(|(p, n)| (wide(p), wide(n))), $unit)
        }

        #[doc = concat!("`void ", stringify!($make), "(path, drive, dir, fname, ext)`: `path` holds 260 (`_MAX_PATH`).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $make(path: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) {
            makepath_s_at(Vc, wide(path), MAX_PATH, [drive, dir, fname, ext].map(wide), $unit);
        }

        #[doc = concat!("`errno_t ", stringify!($make_s), "(path, size, drive, dir, fname, ext)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $make_s(path: Ptr, size: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) -> i32 {
            makepath_s_at(Vc, wide(path), wide(size), [drive, dir, fname, ext].map(wide), $unit)
        }
    )*};
}

splits! {
    _splitpath, _splitpath_s, _makepath, _makepath_s, 1;
    _wsplitpath, _wsplitpath_s, _wmakepath, _wmakepath_s, 2;
}

/// `_searchenv_s`: `file` in the current directory, then in the directories the
/// variable `var` lists.
fn searchenv(file: u64, var: u64, path: u64, size: u64) -> i32 {
    // The value stays msvcrt's: `searchenv_s_at` widens it before anything else
    // runs.
    searchenv_s_at(
        Vc,
        file,
        || if var == 0 { 0 } else { crate::startup::getenv(nt_types::narrow(var)) },
        path,
        size,
        false,
    )
}

fn wsearchenv(file: u64, var: u64, path: u64, size: u64) -> i32 {
    let value = Cell::new(0);
    let read = || {
        if var != 0 {
            value.set(crate::files::variable(var));
        }
        value.get()
    };
    let r = searchenv_s_at(Vc, file, read, path, size, true);
    crate::heap::release(value.get());
    r
}

/// `void _searchenv(const char *filename, const char *varname, char *pathname)`
#[unsafe(no_mangle)]
pub extern "C" fn _searchenv(file: Ptr, var: Ptr, path: Ptr) {
    searchenv(wide(file), wide(var), wide(path), MAX_PATH);
}

/// `errno_t _searchenv_s(const char *filename, const char *varname, char
/// *pathname, size_t numberOfElements)`
#[unsafe(no_mangle)]
pub extern "C" fn _searchenv_s(file: Ptr, var: Ptr, path: Ptr, size: Ptr) -> i32 {
    searchenv(wide(file), wide(var), wide(path), wide(size))
}

/// `void _wsearchenv(const wchar_t *filename, const wchar_t *varname, wchar_t
/// *pathname)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsearchenv(file: Ptr, var: Ptr, path: Ptr) {
    wsearchenv(wide(file), wide(var), wide(path), MAX_PATH);
}

/// `errno_t _wsearchenv_s(const wchar_t *filename, const wchar_t *varname,
/// wchar_t *pathname, size_t numberOfElements)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsearchenv_s(file: Ptr, var: Ptr, path: Ptr, size: Ptr) -> i32 {
    wsearchenv(wide(file), wide(var), wide(path), wide(size))
}

// -------------------------------------------------------- temporary names

/// `char *_mktemp(char *nameTemplate)`: the template with its `XXXXXX` filled
/// in, or NULL.
#[unsafe(no_mangle)]
pub extern "C" fn _mktemp(template: Ptr) -> u64 {
    mktemp_plain(Vc, wide(template), false)
}

/// `wchar_t *_wmktemp(wchar_t *nameTemplate)`
#[unsafe(no_mangle)]
pub extern "C" fn _wmktemp(template: Ptr) -> u64 {
    mktemp_plain(Vc, wide(template), true)
}

/// `errno_t tmpnam_s(char *str, size_t sizeInChars)`
#[unsafe(no_mangle)]
pub extern "C" fn tmpnam_s(str: Ptr, size: Ptr) -> i32 {
    tmpnam_s_at(Vc, wide(str), wide(size), false)
}

/// `errno_t _wtmpnam_s(wchar_t *str, size_t sizeInChars)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtmpnam_s(str: Ptr, size: Ptr) -> i32 {
    tmpnam_s_at(Vc, wide(str), wide(size), true)
}

/// The size of the thread's own buffers, more than the headers' `L_tmpnam`.
const TMPNAM: u64 = 16;

/// `char *tmpnam(char *str)`: a name nothing has yet, `\sxxx.n`, in `str`
/// (`L_tmpnam` bytes), or in the thread's own buffer for NULL.
#[unsafe(no_mangle)]
pub extern "C" fn tmpnam(str: Ptr) -> u64 {
    let out = if str == 0 { field!(errno::ptd(), Ptd.tmpnam_buf).addr() } else { wide(str) };
    if tmpnam_s_at(Vc, out, TMPNAM, false) == 0 { out } else { 0 }
}

/// `wchar_t *_wtmpnam(wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtmpnam(str: Ptr) -> u64 {
    let out = if str == 0 { field!(errno::ptd(), Ptd.wtmpnam_buf).addr() } else { wide(str) };
    if tmpnam_s_at(Vc, out, TMPNAM, true) == 0 { out } else { 0 }
}
