//! Our hid.dll (M10 target program, D770; M11 HID passthrough, D942): the
//! `HidD_` functions over a HID collection's `IOCTL_HID_*` codes, and the
//! `HidP_` functions over the preparsed data those codes hand out
//! (`hid-descriptor`'s blob, D941).
//!
//! - `HidD_GetHidGuid` writes the HID interface class GUID (Learn,
//!   `hidclass.h`).
//! - The `HidD_` functions send the codes `hidsdi.h`'s functions stand for
//!   (Learn); a failing status becomes the thread's last error. A handle
//!   that is not a HID collection keeps D778's answer for
//!   `HidD_GetAttributes` and `HidD_GetPreparsedData`
//!   (`ERROR_INVALID_PARAMETER` for a file, observed); the other functions
//!   now answer what the NT layer answers such a handle (inferred).
//! - `HidD_GetPreparsedData` allocates the blob on the process heap;
//!   `HidD_FreePreparsedData` frees a blob and refuses anything else
//!   (FALSE, inferred).
//! - The `HidP_` functions answer `HIDP_STATUS_INVALID_PREPARSED_DATA` for
//!   data that is not a blob (Learn's status), and otherwise follow Learn's
//!   descriptions; where Learn is silent the choice is marked inferred.

#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::too_many_arguments)]

mod imports;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use hid_descriptor::{self as hd, CapRef, Preparsed, status};
use imports as im;
use nt_types::NtStatus;
use nt_types::abi::{Guid, IoStatusBlock};
use nt_types::hid::ioctl;
use nt_types::{Ptr, SPtr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_PARAMETER: u32 = 87;

nt_types::abi_struct! {
    #[layout(size = 12, no_padding)]
    /// `HID_COLLECTION_INFORMATION` (`hidclass.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CollectionInformation {
        descriptor_size: u32 = 0,
        polled: u8 = 4,
        reserved: u8 = 5,
        vendor_id: u16 = 6,
        product_id: u16 = 8,
        version_number: u16 = 10,
    }
}

nt_types::abi_struct! {
    #[layout(size = 12, no_padding)]
    /// `HIDD_ATTRIBUTES` (`hidsdi.h`), its tail padding named.
    #[repr(C)]
    struct Attributes {
        size: u32 = 0,
        vendor_id: u16 = 4,
        product_id: u16 = 6,
        version_number: u16 = 8,
        _pad: u16 = 10,
    }
}

nt_types::abi_struct! {
    #[layout(size = 4, no_padding)]
    /// `USAGE_AND_PAGE` (`hidpi.h`).
    #[repr(C)]
    struct UsageAndPage {
        usage: u16 = 0,
        usage_page: u16 = 2,
    }
}

/// `NtDeviceIoControlFile(h, code, ...)`: the `Information`, or FALSE with
/// the status's error as the last error.
fn device_io(h: u64, code: u32, input: u64, input_len: u32, output: u64, output_len: u32) -> Option<u64> {
    let mut iosb = IoStatusBlock::default();
    let st = im::NtDeviceIoControlFile(h, 0, 0, 0, ptr::addr_of(&mut iosb), code, input, input_len, output, output_len);
    if st as i32 >= 0 {
        return Some(nt_types::wide(iosb.information));
    }
    ptr::set_last_error(im::RtlNtStatusToDosError(st));
    None
}

fn boolean(r: Option<u64>) -> u32 {
    u32::from(r.is_some())
}

/// `void HidD_GetHidGuid(LPGUID HidGuid)`:
/// `{4D1E55B2-F16F-11CF-88CB-001111000030}`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetHidGuid(guid: Ptr) {
    let guid = nt_types::wide(guid);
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

