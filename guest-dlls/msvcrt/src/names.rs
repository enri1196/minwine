//! msvcrt's directories, drives, paths, searches and temporary names (D1328):
//! the cores ucrtbase uses (`crt_text::names`, `search`, `splitpath`) over
//! msvcrt's own state.

use crt::abi::*;
use crt_text::environ::value_copy;
use crt_text::findfile::{SearchHandle, find_first, find_next, findclose_in};
use crt_text::names::*;
use crt_text::splitpath::{makepath_s_at, split_s, split_unbounded};
use guest_common::field;
use guest_common::ptr::GuestPtr;

use crate::errno::{self, Ptd};
use crate::text::Vc;

text! {
    _chdrive => chdrive_in(drive: i32) -> i32;
    _getdrive => getdrive_in() -> i32;
    _getdiskfree => getdiskfree_in(drive: u32, out: GuestPtr<Diskfree>) -> u32;
    _wgetcwd => getcwd_in(buffer: GuestPtr<u16>, maxlen: i32) -> GuestPtr<u16>;
    _getdcwd => getdcwd_in(drive: i32, buffer: GuestPtr<u8>, maxlen: i32) -> GuestPtr<u8>;
    _wgetdcwd => getdcwd_in(drive: i32, buffer: GuestPtr<u16>, maxlen: i32) -> GuestPtr<u16>;
}

// --------------------------------------------------------------- searches

/// What the plain `_findfirst` and `_findfirsti64` fill, narrow and wide: the
/// `_finddata_t` and `_finddatai64_t` of the SDK's headers on x64; the ones
/// with 32-bit times on x86, where msvcrt.dll's plain names keep their first
/// meaning.
#[cfg(not(target_arch = "x86"))]
mod plain {
    pub use crt::abi::{
        Finddata64 as Data64, Finddata64i32 as Data, Wfinddata64 as WideData64, Wfinddata64i32 as WideData,
    };
}
#[cfg(target_arch = "x86")]
mod plain {
    pub use crt::abi::{
        Finddata32 as Data, Finddata32i64 as Data64, Wfinddata32 as WideData, Wfinddata32i64 as WideData64,
    };
}

macro_rules! searches {
    ($($first:ident, $next:ident, $unit:ty, $data:ty;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($first), "(filespec, fileinfo)`: a handle, or -1.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $first(spec: GuestPtr<$unit>, out: GuestPtr<$data>) -> SearchHandle {
            find_first(Vc, spec, out)
        }

        #[doc = concat!("`int ", stringify!($next), "(intptr_t handle, fileinfo)`: 0, or -1 with `ENOENT` after the last.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $next(handle: SearchHandle, out: GuestPtr<$data>) -> i32 {
            find_next(Vc, handle, out)
        }
    )*};
}

searches! {
    _findfirst, _findnext, u8, plain::Data;
    _findfirsti64, _findnexti64, u8, plain::Data64;
    _findfirst64, _findnext64, u8, Finddata64;
    _wfindfirst, _wfindnext, u16, plain::WideData;
    _wfindfirsti64, _wfindnexti64, u16, plain::WideData64;
    _wfindfirst64, _wfindnext64, u16, Wfinddata64;
}

/// `int _findclose(intptr_t handle)`
#[unsafe(no_mangle)]
pub extern "C" fn _findclose(handle: SearchHandle) -> i32 {
    findclose_in(Vc, handle)
}

// ------------------------------------------------------------------ paths

macro_rules! splits {
    ($($name:ident, $name_s:ident, $make:ident, $make_s:ident, $unit:ty;)*) => {$(
        #[doc = concat!("`void ", stringify!($name), "(path, drive, dir, fname, ext)`: each buffer may be NULL.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(path: GuestPtr<$unit>, drive: GuestPtr<$unit>, dir: GuestPtr<$unit>, fname: GuestPtr<$unit>, ext: GuestPtr<$unit>) {
            split_unbounded(Vc, path, [drive, dir, fname, ext])
        }

        #[doc = concat!("`errno_t ", stringify!($name_s), "(path, drive, size, dir, size, fname, size, ext, size)`: a buffer")]
        /// too small clears them all and is `ERANGE` (Learn).
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "C" fn $name_s(
            path: GuestPtr<$unit>,
            drive: GuestPtr<$unit>,
            drive_size: usize,
            dir: GuestPtr<$unit>,
            dir_size: usize,
            fname: GuestPtr<$unit>,
            fname_size: usize,
            ext: GuestPtr<$unit>,
            ext_size: usize,
        ) -> i32 {
            let bufs = [(drive, drive_size), (dir, dir_size), (fname, fname_size), (ext, ext_size)];
            split_s(Vc, path, bufs)
        }

        #[doc = concat!("`void ", stringify!($make), "(path, drive, dir, fname, ext)`: `path` holds 260 (`_MAX_PATH`).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $make(path: GuestPtr<$unit>, drive: GuestPtr<$unit>, dir: GuestPtr<$unit>, fname: GuestPtr<$unit>, ext: GuestPtr<$unit>) {
            makepath_s_at(Vc, path, MAX_PATH, [drive, dir, fname, ext]);
        }

        #[doc = concat!("`errno_t ", stringify!($make_s), "(path, size, drive, dir, fname, ext)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $make_s(path: GuestPtr<$unit>, size: usize, drive: GuestPtr<$unit>, dir: GuestPtr<$unit>, fname: GuestPtr<$unit>, ext: GuestPtr<$unit>) -> i32 {
            makepath_s_at(Vc, path, size, [drive, dir, fname, ext])
        }
    )*};
}

