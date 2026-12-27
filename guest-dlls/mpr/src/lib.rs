//! mpr.dll (D1137): the Windows networking (WNet) functions an installer's
//! folder page asks about a drive. minwine has no network provider and
//! connects no drive letter, so the answers are the documented errors for
//! that: no drive is connected, and there is no network to be listed.
//!
//! The error is the return value, and the last error too. Which argument is
//! judged first is Windows' (native run L1, D1442).

#![no_std]
#![allow(non_snake_case)]

mod imports;
mod ptr;

use guest_common::handles::HandleTable;

use imports::HeapBlock;
use ptr::GuestPtr;

guest_common::handle_types! {
    /// The handle of an enumeration of network resources: a block's address.
    HEnum;
}

/// What the WNet functions answer here (`winerror.h`).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum WnetError {
    Success = 0,
    FileNotFound = 2,
    InvalidHandle = 6,
    NotEnoughMemory = 8,
    InvalidParameter = 87,
    InvalidLevel = 124,
    NoMoreItems = 259,
    InvalidAddress = 487,
    BadDevice = 1200,
    NoNetwork = 1222,
    NotConnected = 2250,
}

/// This function's answer: a failure is the last error too.
fn answer(r: Result<(), WnetError>) -> WnetError {
    match r {
        Ok(()) => WnetError::Success,
        Err(e) => {
            ptr::set_last_error(e as u32);
            e
        }
    }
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
    /// `LPT1` to `LPT9` and `COM1` to `COM9`, with or without a colon.
    Port,
    Other,
}

impl Local {
    fn of(name: GuestPtr<u16>) -> Result<Local, WnetError> {
        if name.is_null() {
            return Err(WnetError::InvalidAddress);
        }
        // Up to its NUL, and no unit behind it: 0 for one that is not ASCII, but
        // 1 stands for that.
        let mut units = [0u8; 6];
        for (i, unit) in units.iter_mut().enumerate() {
            *unit = match name.add(i).read() {
                0 => break,
                c => u8::try_from(c).map_or(1, |c| c.to_ascii_uppercase()),
            };
        }
        Ok(match units {
            [b'A'..=b'Z', b':', 0, ..] => Local::Drive,
            [b'A'..=b'Z', b':', ..] => Local::OnDrive,
            [b'L', b'P', b'T', b'1'..=b'9', 0, _] | [b'L', b'P', b'T', b'1'..=b'9', b':', 0] => Local::Port,
            [b'C', b'O', b'M', b'1'..=b'9', 0, _] | [b'C', b'O', b'M', b'1'..=b'9', b':', 0] => Local::Port,
            _ => Local::Other,
        })
    }
}

/// `DWORD WNetGetConnectionW(LPCWSTR lpLocalName, LPWSTR lpRemoteName,
/// LPDWORD lpnLength)`: a drive letter is `ERROR_NOT_CONNECTED`, a port
/// `ERROR_FILE_NOT_FOUND`, another name `ERROR_BAD_DEVICE`, and NULL
/// `ERROR_INVALID_ADDRESS`. Without a connection the length is not looked at.
#[unsafe(no_mangle)]
pub extern "system" fn WNetGetConnectionW(
    local: GuestPtr<u16>,
    _remote: GuestPtr<u16>,
    _length: GuestPtr<u32>,
) -> WnetError {
    answer(Local::of(local).and_then(|local| {
        Err(match local {
            Local::Drive => WnetError::NotConnected,
            Local::Port => WnetError::FileNotFound,
            Local::OnDrive | Local::Other => WnetError::BadDevice,
        })
    }))
}