/// `HID_COLLECTION_INFORMATION` of `h`. A handle that is not a HID
/// collection keeps D778's `ERROR_INVALID_PARAMETER` (observed for a
/// file's handle; taken for every refusal of the code, inferred).
fn collection_information(h: u64) -> Option<CollectionInformation> {
    let mut info = CollectionInformation::default();
    let mut iosb = IoStatusBlock::default();
    let st = im::NtDeviceIoControlFile(
        h,
        0,
        0,
        0,
        ptr::addr_of(&mut iosb),
        ioctl::GET_COLLECTION_INFORMATION,
        0,
        0,
        ptr::addr_of(&mut info),
        12,
    );
    if st as i32 >= 0 {
        return Some(info);
    }
    let refused = [
        NtStatus::INVALID_DEVICE_REQUEST,
        NtStatus::OBJECT_TYPE_MISMATCH,
        NtStatus::INVALID_PARAMETER,
        NtStatus::NOT_SUPPORTED,
        NtStatus::NOT_IMPLEMENTED,
    ];
    let e =
        if refused.iter().any(|r| r.to_raw() == st) { ERROR_INVALID_PARAMETER } else { im::RtlNtStatusToDosError(st) };
    ptr::set_last_error(e);
    None
}

/// `BOOLEAN HidD_GetAttributes(HANDLE HidDeviceObject, PHIDD_ATTRIBUTES
/// Attributes)`: `Size` 12, the vendor, product and version.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetAttributes(h: SPtr, attributes: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let attributes = nt_types::wide(attributes);
    let Some(info) = collection_information(h) else { return 0 };
    if attributes == 0 {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let a = GuestPtr::<Attributes>::new(attributes);
    field!(a, Attributes.size).write(12);
    field!(a, Attributes.vendor_id).write(info.vendor_id);
    field!(a, Attributes.product_id).write(info.product_id);
    field!(a, Attributes.version_number).write(info.version_number);
    1
}

/// `BOOLEAN HidD_GetPreparsedData(HANDLE HidDeviceObject,
/// PHIDP_PREPARSED_DATA *PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetPreparsedData(h: SPtr, out: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    let Some(info) = collection_information(h) else { return 0 };
    if out == 0 {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let size = info.descriptor_size;
    let Some(block) = im::HeapBlock::new(u64::from(size)) else {
        ptr::set_last_error(8); // ERROR_NOT_ENOUGH_MEMORY
        return 0;
    };
    // A failure frees the block (its drop).
    if device_io(h, ioctl::GET_COLLECTION_DESCRIPTOR, 0, 0, block.addr(), size).is_none() {
        return 0;
    }
    ptr::write_ptr(out, block.into_raw());
    1
}

/// The preparsed data at `p`, if it is a blob.
fn preparsed<'a>(p: u64) -> Option<Preparsed<'a>> {
    if p == 0 {
        return None;
    }
    let size = Preparsed::size_of(ptr::bytes(p, hd::HEADER_SIZE))?;
    Preparsed::new(ptr::bytes(p, size))
}

/// `BOOLEAN HidD_FreePreparsedData(PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_FreePreparsedData(data: Ptr) -> u32 {
    let data = nt_types::wide(data);
    if preparsed(data).is_none() {
        return 0;
    }
    // Its drop frees it.
    u32::from(im::HeapBlock::from_raw(data).is_some())
}

/// `BOOLEAN HidD_GetFeature(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`: the report ID in the buffer's first byte.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetFeature(h: SPtr, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    boolean(device_io(h, ioctl::GET_FEATURE, 0, 0, buffer, length))
}

/// `BOOLEAN HidD_SetFeature(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_SetFeature(h: SPtr, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    boolean(device_io(h, ioctl::SET_FEATURE, 0, 0, buffer, length))
}

/// `BOOLEAN HidD_GetInputReport(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetInputReport(h: SPtr, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    boolean(device_io(h, ioctl::GET_INPUT_REPORT, 0, 0, buffer, length))
}

/// `BOOLEAN HidD_SetOutputReport(HANDLE HidDeviceObject, PVOID
/// ReportBuffer, ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_SetOutputReport(h: SPtr, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    boolean(device_io(h, ioctl::SET_OUTPUT_REPORT, 0, 0, buffer, length))
}

/// `BOOLEAN HidD_GetManufacturerString(HANDLE HidDeviceObject, PVOID
/// Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetManufacturerString(h: SPtr, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    boolean(device_io(h, ioctl::GET_MANUFACTURER_STRING, 0, 0, buffer, length))
}

