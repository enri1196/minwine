//! Our setupapi.dll (M10 slice 4, D764; D825): the device-interface
//! enumeration DXVK 3.2.1 imports. DXVK lists `GUID_DEVINTERFACE_MONITOR`
//! interfaces to find a monitor's `EDID` registry value.
//!
//! D825: the monitors are devices. A set of monitor interfaces
//! (`GUID_DEVINTERFACE_MONITOR` with `DIGCF_DEVICEINTERFACE`), of the
//! monitor setup class (`GUID_DEVCLASS_MONITOR`) or of all classes holds
//! one device per monitor, in display device order, from user32's monitor
//! device operation (`MONITOR_DEVICE`); any other set is empty, as before.
//!
//! - `SetupDiEnumDeviceInterfaces` and `SetupDiEnumDeviceInfo` list them,
//!   then end with `ERROR_NO_MORE_ITEMS` (Learn);
//! - `SetupDiGetDeviceInterfaceDetailW` gives the interface's device path
//!   (`\\?\DISPLAY#ABC1234#<instance>#{e6f07b5f-...}`, the form Learn
//!   gives `EnumDisplayDevices`' `EDD_GET_DEVICE_INTERFACE_NAME`) and the
//!   device; a short buffer is `ERROR_INSUFFICIENT_BUFFER` with the size;
//! - `SetupDiOpenDevRegKey` opens the device's hardware key (`DIREG_DEV`),
//!   `Enum\<instance id>\Device Parameters`, which holds the monitor's
//!   `EDID` in memory (the NT layer's device keys); a monitor without an
//!   EDID has none (`ERROR_KEY_DOES_NOT_EXIST`, inferred), nor has any
//!   device a software key here;
//! - `SetupDiGetDeviceInstanceIdW` gives `DISPLAY\<model>\<instance>`;
//! - `SetupDiGetDeviceRegistryPropertyA/W` gives the description, hardware
//!   and compatible ids, class, class GUID and manufacturer that Windows'
//!   `monitor.inf` gives a monitor (inferred from published device
//!   listings); another property is `ERROR_INVALID_DATA`.
//!
//! - `SetupDiDestroyDeviceInfoList` frees the set.
//!
//! A handle that is no set of this DLL's is `ERROR_INVALID_HANDLE`
//! (inferred); so are the errors of a device or interface the set does not
//! have (`ERROR_INVALID_PARAMETER`).
//!
//! M11 (D800): God of War Ragnarok lists `GUID_DEVINTERFACE_MONITOR`
//! devices through the ANSI `SetupDiGetClassDevsA` (flags `DIGCF_PRESENT |
//! DIGCF_DEVICEINTERFACE`) and `SetupDiEnumDeviceInfo`, then asks each
//! device for registry properties and its instance id: the same devices.

#![no_std]
#![allow(non_snake_case)]

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use nt_types::abi::{BuffPtr, ObjectAttributes, UnicodeString};
use nt_types::window::{self as op, monitor_device as md};
use nt_types::{NtStatus, RawCall, Sysno};

mod imports;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const ERROR_INVALID_FLAGS: u32 = 1004;
const ERROR_INVALID_USER_BUFFER: u32 = 1784;
/// setupapi.h's `ERROR_KEY_DOES_NOT_EXIST`.
const ERROR_KEY_DOES_NOT_EXIST: u32 = 0xE000_0204;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

