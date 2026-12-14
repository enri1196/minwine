//! Our hid.dll (M10 target program, D770): the HID functions The target program
//! imports. A program finds HID collections through setupapi's
//! `GUID_DEVINTERFACE_HID` interfaces, and minwine's device tree has none
//! (D764), so no handle it can open is a HID collection and no preparsed
//! data exists:
//!
//! - `HidD_GetHidGuid` writes the HID interface class GUID (Learn,
//!   `hidclass.h`);
//! - `HidD_GetAttributes` and `HidD_GetPreparsedData` on a handle that is
//!   not a HID collection fail with `ERROR_INVALID_PARAMETER` (observed
//!   for a file's handle, native run 48516471360, D778);
//! - the other `HidD_` functions that ask a collection something fail
//!   with `ERROR_INVALID_FUNCTION`, a device request the handle's driver
//!   does not handle (inferred);
//! - `HidD_FreePreparsedData` has nothing to free (FALSE, inferred);
//! - the `HidP_` functions given preparsed data answer
//!   `HIDP_STATUS_INVALID_PREPARSED_DATA` (Learn's status for data that is
//!   not a collection's).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::Guid;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_FUNCTION: u32 = 1;
const ERROR_INVALID_PARAMETER: u32 = 87;
/// `HIDP_STATUS_INVALID_PREPARSED_DATA` (`hidpi.h`).
const HIDP_STATUS_INVALID_PREPARSED_DATA: u32 = 0xC011_0001;

/// What `HidD_GetAttributes` and `HidD_GetPreparsedData` answer for a
/// handle that is not a collection's (D778).
fn not_a_collection() -> u32 {
    ptr::set_last_error(ERROR_INVALID_PARAMETER);
    0
}

fn no_collection() -> u32 {
    ptr::set_last_error(ERROR_INVALID_FUNCTION);
    0
}

/// `void HidD_GetHidGuid(LPGUID HidGuid)`:
/// `{4D1E55B2-F16F-11CF-88CB-001111000030}`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetHidGuid(guid: u64) {
    if guid == 0 {
        return;
    }
    let hid = Guid {
        data1: 0x4D1E_55B2,
        data2: 0xF16F,
        data3: 0x11CF,
        data4: [0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30],
    };
    GuestPtr::<Guid>::new(guid).write(hid);
}

/// `BOOLEAN HidD_GetAttributes(HANDLE HidDeviceObject, PHIDD_ATTRIBUTES
/// Attributes)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetAttributes(_h: u64, _attributes: u64) -> u32 {
    not_a_collection()
}

/// `BOOLEAN HidD_GetPreparsedData(HANDLE HidDeviceObject,
/// PHIDP_PREPARSED_DATA *PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetPreparsedData(_h: u64, _data: u64) -> u32 {
    not_a_collection()
}

/// `BOOLEAN HidD_FreePreparsedData(PHIDP_PREPARSED_DATA PreparsedData)`:
/// no preparsed data was handed out.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_FreePreparsedData(_data: u64) -> u32 {
    0
}

/// `BOOLEAN HidD_GetFeature(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetFeature(_h: u64, _buffer: u64, _length: u32) -> u32 {
    no_collection()
}

/// `BOOLEAN HidD_SetFeature(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_SetFeature(_h: u64, _buffer: u64, _length: u32) -> u32 {
    no_collection()
}

/// `BOOLEAN HidD_GetManufacturerString(HANDLE HidDeviceObject, PVOID
/// Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetManufacturerString(_h: u64, _buffer: u64, _length: u32) -> u32 {
    no_collection()
}

/// `BOOLEAN HidD_GetProductString(HANDLE HidDeviceObject, PVOID Buffer,
/// ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetProductString(_h: u64, _buffer: u64, _length: u32) -> u32 {
    no_collection()
}

/// `BOOLEAN HidD_GetSerialNumberString(HANDLE HidDeviceObject, PVOID
/// Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetSerialNumberString(_h: u64, _buffer: u64, _length: u32) -> u32 {
    no_collection()
}

/// `NTSTATUS HidP_GetCaps(PHIDP_PREPARSED_DATA PreparsedData, PHIDP_CAPS
/// Capabilities)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetCaps(_data: u64, _caps: u64) -> u32 {
    HIDP_STATUS_INVALID_PREPARSED_DATA
}

/// `NTSTATUS HidP_GetValueCaps(HIDP_REPORT_TYPE ReportType,
/// PHIDP_VALUE_CAPS ValueCaps, PUSHORT ValueCapsLength,
/// PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetValueCaps(_kind: u32, _caps: u64, _length: u64, _data: u64) -> u32 {
    HIDP_STATUS_INVALID_PREPARSED_DATA
}
