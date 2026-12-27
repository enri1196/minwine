//! mpr.dll (D1137): the Windows networking (WNet) functions an installer's
//! folder page asks about a drive. minwine has no network provider and
//! connects no drive letter, so the answers are the documented errors for
//! that: no drive is connected and no network can be listed. The error is
//! the return value, not the last error (Learn).

#![no_std]

mod ptr;

use ptr::GuestPtr;

guest_common::handle_types! {
    /// The handle of an enumeration of network resources. None is ever open.
    HEnum;
}

/// What the WNet functions answer here (`winerror.h`).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum WnetError {
    InvalidHandle = 6,
    InvalidParameter = 87,
    InvalidLevel = 124,
    BadDevice = 1200,
    NoNetwork = 1222,
    NotConnected = 2250,
}

const UNIVERSAL_NAME_INFO_LEVEL: u32 = 1;
const REMOTE_NAME_INFO_LEVEL: u32 = 2;

/// What a local name names, by its first units.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Local {
    /// `X:` and no more.
    Drive,
    /// A path that starts with `X:`.
    OnDrive,
    Other,
}

impl Local {
    fn of(name: GuestPtr<u16>) -> Local {
        let letter = u8::try_from(name.read()).is_ok_and(|c| c.is_ascii_alphabetic());
        if !letter || name.add(1).read() != u16::from(b':') {
            return Local::Other;
        }
        if name.add(2).read() == 0 { Local::Drive } else { Local::OnDrive }
    }
}

/// `DWORD WNetGetConnectionW(LPCWSTR lpLocalName, LPWSTR lpRemoteName,
/// LPDWORD lpnLength)`: a drive letter is `ERROR_NOT_CONNECTED`, another
/// name `ERROR_BAD_DEVICE` (Learn). A NULL name or length is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WNetGetConnectionW(
    local: GuestPtr<u16>,
    _remote: GuestPtr<u16>,
    length: GuestPtr<u32>,
) -> WnetError {
    if local.is_null() || length.is_null() {
        return WnetError::InvalidParameter;
    }
    match Local::of(local) {
        Local::Drive => WnetError::NotConnected,
        Local::OnDrive | Local::Other => WnetError::BadDevice,
    }
}

/// `DWORD WNetGetUniversalNameW(LPCWSTR lpLocalPath, DWORD dwInfoLevel,
/// LPVOID lpBuffer, LPDWORD lpBufferSize)`: a path on a drive is
/// `ERROR_NOT_CONNECTED`, another `ERROR_BAD_DEVICE`, a level that is not
/// 1 or 2 `ERROR_INVALID_LEVEL` (Learn). NULL pointers are
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WNetGetUniversalNameW(
    path: GuestPtr<u16>,
    level: u32,
    _buffer: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> WnetError {
    if path.is_null() || size.is_null() {
        return WnetError::InvalidParameter;
    }
    if !matches!(level, UNIVERSAL_NAME_INFO_LEVEL | REMOTE_NAME_INFO_LEVEL) {
        return WnetError::InvalidLevel;
    }
    match Local::of(path) {
        Local::Drive | Local::OnDrive => WnetError::NotConnected,
        Local::Other => WnetError::BadDevice,
    }
}

/// `DWORD WNetOpenEnumW(DWORD dwScope, DWORD dwType, DWORD dwUsage,
/// LPNETRESOURCEW lpNetResource, LPHANDLE lphEnum)`: `ERROR_NO_NETWORK`,
/// "the network is unavailable" (Learn), and a NULL handle. Nothing reads the
/// resource.
#[unsafe(no_mangle)]
pub extern "system" fn WNetOpenEnumW(
    _scope: u32,
    _ty: u32,
    _usage: u32,
    _resource: GuestPtr<u8>,
    handle: GuestPtr<HEnum>,
) -> WnetError {
    if handle.is_null() {
        return WnetError::InvalidParameter;
    }
    handle.write(HEnum::NULL);
    WnetError::NoNetwork
}

/// `DWORD WNetEnumResourceW(HANDLE hEnum, LPDWORD lpcCount, LPVOID lpBuffer,
/// LPDWORD lpBufferSize)`: no enumeration is ever open.
#[unsafe(no_mangle)]
pub extern "system" fn WNetEnumResourceW(
    _h: HEnum,
    _count: GuestPtr<u32>,
    _buffer: GuestPtr<u8>,
    _size: GuestPtr<u32>,
) -> WnetError {
    WnetError::InvalidHandle
}

/// `DWORD WNetCloseEnum(HANDLE hEnum)`: no enumeration is ever open.
#[unsafe(no_mangle)]
pub extern "system" fn WNetCloseEnum(_h: HEnum) -> WnetError {
    WnetError::InvalidHandle
}

// Nothing to initialise.
guest_common::dll_entry!();