splits! {
    _splitpath, _splitpath_s, _makepath, _makepath_s, u8;
    _wsplitpath, _wsplitpath_s, _wmakepath, _wmakepath_s, u16;
}

/// `_searchenv_s`: `file` in the current directory, then in the directories the
/// variable `var` lists.
fn searchenv(file: GuestPtr<u8>, var: GuestPtr<u8>, path: GuestPtr<u8>, size: usize) -> i32 {
    let value = || if var.is_null() { Ok(None) } else { value_copy(Vc, var) };
    searchenv_s_at(Vc, file, value, path, size)
}

/// [`searchenv`] with the process's own variable.
fn wsearchenv(file: GuestPtr<u16>, var: GuestPtr<u16>, path: GuestPtr<u16>, size: usize) -> i32 {
    let value = || Ok(if var.is_null() { None } else { crate::files::variable(var) });
    searchenv_s_at(Vc, file, value, path, size)
}

/// `void _searchenv(const char *filename, const char *varname, char *pathname)`
#[unsafe(no_mangle)]
pub extern "C" fn _searchenv(file: GuestPtr<u8>, var: GuestPtr<u8>, path: GuestPtr<u8>) {
    searchenv(file, var, path, MAX_PATH);
}

/// `errno_t _searchenv_s(const char *filename, const char *varname, char
/// *pathname, size_t numberOfElements)`
#[unsafe(no_mangle)]
pub extern "C" fn _searchenv_s(file: GuestPtr<u8>, var: GuestPtr<u8>, path: GuestPtr<u8>, size: usize) -> i32 {
    searchenv(file, var, path, size)
}

/// `void _wsearchenv(const wchar_t *filename, const wchar_t *varname, wchar_t
/// *pathname)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsearchenv(file: GuestPtr<u16>, var: GuestPtr<u16>, path: GuestPtr<u16>) {
    wsearchenv(file, var, path, MAX_PATH);
}

/// `errno_t _wsearchenv_s(const wchar_t *filename, const wchar_t *varname,
/// wchar_t *pathname, size_t numberOfElements)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsearchenv_s(file: GuestPtr<u16>, var: GuestPtr<u16>, path: GuestPtr<u16>, size: usize) -> i32 {
    wsearchenv(file, var, path, size)
}

// -------------------------------------------------------- temporary names

/// `char *_mktemp(char *nameTemplate)`: the template with its `XXXXXX` filled
/// in, or NULL.
#[unsafe(no_mangle)]
pub extern "C" fn _mktemp(template: GuestPtr<u8>) -> GuestPtr<u8> {
    mktemp_plain(Vc, template)
}

/// `wchar_t *_wmktemp(wchar_t *nameTemplate)`
#[unsafe(no_mangle)]
pub extern "C" fn _wmktemp(template: GuestPtr<u16>) -> GuestPtr<u16> {
    mktemp_plain(Vc, template)
}

/// `errno_t tmpnam_s(char *str, size_t sizeInChars)`
#[unsafe(no_mangle)]
pub extern "C" fn tmpnam_s(str: GuestPtr<u8>, size: usize) -> i32 {
    tmpnam_s_at(Vc, str, size)
}

/// `errno_t _wtmpnam_s(wchar_t *str, size_t sizeInChars)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtmpnam_s(str: GuestPtr<u16>, size: usize) -> i32 {
    tmpnam_s_at(Vc, str, size)
}

/// The size of the thread's own buffers, more than the headers' `L_tmpnam`.
const TMPNAM: usize = 16;

/// `char *tmpnam(char *str)`: a name nothing has yet, `\sxxx.n`, in `str`
/// (`L_tmpnam` bytes), or in the thread's own buffer for NULL.
#[unsafe(no_mangle)]
pub extern "C" fn tmpnam(str: GuestPtr<u8>) -> GuestPtr<u8> {
    let out = if str.is_null() { field!(errno::ptd(), Ptd.tmpnam_buf).cast() } else { str };
    if tmpnam_s_at(Vc, out, TMPNAM) == 0 { out } else { GuestPtr::null() }
}

/// `wchar_t *_wtmpnam(wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtmpnam(str: GuestPtr<u16>) -> GuestPtr<u16> {
    let out = if str.is_null() { field!(errno::ptd(), Ptd.wtmpnam_buf).cast() } else { str };
    if tmpnam_s_at(Vc, out, TMPNAM) == 0 { out } else { GuestPtr::null() }
}