/// `BOOLEAN HidD_GetProductString(HANDLE HidDeviceObject, PVOID Buffer,
/// ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetProductString(h: SPtr, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    boolean(device_io(h, ioctl::GET_PRODUCT_STRING, 0, 0, buffer, length))
}

/// `BOOLEAN HidD_GetSerialNumberString(HANDLE HidDeviceObject, PVOID
/// Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetSerialNumberString(h: SPtr, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    boolean(device_io(h, ioctl::GET_SERIALNUMBER_STRING, 0, 0, buffer, length))
}

/// `BOOLEAN HidD_GetIndexedString(HANDLE HidDeviceObject, ULONG
/// StringIndex, PVOID Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetIndexedString(h: SPtr, index: u32, buffer: Ptr, length: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let mut index = index;
    boolean(device_io(h, ioctl::GET_INDEXED_STRING, ptr::addr_of(&mut index), 4, buffer, length))
}

/// `BOOLEAN HidD_GetNumInputBuffers(HANDLE HidDeviceObject, PULONG
/// NumberBuffers)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetNumInputBuffers(h: SPtr, out: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    boolean(device_io(h, ioctl::GET_NUM_DEVICE_INPUT_BUFFERS, 0, 0, out, 4))
}

/// `BOOLEAN HidD_SetNumInputBuffers(HANDLE HidDeviceObject, ULONG
/// NumberBuffers)`: 2 to 512 (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn HidD_SetNumInputBuffers(h: SPtr, n: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let mut n = n;
    boolean(device_io(h, ioctl::SET_NUM_DEVICE_INPUT_BUFFERS, ptr::addr_of(&mut n), 4, 0, 0))
}

/// `BOOLEAN HidD_FlushQueue(HANDLE HidDeviceObject)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_FlushQueue(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    boolean(device_io(h, ioctl::FLUSH_QUEUE, 0, 0, 0, 0))
}

// ------------------------------------------------------------ HidP_

/// `NTSTATUS HidP_GetCaps(PHIDP_PREPARSED_DATA PreparsedData, PHIDP_CAPS
/// Capabilities)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetCaps(data: Ptr, caps: Ptr) -> u32 {
    let data = nt_types::wide(data);
    let caps = nt_types::wide(caps);
    let Some(p) = preparsed(data) else { return status::INVALID_PREPARSED_DATA };
    ptr::write_bytes(GuestPtr::new(caps), p.caps());
    status::SUCCESS
}

/// Does cap `c` serve `usage` (0: any)?
fn has_usage(c: &CapRef<'_>, usage: u16) -> bool {
    usage == 0 || (c.usage_min()..=c.usage_max()).contains(&usage)
}

/// The `HidP_GetSpecific*Caps` functions: the matching caps that fit in
/// `*length` records at `out`, `*length` set to the number written; more
/// than fit is `HIDP_STATUS_BUFFER_TOO_SMALL` (inferred), none
/// `HIDP_STATUS_USAGE_NOT_FOUND` (Learn).
fn specific_caps(kind: u32, button: bool, page: u16, link: u16, usage: u16, out: u64, length: u64, data: u64) -> u32 {
    let Some(p) = preparsed(data) else { return status::INVALID_PREPARSED_DATA };
    if kind > hd::FEATURE {
        return status::INVALID_REPORT_TYPE;
    }
    let room = u32::from(ptr::read_u16(length));
    let mut n = 0u32;
    let mut total = 0u32;
    for c in p.caps_of(kind, button) {
        if (page != 0 && c.usage_page() != page) || (link != 0 && c.link_collection() != link) || !has_usage(&c, usage)
        {
            continue;
        }
        total += 1;
        if n < room {
            ptr::write_bytes(GuestPtr::new(out + u64::from(n) * hd::CAP_SIZE as u64), c.windows());
            n += 1;
        }
    }
    ptr::write_u16(length, n as u16);
    if total == 0 {
        status::USAGE_NOT_FOUND
    } else if total > n {
        status::BUFFER_TOO_SMALL
    } else {
        status::SUCCESS
    }
}

