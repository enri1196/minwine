//! The `HidD_` functions: a collection's `IOCTL_HID_*` codes.

use nt_types::NtStatus;
use nt_types::abi::{Guid, IoStatusBlock};
use nt_types::hid::ioctl;

use crate::imports::{self as im, HeapBlock};
use crate::ptr;
use crate::report::PreparsedData;
use crate::{GuestPtr, GuestSlice, Handle};

/// A system error code (winerror.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Win32(u32);

impl Win32 {
    const NOT_ENOUGH_MEMORY: Win32 = Win32(8);
    const INVALID_PARAMETER: Win32 = Win32(87);
}

/// The error a failing status becomes.
impl From<NtStatus> for Win32 {
    fn from(status: NtStatus) -> Win32 {
        im::RtlNtStatusToDosError(status)
    }
}

/// A function's `BOOLEAN`, its error as the thread's last one.
fn boolean(r: Result<(), Win32>) -> u32 {
    if let Err(Win32(e)) = r {
        ptr::set_last_error(e);
    }
    u32::from(r.is_ok())
}

/// The bytes a code is given or fills in: the program's or a value of this
/// DLL's.
type Buffer = GuestSlice<u8>;

const NONE: Buffer = GuestSlice::new(GuestPtr::null(), 0);

/// The program's `PVOID` and its `ULONG` length in bytes.
fn given(buffer: GuestPtr<u8>, length: u32) -> Buffer {
    GuestSlice::new(buffer, length as usize)
}

fn bytes_of<T>(v: &mut T) -> Buffer {
    GuestSlice::new(GuestPtr::of(v).cast(), size_of::<T>())
}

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

/// A handle that is to be a HID collection's.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Device(Handle);

impl Device {
    /// `NtDeviceIoControlFile` of `code`. The NT layer runs a collection's
    /// codes on the calling thread, a handle for overlapped I/O too (D942), so
    /// `output` is filled in when it returns.
    fn control(self, code: u32, input: Buffer, output: Buffer) -> Result<(), NtStatus> {
        let mut iosb = IoStatusBlock::default();
        let (input_length, output_length) = (input.len() as u32, output.len() as u32);
        let status = im::NtDeviceIoControlFile(
            self.0,
            Handle::NULL,
            0,
            0,
            GuestPtr::of(&mut iosb),
            code,
            input.ptr(),
            input_length,
            output.ptr(),
            output_length,
        );
        if status.0 as i32 >= 0 { Ok(()) } else { Err(status) }
    }

    /// Its `HID_COLLECTION_INFORMATION`. A handle that is not a HID
    /// collection keeps D778's `ERROR_INVALID_PARAMETER` (observed for a
    /// file's handle; taken for every refusal of the code, inferred).
    fn information(self) -> Result<CollectionInformation, Win32> {
        let mut info = CollectionInformation::default();
        match self.control(ioctl::GET_COLLECTION_INFORMATION, NONE, bytes_of(&mut info)) {
            Ok(()) => Ok(info),
            Err(
                NtStatus::INVALID_DEVICE_REQUEST
                | NtStatus::OBJECT_TYPE_MISMATCH
                | NtStatus::INVALID_PARAMETER
                | NtStatus::NOT_SUPPORTED
                | NtStatus::NOT_IMPLEMENTED,
            ) => Err(Win32::INVALID_PARAMETER),
            Err(status) => Err(status.into()),
        }
    }

    /// Its preparsed data, in a block that is freed when dropped.
    fn preparsed_data(self) -> Result<HeapBlock, Win32> {
        let size = self.information()?.descriptor_size;
        let block = HeapBlock::new(u64::from(size)).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        self.control(ioctl::GET_COLLECTION_DESCRIPTOR, NONE, given(GuestPtr::new(block.addr()), size))?;
        Ok(block)
    }
}

/// `void HidD_GetHidGuid(LPGUID HidGuid)`:
/// `{4D1E55B2-F16F-11CF-88CB-001111000030}`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetHidGuid(guid: GuestPtr<Guid>) {
    const HID: Guid = Guid {
        data1: 0x4D1E_55B2,
        data2: 0xF16F,
        data3: 0x11CF,
        data4: [0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30],
    };
    if !guid.is_null() {
        guid.write(HID);
    }
}

nt_types::abi_struct! {
    #[layout(size = 12)]
    /// `HIDD_ATTRIBUTES` (`hidsdi.h`).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Attributes {
        size: u32 = 0,
        vendor_id: u16 = 4,
        product_id: u16 = 6,
        version_number: u16 = 8,
    }
}

/// `BOOLEAN HidD_GetAttributes(HANDLE HidDeviceObject, PHIDD_ATTRIBUTES
/// Attributes)`: `Size` 12, the vendor, product and version.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetAttributes(device: Device, attributes: GuestPtr<Attributes>) -> u32 {
    let get = || {
        let info = device.information()?;
        if attributes.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        guest_common::field!(attributes, Attributes.size).write(size_of::<Attributes>() as u32);
        guest_common::field!(attributes, Attributes.vendor_id).write(info.vendor_id);
        guest_common::field!(attributes, Attributes.product_id).write(info.product_id);
        guest_common::field!(attributes, Attributes.version_number).write(info.version_number);
        Ok(())
    };
    boolean(get())
}

