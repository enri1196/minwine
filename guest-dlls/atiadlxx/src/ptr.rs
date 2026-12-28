//! The ADL SDK's structures atiadlxx.dll writes (`adl_structures.h`, the
//! Windows layout; D848), and user32's `DISPLAY_DEVICEA`, as `#[repr(C)]`
//! types written whole through `GuestPtr` (D688).

use guest_common::ptr::Pod;

/// `ADL_MAX_PATH`.
pub const ADL_MAX_PATH: usize = 256;

/// A `char[ADL_MAX_PATH]` field.
pub type AdlString = [u8; ADL_MAX_PATH];

/// `AdapterInfo`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AdapterInfo {
    pub size: i32,
    pub adapter_index: i32,
    pub udid: AdlString,
    pub bus_number: i32,
    pub device_number: i32,
    pub function_number: i32,
    pub vendor_id: i32,
    pub adapter_name: AdlString,
    pub display_name: AdlString,
    pub present: i32,
    pub exist: i32,
    pub driver_path: AdlString,
    pub driver_path_ext: AdlString,
    pub pnp_string: AdlString,
    pub os_display_index: i32,
}

/// `AdapterInfoX2`: `AdapterInfo`, then `iInfoMask` and `iInfoValue`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AdapterInfoX2 {
    pub info: AdapterInfo,
    pub info_mask: i32,
    pub info_value: i32,
}

/// `ADLMemoryInfo`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryInfo {
    pub memory_size: i64,
    pub memory_type: AdlString,
    pub memory_bandwidth: i64,
}

/// `ADLMemoryInfo2`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryInfo2 {
    pub memory_size: i64,
    pub memory_type: AdlString,
    pub memory_bandwidth: i64,
    pub hyper_memory_size: i64,
    pub invisible_memory_size: i64,
    pub visible_memory_size: i64,
}

/// `ADLVersionsInfo`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VersionsInfo {
    pub driver_ver: AdlString,
    pub catalyst_version: AdlString,
    pub catalyst_web_link: AdlString,
}

/// `ADLVersionsInfoX2`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VersionsInfoX2 {
    pub driver_ver: AdlString,
    pub catalyst_version: AdlString,
    pub crimson_version: AdlString,
    pub catalyst_web_link: AdlString,
}

/// user32's `DISPLAY_DEVICEA`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DisplayDeviceA {
    pub cb: u32,
    pub device_name: [u8; 32],
    pub device_string: [u8; 128],
    pub state_flags: u32,
    pub device_id: [u8; 128],
    pub device_key: [u8; 128],
}

const _: () = {
    assert!(size_of::<AdapterInfo>() == 0x624);
    assert!(core::mem::offset_of!(AdapterInfo, udid) == 0x8);
    assert!(core::mem::offset_of!(AdapterInfo, bus_number) == 0x108);
    assert!(core::mem::offset_of!(AdapterInfo, vendor_id) == 0x114);
    assert!(core::mem::offset_of!(AdapterInfo, adapter_name) == 0x118);
    assert!(core::mem::offset_of!(AdapterInfo, display_name) == 0x218);
    assert!(core::mem::offset_of!(AdapterInfo, present) == 0x318);
    assert!(core::mem::offset_of!(AdapterInfo, driver_path) == 0x320);
    assert!(core::mem::offset_of!(AdapterInfo, pnp_string) == 0x520);
    assert!(size_of::<AdapterInfoX2>() == 0x62C);
    assert!(size_of::<MemoryInfo>() == 8 + ADL_MAX_PATH + 8);
    assert!(size_of::<MemoryInfo2>() == 8 + ADL_MAX_PATH + 32);
    assert!(size_of::<VersionsInfo>() == 3 * ADL_MAX_PATH);
    assert!(size_of::<VersionsInfoX2>() == 4 * ADL_MAX_PATH);
    assert!(size_of::<DisplayDeviceA>() == 424);
};

// SAFETY: `#[repr(C)]` structs of `i32`, `i64`, `u32` and byte arrays,
// whose sizes the asserts above pin; every bit pattern of each field is a
// value, and `AdapterInfoX2`'s and `MemoryInfo`'s fields leave no padding.
unsafe impl Pod for AdapterInfo {}
// SAFETY: as above.
unsafe impl Pod for AdapterInfoX2 {}
// SAFETY: as above.
unsafe impl Pod for MemoryInfo {}
// SAFETY: as above.
unsafe impl Pod for MemoryInfo2 {}
// SAFETY: as above.
unsafe impl Pod for VersionsInfo {}
// SAFETY: as above.
unsafe impl Pod for VersionsInfoX2 {}
// SAFETY: as above.
unsafe impl Pod for DisplayDeviceA {}
// SAFETY: `repr(transparent)` over a pointer-sized number.
unsafe impl Pod for crate::context::AdlContext {}

/// An `AdlString` holding `s`, cut to leave its NUL.
pub fn adl_string(s: &[u8]) -> AdlString {
    let mut b = [0u8; ADL_MAX_PATH];
    let n = s.len().min(ADL_MAX_PATH - 1);
    b[..n].copy_from_slice(&s[..n]);
    b
}

impl AdapterInfo {
    pub const ZERO: AdapterInfo = AdapterInfo {
        size: 0,
        adapter_index: 0,
        udid: [0; ADL_MAX_PATH],
        bus_number: 0,
        device_number: 0,
        function_number: 0,
        vendor_id: 0,
        adapter_name: [0; ADL_MAX_PATH],
        display_name: [0; ADL_MAX_PATH],
        present: 0,
        exist: 0,
        driver_path: [0; ADL_MAX_PATH],
        driver_path_ext: [0; ADL_MAX_PATH],
        pnp_string: [0; ADL_MAX_PATH],
        os_display_index: 0,
    };
}

impl DisplayDeviceA {
    /// Empty, with `cb` set.
    pub const fn new() -> DisplayDeviceA {
        DisplayDeviceA {
            cb: size_of::<DisplayDeviceA>() as u32,
            device_name: [0; 32],
            device_string: [0; 128],
            state_flags: 0,
            device_id: [0; 128],
            device_key: [0; 128],
        }
    }
}
