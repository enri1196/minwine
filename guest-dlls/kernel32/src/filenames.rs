//! Short names and the bandwidth of files (M11, D1304). Files of minwine's
//! drives have no short names, and no driver reserves bandwidth.

use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{AnsiString, BuffPtr, IoStatusBlock, UnicodeString};
use nt_types::file::{access as acc, info_class as ic, object_class};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::imports::{self, HeapBlock};
use crate::nt::{bool_of, err, fail};

/// Is `h` a file's handle? Its last error is set when it is not.
fn is_file(h: u64) -> bool {
    let (mut iosb, mut info) = (IoStatusBlock::default(), [0u64; 3]);
    let class = ic::FILE_STANDARD_INFORMATION;
    bool_of(imports::NtQueryInformationFile(h, addr_of(&mut iosb), addr_of(&mut info), 24, class)) != 0
}

/// Is the name at `name` an 8.3 one? Its OEM form goes to the string at `oem`
/// (or 0), and whether it has a space to `spaces`.
fn legal(name: u64, oem: u64, spaces: &mut u8) -> bool {
    let mut us = UnicodeString::default();
    imports::RtlInitUnicodeString(addr_of(&mut us), name);
    imports::RtlIsNameLegalDOS8Dot3(addr_of(&mut us), oem, addr_of(spaces)) != 0
}

/// `BOOL AreShortNamesEnabled(HANDLE Handle, BOOL *Enabled)`: never.
#[unsafe(no_mangle)]
pub extern "system" fn AreShortNamesEnabled(h: SPtr, enabled: Ptr) -> u32 {
    if enabled == narrow(0) {
        return fail(err::INVALID_PARAMETER);
    }
    if !is_file(wide_s(h)) {
        return 0;
    }
    ptr::write_u32(wide(enabled), 0);
    1
}

/// `BOOL SetFileShortNameW(HANDLE hFile, LPCWSTR lpShortName)`: no name takes
/// away the one there is not (Learn: success); a name that is no 8.3 one is
/// `ERROR_INVALID_PARAMETER` (Learn), and a good one
/// `ERROR_SHORT_NAMES_NOT_ENABLED_ON_VOLUME`, as the volume has none
/// (`winerror.h`'s text; that this function gives it is inferred). The handle
/// needs `DELETE`.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileShortNameW(h: SPtr, name: Ptr) -> u32 {
    let (h, name) = (wide_s(h), wide(name));
    if name == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if !is_file(h) {
        return 0;
    }
    // OBJECT_BASIC_INFORMATION: `GrantedAccess` behind the attributes.
    let mut basic = [0u32; 14];
    let s = imports::NtQueryObject(h, object_class::BASIC, addr_of(&mut basic), size_of_val(&basic) as u32, 0);
    if s != 0 {
        return bool_of(s);
    }
    if basic[1] & acc::DELETE == 0 {
        return fail(err::ACCESS_DENIED);
    }
    if GuestPtr::<u16>::new(name).read() == 0 {
        return 1;
    }
    if !legal(name, 0, &mut 0) {
        return fail(err::INVALID_PARAMETER);
    }
    fail(err::SHORT_NAMES_NOT_ENABLED_ON_VOLUME)
}

/// `BOOL SetFileShortNameA(HANDLE hFile, LPCSTR lpShortName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileShortNameA(h: SPtr, name: Ptr) -> u32 {
    match crate::wide(wide(name)) {
        Ok(w) => SetFileShortNameW(h, narrow(w.as_ref().map_or(0, HeapBlock::addr))),
        Err(()) => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL CheckNameLegalDOS8Dot3W(LPCWSTR lpName, LPSTR lpOemName, DWORD
/// OemNameSize, PBOOL pbNameContainsSpaces, PBOOL pbNameLegal)`: over ntdll's
/// `RtlIsNameLegalDOS8Dot3`. The OEM name ends in a NUL when there is room; a
/// longer one is cut (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CheckNameLegalDOS8Dot3W(name: Ptr, oem: Ptr, size: u32, spaces: Ptr, is_legal: Ptr) -> u32 {
    if name == narrow(0) || is_legal == narrow(0) || (oem == narrow(0)) != (size == 0) {
        return fail(err::INVALID_PARAMETER);
    }
    let size = size.min(0xFFFF) as u16;
    let mut to = AnsiString { length: 0, maximum_length: size, buffer: BuffPtr::new(wide(oem)) };
    let mut space = 0u8;
    let at = if size == 0 { 0 } else { addr_of(&mut to) };
    let ok = legal(wide(name), at, &mut space);
    if ok {
        let end = GuestPtr::<AnsiString>::new(addr_of(&mut to)).read().length;
        if end < size {
            GuestPtr::<u8>::new(wide(oem)).add(end.into()).write(0);
        }
        if spaces != narrow(0) {
            ptr::write_u32(wide(spaces), space.into());
        }
    }
    ptr::write_u32(wide(is_legal), ok.into());
    1
}

/// `BOOL CheckNameLegalDOS8Dot3A(LPCSTR lpName, LPSTR lpOemName, DWORD
/// OemNameSize, PBOOL pbNameContainsSpaces, PBOOL pbNameLegal)`
#[unsafe(no_mangle)]
pub extern "system" fn CheckNameLegalDOS8Dot3A(name: Ptr, oem: Ptr, size: u32, spaces: Ptr, is_legal: Ptr) -> u32 {
    match crate::wide(wide(name)) {
        Ok(w) => CheckNameLegalDOS8Dot3W(narrow(w.as_ref().map_or(0, HeapBlock::addr)), oem, size, spaces, is_legal),
        Err(()) => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// A file's handle, on a volume whose driver keeps no reservations:
/// `ERROR_INVALID_FUNCTION`, what a driver without a request answers
/// (inferred).
fn no_reservations(h: SPtr, out: &[Ptr]) -> u32 {
    if out.contains(&narrow(0)) {
        return fail(err::INVALID_PARAMETER);
    }
    if is_file(wide_s(h)) { fail(err::INVALID_FUNCTION) } else { 0 }
}

/// `BOOL GetFileBandwidthReservation(HANDLE hFile, LPDWORD
/// lpPeriodMilliseconds, LPDWORD lpBytesPerPeriod, LPBOOL pDiscardable, LPDWORD
/// lpTransferSize, LPDWORD lpNumOutstandingRequests)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileBandwidthReservation(
    h: SPtr,
    period: Ptr,
    bytes: Ptr,
    discardable: Ptr,
    transfer: Ptr,
    requests: Ptr,
) -> u32 {
    no_reservations(h, &[period, bytes, discardable, transfer, requests])
}

/// `BOOL SetFileBandwidthReservation(HANDLE hFile, DWORD nPeriodMilliseconds,
/// DWORD nBytesPerPeriod, BOOL bDiscardable, LPDWORD lpTransferSize, LPDWORD
/// lpNumOutstandingRequests)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileBandwidthReservation(
    h: SPtr,
    _period: u32,
    _bytes: u32,
    _discardable: u32,
    transfer: Ptr,
    requests: Ptr,
) -> u32 {
    no_reservations(h, &[transfer, requests])
}
