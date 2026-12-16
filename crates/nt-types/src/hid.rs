//! HID collections (M11, D940-D943).
//!
//! - `MinwineHidDevice(ULONG Index, PVOID Record, ULONG Length)`, syscall
//!   182, broker class: the record of the host's HID collection number
//!   `Index` (counted from 0, in the NT layer's order), for setupapi.dll's
//!   `GUID_DEVINTERFACE_HID` sets. `STATUS_NO_MORE_ENTRIES` past the last;
//!   `STATUS_BUFFER_TOO_SMALL` for a `Length` under [`record::SIZE`]; an
//!   unwritable record `STATUS_ACCESS_VIOLATION`. The record's layout is
//!   minwine's own ([`record`]); its strings are the forms Windows gives
//!   (inferred from published device listings, D942).
//! - The `IOCTL_HID_*` codes a collection's handle serves (`hidclass.h`).

/// [`MinwineHidDevice`](crate::Sysno::MinwineHidDevice)'s record: little
/// endian, the strings NUL-terminated UTF-16 (a `MULTI_SZ` ends with two
/// NULs).
pub mod record {
    pub const VENDOR: usize = 0;
    pub const PRODUCT: usize = 2;
    pub const VERSION: usize = 4;
    /// The top-level collection's usage page and usage.
    pub const USAGE_PAGE: usize = 6;
    pub const USAGE: usize = 8;
    /// Linux's `BUS_*` (3 USB, 5 Bluetooth).
    pub const BUS: usize = 10;
    /// The collection's number on its device, from 1, when it has several;
    /// 0 when it has one.
    pub const COLLECTION: usize = 12;
    pub const FLAGS: usize = 14;
    /// The interface's device path (`\\?\hid#...#{4d1e55b2-...}`).
    pub const PATH: usize = 16;
    pub const PATH_UNITS: usize = 160;
    /// The device instance id (`HID\VID_054C&PID_0CE6\...`).
    pub const INSTANCE: usize = PATH + 2 * PATH_UNITS;
    pub const INSTANCE_UNITS: usize = 160;
    /// `SPDRP_HARDWAREID`'s `MULTI_SZ`.
    pub const HARDWARE_IDS: usize = INSTANCE + 2 * INSTANCE_UNITS;
    pub const HARDWARE_IDS_UNITS: usize = 384;
    /// `SPDRP_COMPATIBLEIDS`' `MULTI_SZ`.
    pub const COMPATIBLE_IDS: usize = HARDWARE_IDS + 2 * HARDWARE_IDS_UNITS;
    pub const COMPATIBLE_IDS_UNITS: usize = 128;
    pub const SIZE: usize = COMPATIBLE_IDS + 2 * COMPATIBLE_IDS_UNITS;
}

/// `GUID_DEVINTERFACE_HID`, as text and as stored.
pub const INTERFACE_GUID: &str = "{4d1e55b2-f16f-11cf-88cb-001111000030}";
pub const INTERFACE: [u8; 16] =
    [0xB2, 0x55, 0x1E, 0x4D, 0x6F, 0xF1, 0xCF, 0x11, 0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30];
/// `GUID_DEVCLASS_HIDCLASS`, as text and as stored.
pub const CLASS_GUID: &str = "{745a17a0-74d3-11d0-b6fe-00a0c90f57da}";
pub const CLASS: [u8; 16] =
    [0xA0, 0x17, 0x5A, 0x74, 0xD3, 0x74, 0xD0, 0x11, 0xB6, 0xFE, 0x00, 0xA0, 0xC9, 0x0F, 0x57, 0xDA];

/// `hidclass.h`'s codes: `CTL_CODE(FILE_DEVICE_KEYBOARD, id, method,
/// FILE_ANY_ACCESS)`.
pub mod ioctl {
    const fn code(id: u32, method: u32) -> u32 {
        0x000B_0000 | (id << 2) | method
    }
    pub const GET_NUM_DEVICE_INPUT_BUFFERS: u32 = code(104, 0);
    pub const SET_NUM_DEVICE_INPUT_BUFFERS: u32 = code(105, 0);
    pub const GET_COLLECTION_INFORMATION: u32 = code(106, 0);
    pub const GET_COLLECTION_DESCRIPTOR: u32 = code(100, 3);
    pub const FLUSH_QUEUE: u32 = code(101, 3);
    pub const SET_FEATURE: u32 = code(100, 1);
    pub const SET_OUTPUT_REPORT: u32 = code(101, 1);
    pub const GET_FEATURE: u32 = code(100, 2);
    pub const GET_INPUT_REPORT: u32 = code(104, 2);
    pub const GET_MANUFACTURER_STRING: u32 = code(110, 2);
    pub const GET_PRODUCT_STRING: u32 = code(111, 2);
    pub const GET_SERIALNUMBER_STRING: u32 = code(112, 2);
    pub const GET_INDEXED_STRING: u32 = code(120, 2);

    /// `FILE_DEVICE_KEYBOARD`, the device type of every HID code.
    pub const DEVICE_TYPE: u32 = 0x0B;
    /// `METHOD_IN_DIRECT`, `METHOD_OUT_DIRECT`: the codes whose second
    /// buffer carries data the device reads (the report ID first).
    pub const METHOD_IN_DIRECT: u32 = 1;
    pub const METHOD_OUT_DIRECT: u32 = 2;

    /// Does `code` pass its output buffer's contents to the device: a
    /// `FILE_DEVICE_KEYBOARD` code of a direct method?
    pub const fn reads_output(code: u32) -> bool {
        code >> 16 == DEVICE_TYPE && matches!(code & 3, METHOD_IN_DIRECT | METHOD_OUT_DIRECT)
    }
}

/// `sizeof(HID_COLLECTION_INFORMATION)`.
pub const COLLECTION_INFORMATION_SIZE: usize = 12;

/// `HidD_SetNumInputBuffers`' range and the default (Learn).
pub const MIN_INPUT_BUFFERS: u32 = 2;
pub const MAX_INPUT_BUFFERS: u32 = 512;
pub const DEFAULT_INPUT_BUFFERS: u32 = 32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_hidclass_h() {
        assert_eq!(ioctl::GET_COLLECTION_INFORMATION, 0x000B_01A8);
        assert_eq!(ioctl::GET_COLLECTION_DESCRIPTOR, 0x000B_0193);
        assert_eq!(ioctl::GET_FEATURE, 0x000B_0192);
        assert_eq!(ioctl::SET_FEATURE, 0x000B_0191);
        assert_eq!(ioctl::GET_INPUT_REPORT, 0x000B_01A2);
        assert_eq!(ioctl::SET_OUTPUT_REPORT, 0x000B_0195);
        assert_eq!(ioctl::GET_PRODUCT_STRING, 0x000B_01BE);
        assert!(ioctl::reads_output(ioctl::GET_FEATURE) && ioctl::reads_output(ioctl::SET_FEATURE));
        assert!(!ioctl::reads_output(ioctl::GET_COLLECTION_DESCRIPTOR));
        assert!(!ioctl::reads_output(0x0039_0006));
        assert_eq!(record::SIZE, 1680);
    }
}
