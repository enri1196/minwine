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
//! D942 (M11): the host's HID collections are devices too. A set of HID
//! interfaces (`GUID_DEVINTERFACE_HID` with `DIGCF_DEVICEINTERFACE`), of the
//! HID setup class (`GUID_DEVCLASS_HIDCLASS`) or of all classes holds one
//! device per collection, from the NT layer's `MinwineHidDevice` records,
//! after the monitors in a set of all classes. Their interface path,
//! instance id and hardware ids are the record's (Windows' forms, inferred
//! from published device listings); their description follows the
//! collection's usage, their class is `HIDClass` and their manufacturer
//! `(Standard system devices)` (inferred likewise); they have no
//! compatible ids and no hardware key here. `CM_Get_Device_IDW` gives their
//! instance ids; cfgmgr32's id lists and `CM_Locate_DevNodeW` still list
//! the monitors only (D909).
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
//! M11 (D800): a target program lists `GUID_DEVINTERFACE_MONITOR`
//! devices through the ANSI `SetupDiGetClassDevsA` (flags `DIGCF_PRESENT |
//! DIGCF_DEVICEINTERFACE`) and `SetupDiEnumDeviceInfo`, then asks each
//! device for registry properties and its instance id: the same devices.

#![no_std]
#![allow(non_snake_case)]

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use nt_types::abi::{BuffPtr, ObjectAttributes, UnicodeString};
use nt_types::hid::{self as hidt, record as hr};
use nt_types::window::{self as op, monitor_device as md};
use nt_types::{NtStatus, RawCall, Sysno};
use nt_types::{Ptr, SPtr};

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
    #[layout(size = 32, x86 = 28, no_padding)]
    /// `SP_DEVICE_INTERFACE_DATA` on x64; `Reserved` holds the device's
    /// index + 1. The program's memory: reached through a `GuestPtr` only.
    #[repr(C)]
    struct InterfaceData {
        cb_size: u32 = 0 | 0,
        interface_class_guid: [u8; 16] = 4 | 4,
        flags: u32 = 20 | 20,
        reserved: Ptr = 24 | 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, x86 = 28, no_padding)]
    /// `SP_DEVINFO_DATA` on x64; `DevInst` is the device's index + 1.
    #[repr(C)]
    struct DevinfoData {
        cb_size: u32 = 0 | 0,
        class_guid: [u8; 16] = 4 | 4,
        dev_inst: u32 = 20 | 20,
        reserved: Ptr = 24 | 24,
    }
}

/// `sizeof(SP_DEVICE_INTERFACE_DATA)`.
const INTERFACE_DATA_SIZE: u32 = size_of::<InterfaceData>() as u32;
/// `sizeof(SP_DEVINFO_DATA)`.
const DEVINFO_DATA_SIZE: u32 = size_of::<DevinfoData>() as u32;
/// `sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W)` on x64: `cbSize` and one
/// unit of `DevicePath` at 4, padded; 6 on x86, where `setupapi.h` packs
/// it (`pshpack1.h`).
const DETAIL_DATA_SIZE: u32 = nt_types::pick(8, 6) as u32;
/// `sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_A)`: one byte of the path, packed
/// likewise.
const DETAIL_DATA_SIZE_A: u32 = nt_types::pick(8, 5) as u32;

/// `GUID_DEVINTERFACE_MONITOR` and `GUID_DEVCLASS_MONITOR`, as stored.
const MONITOR_INTERFACE: [u8; 16] = guid(0xe6f0_7b5f, 0xee97, 0x4a90, [0xb0, 0x76, 0x33, 0xf5, 0x7b, 0xf4, 0xea, 0xa7]);
const MONITOR_CLASS: [u8; 16] = guid(0x4d36_e96e, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18]);
const MONITOR_CLASS_TEXT: &str = "{4d36e96e-e325-11ce-bfc1-08002be10318}";

/// The device node number of HID collection 0 (D942); monitor `i` is
/// `i + 1`, the root [`ROOT_DEVINST`]. This DLL's own numbering (inferred:
/// device node numbers are opaque).
const HID_DEVINST: u32 = 0x0002_0000;

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}

const SETS: usize = 64;

/// What a set holds: a live bit and a bit per device kind.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Set(u8);

impl Set {
    const FREE: Set = Set(0);
    const EMPTY: Set = Set(1);
    const MONITORS: Set = Set(1 | 2);
    const HIDS: Set = Set(1 | 4);
    fn monitors(self) -> bool {
        self.0 & 2 != 0
    }
    fn hids(self) -> bool {
        self.0 & 4 != 0
    }
    /// Both sets' devices.
    fn with(self, o: Set) -> Set {
        Set(self.0 | o.0)
    }
    /// The devices both sets hold.
    fn only(self, o: Set) -> Set {
        Set(self.0 & o.0)
    }
}

/// The live sets: a set's handle is the address of its marker.
static MARKERS: [u64; SETS] = [0; SETS];
static LIVE: SpinLock<[Set; SETS]> = SpinLock::new([Set::FREE; SETS]);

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
    (s != Set::FREE).then_some((i, s))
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