/// `DIGCF_DEFAULT`, `_PRESENT`, `_ALLCLASSES`, `_PROFILE`,
/// `_DEVICEINTERFACE`.
const DIGCF_ALL: u32 = 0x1F;
const DIGCF_ALLCLASSES: u32 = 0x4;
const DIGCF_DEVICEINTERFACE: u32 = 0x10;
const DICS_FLAG_GLOBAL: u32 = 1;
const DICS_FLAG_CONFIGSPECIFIC: u32 = 2;
const DIREG_DEV: u32 = 1;
const DIREG_DRV: u32 = 2;
const DIREG_BOTH: u32 = 4;
const SPINT_ACTIVE: u32 = 1;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// `SP_DEVICE_INTERFACE_DATA` on x64; `Reserved` holds the device's
    /// index + 1. The program's memory: reached through a `GuestPtr` only.
    #[repr(C)]
    struct InterfaceData {
        cb_size: u32 = 0,
        interface_class_guid: [u8; 16] = 4,
        flags: u32 = 20,
        reserved: u64 = 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// `SP_DEVINFO_DATA` on x64; `DevInst` is the device's index + 1.
    #[repr(C)]
    struct DevinfoData {
        cb_size: u32 = 0,
        class_guid: [u8; 16] = 4,
        dev_inst: u32 = 20,
        reserved: u64 = 24,
    }
}

/// `sizeof(SP_DEVICE_INTERFACE_DATA)`.
const INTERFACE_DATA_SIZE: u32 = size_of::<InterfaceData>() as u32;
/// `sizeof(SP_DEVINFO_DATA)`.
const DEVINFO_DATA_SIZE: u32 = size_of::<DevinfoData>() as u32;
/// `sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W)` on x64: `cbSize` and one
/// unit of `DevicePath` at 4, padded.
const DETAIL_DATA_SIZE: u32 = 8;

/// `GUID_DEVINTERFACE_MONITOR` and `GUID_DEVCLASS_MONITOR`, as stored.
const MONITOR_INTERFACE: [u8; 16] = guid(0xe6f0_7b5f, 0xee97, 0x4a90, [0xb0, 0x76, 0x33, 0xf5, 0x7b, 0xf4, 0xea, 0xa7]);
const MONITOR_CLASS: [u8; 16] = guid(0x4d36_e96e, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18]);
const MONITOR_CLASS_TEXT: &str = "{4d36e96e-e325-11ce-bfc1-08002be10318}";

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}

const SETS: usize = 64;

/// What a set holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Set {
    Free,
    Empty,
    Monitors,
}

/// The live sets: a set's handle is the address of its marker.
static MARKERS: [u64; SETS] = [0; SETS];
static LIVE: SpinLock<[Set; SETS]> = SpinLock::new([Set::Free; SETS]);

fn fail<T>(error: u32, value: T) -> T {
    ptr::set_last_error(error);
    value
}

/// The set `h` names, if it is live: its index and what it holds.
fn set_of(h: u64) -> Option<(usize, Set)> {
    let base = MARKERS.as_ptr() as u64;
    if h < base || !(h - base).is_multiple_of(8) || (h - base) / 8 >= SETS as u64 {
        return None;
    }
    let i = ((h - base) / 8) as usize;
    let s = LIVE.lock()[i];
    (s != Set::Free).then_some((i, s))
}

fn read_guid(at: u64) -> [u8; 16] {
    let mut g = [0u8; 16];
    ptr::read_bytes_into(ptr::GuestPtr::new(at), &mut g);
    g
}

/// The monitor device record at `index` (D825), from user32's operation.
fn monitor(index: u64) -> Option<[u8; md::SIZE]> {
    let mut b = [0u8; md::SIZE];
    let mut request = op::WindowCall::default();
    request.args[0] = index;
    request.args[1] = b.as_mut_ptr() as u64;
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::MONITOR_DEVICE), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    (status == NtStatus::SUCCESS && result.error == 0 && result.value == 1).then_some(b)
}

/// A UTF-16 text of at most 200 units.
struct Text {
    units: [u16; 200],
    len: usize,
}