/// `NTSTATUS HidP_GetButtonCaps(HIDP_REPORT_TYPE ReportType,
/// PHIDP_BUTTON_CAPS ButtonCaps, PUSHORT ButtonCapsLength,
/// PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetButtonCaps(kind: u32, caps: Ptr, length: Ptr, data: Ptr) -> u32 {
    let caps = nt_types::wide(caps);
    let length = nt_types::wide(length);
    let data = nt_types::wide(data);
    specific_caps(kind, true, 0, 0, 0, caps, length, data)
}

/// `NTSTATUS HidP_GetSpecificButtonCaps(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PHIDP_BUTTON_CAPS
/// ButtonCaps, PUSHORT ButtonCapsLength, PHIDP_PREPARSED_DATA
/// PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetSpecificButtonCaps(
    kind: u32,
    page: u16,
    link: u16,
    usage: u16,
    caps: Ptr,
    length: Ptr,
    data: Ptr,
) -> u32 {
    let caps = nt_types::wide(caps);
    let length = nt_types::wide(length);
    let data = nt_types::wide(data);
    specific_caps(kind, true, page, link, usage, caps, length, data)
}

/// `NTSTATUS HidP_GetValueCaps(HIDP_REPORT_TYPE ReportType,
/// PHIDP_VALUE_CAPS ValueCaps, PUSHORT ValueCapsLength,
/// PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetValueCaps(kind: u32, caps: Ptr, length: Ptr, data: Ptr) -> u32 {
    let caps = nt_types::wide(caps);
    let length = nt_types::wide(length);
    let data = nt_types::wide(data);
    specific_caps(kind, false, 0, 0, 0, caps, length, data)
}

/// `NTSTATUS HidP_GetSpecificValueCaps(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PHIDP_VALUE_CAPS
/// ValueCaps, PUSHORT ValueCapsLength, PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetSpecificValueCaps(
    kind: u32,
    page: u16,
    link: u16,
    usage: u16,
    caps: Ptr,
    length: Ptr,
    data: Ptr,
) -> u32 {
    let caps = nt_types::wide(caps);
    let length = nt_types::wide(length);
    let data = nt_types::wide(data);
    specific_caps(kind, false, page, link, usage, caps, length, data)
}

/// `NTSTATUS HidP_GetLinkCollectionNodes(PHIDP_LINK_COLLECTION_NODE
/// LinkCollectionNodes, PULONG LinkCollectionNodesLength,
/// PHIDP_PREPARSED_DATA PreparsedData)`: all of them, or
/// `HIDP_STATUS_BUFFER_TOO_SMALL` with the number needed (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetLinkCollectionNodes(nodes: Ptr, length: Ptr, data: Ptr) -> u32 {
    let nodes = nt_types::wide(nodes);
    let length = nt_types::wide(length);
    let data = nt_types::wide(data);
    let Some(p) = preparsed(data) else { return status::INVALID_PREPARSED_DATA };
    let room = ptr::read_u32(length) as usize;
    let n = p.node_count();
    ptr::write_u32(length, n as u32);
    if room < n {
        return status::BUFFER_TOO_SMALL;
    }
    // The last field, `UserContext`, is a pointer, NULL here.
    let size = hd::NODE_SIZE - 8 + size_of::<Ptr>();
    for i in 0..n {
        ptr::write_bytes(GuestPtr::new(nodes + (i * size) as u64), &p.node(i)[..size]);
    }
    status::SUCCESS
}

/// `ULONG HidP_MaxUsageListLength(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, PHIDP_PREPARSED_DATA PreparsedData)`: 0 for bad data.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_MaxUsageListLength(kind: u32, page: u16, data: Ptr) -> u32 {
    let data = nt_types::wide(data);
    preparsed(data).map_or(0, |p| p.max_usage_list_length(kind, page))
}

/// A report function's `Report`/`ReportLength`.
fn report<'a>(at: u64, len: u32) -> &'a [u8] {
    if at == 0 { &[] } else { ptr::bytes(at, len as usize) }
}

