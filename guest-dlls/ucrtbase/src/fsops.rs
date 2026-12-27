//! Directories, drives and searches (D182): the exports over [`crt_text::files`],
//! [`crt_text::names`] and [`crt_text::findfile`], with their `_o_` twins, which
//! report in the OS CRT state (D154, D887).

use crt::abi::{
    Diskfree, Finddata32, Finddata32i64, Finddata64, Finddata64i32, Wfinddata32, Wfinddata32i64, Wfinddata64,
    Wfinddata64i32,
};
use crt_text::files::{chdir_in, mkdir_in, rmdir_in};
use crt_text::findfile::{SearchHandle, find_first, find_next, findclose_in};
use crt_text::names::{chdrive_in, getcwd_in, getdcwd_in, getdiskfree_in, getdrive_in};
use guest_common::ptr::GuestPtr;

use crate::imports::GetLogicalDrives;

// ------------------------------------------------------------- directories

twin! {
    /// `int _getdrive(void)`: the current drive, A: = 1; 0 for a UNC directory.
    _getdrive, _o__getdrive => getdrive_in() -> i32
}

twin! {
    /// `int _mkdir(const char *dirname)`
    _mkdir, _o__mkdir => mkdir_in(path: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wmkdir(const wchar_t *dirname)`
    _wmkdir, _o__wmkdir => mkdir_in(path: GuestPtr<u16>) -> i32
}

twin! {
    /// `int _rmdir(const char *dirname)`
    _rmdir, _o__rmdir => rmdir_in(path: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wrmdir(const wchar_t *dirname)`
    _wrmdir, _o__wrmdir => rmdir_in(path: GuestPtr<u16>) -> i32
}

twin! {
    /// `int _chdir(const char *dirname)`
    _chdir, _o__chdir => chdir_in(path: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wchdir(const wchar_t *dirname)`
    _wchdir, _o__wchdir => chdir_in(path: GuestPtr<u16>) -> i32
}

twin! {
    /// `int _chdrive(int drive)`: see [`chdrive_in`].
    _chdrive, _o__chdrive => chdrive_in(drive: i32) -> i32
}

twin! {
    /// `unsigned _getdiskfree(unsigned drive, struct _diskfree_t *driveinfo)`:
    /// see [`getdiskfree_in`].
    _getdiskfree, _o__getdiskfree => getdiskfree_in(drive: u32, out: GuestPtr<Diskfree>) -> u32
}

/// `unsigned long _getdrives(void)` (D893): `GetLogicalDrives`, A: in bit
/// 0; 0 on failure with the error for `GetLastError` (Learn). No CRT
/// state, so its twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn _getdrives() -> u32 {
    GetLogicalDrives()
}

twin! {
    /// `wchar_t *_wgetcwd(wchar_t *buffer, int maxlen)`: see [`getcwd_in`].
    _wgetcwd, _o__wgetcwd => getcwd_in(buffer: GuestPtr<u16>, maxlen: i32) -> GuestPtr<u16>
}

twin! {
    /// `char *_getcwd(char *buffer, int maxlen)`: see [`getcwd_in`]; the twin
    /// converts in the OS locale.
    _getcwd, _o__getcwd => getcwd_in(buffer: GuestPtr<u8>, maxlen: i32) -> GuestPtr<u8>
}

twin! {
    /// `char *_getdcwd(int drive, char *buffer, int maxlen)`: see
    /// [`getdcwd_in`]; the twin converts in the OS locale.
    _getdcwd, _o__getdcwd => getdcwd_in(drive: i32, buffer: GuestPtr<u8>, maxlen: i32) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_wgetdcwd(int drive, wchar_t *buffer, int maxlen)`: see
    /// [`getdcwd_in`].
    _wgetdcwd, _o__wgetdcwd => getdcwd_in(drive: i32, buffer: GuestPtr<u16>, maxlen: i32) -> GuestPtr<u16>
}

// ------------------------------------------------------------- searches

/// The `_findfirst*`/`_findnext*` pairs (D182, D893): [`find_first`] and
/// [`find_next`] over their structure (Learn "_findfirst, ...": 32-bit or
/// 64-bit times and size, narrow or wide names). The narrow twins convert the
/// pattern and the names in the OS locale (D890), the wide ones report in the
/// OS state.
macro_rules! find_pair {
    ($first:ident, $o_first:ident, $next:ident, $o_next:ident, $unit:ty, $data:ty) => {
        twin! {
            #[doc = concat!("`intptr_t ", stringify!($first), "(filespec, fileinfo)`: see [`find_first`].")]
            $first, $o_first => find_first(spec: GuestPtr<$unit>, out: GuestPtr<$data>) -> SearchHandle
        }

        twin! {
            #[doc = concat!("`int ", stringify!($next), "(handle, fileinfo)`: see [`find_next`].")]
            $next, $o_next => find_next(handle: SearchHandle, out: GuestPtr<$data>) -> i32
        }
    };
}

find_pair!(_findfirst64i32, _o__findfirst64i32, _findnext64i32, _o__findnext64i32, u8, Finddata64i32);
find_pair!(_findfirst32, _o__findfirst32, _findnext32, _o__findnext32, u8, Finddata32);
find_pair!(_findfirst32i64, _o__findfirst32i64, _findnext32i64, _o__findnext32i64, u8, Finddata32i64);
find_pair!(_findfirst64, _o__findfirst64, _findnext64, _o__findnext64, u8, Finddata64);
find_pair!(_wfindfirst32, _o__wfindfirst32, _wfindnext32, _o__wfindnext32, u16, Wfinddata32);
find_pair!(_wfindfirst32i64, _o__wfindfirst32i64, _wfindnext32i64, _o__wfindnext32i64, u16, Wfinddata32i64);
find_pair!(_wfindfirst64, _o__wfindfirst64, _wfindnext64, _o__wfindnext64, u16, Wfinddata64);
find_pair!(_wfindfirst64i32, _o__wfindfirst64i32, _wfindnext64i32, _o__wfindnext64i32, u16, Wfinddata64i32);

twin! {
    /// `int _findclose(intptr_t handle)`: `ENOENT` when it is no search.
    _findclose, _o__findclose => findclose_in(handle: SearchHandle) -> i32
}