impl Text {
    fn new() -> Text {
        Text { units: [0; 200], len: 0 }
    }
    fn push(&mut self, u: u16) {
        if self.len < self.units.len() - 1 {
            self.units[self.len] = u;
            self.len += 1;
        }
    }
    fn str(&mut self, s: &str) {
        for u in s.encode_utf16() {
            self.push(u);
        }
    }
    /// The record's instance id, `#` for `\\` when `hash`.
    fn instance(&mut self, b: &[u8; md::SIZE], hash: bool) {
        for i in 0..128 {
            let u = u16::from_le_bytes([b[md::INSTANCE + 2 * i], b[md::INSTANCE + 2 * i + 1]]);
            if u == 0 {
                break;
            }
            self.push(if hash && u == u16::from(b'\\') { u16::from(b'#') } else { u });
        }
    }
    /// The model part of the instance id (`ABC1234`).
    fn model(&mut self, b: &[u8; md::SIZE]) {
        let mut part = 0;
        for i in 0..128 {
            let u = u16::from_le_bytes([b[md::INSTANCE + 2 * i], b[md::INSTANCE + 2 * i + 1]]);
            if u == 0 {
                break;
            }
            if u == u16::from(b'\\') {
                part += 1;
            } else if part == 1 {
                self.push(u);
            }
        }
    }
    fn units(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// The interface's device path.
fn device_path(b: &[u8; md::SIZE]) -> Text {
    let mut t = Text::new();
    t.str("\\\\?\\");
    t.instance(b, true);
    t.push(u16::from(b'#'));
    t.str(md::INTERFACE_GUID);
    t
}

fn write_units(at: u64, s: &[u16]) {
    let p = GuestPtr::<u16>::new(at);
    for (i, &u) in s.iter().enumerate() {
        p.add(i).write(u);
    }
    p.add(s.len()).write(0);
}

/// Fill an `SP_DEVINFO_DATA` for device `index` (its `cbSize` checked by
/// the caller).
fn fill_devinfo(at: u64, index: u64) {
    let d = GuestPtr::<DevinfoData>::new(at);
    field!(d, DevinfoData.class_guid).write(MONITOR_CLASS);
    field!(d, DevinfoData.dev_inst).write(index as u32 + 1);
    field!(d, DevinfoData.reserved).write(0);
}

/// The device `SP_DEVINFO_DATA` names in a set: its index and record.
fn device_of(set: Set, data: u64) -> Result<(u64, [u8; md::SIZE]), u32> {
    if data == 0 || ptr::read_u32(data) != DEVINFO_DATA_SIZE {
        return Err(ERROR_INVALID_USER_BUFFER);
    }
    let inst = field!(GuestPtr::<DevinfoData>::new(data), DevinfoData.dev_inst).read();
    if set != Set::Monitors || inst == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let index = u64::from(inst - 1);
    monitor(index).map(|b| (index, b)).ok_or(ERROR_INVALID_PARAMETER)
}

/// `HDEVINFO SetupDiGetClassDevsW(const GUID *ClassGuid, PCWSTR
/// Enumerator, HWND hwndParent, DWORD Flags)`: the monitors for the
/// monitor interface or setup class or all classes, else an empty set.
/// Unknown flags are `ERROR_INVALID_FLAGS`; no class without
/// `DIGCF_ALLCLASSES` (or with `DIGCF_DEVICEINTERFACE`, an interface class)
/// is `ERROR_INVALID_PARAMETER` (Learn: ClassGuid is required then).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetClassDevsW(class: u64, _enumerator: u64, _parent: u64, flags: u32) -> u64 {
    if flags & !DIGCF_ALL != 0 {
        return fail(ERROR_INVALID_FLAGS, INVALID_HANDLE_VALUE);
    }
    if class == 0 && flags & (DIGCF_ALLCLASSES | DIGCF_DEVICEINTERFACE) == 0 {
        return fail(ERROR_INVALID_PARAMETER, INVALID_HANDLE_VALUE);
    }
    let holds = if flags & DIGCF_ALLCLASSES != 0 {
        Set::Monitors
    } else {
        let want = if flags & DIGCF_DEVICEINTERFACE != 0 { MONITOR_INTERFACE } else { MONITOR_CLASS };
        if class != 0 && read_guid(class) == want { Set::Monitors } else { Set::Empty }
    };
    let mut live = LIVE.lock();
    let Some(i) = live.iter().position(|&l| l == Set::Free) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY, INVALID_HANDLE_VALUE);
    };
    live[i] = holds;
    (&raw const MARKERS[i]) as u64
}