/// The usages on in a report, written by `put(i, page, usage)` while `i`
/// is under `*length` (a `ULONG`); more is `HIDP_STATUS_BUFFER_TOO_SMALL`
/// with `*length` the number needed (Learn).
fn get_usages(
    kind: u32,
    page: u16,
    link: u16,
    length: u64,
    data: u64,
    at: u64,
    len: u32,
    mut put: impl FnMut(u32, u16, u16),
) -> u32 {
    let Some(p) = preparsed(data) else { return status::INVALID_PREPARSED_DATA };
    let room = ptr::read_u32(length);
    let mut n = 0u32;
    let r = p.usages(kind, page, link, report(at, len), |pg, u| {
        if n < room {
            put(n, pg, u);
        }
        n += 1;
    });
    if let Err(e) = r {
        return e;
    }
    ptr::write_u32(length, n);
    if n > room { status::BUFFER_TOO_SMALL } else { status::SUCCESS }
}

/// `NTSTATUS HidP_GetUsages(HIDP_REPORT_TYPE ReportType, USAGE UsagePage,
/// USHORT LinkCollection, PUSAGE UsageList, PULONG UsageLength,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetUsages(
    kind: u32,
    page: u16,
    link: u16,
    list: Ptr,
    length: Ptr,
    data: Ptr,
    at: Ptr,
    len: u32,
) -> u32 {
    let list = nt_types::wide(list);
    let length = nt_types::wide(length);
    let data = nt_types::wide(data);
    let at = nt_types::wide(at);
    let list = GuestPtr::<u16>::new(list);
    get_usages(kind, page, link, length, data, at, len, |i, _, u| list.add(i as usize).write(u))
}

/// `NTSTATUS HidP_GetUsagesEx(HIDP_REPORT_TYPE ReportType, USHORT
/// LinkCollection, PUSAGE_AND_PAGE ButtonList, ULONG *UsageLength,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`:
/// every page, as (usage, page) pairs.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetUsagesEx(
    kind: u32,
    link: u16,
    list: Ptr,
    length: Ptr,
    data: Ptr,
    at: Ptr,
    len: u32,
) -> u32 {
    let list = nt_types::wide(list);
    let length = nt_types::wide(length);
    let data = nt_types::wide(data);
    let at = nt_types::wide(at);
    let list = GuestPtr::<UsageAndPage>::new(list);
    get_usages(kind, 0, link, length, data, at, len, |i, pg, u| {
        let e = list.add(i as usize);
        field!(e, UsageAndPage.usage).write(u);
        field!(e, UsageAndPage.usage_page).write(pg);
    })
}

/// `NTSTATUS HidP_GetUsageValue(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PULONG UsageValue,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetUsageValue(
    kind: u32,
    page: u16,
    link: u16,
    usage: u16,
    value: Ptr,
    data: Ptr,
    at: Ptr,
    len: u32,
) -> u32 {
    let value = nt_types::wide(value);
    let data = nt_types::wide(data);
    let at = nt_types::wide(at);
    let Some(p) = preparsed(data) else { return status::INVALID_PREPARSED_DATA };
    match p.usage_value(kind, page, link, usage, report(at, len)) {
        Ok(v) => {
            ptr::write_u32(value, v);
            status::SUCCESS
        }
        Err(e) => e,
    }
}

/// `NTSTATUS HidP_GetScaledUsageValue(HIDP_REPORT_TYPE ReportType, USAGE
/// UsagePage, USHORT LinkCollection, USAGE Usage, PLONG UsageValue,
/// PHIDP_PREPARSED_DATA PreparsedData, PCHAR Report, ULONG ReportLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidP_GetScaledUsageValue(
    kind: u32,
    page: u16,
    link: u16,
    usage: u16,
    value: Ptr,
    data: Ptr,
    at: Ptr,
    len: u32,
) -> u32 {
    let value = nt_types::wide(value);
    let data = nt_types::wide(data);
    let at = nt_types::wide(at);
    let Some(p) = preparsed(data) else { return status::INVALID_PREPARSED_DATA };
    match p.scaled_usage_value(kind, page, link, usage, report(at, len)) {
        Ok(v) => {
            ptr::write_u32(value, v as u32);
            status::SUCCESS
        }
        Err(e) => e,
    }
}
