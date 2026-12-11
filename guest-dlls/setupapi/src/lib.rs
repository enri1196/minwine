//! Our setupapi.dll (M10 slice 4, D764): the device-interface enumeration
//! DXVK 3.2.1 imports. DXVK lists `GUID_DEVINTERFACE_MONITOR` interfaces to
//! find a monitor's `EDID` registry value.
//!
//! minwine has no Plug and Play device tree, so every device information
//! set is empty:
//!
//! - `SetupDiGetClassDevsW` returns a new, empty set;
//! - `SetupDiEnumDeviceInterfaces` ends at once (`ERROR_NO_MORE_ITEMS`,
//!   Learn's end of the enumeration);
//! - `SetupDiGetDeviceInterfaceDetailW` and `SetupDiOpenDevRegKey` cannot
//!   be given an element of an empty set (`ERROR_INVALID_PARAMETER`,
//!   inferred);
//! - `SetupDiDestroyDeviceInfoList` frees the set.
//!
//! A handle that is no set of this DLL's is `ERROR_INVALID_HANDLE`
//! (inferred).
//!
//! M11 (D800): God of War Ragnarok lists `GUID_DEVINTERFACE_MONITOR`
//! devices too, through the ANSI `SetupDiGetClassDevsA` (flags
//! `DIGCF_PRESENT | DIGCF_DEVICEINTERFACE`) and `SetupDiEnumDeviceInfo`,
//! then asks each device for registry properties and its instance id. The
//! set is as empty as DXVK's: listing monitors would hand the guest the
//! host's hardware ids and EDIDs.
//!
//! - `SetupDiGetClassDevsA` is the W form (the enumerator is not read);
//! - `SetupDiEnumDeviceInfo` ends at once (`ERROR_NO_MORE_ITEMS`, Learn);
//! - `SetupDiGetDeviceRegistryPropertyA/W` and
//!   `SetupDiGetDeviceInstanceIdW` have no device of an empty set to read
//!   (`ERROR_INVALID_PARAMETER`, inferred, as above).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr;
use guest_common::sync::SpinLock;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const ERROR_INVALID_FLAGS: u32 = 1004;
const ERROR_INVALID_USER_BUFFER: u32 = 1784;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

/// `DIGCF_DEFAULT`, `_PRESENT`, `_ALLCLASSES`, `_PROFILE`,
/// `_DEVICEINTERFACE`.
const DIGCF_ALL: u32 = 0x1F;
const DIGCF_ALLCLASSES: u32 = 0x4;
const DIGCF_DEVICEINTERFACE: u32 = 0x10;

/// `sizeof(SP_DEVICE_INTERFACE_DATA)` on x64.
const INTERFACE_DATA_SIZE: u32 = 32;
/// `sizeof(SP_DEVINFO_DATA)` on x64: `cbSize`, `ClassGuid`, `DevInst`,
/// `Reserved` (a `ULONG_PTR` at 24).
const DEVINFO_DATA_SIZE: u32 = 32;

const SETS: usize = 64;

/// The live sets: a set's handle is the address of its marker.
static MARKERS: [u64; SETS] = [0; SETS];
static LIVE: SpinLock<[bool; SETS]> = SpinLock::new([false; SETS]);

fn fail<T>(error: u32, value: T) -> T {
    ptr::set_last_error(error);
    value
}

/// The set `h` names, if it is live.
fn set_of(h: u64) -> Option<usize> {
    let base = MARKERS.as_ptr() as u64;
    if h < base || !(h - base).is_multiple_of(8) || (h - base) / 8 >= SETS as u64 {
        return None;
    }
    let i = ((h - base) / 8) as usize;
    LIVE.lock()[i].then_some(i)
}

/// `HDEVINFO SetupDiGetClassDevsW(const GUID *ClassGuid, PCWSTR
/// Enumerator, HWND hwndParent, DWORD Flags)`: an empty set. Unknown flags
/// are `ERROR_INVALID_FLAGS`; no class without `DIGCF_ALLCLASSES` (or with
/// `DIGCF_DEVICEINTERFACE`, an interface class) is
/// `ERROR_INVALID_PARAMETER` (Learn: ClassGuid is required then).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetClassDevsW(class: u64, _enumerator: u64, _parent: u64, flags: u32) -> u64 {
    if flags & !DIGCF_ALL != 0 {
        return fail(ERROR_INVALID_FLAGS, INVALID_HANDLE_VALUE);
    }
    if class == 0 && flags & (DIGCF_ALLCLASSES | DIGCF_DEVICEINTERFACE) == 0 {
        return fail(ERROR_INVALID_PARAMETER, INVALID_HANDLE_VALUE);
    }
    let mut live = LIVE.lock();
    let Some(i) = live.iter().position(|&l| !l) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY, INVALID_HANDLE_VALUE);
    };
    live[i] = true;
    (&raw const MARKERS[i]) as u64
}

/// `BOOL SetupDiDestroyDeviceInfoList(HDEVINFO DeviceInfoSet)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiDestroyDeviceInfoList(set: u64) -> u32 {
    let Some(i) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    LIVE.lock()[i] = false;
    1
}