/// `BOOL SetupDiDestroyDeviceInfoList(HDEVINFO DeviceInfoSet)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiDestroyDeviceInfoList(set: u64) -> u32 {
    let Some((i, _)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    LIVE.lock()[i] = Set::Free;
    1
}

/// `BOOL SetupDiEnumDeviceInterfaces(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, const GUID *InterfaceClassGuid, DWORD
/// MemberIndex, PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData)`: each
/// monitor's interface (one per monitor; with a device, that device's
/// only). A `cbSize` that is not the structure's is
/// `ERROR_INVALID_USER_BUFFER` (inferred order: the handle first).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInterfaces(set: u64, device: u64, class: u64, index: u32, data: u64) -> u32 {
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    if class == 0 {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    if data == 0 || ptr::read_u32(data) != INTERFACE_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    if holds != Set::Monitors || read_guid(class) != MONITOR_INTERFACE {
        return fail(ERROR_NO_MORE_ITEMS, 0);
    }
    let which = if device == 0 {
        u64::from(index)
    } else {
        match device_of(holds, device) {
            Ok((i, _)) if index == 0 => i,
            Ok(_) => return fail(ERROR_NO_MORE_ITEMS, 0),
            Err(e) => return fail(e, 0),
        }
    };
    if monitor(which).is_none() {
        return fail(ERROR_NO_MORE_ITEMS, 0);
    }
    let d = GuestPtr::<InterfaceData>::new(data);
    field!(d, InterfaceData.interface_class_guid).write(MONITOR_INTERFACE);
    field!(d, InterfaceData.flags).write(SPINT_ACTIVE);
    field!(d, InterfaceData.reserved).write(which + 1);
    1
}

/// `BOOL SetupDiGetDeviceInterfaceDetailW(HDEVINFO DeviceInfoSet,
/// PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData,
/// PSP_DEVICE_INTERFACE_DETAIL_DATA_W DeviceInterfaceDetailData, DWORD
/// DeviceInterfaceDetailDataSize, PDWORD RequiredSize, PSP_DEVINFO_DATA
/// DeviceInfoData)`: the interface's device path and its device.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInterfaceDetailW(
    set: u64,
    data: u64,
    detail: u64,
    size: u32,
    required: u64,
    device: u64,
) -> u32 {
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    if data == 0 || ptr::read_u32(data) != INTERFACE_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    let which = field!(GuestPtr::<InterfaceData>::new(data), InterfaceData.reserved).read();
    let record = if holds == Set::Monitors && which != 0 { monitor(which - 1) } else { None };
    let Some(b) = record else { return fail(ERROR_INVALID_PARAMETER, 0) };
    if detail == 0 && size != 0 {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    if detail != 0 && ptr::read_u32(detail) != DETAIL_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    if device != 0 && ptr::read_u32(device) != DEVINFO_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    let path = device_path(&b);
    let need = 4 + 2 * (path.len as u32 + 1);
    if required != 0 {
        ptr::write_u32(required, need);
    }
    if device != 0 {
        fill_devinfo(device, which - 1);
    }
    if detail == 0 || size < need {
        return fail(ERROR_INSUFFICIENT_BUFFER, 0);
    }
    write_units(detail + 4, path.units());
    1
}

/// `HKEY SetupDiOpenDevRegKey(HDEVINFO DeviceInfoSet, PSP_DEVINFO_DATA
/// DeviceInfoData, DWORD Scope, DWORD HwProfile, DWORD KeyType, REGSAM
/// samDesired)`: the device's hardware key, `Device Parameters` below its
/// `Enum` key, opened with `samDesired`; `INVALID_HANDLE_VALUE` on a
/// failure.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiOpenDevRegKey(
    set: u64,
    device: u64,
    scope: u32,
    _profile: u32,
    kind: u32,
    access: u32,
) -> u64 {
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, INVALID_HANDLE_VALUE) };
    if !matches!(scope, DICS_FLAG_GLOBAL | DICS_FLAG_CONFIGSPECIFIC)
        || !matches!(kind, DIREG_DEV | DIREG_DRV | DIREG_BOTH)
    {
        return fail(ERROR_INVALID_FLAGS, INVALID_HANDLE_VALUE);
    }
    let b = match device_of(holds, device) {
        Ok((_, b)) => b,
        Err(e) => return fail(e, INVALID_HANDLE_VALUE),
    };
    if kind != DIREG_DEV {
        return fail(ERROR_KEY_DOES_NOT_EXIST, INVALID_HANDLE_VALUE);
    }
    let mut name = Text::new();
    name.str("\\REGISTRY\\MACHINE\\SYSTEM\\CurrentControlSet\\Enum\\");
    name.instance(&b, false);
    name.str("\\Device Parameters");
    let mut us = UnicodeString::counted(BuffPtr::new(name.units.as_ptr() as u64), name.len);
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    let mut h = 0u64;
    let s = imports::NtOpenKey(ptr::addr_of(&mut h), access, ptr::addr_of(&mut oa));
    if s != 0 {
        return fail(ERROR_KEY_DOES_NOT_EXIST, INVALID_HANDLE_VALUE);
    }
    h
}

