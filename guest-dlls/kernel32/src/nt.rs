//! What kernel32's functions over ntdll share (D1304): the last error of a
//! status, and NT paths.

use guest_common::ptr::addr_of;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, UnicodeString};

use crate::imports;

/// Win32 error codes (`winerror.h`).
pub mod err {
    pub const INVALID_FUNCTION: u32 = 1;
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const PATH_NOT_FOUND: u32 = 3;
    pub const ACCESS_DENIED: u32 = 5;
    pub const INVALID_HANDLE: u32 = 6;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const NO_MORE_FILES: u32 = 18;
    pub const SEEK: u32 = 25;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const INVALID_NAME: u32 = 123;
    pub const DIR_NOT_ROOT: u32 = 144;
    pub const DIR_NOT_EMPTY: u32 = 145;
    pub const FILENAME_EXCED_RANGE: u32 = 206;
    pub const SHORT_NAMES_NOT_ENABLED_ON_VOLUME: u32 = 305;
}

/// `SetLastError(e)` and FALSE.
pub fn fail(e: u32) -> u32 {
    imports::SetLastError(e);
    0
}

/// TRUE for a success, else FALSE with the status's error.
pub fn bool_of(status: u32) -> u32 {
    if NtStatus(status).is_success() { 1 } else { fail(imports::RtlNtStatusToDosError(status)) }
}

/// An NT path from a DOS one, freed on drop.
pub struct NtPath {
    pub us: UnicodeString,
}

impl NtPath {
    /// The NT path of the NUL-terminated DOS path at `dos`, or the status.
    pub fn new(dos: u64) -> Result<NtPath, u32> {
        if dos == 0 {
            return Err(NtStatus::OBJECT_NAME_INVALID.to_raw());
        }
        let mut p = NtPath { us: UnicodeString::default() };
        let s = imports::RtlDosPathNameToNtPathName_U_WithStatus(dos, addr_of(&mut p.us), 0, 0);
        if s != 0 {
            p.us.buffer = BuffPtr::null();
            return Err(s);
        }
        Ok(p)
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        if !self.us.buffer.is_null() {
            imports::RtlFreeUnicodeString(addr_of(&mut self.us));
        }
    }
}
