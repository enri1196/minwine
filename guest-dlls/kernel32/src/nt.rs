//! What kernel32's functions over ntdll share (D1304): the last error of a
//! status, and NT paths.

use guest_common::ptr::addr_of;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, UnicodeString};

use crate::imports;

/// Win32 error codes (`winerror.h`).
pub mod err {
    pub const PATH_NOT_FOUND: u32 = 3;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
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