/// `BOOL SetupDiEnumDeviceInterfaces(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, const GUID *InterfaceClassGuid, DWORD
/// MemberIndex, PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData)`: no
/// interface at any index. A `cbSize` that is not the structure's is
/// `ERROR_INVALID_USER_BUFFER` (inferred order: the handle first).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInterfaces(set: u64, _device: u64, class: u64, _index: u32, data: u64) -> u32 {
    if set_of(set).is_none() {
        return fail(ERROR_INVALID_HANDLE, 0);
    }
    if class == 0 {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    if data == 0 || ptr::read_u32(data) != INTERFACE_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    fail(ERROR_NO_MORE_ITEMS, 0)
}

/// `BOOL SetupDiGetDeviceInterfaceDetailW(HDEVINFO DeviceInfoSet,
/// PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData,
/// PSP_DEVICE_INTERFACE_DETAIL_DATA_W DeviceInterfaceDetailData, DWORD
/// DeviceInterfaceDetailDataSize, PDWORD RequiredSize, PSP_DEVINFO_DATA
/// DeviceInfoData)`: an empty set has no interface to describe.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInterfaceDetailW(
    set: u64,
    _data: u64,
    _detail: u64,
    _size: u32,
    _required: u64,
    _device: u64,
) -> u32 {
    if set_of(set).is_none() {
        return fail(ERROR_INVALID_HANDLE, 0);
    }
    fail(ERROR_INVALID_PARAMETER, 0)
}

/// `HKEY SetupDiOpenDevRegKey(HDEVINFO DeviceInfoSet, PSP_DEVINFO_DATA
/// DeviceInfoData, DWORD Scope, DWORD HwProfile, DWORD KeyType, REGSAM
/// samDesired)`: an empty set has no device whose key could open;
/// `INVALID_HANDLE_VALUE`.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiOpenDevRegKey(
    set: u64,
    _device: u64,
    _scope: u32,
    _profile: u32,
    _kind: u32,
    _access: u32,
) -> u64 {
    if set_of(set).is_none() {
        return fail(ERROR_INVALID_HANDLE, INVALID_HANDLE_VALUE);
    }
    fail(ERROR_INVALID_PARAMETER, INVALID_HANDLE_VALUE)
}

/// `HDEVINFO SetupDiGetClassDevsA(const GUID *ClassGuid, PCSTR Enumerator,
/// HWND hwndParent, DWORD Flags)` (D800): the W form; the enumerator is
/// not read (an empty set has nothing to filter).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetClassDevsA(class: u64, enumerator: u64, parent: u64, flags: u32) -> u64 {
    SetupDiGetClassDevsW(class, enumerator, parent, flags)
}

/// `BOOL SetupDiEnumDeviceInfo(HDEVINFO DeviceInfoSet, DWORD MemberIndex,
/// PSP_DEVINFO_DATA DeviceInfoData)` (D800): no device at any index,
/// `ERROR_NO_MORE_ITEMS` (Learn's end of the enumeration). A `cbSize` that
/// is not the structure's is `ERROR_INVALID_USER_BUFFER` (inferred, as
/// `SetupDiEnumDeviceInterfaces`).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInfo(set: u64, _index: u32, data: u64) -> u32 {
    if set_of(set).is_none() {
        return fail(ERROR_INVALID_HANDLE, 0);
    }
    if data == 0 || ptr::read_u32(data) != DEVINFO_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    fail(ERROR_NO_MORE_ITEMS, 0)
}

/// A call about one device of `set`: an empty set has none
/// (`ERROR_INVALID_PARAMETER`, inferred).
fn no_device(set: u64) -> u32 {
    if set_of(set).is_none() {
        return fail(ERROR_INVALID_HANDLE, 0);
    }
    fail(ERROR_INVALID_PARAMETER, 0)
}

/// `BOOL SetupDiGetDeviceRegistryPropertyA(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, DWORD Property, PDWORD
/// PropertyRegDataType, PBYTE PropertyBuffer, DWORD PropertyBufferSize,
/// PDWORD RequiredSize)` (D800).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceRegistryPropertyA(
    set: u64,
    _device: u64,
    _property: u32,
    _kind: u64,
    _buffer: u64,
    _size: u32,
    _required: u64,
) -> u32 {
    no_device(set)
}

/// `BOOL SetupDiGetDeviceRegistryPropertyW(...)` (D800): as the A form.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceRegistryPropertyW(
    set: u64,
    _device: u64,
    _property: u32,
    _kind: u64,
    _buffer: u64,
    _size: u32,
    _required: u64,
) -> u32 {
    no_device(set)
}

/// `BOOL SetupDiGetDeviceInstanceIdW(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, PWSTR DeviceInstanceId, DWORD
/// DeviceInstanceIdSize, PDWORD RequiredSize)` (D800).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInstanceIdW(
    set: u64,
    _device: u64,
    _id: u64,
    _size: u32,
    _required: u64,
) -> u32 {
    no_device(set)
}