/// `HDEVINFO SetupDiGetClassDevsA(const GUID *ClassGuid, PCSTR Enumerator,
/// HWND hwndParent, DWORD Flags)` (D800): the W form; the enumerator is
/// not read (every device here is the `DISPLAY` enumerator's).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetClassDevsA(class: u64, enumerator: u64, parent: u64, flags: u32) -> u64 {
    SetupDiGetClassDevsW(class, enumerator, parent, flags)
}

/// `BOOL SetupDiEnumDeviceInfo(HDEVINFO DeviceInfoSet, DWORD MemberIndex,
/// PSP_DEVINFO_DATA DeviceInfoData)`: each monitor, then
/// `ERROR_NO_MORE_ITEMS` (Learn's end of the enumeration). A `cbSize` that
/// is not the structure's is `ERROR_INVALID_USER_BUFFER` (inferred, as
/// `SetupDiEnumDeviceInterfaces`).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInfo(set: u64, index: u32, data: u64) -> u32 {
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    if data == 0 || ptr::read_u32(data) != DEVINFO_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    if holds != Set::Monitors || monitor(u64::from(index)).is_none() {
        return fail(ERROR_NO_MORE_ITEMS, 0);
    }
    fill_devinfo(data, u64::from(index));
    1
}

/// `SPDRP_*` this DLL answers for a monitor.
const SPDRP_DEVICEDESC: u32 = 0;
const SPDRP_HARDWAREID: u32 = 1;
const SPDRP_COMPATIBLEIDS: u32 = 2;
const SPDRP_CLASS: u32 = 7;
const SPDRP_CLASSGUID: u32 = 8;
const SPDRP_MFG: u32 = 0xB;
const REG_SZ: u32 = 1;
const REG_MULTI_SZ: u32 = 7;

