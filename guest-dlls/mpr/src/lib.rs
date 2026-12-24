//! mpr.dll (D1137): the Windows networking (WNet) functions an installer's
//! folder page asks about a drive. minwine has no network provider and
//! connects no drive letter, so the answers are the documented errors for
//! that: no drive is connected and no network can be listed. The error is
//! the return value, not the last error (Learn).

#![no_std]

use guest_common::ptr::{self, GuestPtr};
use nt_types::{Ptr, SPtr, wide};

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_LEVEL: u32 = 124;
const ERROR_BAD_DEVICE: u32 = 1200;
const ERROR_NO_NETWORK: u32 = 1222;
const ERROR_NOT_CONNECTED: u32 = 2250;

/// `UNIVERSAL_NAME_INFO_LEVEL`, `REMOTE_NAME_INFO_LEVEL`.
const LEVELS: [u32; 2] = [1, 2];

/// Whether the string at `name` starts with a drive letter and a colon;
/// with `whole`, whether it is only that.
fn drive(name: u64, whole: bool) -> bool {
    let p = GuestPtr::<u16>::new(name);
    let Some(letter) = char::from_u32(p.read().into()) else { return false };
    letter.is_ascii_alphabetic() && p.add(1).read() == u16::from(b':') && (!whole || p.add(2).read() == 0)
}

/// `DWORD WNetGetConnectionW(LPCWSTR lpLocalName, LPWSTR lpRemoteName,
/// LPDWORD lpnLength)`: a drive letter is `ERROR_NOT_CONNECTED`, another
/// name `ERROR_BAD_DEVICE` (Learn). A NULL name or length is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WNetGetConnectionW(local: Ptr, _remote: Ptr, length: Ptr) -> u32 {
    if local == 0 || length == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    if drive(wide(local), true) { ERROR_NOT_CONNECTED } else { ERROR_BAD_DEVICE }
}

/// `DWORD WNetGetUniversalNameW(LPCWSTR lpLocalPath, DWORD dwInfoLevel,
/// LPVOID lpBuffer, LPDWORD lpBufferSize)`: a path on a drive is
/// `ERROR_NOT_CONNECTED`, another `ERROR_BAD_DEVICE`, a level that is not
/// 1 or 2 `ERROR_INVALID_LEVEL` (Learn). NULL pointers are
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WNetGetUniversalNameW(path: Ptr, level: u32, _buffer: Ptr, size: Ptr) -> u32 {
    if path == 0 || size == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    if !LEVELS.contains(&level) {
        return ERROR_INVALID_LEVEL;
    }
    if drive(wide(path), false) { ERROR_NOT_CONNECTED } else { ERROR_BAD_DEVICE }
}

/// `DWORD WNetOpenEnumW(DWORD dwScope, DWORD dwType, DWORD dwUsage,
/// LPNETRESOURCEW lpNetResource, LPHANDLE lphEnum)`: `ERROR_NO_NETWORK`,
/// "the network is unavailable" (Learn), and a NULL handle.
#[unsafe(no_mangle)]
pub extern "system" fn WNetOpenEnumW(_scope: u32, _ty: u32, _usage: u32, _resource: Ptr, handle: Ptr) -> u32 {
    if handle == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    ptr::write_ptr(wide(handle), 0);
    ERROR_NO_NETWORK
}

/// `DWORD WNetEnumResourceW(HANDLE hEnum, LPDWORD lpcCount, LPVOID lpBuffer,
/// LPDWORD lpBufferSize)`: no enumeration is ever open.
#[unsafe(no_mangle)]
pub extern "system" fn WNetEnumResourceW(_h: SPtr, _count: Ptr, _buffer: Ptr, _size: Ptr) -> u32 {
    ERROR_INVALID_HANDLE
}

/// `DWORD WNetCloseEnum(HANDLE hEnum)`: no enumeration is ever open.
#[unsafe(no_mangle)]
pub extern "system" fn WNetCloseEnum(_h: SPtr) -> u32 {
    ERROR_INVALID_HANDLE
}

// Nothing to initialise.
guest_common::dll_entry!();
