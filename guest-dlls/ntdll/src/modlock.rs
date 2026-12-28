//! `RtlLockModuleSection` and `RtlUnlockModuleSection` (D1277): the pages of
//! the section of a loaded image that holds an address, through
//! `NtLockVirtualMemory` (D1111).

use core::ffi::c_void;

use guest_common::handle::Handle;
use nt_types::{NtStatus, Ptr, SPtr};
use pe_core::image::Infallibly;

use crate::image::{RtlImageNtHeader, at, base_of, entry_for, section_of};
use crate::ptr::GuestPtr;
use crate::stubs;

/// `MAP_PROCESS`, the working set of the process.
const MAP_PROCESS: u32 = 1;

/// The start and size in memory of the section that holds `address`.
fn section(address: GuestPtr<c_void>) -> Option<(GuestPtr<c_void>, u32)> {
    let module = base_of(entry_for(address)?);
    let offset = address.cast::<u8>().count_from(at(module, 0));
    let s = section_of(RtlImageNtHeader(module), offset as u32)?;
    Some((at(module, s.virtual_address().infallible()), s.virtual_size().infallible()))
}

/// `NtLockVirtualMemory` and `NtUnlockVirtualMemory`, which round the start and
/// the size they are given to pages.
type OnPages = extern "system" fn(SPtr, Ptr, Ptr, u32) -> u32;

fn on_section(address: GuestPtr<c_void>, call: OnPages) -> NtStatus {
    let Some((start, size)) = section(address) else { return NtStatus::INVALID_PARAMETER };
    let (mut start, mut size) = (start, size as usize);
    let (start, size) = (GuestPtr::of(&mut start), GuestPtr::of(&mut size));
    NtStatus(call(Handle::CURRENT_PROCESS.arg(), start.arg(), size.arg(), MAP_PROCESS))
}

/// `NTSTATUS RtlLockModuleSection(PVOID Address)`: into the working set
/// (phnt). An address in no section is `STATUS_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockModuleSection(address: GuestPtr<c_void>) -> NtStatus {
    on_section(address, stubs::NtLockVirtualMemory)
}

/// `NTSTATUS RtlUnlockModuleSection(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockModuleSection(address: GuestPtr<c_void>) -> NtStatus {
    on_section(address, stubs::NtUnlockVirtualMemory)
}