/// HID collection `index`'s record (D942), from the NT layer; index 0
/// lists the host's collections again.
fn hid(index: u64) -> Option<[u8; hr::SIZE]> {
    let mut b = [0u8; hr::SIZE];
    let status =
        ptr::gate_call(&RawCall::new(Sysno::MinwineHidDevice, &[index, b.as_mut_ptr() as u64, hr::SIZE as u64]));
    (status == NtStatus::SUCCESS).then_some(b)
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

/// A device of a set, with its device node number: a monitor (D825) or a
/// HID collection (D942). On the stack only (no heap in this DLL), so the
/// size difference is fine.
#[allow(clippy::large_enum_variant)]
enum Dev {
    Monitor(u32, [u8; md::SIZE]),
    Hid(u32, [u8; hr::SIZE]),
}

impl Dev {
    fn inst(&self) -> u32 {
        match self {
            Dev::Monitor(i, _) | Dev::Hid(i, _) => *i,
        }
    }
    fn in_set(&self, set: Set) -> bool {
        match self {
            Dev::Monitor(..) => set.monitors(),
            Dev::Hid(..) => set.hids(),
        }
    }
    /// Its setup class GUID, as stored.
    fn class(&self) -> [u8; 16] {
        match self {
            Dev::Monitor(..) => MONITOR_CLASS,
            Dev::Hid(..) => hidt::CLASS,
        }
    }
    /// Its interface's class GUID, as stored.
    fn interface(&self) -> [u8; 16] {
        match self {
            Dev::Monitor(..) => MONITOR_INTERFACE,
            Dev::Hid(..) => hidt::INTERFACE,
        }
    }
    fn instance_id(&self) -> Text {
        let mut t = Text::new();
        match self {
            Dev::Monitor(_, b) => t.instance(b, false),
            Dev::Hid(_, b) => t.record(b, hr::INSTANCE, hr::INSTANCE_UNITS, false),
        }
        t
    }
    /// Its interface's device path.
    fn path(&self) -> Text {
        match self {
            Dev::Monitor(_, b) => device_path(b),
            Dev::Hid(_, b) => {
                let mut t = Text::new();
                t.record(b, hr::PATH, hr::PATH_UNITS, false);
                t
            }
        }
    }
}

/// The device whose node number is `inst`.
fn dev(inst: u32) -> Option<Dev> {
    if inst >= HID_DEVINST {
        hid(u64::from(inst - HID_DEVINST)).map(|b| Dev::Hid(inst, b))
    } else if inst != 0 && inst < ROOT_DEVINST {
        monitor(u64::from(inst - 1)).map(|b| Dev::Monitor(inst, b))
    } else {
        None
    }
}

/// The `n`th device of a set: its monitors, then its HID collections.
fn nth(set: Set, n: u64) -> Option<Dev> {
    let mut n = n;
    if set.monitors() {
        if let Some(b) = monitor(n) {
            return Some(Dev::Monitor(n as u32 + 1, b));
        }
        n -= (0..n).take_while(|&i| monitor(i).is_some()).count() as u64;
    }
    if set.hids() && n < u64::from(u32::MAX - HID_DEVINST) {
        return hid(n).map(|b| Dev::Hid(HID_DEVINST + n as u32, b));
    }
    None
}

/// The longest device instance id (`MAX_DEVICE_ID_LEN`).
const MAX_DEVICE_ID_LEN: usize = 200;

/// A UTF-16 text of at most 511 units (a HID record's hardware ids are the
/// longest).
struct Text {
    units: [u16; 512],
    len: usize,
}

impl Text {
    fn new() -> Text {
        Text { units: [0; 512], len: 0 }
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
    /// A HID record's string at `at`, of at most `units`; a `MULTI_SZ`'s
    /// strings when `multi`, NUL-separated (the final NUL is added when
    /// written).
    fn record(&mut self, b: &[u8; hr::SIZE], at: usize, units: usize, multi: bool) {
        let mut prev = 1u16;
        for i in 0..units {
            let u = u16_at(b, at + 2 * i);
            if u == 0 && (!multi || prev == 0) {
                break;
            }
            if u != 0 || prev != 0 {
                self.push(u);
            }
            prev = u;
        }
        // A MULTI_SZ's last string's NUL is the one added when written.
        if multi && self.len > 0 && self.units[self.len - 1] == 0 {
            self.len -= 1;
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

/// `s` and its NUL at `at`: UTF-16, or for an A function a byte each (every
/// text here is ASCII).
fn write_text(at: u64, s: &[u16], wide: bool) {
    if wide {
        return write_units(at, s);
    }
    let p = GuestPtr::<u8>::new(at);
    for (i, &u) in s.iter().chain(&[0]).enumerate() {
        p.add(i).write(u as u8);
    }
}

fn write_units(at: u64, s: &[u16]) {
    let p = GuestPtr::<u16>::new(at);
    for (i, &u) in s.iter().enumerate() {
        p.add(i).write(u);
    }
    p.add(s.len()).write(0);
}

/// Fill an `SP_DEVINFO_DATA` for device `dev` (its `cbSize` checked by
/// the caller).
fn fill_devinfo(at: u64, dev: &Dev) {
    let d = GuestPtr::<DevinfoData>::new(at);
    field!(d, DevinfoData.class_guid).write(dev.class());
    field!(d, DevinfoData.dev_inst).write(dev.inst());
    field!(d, DevinfoData.reserved).write(0);
}

/// The device `SP_DEVINFO_DATA` names in a set.
fn device_of(set: Set, data: u64) -> Result<Dev, u32> {
    if data == 0 || ptr::read_u32(data) != DEVINFO_DATA_SIZE {
        return Err(ERROR_INVALID_USER_BUFFER);
    }
    let inst = field!(GuestPtr::<DevinfoData>::new(data), DevinfoData.dev_inst).read();
    dev(inst).filter(|d| d.in_set(set)).ok_or(ERROR_INVALID_PARAMETER)
}

/// `HDEVINFO SetupDiGetClassDevsW(const GUID *ClassGuid, PCWSTR
/// Enumerator, HWND hwndParent, DWORD Flags)`: the monitors for the
/// monitor interface or setup class, the HID collections for the HID
/// interface or setup class (D942), both for all classes, else an empty
/// set.
/// Unknown flags are `ERROR_INVALID_FLAGS`; no class without
/// `DIGCF_ALLCLASSES` (or with `DIGCF_DEVICEINTERFACE`, an interface class)
/// is `ERROR_INVALID_PARAMETER` (Learn: ClassGuid is required then).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetClassDevsW(class: Ptr, _enumerator: Ptr, _parent: Ptr, flags: u32) -> u64 {
    let class = nt_types::wide(class);
    if flags & !DIGCF_ALL != 0 {
        return fail(ERROR_INVALID_FLAGS, INVALID_HANDLE_VALUE);
    }
    if class == 0 && flags & (DIGCF_ALLCLASSES | DIGCF_DEVICEINTERFACE) == 0 {
        return fail(ERROR_INVALID_PARAMETER, INVALID_HANDLE_VALUE);
    }
    let holds = if flags & DIGCF_ALLCLASSES != 0 {
        Set::MONITORS.with(Set::HIDS)
    } else if class == 0 {
        Set::EMPTY
    } else {
        let (monitors, hids) = if flags & DIGCF_DEVICEINTERFACE != 0 {
            (MONITOR_INTERFACE, hidt::INTERFACE)
        } else {
            (MONITOR_CLASS, hidt::CLASS)
        };
        let g = read_guid(class);
        if g == monitors {
            Set::MONITORS
        } else if g == hids {
            Set::HIDS
        } else {
            Set::EMPTY
        }
    };
    let mut live = LIVE.lock();
    let Some(i) = live.iter().position(|&l| l == Set::FREE) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY, INVALID_HANDLE_VALUE);
    };
    live[i] = holds;
    (&raw const MARKERS[i]) as u64
}

/// `BOOL SetupDiDestroyDeviceInfoList(HDEVINFO DeviceInfoSet)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiDestroyDeviceInfoList(set: Ptr) -> u32 {
    let set = nt_types::wide(set);
    let Some((i, _)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    LIVE.lock()[i] = Set::FREE;
    1
}

/// `BOOL SetupDiEnumDeviceInterfaces(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, const GUID *InterfaceClassGuid, DWORD
/// MemberIndex, PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData)`: each
/// monitor's or HID collection's interface of that class (one per device;
/// with a device, that device's only). A `cbSize` that is not the structure's is
/// `ERROR_INVALID_USER_BUFFER` (inferred order: the handle first).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInterfaces(set: Ptr, device: Ptr, class: Ptr, index: u32, data: Ptr) -> u32 {
    let set = nt_types::wide(set);
    let device = nt_types::wide(device);
    let class = nt_types::wide(class);
    let data = nt_types::wide(data);
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    if class == 0 {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    if data == 0 || ptr::read_u32(data) != INTERFACE_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    let want = read_guid(class);
    let kind = if want == MONITOR_INTERFACE {
        Set::MONITORS
    } else if want == hidt::INTERFACE {
        Set::HIDS
    } else {
        Set::EMPTY
    };
    let found = if device == 0 {
        nth(holds.only(kind), u64::from(index))
    } else {
        match device_of(holds, device) {
            Ok(d) if index == 0 && d.in_set(kind) => Some(d),
            Ok(_) => None,
            Err(e) => return fail(e, 0),
        }
    };
    let Some(dev) = found else { return fail(ERROR_NO_MORE_ITEMS, 0) };
    let d = GuestPtr::<InterfaceData>::new(data);
    field!(d, InterfaceData.interface_class_guid).write(dev.interface());
    field!(d, InterfaceData.flags).write(SPINT_ACTIVE);
    field!(d, InterfaceData.reserved).write(nt_types::narrow(u64::from(dev.inst())));
    1
}

/// `BOOL SetupDiGetDeviceInterfaceDetailW(HDEVINFO DeviceInfoSet,
/// PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData,
/// PSP_DEVICE_INTERFACE_DETAIL_DATA_W DeviceInterfaceDetailData, DWORD
/// DeviceInterfaceDetailDataSize, PDWORD RequiredSize, PSP_DEVINFO_DATA
/// DeviceInfoData)`: the interface's device path and its device.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInterfaceDetailW(
    set: Ptr,
    data: Ptr,
    detail: Ptr,
    size: u32,
    required: Ptr,
    device: Ptr,
) -> u32 {
    interface_detail(set, data, detail, size, required, device, true)
}

/// `BOOL SetupDiGetDeviceInterfaceDetailA(...)` (D1230): the W form with the
/// path in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInterfaceDetailA(
    set: Ptr,
    data: Ptr,
    detail: Ptr,
    size: u32,
    required: Ptr,
    device: Ptr,
) -> u32 {
    interface_detail(set, data, detail, size, required, device, false)
}