/// A monitor's registry property: its type and text (a `REG_MULTI_SZ`'s
/// one string; its second NUL is added when written).
fn property(b: &[u8; md::SIZE], property: u32) -> Option<(u32, Text)> {
    let mut t = Text::new();
    let edid = u32::from_le_bytes([b[md::FLAGS], b[md::FLAGS + 1], b[md::FLAGS + 2], b[md::FLAGS + 3]])
        & md::EDID_IDS_VALID
        != 0;
    let ty = match property {
        SPDRP_DEVICEDESC => {
            t.str(if edid { "Generic PnP Monitor" } else { "Generic Non-PnP Monitor" });
            REG_SZ
        }
        SPDRP_HARDWAREID => {
            t.str("MONITOR\\");
            t.model(b);
            REG_MULTI_SZ
        }
        SPDRP_COMPATIBLEIDS => {
            t.str("*PNP09FF");
            REG_MULTI_SZ
        }
        SPDRP_CLASS => {
            t.str("Monitor");
            REG_SZ
        }
        SPDRP_CLASSGUID => {
            t.str(MONITOR_CLASS_TEXT);
            REG_SZ
        }
        SPDRP_MFG => {
            t.str("(Standard monitor types)");
            REG_SZ
        }
        _ => return None,
    };
    Some((ty, t))
}

/// `SetupDiGetDeviceRegistryPropertyA/W`'s body; `wide` for W. The API's
/// seven parameters and the flag.
#[allow(clippy::too_many_arguments)]
fn registry_property(
    set: u64,
    device: u64,
    prop: u32,
    kind: u64,
    buffer: u64,
    size: u32,
    required: u64,
    wide: bool,
) -> u32 {
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    let b = match device_of(holds, device) {
        Ok((_, b)) => b,
        Err(e) => return fail(e, 0),
    };
    let Some((ty, t)) = property(&b, prop) else { return fail(ERROR_INVALID_DATA, 0) };
    let units = t.len + if ty == REG_MULTI_SZ { 2 } else { 1 };
    let need = (units * if wide { 2 } else { 1 }) as u32;
    if kind != 0 {
        ptr::write_u32(kind, ty);
    }
    if required != 0 {
        ptr::write_u32(required, need);
    }
    if buffer == 0 || size < need {
        return fail(ERROR_INSUFFICIENT_BUFFER, 0);
    }
    for (i, &u) in t.units().iter().chain(core::iter::repeat_n(&0u16, units - t.len)).enumerate() {
        if wide {
            GuestPtr::<u16>::new(buffer).add(i).write(u);
        } else {
            GuestPtr::<u8>::new(buffer).add(i).write(u as u8);
        }
    }
    1
}

/// `BOOL SetupDiGetDeviceRegistryPropertyA(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, DWORD Property, PDWORD
/// PropertyRegDataType, PBYTE PropertyBuffer, DWORD PropertyBufferSize,
/// PDWORD RequiredSize)` (D800).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceRegistryPropertyA(
    set: u64,
    device: u64,
    property: u32,
    kind: u64,
    buffer: u64,
    size: u32,
    required: u64,
) -> u32 {
    registry_property(set, device, property, kind, buffer, size, required, false)
}

/// `BOOL SetupDiGetDeviceRegistryPropertyW(...)` (D800): as the A form, in
/// UTF-16.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceRegistryPropertyW(
    set: u64,
    device: u64,
    property: u32,
    kind: u64,
    buffer: u64,
    size: u32,
    required: u64,
) -> u32 {
    registry_property(set, device, property, kind, buffer, size, required, true)
}

/// `BOOL SetupDiGetDeviceInstanceIdW(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, PWSTR DeviceInstanceId, DWORD
/// DeviceInstanceIdSize, PDWORD RequiredSize)` (D800): the device's
/// instance id; the size in characters, its NUL counted.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInstanceIdW(set: u64, device: u64, id: u64, size: u32, required: u64) -> u32 {
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    let b = match device_of(holds, device) {
        Ok((_, b)) => b,
        Err(e) => return fail(e, 0),
    };
    let mut t = Text::new();
    t.instance(&b, false);
    let need = t.len as u32 + 1;
    if required != 0 {
        ptr::write_u32(required, need);
    }
    if id == 0 || size < need {
        return fail(ERROR_INSUFFICIENT_BUFFER, 0);
    }
    write_units(id, t.units());
    1
}