/// `BOOLEAN HidD_GetPreparsedData(HANDLE HidDeviceObject,
/// PHIDP_PREPARSED_DATA *PreparsedData)`: a block of the process heap that
/// [`HidD_FreePreparsedData`] frees.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetPreparsedData(device: Device, out: GuestPtr<GuestPtr<PreparsedData>>) -> u32 {
    let get = || {
        if out.is_null() {
            // What is wrong with the handle comes first.
            return device.information().and(Err(Win32::INVALID_PARAMETER));
        }
        out.write(GuestPtr::new(device.preparsed_data()?.into_raw()));
        Ok(())
    };
    boolean(get())
}

/// `BOOLEAN HidD_FreePreparsedData(PHIDP_PREPARSED_DATA PreparsedData)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_FreePreparsedData(data: GuestPtr<PreparsedData>) -> u32 {
    if PreparsedData::at(data).is_err() {
        return 0;
    }
    // Its drop frees it.
    u32::from(HeapBlock::from_raw(data.addr()).is_some())
}

/// Send `code`, which gives or takes a report, or gives a string, in the
/// program's buffer.
fn exchange(device: Device, code: u32, buffer: GuestPtr<u8>, length: u32) -> u32 {
    boolean(device.control(code, NONE, given(buffer, length)).map_err(Win32::from))
}

/// `BOOLEAN HidD_GetFeature(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`: the report ID in the buffer's first byte.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetFeature(device: Device, buffer: GuestPtr<u8>, length: u32) -> u32 {
    exchange(device, ioctl::GET_FEATURE, buffer, length)
}

/// `BOOLEAN HidD_SetFeature(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_SetFeature(device: Device, buffer: GuestPtr<u8>, length: u32) -> u32 {
    exchange(device, ioctl::SET_FEATURE, buffer, length)
}

/// `BOOLEAN HidD_GetInputReport(HANDLE HidDeviceObject, PVOID ReportBuffer,
/// ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetInputReport(device: Device, buffer: GuestPtr<u8>, length: u32) -> u32 {
    exchange(device, ioctl::GET_INPUT_REPORT, buffer, length)
}

/// `BOOLEAN HidD_SetOutputReport(HANDLE HidDeviceObject, PVOID
/// ReportBuffer, ULONG ReportBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_SetOutputReport(device: Device, buffer: GuestPtr<u8>, length: u32) -> u32 {
    exchange(device, ioctl::SET_OUTPUT_REPORT, buffer, length)
}

/// `BOOLEAN HidD_GetManufacturerString(HANDLE HidDeviceObject, PVOID
/// Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetManufacturerString(device: Device, buffer: GuestPtr<u8>, length: u32) -> u32 {
    exchange(device, ioctl::GET_MANUFACTURER_STRING, buffer, length)
}

/// `BOOLEAN HidD_GetProductString(HANDLE HidDeviceObject, PVOID Buffer,
/// ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetProductString(device: Device, buffer: GuestPtr<u8>, length: u32) -> u32 {
    exchange(device, ioctl::GET_PRODUCT_STRING, buffer, length)
}

/// `BOOLEAN HidD_GetSerialNumberString(HANDLE HidDeviceObject, PVOID
/// Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetSerialNumberString(device: Device, buffer: GuestPtr<u8>, length: u32) -> u32 {
    exchange(device, ioctl::GET_SERIALNUMBER_STRING, buffer, length)
}

/// `BOOLEAN HidD_GetIndexedString(HANDLE HidDeviceObject, ULONG
/// StringIndex, PVOID Buffer, ULONG BufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetIndexedString(device: Device, mut index: u32, buffer: GuestPtr<u8>, length: u32) -> u32 {
    let sent = device.control(ioctl::GET_INDEXED_STRING, bytes_of(&mut index), given(buffer, length));
    boolean(sent.map_err(Win32::from))
}

/// `BOOLEAN HidD_GetNumInputBuffers(HANDLE HidDeviceObject, PULONG
/// NumberBuffers)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_GetNumInputBuffers(device: Device, out: GuestPtr<u32>) -> u32 {
    exchange(device, ioctl::GET_NUM_DEVICE_INPUT_BUFFERS, out.cast(), size_of::<u32>() as u32)
}

/// `BOOLEAN HidD_SetNumInputBuffers(HANDLE HidDeviceObject, ULONG
/// NumberBuffers)`: 2 to 512 (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn HidD_SetNumInputBuffers(device: Device, mut n: u32) -> u32 {
    boolean(device.control(ioctl::SET_NUM_DEVICE_INPUT_BUFFERS, bytes_of(&mut n), NONE).map_err(Win32::from))
}

/// `BOOLEAN HidD_FlushQueue(HANDLE HidDeviceObject)`.
#[unsafe(no_mangle)]
pub extern "system" fn HidD_FlushQueue(device: Device) -> u32 {
    boolean(device.control(ioctl::FLUSH_QUEUE, NONE, NONE).map_err(Win32::from))
}
