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

use nt_types::NtStatus;
use nt_types::abi::SystemFirmwareTableInformation as Head;
use nt_types::memory::{FIRMWARE_TABLE_ENUMERATE, FIRMWARE_TABLE_GET, SYSTEM_FIRMWARE_TABLE_INFORMATION};

use crate::answer::{Win32, of_status, or_zero, set_last};
use crate::imports::HeapBlock;
use crate::nt::imports as ntdll;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::touch_room;

const HEAD: u32 = size_of::<Head>() as u32;

/// One query: the bytes written to `buffer`, or the size needed when it
/// is short (the last error set), or 0 with the last error.
fn query(provider: u32, action: u32, id: u32, buffer: GuestPtr<u8>, size: u32) -> u32 {
    let size = if buffer.is_null() { 0 } else { size.min(u32::MAX - HEAD) };
    // Before there is a block of ours to lose.
    touch_room(GuestSlice::new(buffer, size as usize));
    let Some(block) = HeapBlock::new(u64::from(size + HEAD)) else {
        return or_zero(Err(Win32::NOT_ENOUGH_MEMORY));
    };
    let head = GuestPtr::<Head>::new(block.addr());
    head.write(Head { provider_signature: provider, action, table_id: id, table_buffer_length: size });
    let class = SYSTEM_FIRMWARE_TABLE_INFORMATION;
    let status = ntdll::NtQuerySystemInformation(class, head.cast(), size + HEAD, GuestPtr::null());
    let length = head.read().table_buffer_length;
    let error = match status {
        NtStatus::SUCCESS => {
            // What the buffer was said to hold, whatever the length says.
            let length = length.min(size);
            ptr::copy(buffer.addr(), head.add(1).addr(), length.into());
            set_last(Win32::SUCCESS);
            return length;
        }
        NtStatus::BUFFER_TOO_SMALL => {
            set_last(Win32::INSUFFICIENT_BUFFER);
            return length;
        }
        status => of_status(status),
    };
    or_zero(Err(error))
}

/// `UINT GetSystemFirmwareTable(DWORD FirmwareTableProviderSignature,
/// DWORD FirmwareTableID, PVOID pFirmwareTableBuffer, DWORD BufferSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemFirmwareTable(provider: u32, id: u32, buffer: GuestPtr<u8>, size: u32) -> u32 {
    query(provider, FIRMWARE_TABLE_GET, id, buffer, size)
}

/// `UINT EnumSystemFirmwareTables(DWORD FirmwareTableProviderSignature,
/// PVOID pFirmwareTableEnumBuffer, DWORD BufferSize)`: the provider's
/// table ids, a `DWORD` each.
#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemFirmwareTables(provider: u32, buffer: GuestPtr<u8>, size: u32) -> u32 {
    query(provider, FIRMWARE_TABLE_ENUMERATE, 0, buffer, size)
}