/// `SetupDiGetDeviceInterfaceDetailA/W`'s body; `wide` for W.
fn interface_detail(set: Ptr, data: Ptr, detail: Ptr, size: u32, required: Ptr, device: Ptr, wide: bool) -> u32 {
    let set = nt_types::wide(set);
    let data = nt_types::wide(data);
    let detail = nt_types::wide(detail);
    let required = nt_types::wide(required);
    let device = nt_types::wide(device);
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    if data == 0 || ptr::read_u32(data) != INTERFACE_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    let which = field!(GuestPtr::<InterfaceData>::new(data), InterfaceData.reserved).read();
    let which = nt_types::wide(which);
    let found = u32::try_from(which).ok().and_then(dev).filter(|d| d.in_set(holds));
    let Some(dev) = found else { return fail(ERROR_INVALID_PARAMETER, 0) };
    if detail == 0 && size != 0 {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    if detail != 0 && ptr::read_u32(detail) != if wide { DETAIL_DATA_SIZE } else { DETAIL_DATA_SIZE_A } {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    if device != 0 && ptr::read_u32(device) != DEVINFO_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    let path = dev.path();
    let need = 4 + if wide { 2 } else { 1 } * (path.len as u32 + 1);
    if required != 0 {
        ptr::write_u32(required, need);
    }
    if device != 0 {
        fill_devinfo(device, &dev);
    }
    if detail == 0 || size < need {
        return fail(ERROR_INSUFFICIENT_BUFFER, 0);
    }
    write_text(detail + 4, path.units(), wide);
    1
}

/// `HKEY SetupDiOpenDevRegKey(HDEVINFO DeviceInfoSet, PSP_DEVINFO_DATA
/// DeviceInfoData, DWORD Scope, DWORD HwProfile, DWORD KeyType, REGSAM
/// samDesired)`: the device's hardware key, `Device Parameters` below its
/// `Enum` key, opened with `samDesired`; `INVALID_HANDLE_VALUE` on a
/// failure.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiOpenDevRegKey(
    set: Ptr,
    device: Ptr,
    scope: u32,
    _profile: u32,
    kind: u32,
    access: u32,
) -> u64 {
    let set = nt_types::wide(set);
    let device = nt_types::wide(device);
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, INVALID_HANDLE_VALUE) };
    if !matches!(scope, DICS_FLAG_GLOBAL | DICS_FLAG_CONFIGSPECIFIC)
        || !matches!(kind, DIREG_DEV | DIREG_DRV | DIREG_BOTH)
    {
        return fail(ERROR_INVALID_FLAGS, INVALID_HANDLE_VALUE);
    }
    let dev = match device_of(holds, device) {
        Ok(d) => d,
        Err(e) => return fail(e, INVALID_HANDLE_VALUE),
    };
    if kind != DIREG_DEV {
        return fail(ERROR_KEY_DOES_NOT_EXIST, INVALID_HANDLE_VALUE);
    }
    let mut name = Text::new();
    name.str("\\REGISTRY\\MACHINE\\SYSTEM\\CurrentControlSet\\Enum\\");
    for &u in dev.instance_id().units() {
        name.push(u);
    }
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
pub extern "system" fn SetupDiGetClassDevsA(class: Ptr, enumerator: Ptr, parent: Ptr, flags: u32) -> u64 {
    SetupDiGetClassDevsW(class, enumerator, parent, flags)
}

