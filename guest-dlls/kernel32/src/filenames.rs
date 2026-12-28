//! Short names and the bandwidth of files (M11, D1304). Files of minwine's
//! drives have no short names, and no driver reserves bandwidth.

use nt_types::NtStatus;
use nt_types::abi::{AnsiString, BuffPtr, IoStatusBlock, UnicodeString};
use nt_types::file::{access as acc, info_class as ic, object_class};

use crate::error::*;
use crate::handle::FileHandle;
use crate::imports;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{Char, Text, put};

/// Is `h` a file's handle? The error says why not.
fn is_file(h: FileHandle) -> R<()> {
    let (mut iosb, mut info) = (IoStatusBlock::default(), [0u64; 3]);
    let (iosb, info) = (GuestPtr::of(&mut iosb), GuestPtr::of(&mut info).cast());
    check(imports::NtQueryInformationFile(h, iosb, info, 24, ic::FILE_STANDARD_INFORMATION))
}

/// An 8.3 name: its OEM form, as much of it as was asked for, and whether it
/// has a space.
struct ShortName {
    oem: [u8; ShortName::ROOM],
    len: usize,
    spaces: bool,
}

impl ShortName {
    /// More than eight characters, a point and three.
    const ROOM: usize = 24;

    /// `name`, with at most `size` bytes of its OEM form; `None` when it is no
    /// 8.3 name.
    fn new(name: &Text, size: usize) -> Option<ShortName> {
        let mut us = UnicodeString::default();
        imports::RtlInitUnicodeString(GuestPtr::of(&mut us), name.ptr());
        let mut short = ShortName { oem: [0; _], len: 0, spaces: false };
        let mut spaces = 0;
        let mut to = AnsiString {
            length: 0,
            maximum_length: size.min(ShortName::ROOM) as u16,
            buffer: BuffPtr::new(ptr::start_of_mut(&mut short.oem).addr()),
        };
        let at = GuestPtr::of(&mut to);
        let room = if size == 0 { GuestPtr::null() } else { at };
        let legal = imports::RtlIsNameLegalDOS8Dot3(GuestPtr::of(&mut us), room, GuestPtr::of(&mut spaces)) != 0;
        short.len = at.read().length.into();
        short.spaces = spaces != 0;
        legal.then_some(short)
    }
}

/// `BOOL AreShortNamesEnabled(HANDLE Handle, BOOL *Enabled)`: never.
#[unsafe(no_mangle)]
pub extern "system" fn AreShortNamesEnabled(h: FileHandle, enabled: GuestPtr<u32>) -> u32 {
    boolean(given(enabled).and_then(|enabled| is_file(h).map(|()| enabled.write(0))))
}

/// `SetFileShortName`, in either character.
fn set_short_name<T: Char + PartialEq>(h: FileHandle, name: GuestPtr<T>) -> R<()> {
    let name = given(name)?;
    is_file(h)?;
    // OBJECT_BASIC_INFORMATION: `GrantedAccess` behind the attributes.
    let mut basic = [0u32; 14];
    let size = size_of_val(&basic) as u32;
    let to = GuestPtr::of(&mut basic).cast();
    let status = imports::NtQueryObject(h.into(), object_class::BASIC, to, size, GuestPtr::null());
    if status != NtStatus::SUCCESS {
        return check(status);
    }
    if basic[1] & acc::DELETE == 0 {
        return Err(Win32::ACCESS_DENIED);
    }
    let name = Text::new(name)?;
    if name.units().is_empty() {
        return Ok(());
    }
    ShortName::new(&name, 0).ok_or(Win32::INVALID_PARAMETER)?;
    Err(SHORT_NAMES_NOT_ENABLED_ON_VOLUME)
}

/// `BOOL SetFileShortNameW(HANDLE hFile, LPCWSTR lpShortName)`: no name takes
/// away the one there is not (Learn: success); a name that is no 8.3 one is
/// `ERROR_INVALID_PARAMETER` (Learn), and a good one
/// `ERROR_SHORT_NAMES_NOT_ENABLED_ON_VOLUME`, as the volume has none
/// (`winerror.h`'s text; that this function gives it is inferred). The handle
/// needs `DELETE`.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileShortNameW(h: FileHandle, name: GuestPtr<u16>) -> u32 {
    boolean(set_short_name(h, name))
}

