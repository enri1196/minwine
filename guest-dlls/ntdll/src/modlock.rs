//! `RtlLockModuleSection` and `RtlUnlockModuleSection` (D1277): the pages of
//! the section of a loaded image that holds an address, through
//! `NtLockVirtualMemory` (D1111).

use nt_types::abi::LdrDataTableEntry;
use nt_types::{Handle, NtStatus, Ptr, SPtr, narrow, wide};
use pe_core::image::Infallibly;

use crate::image::{RtlImageNtHeader, entry_for, section_of};
use crate::ptr::addr_of;
use crate::stubs;

/// `MAP_PROCESS`, the working set of the process.
const MAP_PROCESS: u32 = 1;

/// The start and size in memory of the section that holds `address`.
fn section(address: u64) -> Option<(u64, u64)> {
    let e = entry_for(address)?;
    let base = wide(guest_common::field!(e, LdrDataTableEntry.dll_base).read());
    let s = section_of(RtlImageNtHeader(narrow(base)), (address - base) as u32)?;
    Some((base + u64::from(s.virtual_address().infallible()), u64::from(s.virtual_size().infallible())))
}

fn on_section(address: Ptr, call: extern "system" fn(SPtr, Ptr, Ptr, u32) -> u32) -> u32 {
    let Some((mut start, mut size)) = section(wide(address)) else {
        return NtStatus::INVALID_PARAMETER.to_raw();
    };
    call(
        narrow(Handle::CURRENT_PROCESS.0) as SPtr,
        narrow(addr_of(&mut start)),
        narrow(addr_of(&mut size)),
        MAP_PROCESS,
    )
}

/// `NTSTATUS RtlLockModuleSection(PVOID Address)`: into the working set
/// (phnt). An address in no section is `STATUS_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockModuleSection(address: Ptr) -> u32 {
    on_section(address, stubs::NtLockVirtualMemory)
}

/// `NTSTATUS RtlUnlockModuleSection(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockModuleSection(address: Ptr) -> u32 {
    on_section(address, stubs::NtUnlockVirtualMemory)
}