/// `BOOL SetupDiEnumDeviceInfo(HDEVINFO DeviceInfoSet, DWORD MemberIndex,
/// PSP_DEVINFO_DATA DeviceInfoData)`: each monitor, then each HID
/// collection (D942), then
/// `ERROR_NO_MORE_ITEMS` (Learn's end of the enumeration). A `cbSize` that
/// is not the structure's is `ERROR_INVALID_USER_BUFFER` (inferred, as
/// `SetupDiEnumDeviceInterfaces`).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInfo(set: Ptr, index: u32, data: Ptr) -> u32 {
    let set = nt_types::wide(set);
    let data = nt_types::wide(data);
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    if data == 0 || ptr::read_u32(data) != DEVINFO_DATA_SIZE {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    let Some(dev) = nth(holds, u64::from(index)) else { return fail(ERROR_NO_MORE_ITEMS, 0) };
    fill_devinfo(data, &dev);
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

/// A device's registry property: its type and text (a `REG_MULTI_SZ`'s
/// strings, NUL-separated; its final NULs are added when written).
fn property(dev: &Dev, property: u32) -> Option<(u32, Text)> {
    match dev {
        Dev::Monitor(_, b) => monitor_property(b, property),
        Dev::Hid(_, b) => hid_property(b, property),
    }
}

/// The description Windows' `input.inf` gives a HID collection of this
/// usage (inferred from published device listings, D942).
fn hid_description(page: u16, usage: u16) -> &'static str {
    match (page, usage) {
        (0x01, 0x02) => "HID-compliant mouse",
        (0x01, 0x04) | (0x01, 0x05) => "HID-compliant game controller",
        (0x01, 0x06) | (0x01, 0x07) => "HID Keyboard Device",
        (0x01, 0x80) => "HID-compliant system controller",
        (0x0C, 0x01) => "HID-compliant consumer control device",
        (0xFF00..=0xFFFF, _) => "HID-compliant vendor-defined device",
        _ => "HID-compliant device",
    }
}

/// A HID collection's registry property (D942): the record's ids; the
/// rest inferred from published device listings. No compatible ids is
/// `None` (`ERROR_INVALID_DATA`, inferred).
fn hid_property(b: &[u8; hr::SIZE], property: u32) -> Option<(u32, Text)> {
    let mut t = Text::new();
    let ty = match property {
        SPDRP_DEVICEDESC => {
            t.str(hid_description(u16_at(b, hr::USAGE_PAGE), u16_at(b, hr::USAGE)));
            REG_SZ
        }
        SPDRP_HARDWAREID => {
            t.record(b, hr::HARDWARE_IDS, hr::HARDWARE_IDS_UNITS, true);
            REG_MULTI_SZ
        }
        SPDRP_COMPATIBLEIDS => {
            t.record(b, hr::COMPATIBLE_IDS, hr::COMPATIBLE_IDS_UNITS, true);
            if t.len == 0 {
                return None;
            }
            REG_MULTI_SZ
        }
        SPDRP_CLASS => {
            t.str("HIDClass");
            REG_SZ
        }
        SPDRP_CLASSGUID => {
            t.str(hidt::CLASS_GUID);
            REG_SZ
        }
        SPDRP_MFG => {
            t.str("(Standard system devices)");
            REG_SZ
        }
        _ => return None,
    };
    Some((ty, t))
}

/// A monitor's registry property (D825).
fn monitor_property(b: &[u8; md::SIZE], property: u32) -> Option<(u32, Text)> {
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
    let dev = match device_of(holds, device) {
        Ok(d) => d,
        Err(e) => return fail(e, 0),
    };
    let Some((ty, t)) = property(&dev, prop) else { return fail(ERROR_INVALID_DATA, 0) };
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
    set: Ptr,
    device: Ptr,
    property: u32,
    kind: Ptr,
    buffer: Ptr,
    size: u32,
    required: Ptr,
) -> u32 {
    let set = nt_types::wide(set);
    let device = nt_types::wide(device);
    let kind = nt_types::wide(kind);
    let buffer = nt_types::wide(buffer);
    let required = nt_types::wide(required);
    registry_property(set, device, property, kind, buffer, size, required, false)
}

/// `BOOL SetupDiGetDeviceRegistryPropertyW(...)` (D800): as the A form, in
/// UTF-16.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceRegistryPropertyW(
    set: Ptr,
    device: Ptr,
    property: u32,
    kind: Ptr,
    buffer: Ptr,
    size: u32,
    required: Ptr,
) -> u32 {
    let set = nt_types::wide(set);
    let device = nt_types::wide(device);
    let kind = nt_types::wide(kind);
    let buffer = nt_types::wide(buffer);
    let required = nt_types::wide(required);
    registry_property(set, device, property, kind, buffer, size, required, true)
}

/// `BOOL SetupDiGetDeviceInstanceIdW(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, PWSTR DeviceInstanceId, DWORD
/// DeviceInstanceIdSize, PDWORD RequiredSize)` (D800): the device's
/// instance id; the size in characters, its NUL counted.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInstanceIdW(set: Ptr, device: Ptr, id: Ptr, size: u32, required: Ptr) -> u32 {
    let set = nt_types::wide(set);
    let device = nt_types::wide(device);
    let id = nt_types::wide(id);
    let required = nt_types::wide(required);
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    let t = match device_of(holds, device) {
        Ok(d) => d.instance_id(),
        Err(e) => return fail(e, 0),
    };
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

// ------------------------------------------------------------ D907

/// setupapi.h's `ERROR_INVALID_MACHINENAME`;
/// winerror.h's `ERROR_NOT_FOUND`.
const ERROR_INVALID_MACHINENAME: u32 = 0xE000_0220;
const ERROR_NOT_FOUND: u32 = 1168;

