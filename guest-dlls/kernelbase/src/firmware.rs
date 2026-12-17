//! The firmware tables (M11, D797): `GetSystemFirmwareTable` and
//! `EnumSystemFirmwareTables` over `NtQuerySystemInformation
//! (SystemFirmwareTableInformation)`, whose buffer is a
//! `SYSTEM_FIRMWARE_TABLE_INFORMATION` head and the table after it (phnt;
//! that Windows' kernelbase goes this way is inferred). nt-layer
//! `firmware.rs` answers: the `'RSMB'` provider's synthesized SMBIOS table;
//! no `'ACPI'` or `'FIRM'` tables.
//!
//! Documented (Learn): a NULL buffer gives the size needed; a buffer too
//! small gives the size needed, greater than `BufferSize`; another failure
//! is 0 with the last error. Observed (native run 48735496584, D806): a
//! short or NULL buffer's last error is `ERROR_INSUFFICIENT_BUFFER`, and
//! a success sets the last error to 0. Each failure's error is its
//! status's.

use core::mem::size_of;

use guest_common::ptr::{GuestPtr, copy};
use nt_types::NtStatus;
use nt_types::abi::SystemFirmwareTableInformation;
use nt_types::memory::{FIRMWARE_TABLE_ENUMERATE, FIRMWARE_TABLE_GET, SYSTEM_FIRMWARE_TABLE_INFORMATION};

use crate::base::{err, fail, nt_error, set_error};
use crate::imports::{self, HeapBlock};
use nt_types::Ptr;

const HEAD: u32 = size_of::<SystemFirmwareTableInformation>() as u32;

/// One query: the bytes written to `buffer`, or the size needed when it
/// is short (the last error set), or 0 with the last error.
fn query(provider: u32, action: u32, id: u32, buffer: u64, size: u32) -> u32 {
    let size = if buffer == 0 { 0 } else { size.min(u32::MAX - HEAD) };
    let Some(block) = HeapBlock::new(u64::from(size + HEAD)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let head = GuestPtr::<SystemFirmwareTableInformation>::new(block.addr());
    head.write(SystemFirmwareTableInformation {
        provider_signature: provider,
        action,
        table_id: id,
        table_buffer_length: size,
    });
    let s = imports::NtQuerySystemInformation(SYSTEM_FIRMWARE_TABLE_INFORMATION, block.addr(), size + HEAD, 0);
    let length = head.read().table_buffer_length;
    if s == NtStatus::BUFFER_TOO_SMALL.to_raw() {
        set_error(err::INSUFFICIENT_BUFFER);
        return length;
    }
    if s != 0 {
        nt_error(s);
        return 0;
    }
    let table = GuestPtr::<SystemFirmwareTableInformation>::new(block.addr()).add(1).addr();
    copy(buffer, table, u64::from(length));
    set_error(0);
    length
}

/// `UINT GetSystemFirmwareTable(DWORD FirmwareTableProviderSignature,
/// DWORD FirmwareTableID, PVOID pFirmwareTableBuffer, DWORD BufferSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemFirmwareTable(provider: u32, id: u32, buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    query(provider, FIRMWARE_TABLE_GET, id, buffer, size)
}

/// `UINT EnumSystemFirmwareTables(DWORD FirmwareTableProviderSignature,
/// PVOID pFirmwareTableEnumBuffer, DWORD BufferSize)`: the provider's
/// table ids, a `DWORD` each.
#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemFirmwareTables(provider: u32, buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    query(provider, FIRMWARE_TABLE_ENUMERATE, 0, buffer, size)
}