/// `BOOL SetFileShortNameA(HANDLE hFile, LPCSTR lpShortName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileShortNameA(h: FileHandle, name: GuestPtr<u8>) -> u32 {
    boolean(set_short_name(h, name))
}

/// `CheckNameLegalDOS8Dot3`, in either character. The name is given back before
/// the program's memory is written.
fn check_name<T: Char>(
    name: GuestPtr<T>,
    oem: GuestSlice<u8>,
    spaces: GuestPtr<u32>,
    is_legal: GuestPtr<u32>,
) -> R<()> {
    let (name, is_legal) = (given(name)?, given(is_legal)?);
    if oem.is_null() != oem.is_empty() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let short = Text::new(name).map(|name| ShortName::new(&name, oem.len()))?;
    if let Some(short) = &short {
        // With the NUL behind it, when there is room.
        put(oem.ptr(), &short.oem[..(short.len + 1).min(oem.len())]);
        if !spaces.is_null() {
            spaces.write(short.spaces.into());
        }
    }
    is_legal.write(short.is_some().into());
    Ok(())
}

/// `BOOL CheckNameLegalDOS8Dot3W(LPCWSTR lpName, LPSTR lpOemName, DWORD
/// OemNameSize, PBOOL pbNameContainsSpaces, PBOOL pbNameLegal)`: over ntdll's
/// `RtlIsNameLegalDOS8Dot3`. The OEM name ends in a NUL when there is room; a
/// longer one is cut (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CheckNameLegalDOS8Dot3W(
    name: GuestPtr<u16>,
    oem: GuestPtr<u8>,
    size: u32,
    spaces: GuestPtr<u32>,
    is_legal: GuestPtr<u32>,
) -> u32 {
    boolean(check_name(name, GuestSlice::new(oem, size as usize), spaces, is_legal))
}

/// `BOOL CheckNameLegalDOS8Dot3A(LPCSTR lpName, LPSTR lpOemName, DWORD
/// OemNameSize, PBOOL pbNameContainsSpaces, PBOOL pbNameLegal)`
#[unsafe(no_mangle)]
pub extern "system" fn CheckNameLegalDOS8Dot3A(
    name: GuestPtr<u8>,
    oem: GuestPtr<u8>,
    size: u32,
    spaces: GuestPtr<u32>,
    is_legal: GuestPtr<u32>,
) -> u32 {
    boolean(check_name(name, GuestSlice::new(oem, size as usize), spaces, is_legal))
}

/// A file's handle, on a volume whose driver keeps no reservations:
/// `ERROR_INVALID_FUNCTION`, what a driver without a request answers
/// (inferred).
fn no_reservations(h: FileHandle, out: &[GuestPtr<u32>]) -> u32 {
    let file = if out.contains(&GuestPtr::null()) { Err(Win32::INVALID_PARAMETER) } else { is_file(h) };
    boolean(file.and(Err(INVALID_FUNCTION)))
}

/// `BOOL GetFileBandwidthReservation(HANDLE hFile, LPDWORD
/// lpPeriodMilliseconds, LPDWORD lpBytesPerPeriod, LPBOOL pDiscardable, LPDWORD
/// lpTransferSize, LPDWORD lpNumOutstandingRequests)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileBandwidthReservation(
    h: FileHandle,
    period: GuestPtr<u32>,
    bytes: GuestPtr<u32>,
    discardable: GuestPtr<u32>,
    transfer: GuestPtr<u32>,
    requests: GuestPtr<u32>,
) -> u32 {
    no_reservations(h, &[period, bytes, discardable, transfer, requests])
}

/// `BOOL SetFileBandwidthReservation(HANDLE hFile, DWORD nPeriodMilliseconds,
/// DWORD nBytesPerPeriod, BOOL bDiscardable, LPDWORD lpTransferSize, LPDWORD
/// lpNumOutstandingRequests)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileBandwidthReservation(
    h: FileHandle,
    _period: u32,
    _bytes: u32,
    _discardable: u32,
    transfer: GuestPtr<u32>,
    requests: GuestPtr<u32>,
) -> u32 {
    no_reservations(h, &[transfer, requests])
}