/// `HDEVINFO SetupDiGetClassDevsExW(const GUID *ClassGuid, PCWSTR
/// Enumerator, HWND hwndParent, DWORD Flags, HDEVINFO DeviceInfoSet, PCWSTR
/// MachineName, PVOID Reserved)` (D907): `SetupDiGetClassDevsW` on this
/// computer. With `DeviceInfoSet` the devices go into that set, whose handle
/// is returned (Learn); a handle that names no set is
/// `ERROR_INVALID_HANDLE` (inferred). A `MachineName` is
/// `ERROR_INVALID_MACHINENAME`: minwine has no remote computer (inferred
/// code; Learn: remote use is unsupported since Windows 8). A non-NULL
/// `Reserved` is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetupDiGetClassDevsExW(
    class: Ptr,
    enumerator: Ptr,
    parent: Ptr,
    flags: u32,
    existing: SPtr,
    machine: Ptr,
    reserved: Ptr,
) -> u64 {
    let existing = nt_types::wide_s(existing);
    let machine = nt_types::wide(machine);
    let reserved = nt_types::wide(reserved);
    if reserved != 0 {
        return fail(ERROR_INVALID_PARAMETER, INVALID_HANDLE_VALUE);
    }
    if machine != 0 && ptr::read_u16(machine) != 0 {
        return fail(ERROR_INVALID_MACHINENAME, INVALID_HANDLE_VALUE);
    }
    let into = if existing != 0 && existing != INVALID_HANDLE_VALUE {
        match set_of(existing) {
            Some((i, _)) => Some(i),
            None => return fail(ERROR_INVALID_HANDLE, INVALID_HANDLE_VALUE),
        }
    } else {
        None
    };
    let new = SetupDiGetClassDevsW(class, enumerator, parent, flags);
    let Some(i) = into else { return new };
    if new == INVALID_HANDLE_VALUE {
        return new;
    }
    // Merge: the existing set holds the devices of both.
    if let Some((j, holds)) = set_of(new) {
        let mut live = LIVE.lock();
        live[i] = live[i].with(holds);
        live[j] = Set::FREE;
    }
    existing
}

nt_types::abi_struct! {
    #[layout(size = 20, no_padding)]
    /// `DEVPROPKEY`: the format id and the property id.
    #[repr(C)]
    struct DevPropKey {
        fmtid: [u8; 16] = 0,
        pid: u32 = 16,
    }
}

/// `DEVPROPTYPE`s.
const DEVPROP_TYPE_GUID: u32 = 0x0D;
const DEVPROP_TYPE_STRING: u32 = 0x12;
const DEVPROP_TYPE_STRING_LIST: u32 = 0x2012;
/// `DEVPKEY_Device_*`'s format id and `DEVPKEY_Device_InstanceId`'s.
const DEVPKEY_DEVICE: [u8; 16] = guid(0xa45c_254e, 0xdf1c, 0x4efd, [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0]);
const DEVPKEY_INSTANCE: [u8; 16] = guid(0x78c3_4fc8, 0x104a, 0x4aca, [0x9e, 0xa4, 0x52, 0x4d, 0x52, 0x99, 0x6e, 0x57]);

/// The `SPDRP_*` a `DEVPKEY_Device_*` property id names (devpkey.h: the
/// property id is the `SPDRP_*` + 2 for these).
fn spdrp_of(pid: u32) -> Option<u32> {
    match pid {
        2 => Some(SPDRP_DEVICEDESC),
        3 => Some(SPDRP_HARDWAREID),
        4 => Some(SPDRP_COMPATIBLEIDS),
        9 => Some(SPDRP_CLASS),
        10 => Some(SPDRP_CLASSGUID),
        13 => Some(SPDRP_MFG),
        _ => None,
    }
}

/// `BOOL SetupDiGetDevicePropertyW(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, const DEVPROPKEY *PropertyKey,
/// DEVPROPTYPE *PropertyType, PBYTE PropertyBuffer, DWORD
/// PropertyBufferSize, PDWORD RequiredSize, DWORD Flags)` (D907): the
/// monitor properties `SetupDiGetDeviceRegistryPropertyW` gives, under
/// their `DEVPKEY_Device_*` keys (strings as `DEVPROP_TYPE_STRING`, the id
/// lists as `DEVPROP_TYPE_STRING_LIST`, the class GUID as
/// `DEVPROP_TYPE_GUID`), and `DEVPKEY_Device_InstanceId`. Another key is
/// `ERROR_NOT_FOUND` (Learn); flags other than 0 `ERROR_INVALID_FLAGS`,
/// a NULL key or type `ERROR_INVALID_USER_BUFFER` (Learn's errors; the
/// order of the checks is inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetupDiGetDevicePropertyW(
    set: Ptr,
    device: Ptr,
    key: SPtr,
    kind: Ptr,
    buffer: Ptr,
    size: u32,
    required: Ptr,
    flags: u32,
) -> u32 {
    let set = nt_types::wide(set);
    let device = nt_types::wide(device);
    let key = nt_types::wide_s(key);
    let kind = nt_types::wide(kind);
    let buffer = nt_types::wide(buffer);
    let required = nt_types::wide(required);
    let Some((_, holds)) = set_of(set) else { return fail(ERROR_INVALID_HANDLE, 0) };
    if flags != 0 {
        return fail(ERROR_INVALID_FLAGS, 0);
    }
    if key == 0 || kind == 0 || (buffer == 0 && size != 0) {
        return fail(ERROR_INVALID_USER_BUFFER, 0);
    }
    let dev = match device_of(holds, device) {
        Ok(d) => d,
        Err(e) => return fail(e, 0),
    };
    let (fmtid, pid) = (read_guid(key), field!(GuestPtr::<DevPropKey>::new(key), DevPropKey.pid).read());
    let (ty, t) = if fmtid == DEVPKEY_INSTANCE && pid == 256 {
        (DEVPROP_TYPE_STRING, dev.instance_id())
    } else {
        let p = if fmtid == DEVPKEY_DEVICE { spdrp_of(pid) } else { None };
        let Some((reg, t)) = p.and_then(|p| property(&dev, p)) else { return fail(ERROR_NOT_FOUND, 0) };
        if p == Some(SPDRP_CLASSGUID) {
            (DEVPROP_TYPE_GUID, t)
        } else {
            (if reg == REG_MULTI_SZ { DEVPROP_TYPE_STRING_LIST } else { DEVPROP_TYPE_STRING }, t)
        }
    };
    let need = match ty {
        DEVPROP_TYPE_GUID => 16,
        DEVPROP_TYPE_STRING_LIST => 2 * (t.len as u32 + 2),
        _ => 2 * (t.len as u32 + 1),
    };
    ptr::write_u32(kind, ty);
    if required != 0 {
        ptr::write_u32(required, need);
    }
    if buffer == 0 || size < need {
        return fail(ERROR_INSUFFICIENT_BUFFER, 0);
    }
    if ty == DEVPROP_TYPE_GUID {
        ptr::write_bytes(GuestPtr::new(buffer), &dev.class());
    } else {
        write_units(buffer, t.units());
        if ty == DEVPROP_TYPE_STRING_LIST {
            GuestPtr::<u16>::new(buffer).add(t.len + 1).write(0);
        }
    }
    1
}

/// `CONFIGRET`s.
const CR_SUCCESS: u32 = 0x00;
const CR_INVALID_POINTER: u32 = 0x03;
const CR_INVALID_FLAG: u32 = 0x04;
const CR_INVALID_DEVNODE: u32 = 0x05;
const CR_BUFFER_SMALL: u32 = 0x1A;