/// `DWORD WNetGetUniversalNameW(LPCWSTR lpLocalPath, DWORD dwInfoLevel,
/// LPVOID lpBuffer, LPDWORD lpBufferSize)`: a path that is on no drive is
/// `ERROR_BAD_DEVICE`, NULL `ERROR_INVALID_ADDRESS`, a level that is not 1 or 2
/// `ERROR_INVALID_LEVEL`, and a path on a drive `ERROR_NOT_CONNECTED`. Without a
/// connection the size is not looked at.
#[unsafe(no_mangle)]
pub extern "system" fn WNetGetUniversalNameW(
    path: GuestPtr<u16>,
    level: u32,
    _buffer: GuestPtr<u8>,
    _size: GuestPtr<u32>,
) -> WnetError {
    answer(Local::of(path).and_then(|path| {
        Err(match path {
            Local::Port | Local::Other => WnetError::BadDevice,
            _ if !matches!(level, UNIVERSAL_NAME_INFO_LEVEL | REMOTE_NAME_INFO_LEVEL) => WnetError::InvalidLevel,
            Local::Drive | Local::OnDrive => WnetError::NotConnected,
        })
    }))
}

/// A `dwScope`: which resources an enumeration lists.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Scope(u32);

impl Scope {
    const CONNECTED: Scope = Scope(1);
    const REMEMBERED: Scope = Scope(3);
    /// `RESOURCE_CONTEXT`.
    const LAST: Scope = Scope(5);
}

/// The open enumerations. None lists anything. The most of them is a limit of
/// minwine's.
static ENUMERATIONS: HandleTable<HeapBlock, 256, HEnum> = HandleTable::new();

/// `DWORD WNetOpenEnumW(DWORD dwScope, DWORD dwType, DWORD dwUsage,
/// LPNETRESOURCEW lpNetResource, LPHANDLE lphEnum)`: an enumeration of the
/// connections that there are, or that are remembered. To look at the network
/// itself is `ERROR_NO_NETWORK`, "the network is unavailable" (Learn), and a NULL
/// handle; a scope that is none `ERROR_INVALID_PARAMETER`. Nothing reads the
/// resource.
#[unsafe(no_mangle)]
pub extern "system" fn WNetOpenEnumW(
    scope: Scope,
    _ty: u32,
    _usage: u32,
    _resource: GuestPtr<u8>,
    handle: GuestPtr<HEnum>,
) -> WnetError {
    if scope.0 > Scope::LAST.0 || scope.0 == 0 {
        return answer(Err(WnetError::InvalidParameter));
    }
    // It faults here, before there is a handle that nobody would close.
    handle.probe_write();
    if !matches!(scope, Scope::CONNECTED | Scope::REMEMBERED) {
        handle.write(HEnum::NULL);
        return answer(Err(WnetError::NoNetwork));
    }
    let made = HeapBlock::new_zeroed(8).and_then(|block| ENUMERATIONS.insert(block).ok());
    answer(made.map(|h| handle.write(h)).ok_or(WnetError::NotEnoughMemory))
}

/// `DWORD WNetEnumResourceW(HANDLE hEnum, LPDWORD lpcCount, LPVOID lpBuffer,
/// LPDWORD lpBufferSize)`: there are no entries, `ERROR_NO_MORE_ITEMS`. A handle
/// that is none is `ERROR_INVALID_HANDLE`, where Windows faults on NULL.
#[unsafe(no_mangle)]
pub extern "system" fn WNetEnumResourceW(
    h: HEnum,
    _count: GuestPtr<u32>,
    _buffer: GuestPtr<u8>,
    _size: GuestPtr<u32>,
) -> WnetError {
    answer(Err(if ENUMERATIONS.contains(h) { WnetError::NoMoreItems } else { WnetError::InvalidHandle }))
}

/// `DWORD WNetCloseEnum(HANDLE hEnum)`: a handle that is none, or not any more, is
/// `ERROR_INVALID_HANDLE`, where Windows may end the program.
#[unsafe(no_mangle)]
pub extern "system" fn WNetCloseEnum(h: HEnum) -> WnetError {
    answer(ENUMERATIONS.remove(h).map(drop).ok_or(WnetError::InvalidHandle))
}

// Nothing to initialise.
guest_common::dll_entry!();