/// `CONFIGRET CM_Get_Device_IDW(DEVINST dnDevInst, PWSTR Buffer, ULONG
/// BufferLen, ULONG ulFlags)` (D907): the instance id of a device this
/// DLL's sets name (`SP_DEVINFO_DATA.DevInst`: a monitor or, D942, a HID
/// collection), as `SetupDiGetDeviceInstanceIdW` gives it. The length is in characters; an
/// id exactly `BufferLen` long is written without its NUL (Learn), a
/// longer one is `CR_BUFFER_SMALL` with nothing written (inferred). A
/// `DEVINST` that is no device is `CR_INVALID_DEVNODE`, a NULL buffer
/// `CR_INVALID_POINTER`, flags `CR_INVALID_FLAG` (Learn's codes, the
/// order inferred). cfgmgr32's own device nodes (its root, D770) are not
/// these (`limit devinst-namespaces`).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_IDW(inst: u32, buffer: Ptr, len: u32, flags: u32) -> u32 {
    device_id(inst, buffer, len, flags, true)
}

/// `CONFIGRET CM_Get_Device_IDA(...)` (D1230): the W form, in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_IDA(inst: u32, buffer: Ptr, len: u32, flags: u32) -> u32 {
    device_id(inst, buffer, len, flags, false)
}

/// `CM_Get_Device_IDA/W`'s body; `wide` for W.
fn device_id(inst: u32, buffer: Ptr, len: u32, flags: u32, wide: bool) -> u32 {
    let buffer = nt_types::wide(buffer);
    if buffer == 0 {
        return CR_INVALID_POINTER;
    }
    if flags != 0 {
        return CR_INVALID_FLAG;
    }
    let t = if inst == ROOT_DEVINST {
        // D909: the root `CM_Locate_DevNodeW` gives.
        let mut t = Text::new();
        t.str(ROOT_ID);
        t
    } else {
        let Some(d) = dev(inst) else { return CR_INVALID_DEVNODE };
        d.instance_id()
    };
    let n = t.len;
    if (len as usize) < n {
        return CR_BUFFER_SMALL;
    }
    if len as usize == n {
        // No room for the NUL.
        for (i, &u) in t.units().iter().enumerate() {
            if wide {
                GuestPtr::<u16>::new(buffer).add(i).write(u);
            } else {
                GuestPtr::<u8>::new(buffer).add(i).write(u as u8);
            }
        }
    } else {
        write_text(buffer, t.units(), wide);
    }
    CR_SUCCESS
}

// ------------------------------------------------------------ D909

const CR_NO_SUCH_DEVNODE: u32 = 0x0D;
const CR_INVALID_DEVICE_ID: u32 = 0x1E;

/// The root device node `CM_Locate_DevNodeW` gives for no id (D909), in
/// this DLL's device node numbering (monitor index + 1, D907); its value
/// is this DLL's own (inferred: device node numbers are opaque).
const ROOT_DEVINST: u32 = 0x0001_0000;
const ROOT_ID: &str = "HTREE\\ROOT\\0";

/// The most monitors listed.
const MAX_DEVICES: u64 = 64;

/// `CM_GETIDLIST_FILTER_*`.
const FILTER_ENUMERATOR: u32 = 0x01;
const FILTER_SERVICE: u32 = 0x02;
const FILTER_RELATIONS: u32 = 0x04 | 0x08 | 0x10 | 0x20 | 0x80;
const FILTER_PRESENT: u32 = 0x100;
const FILTER_CLASS: u32 = 0x200;
const FILTER_DONOTGENERATE: u32 = 0x1000_0040;
const FILTER_BITS: u32 = 0x1000_03FF;

fn upper(u: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&u) { u - 32 } else { u }
}

/// The NUL-terminated string at `at`, at most 200 units (longer is `None`).
fn read_text(at: u64) -> Option<Text> {
    let mut t = Text::new();
    let p = GuestPtr::<u16>::new(at);
    for i in 0..MAX_DEVICE_ID_LEN {
        let u = p.add(i).read();
        if u == 0 {
            return Some(t);
        }
        t.units[i] = u;
        t.len = i + 1;
    }
    None
}

fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| upper(x) == upper(y))
}

/// Does monitor `b` pass the list filter (D909)? `ENUMERATOR` compares
/// the instance id's first part, or the first two when the filter has
/// two (Learn: "an enumerator, or an enumerator and a device id");
/// `SERVICE` the monitor's service, `monitor` (inferred from published
/// device listings); `CLASS` its setup class GUID. `PRESENT` holds for
/// every listed monitor.
fn passes(b: &[u8; md::SIZE], filter: &[u16], flags: u32) -> bool {
    let mut id = Text::new();
    id.instance(b, false);
    if flags & FILTER_ENUMERATOR != 0 {
        let parts = filter.iter().filter(|&&u| u == u16::from(b'\\')).count() + 1;
        let mut seen = 0;
        let end = id.units().iter().position(|&u| {
            if u == u16::from(b'\\') {
                seen += 1;
            }
            seen == parts
        });
        return same(&id.units()[..end.unwrap_or(id.len)], filter);
    }
    if flags & FILTER_SERVICE != 0 {
        let service: [u16; 7] = [109, 111, 110, 105, 116, 111, 114];
        return same(&service, filter);
    }
    if flags & FILTER_CLASS != 0 {
        let mut class = Text::new();
        class.str(MONITOR_CLASS_TEXT);
        return same(class.units(), filter);
    }
    true
}

/// The device instance ids `CM_Get_Device_ID_List(_Size)W` gives for
/// `filter` and `flags`, each passed to `each` (D909): the monitors (D825)
/// that pass. A relations filter names a device: a monitor has no
/// relations (an empty list); another id is `CR_INVALID_DEVICE_ID`
/// (inferred). Checks, in an inferred order: unknown flags
/// `CR_INVALID_FLAG`, a filter flag without a filter `CR_INVALID_POINTER`.
fn each_id(filter: u64, flags: u32, mut each: impl FnMut(&[u16])) -> Result<(), u32> {
    if flags & !FILTER_BITS != 0 {
        return Err(CR_INVALID_FLAG);
    }
    let kind = flags & !FILTER_PRESENT & !FILTER_DONOTGENERATE;
    if kind == 0 {
        // No filter: the filter string is ignored (Learn).
        for i in 0..MAX_DEVICES {
            let Some(b) = monitor(i) else { break };
            let mut t = Text::new();
            t.instance(&b, false);
            each(t.units());
        }
        return Ok(());
    }
    if filter == 0 {
        return Err(CR_INVALID_POINTER);
    }
    let f = read_text(filter).ok_or(CR_INVALID_DEVICE_ID)?;
    if kind & FILTER_RELATIONS != 0 {
        let known = (0..MAX_DEVICES).map_while(monitor).any(|b| {
            let mut t = Text::new();
            t.instance(&b, false);
            same(t.units(), f.units())
        });
        let mut root = Text::new();
        root.str(ROOT_ID);
        return if known || same(root.units(), f.units()) { Ok(()) } else { Err(CR_INVALID_DEVICE_ID) };
    }
    for i in 0..MAX_DEVICES {
        let Some(b) = monitor(i) else { break };
        if passes(&b, f.units(), kind) {
            let mut t = Text::new();
            t.instance(&b, false);
            each(t.units());
        }
    }
    Ok(())
}

/// `CONFIGRET CM_Get_Device_ID_List_SizeW(PULONG pulLen, PCWSTR pszFilter,
/// ULONG ulFlags)` (D909): the list's size in characters, each id's NUL
/// and the list's final NUL counted (an empty list is 1, inferred). NULL
/// `pulLen` is `CR_INVALID_POINTER` (Learn's parameter rules).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_List_SizeW(len: Ptr, filter: Ptr, flags: u32) -> u32 {
    let len = nt_types::wide(len);
    let filter = nt_types::wide(filter);
    if len == 0 {
        return CR_INVALID_POINTER;
    }
    let mut n = 1u32;
    match each_id(filter, flags, |id| n += id.len() as u32 + 1) {
        Ok(()) => {
            ptr::write_u32(len, n);
            CR_SUCCESS
        }
        Err(e) => e,
    }
}

/// `CONFIGRET CM_Get_Device_ID_ListW(PCWSTR pszFilter, PZZWSTR Buffer,
/// ULONG BufferLen, ULONG ulFlags)` (D909): the list, NUL-separated and
/// ended by a second NUL. NULL `Buffer` or a zero length is
/// `CR_INVALID_POINTER`; a list longer than `BufferLen` characters is
/// `CR_BUFFER_SMALL` (Learn), the buffer then holding no list (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_ListW(filter: Ptr, buffer: Ptr, len: u32, flags: u32) -> u32 {
    let filter = nt_types::wide(filter);
    let buffer = nt_types::wide(buffer);
    if buffer == 0 || len == 0 {
        return CR_INVALID_POINTER;
    }
    let mut need = 1u32;
    if let Err(e) = each_id(filter, flags, |id| need += id.len() as u32 + 1) {
        return e;
    }
    if need > len {
        ptr::write_u16(buffer, 0);
        return CR_BUFFER_SMALL;
    }
    let mut at = buffer;
    let _ = each_id(filter, flags, |id| {
        write_units(at, id);
        at += 2 * (id.len() as u64 + 1);
    });
    ptr::write_u16(at, 0);
    CR_SUCCESS
}

/// `CM_LOCATE_DEVNODE_*`.
const LOCATE_BITS: u32 = 0x07;

/// `CONFIGRET CM_Locate_DevNodeW(PDEVINST pdnDevInst, DEVINSTID_W
/// pDeviceID, ULONG ulFlags)` (D909): the device node of a monitor's
/// instance id (case not significant, inferred), or the root for NULL or
/// an empty id (Learn). Another id is `CR_NO_SUCH_DEVNODE`; an id longer
/// than a device instance id can be (200 characters, `MAX_DEVICE_ID_LEN`)
/// `CR_INVALID_DEVICE_ID`; NULL `pdnDevInst` `CR_INVALID_POINTER`;
/// unknown flags `CR_INVALID_FLAG` (Learn, order inferred). `*pdnDevInst`
/// is 0 on failure (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Locate_DevNodeW(inst: Ptr, id: Ptr, flags: u32) -> u32 {
    let inst = nt_types::wide(inst);
    let id = nt_types::wide(id);
    if inst == 0 {
        return CR_INVALID_POINTER;
    }
    ptr::write_u32(inst, 0);
    if flags & !LOCATE_BITS != 0 {
        return CR_INVALID_FLAG;
    }
    let Some(want) = (if id == 0 { Some(Text::new()) } else { read_text(id) }) else { return CR_INVALID_DEVICE_ID };
    let mut root = Text::new();
    root.str(ROOT_ID);
    if want.len == 0 || same(want.units(), root.units()) {
        ptr::write_u32(inst, ROOT_DEVINST);
        return CR_SUCCESS;
    }
    for i in 0..MAX_DEVICES {
        let Some(b) = monitor(i) else { break };
        let mut t = Text::new();
        t.instance(&b, false);
        if same(t.units(), want.units()) {
            ptr::write_u32(inst, i as u32 + 1);
            return CR_SUCCESS;
        }
    }
    CR_NO_SUCH_DEVNODE
}

/// `CONFIGRET CM_Get_Parent(PDEVINST pdnDevInst, DEVINST dnDevInst, ULONG
/// ulFlags)` (D1230): the root for each device (Windows has the display
/// adapter or the USB device there, which this tree lacks; `limit
/// device-parents`), and `CR_NO_SUCH_DEVNODE` for the root, which has no
/// parent (Learn). The arguments' checks are `CM_Locate_DevNodeW`'s
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Parent(parent: Ptr, inst: u32, flags: u32) -> u32 {
    let parent = nt_types::wide(parent);
    if parent == 0 {
        return CR_INVALID_POINTER;
    }
    if flags != 0 {
        return CR_INVALID_FLAG;
    }
    if inst == ROOT_DEVINST {
        return CR_NO_SUCH_DEVNODE;
    }
    if dev(inst).is_none() {
        return CR_INVALID_DEVNODE;
    }
    ptr::write_u32(parent, ROOT_DEVINST);
    CR_SUCCESS
}

/// `ERROR_FILE_NOT_FOUND`.
const ERROR_FILE_NOT_FOUND: u32 = 2;

/// `BOOL SetupGetInfDriverStoreLocationW(PCWSTR FileName,
/// PSP_ALTPLATFORM_INFO AlternatePlatformInfo, PCWSTR LocaleName, PWSTR
/// ReturnBuffer, DWORD ReturnBufferSize, PDWORD RequiredSize)` (D909):
/// minwine's driver store holds no INF, so every name is
/// `ERROR_FILE_NOT_FOUND` (inferred: Windows' answer for a published name
/// that is not in its store); a NULL `FileName`, or a NULL `ReturnBuffer`
/// with a size, is `ERROR_INVALID_PARAMETER` (inferred). A caller such as
/// XeSS's driver lookup then takes its no-driver path.
#[unsafe(no_mangle)]
pub extern "system" fn SetupGetInfDriverStoreLocationW(
    name: Ptr,
    _platform: Ptr,
    _locale: Ptr,
    buffer: Ptr,
    size: u32,
    _required: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let buffer = nt_types::wide(buffer);
    if name == 0 || ptr::read_u16(name) == 0 || (buffer == 0 && size != 0) {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    fail(ERROR_FILE_NOT_FOUND, 0)
}

/// The setup classes `SetupDiClassGuidsFromNameA/W` knows (D958): each
/// class's `Class` name and GUID, the system-defined device setup classes
/// Learn lists ("System-Defined Device Setup Classes Available to
/// Vendors"; the GUIDs are `devguid.h`'s). Windows reads the names from
/// the `Class` values under `HKLM\SYSTEM\CurrentControlSet\Control\Class`;
/// minwine's registry has no such keys, so the table stands in for them.
const CLASSES: [(&str, [u8; 16]); 24] = [
    ("Battery", guid(0x7263_1e54, 0x78a4, 0x11d0, [0xbc, 0xf7, 0x00, 0xaa, 0x00, 0xb7, 0xb3, 0x2a])),
    ("Biometric", guid(0x53d2_9ef7, 0x377c, 0x4d14, [0x86, 0x4b, 0xeb, 0x3a, 0x85, 0x76, 0x93, 0x59])),
    ("Bluetooth", guid(0xe0cb_f06c, 0xcd8b, 0x4647, [0xbb, 0x8a, 0x26, 0x3b, 0x43, 0xf0, 0xf9, 0x74])),
    ("Camera", guid(0xca3e_7ab9, 0xb4c3, 0x4ae6, [0x82, 0x51, 0x57, 0x9e, 0xf9, 0x33, 0x89, 0x0f])),
    ("CDROM", guid(0x4d36_e965, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Computer", guid(0x4d36_e966, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("DiskDrive", guid(0x4d36_e967, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Display", guid(0x4d36_e968, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Firmware", guid(0xf2e7_dd72, 0x6468, 0x4e36, [0xb6, 0xf1, 0x64, 0x88, 0xf4, 0x2c, 0x1b, 0x52])),
    ("HDC", guid(0x4d36_e96a, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("HIDClass", hidt::CLASS),
    ("Image", guid(0x6bdd_1fc6, 0x810f, 0x11d0, [0xbe, 0xc7, 0x08, 0x00, 0x2b, 0xe2, 0x09, 0x2f])),
    ("Keyboard", guid(0x4d36_e96b, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("MEDIA", guid(0x4d36_e96c, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Monitor", MONITOR_CLASS),
    ("Mouse", guid(0x4d36_e96f, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Net", guid(0x4d36_e972, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Ports", guid(0x4d36_e978, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Printer", guid(0x4d36_e979, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Processor", guid(0x5012_7dc3, 0x0f36, 0x415e, [0xa6, 0xcc, 0x4c, 0xb3, 0xbe, 0x91, 0x0b, 0x65])),
    ("SCSIAdapter", guid(0x4d36_e97b, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("System", guid(0x4d36_e97d, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("USB", guid(0x36fc_9e60, 0xc465, 0x11cf, [0x80, 0x56, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00])),
    ("Volume", guid(0x71a2_7cdd, 0x812a, 0x11d0, [0xbe, 0xc7, 0x08, 0x00, 0x2b, 0xe2, 0x09, 0x2f])),
];

/// `MAX_CLASS_NAME_LEN`: a class name's units, its NUL included.
const MAX_CLASS_NAME_LEN: usize = 32;

/// `SetupDiClassGuidsFromNameA/W`'s body (D958), over the name's units
/// (`wide`: UTF-16, else bytes). The class GUIDs named `name`, case
/// ignored: `*RequiredSize` (when given) gets their count, then a list too
/// short for them is FALSE with `ERROR_INSUFFICIENT_BUFFER` (Learn's
/// two-call pattern; the code is inferred), else they are copied and the
/// call is TRUE. A name no class has is TRUE with a count of 0 (inferred);
/// a NULL name, or a NULL list with a size, is `ERROR_INVALID_PARAMETER`
/// (inferred).
fn class_guids_from_name(name: u64, wide: bool, list: u64, size: u32, required: u64) -> u32 {
    if name == 0 || (list == 0 && size != 0) {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    let mut units = [0u16; MAX_CLASS_NAME_LEN];
    let mut len = 0;
    loop {
        let u = if wide {
            GuestPtr::<u16>::new(name).add(len).read()
        } else {
            u16::from(GuestPtr::<u8>::new(name).add(len).read())
        };
        if u == 0 {
            break;
        }
        if len == MAX_CLASS_NAME_LEN {
            // Longer than any class name: no class has it.
            len = usize::MAX;
            break;
        }
        units[len] = u;
        len += 1;
    }
    let found = CLASSES
        .iter()
        .find(|(n, _)| len == n.len() && units.iter().zip(n.bytes()).all(|(&u, b)| upper(u) == upper(u16::from(b))));
    let count = u32::from(found.is_some());
    if required != 0 {
        ptr::write_u32(required, count);
    }
    if count > size {
        return fail(ERROR_INSUFFICIENT_BUFFER, 0);
    }
    if let Some((_, g)) = found {
        GuestPtr::<[u8; 16]>::new(list).write(*g);
    }
    1
}

/// `BOOL SetupDiClassGuidsFromNameA(PCSTR ClassName, LPGUID ClassGuidList,
/// DWORD ClassGuidListSize, PDWORD RequiredSize)` (D958): God of War
/// Ragnarök's PS PC SDK asks for `processor`'s.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiClassGuidsFromNameA(name: Ptr, list: Ptr, size: u32, required: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let list = nt_types::wide(list);
    let required = nt_types::wide(required);
    class_guids_from_name(name, false, list, size, required)
}

/// `BOOL SetupDiClassGuidsFromNameW(PCWSTR ClassName, LPGUID ClassGuidList,
/// DWORD ClassGuidListSize, PDWORD RequiredSize)` (D958).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiClassGuidsFromNameW(name: Ptr, list: Ptr, size: u32, required: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let list = nt_types::wide(list);
    let required = nt_types::wide(required);
    class_guids_from_name(name, true, list, size, required)
}
