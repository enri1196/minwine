//! The `SetupDi*` functions over the device information sets, and
//! `SetupGetInfDriverStoreLocationW`.

use alloc::vec::Vec;

use guest_common::field;
use guest_common::hwnd::Hwnd;
use nt_types::Ptr;
use nt_types::abi::{BuffPtr, Guid, ObjectAttributes, UnicodeString};

use crate::device::{self, Device, Devices, Kind, Property, guid};
use crate::error::{Error, bool_of, or};
use crate::imports::{self, ProcessHeap};
use crate::node::DevInst;
use crate::ptr::GuestPtr;
use crate::set::{HDevInfo, HKey};
use crate::text::{Chars, Text};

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
const REG_SZ: u32 = 1;
const REG_MULTI_SZ: u32 = 7;

nt_types::abi_struct! {
    #[layout(size = 32, x86 = 28, no_padding)]
    /// `SP_DEVICE_INTERFACE_DATA`; `Reserved` holds the device's number. The
    /// program's memory: reached through a `GuestPtr` only.
    #[repr(C)]
    pub struct InterfaceData {
        cb_size: u32 = 0 | 0,
        interface_class_guid: Guid = 4 | 4,
        flags: u32 = 20 | 20,
        reserved: Ptr = 24 | 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, x86 = 28, no_padding)]
    /// `SP_DEVINFO_DATA`.
    #[repr(C)]
    pub struct DevInfoData {
        cb_size: u32 = 0 | 0,
        class_guid: Guid = 4 | 4,
        dev_inst: DevInst = 20 | 20,
        reserved: Ptr = 24 | 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 20, no_padding)]
    /// `DEVPROPKEY`: the format id and the property id.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct DevPropKey {
        fmtid: Guid = 0,
        pid: u32 = 16,
    }
}

/// `SP_DEVICE_INTERFACE_DETAIL_DATA_A` and `_W`: `cbSize`, then the path's
/// characters, whose type is `C`.
#[repr(C)]
pub struct InterfaceDetail<C> {
    cb_size: u32,
    path: [C; 0],
}

type DetailA = InterfaceDetail<u8>;
type DetailW = InterfaceDetail<u16>;

/// What each structure's `cbSize` has to be. An interface's detail has one
/// character in it, padded on x64; on x86 `setupapi.h` packs it (`pshpack1.h`).
const INTERFACE_DATA_SIZE: u32 = size_of::<InterfaceData>() as u32;
const DEVINFO_DATA_SIZE: u32 = size_of::<DevInfoData>() as u32;
const DETAIL_SIZE_A: u32 = nt_types::pick(8, 5) as u32;
const DETAIL_SIZE_W: u32 = nt_types::pick(8, 6) as u32;

impl InterfaceData {
    /// Check the program's (its `cbSize`: inferred, as is that the handle is
    /// checked first).
    fn check(data: GuestPtr<InterfaceData>) -> Result<(), Error> {
        if data.is_null() || field!(data, InterfaceData.cb_size).read() != INTERFACE_DATA_SIZE {
            return Err(Error::InvalidUserBuffer);
        }
        Ok(())
    }

    /// The number of the device whose interface it is.
    fn inst(data: GuestPtr<InterfaceData>) -> Option<DevInst> {
        let number = nt_types::wide(field!(data, InterfaceData.reserved).read());
        u32::try_from(number).ok().map(DevInst::new)
    }

    fn fill(data: GuestPtr<InterfaceData>, device: &Device) {
        field!(data, InterfaceData.interface_class_guid).write(device.kind().interface());
        field!(data, InterfaceData.flags).write(SPINT_ACTIVE);
        field!(data, InterfaceData.reserved).write(nt_types::narrow(device.inst().number().into()));
    }
}

impl DevInfoData {
    /// Check the program's.
    fn check(data: GuestPtr<DevInfoData>) -> Result<(), Error> {
        if data.is_null() || field!(data, DevInfoData.cb_size).read() != DEVINFO_DATA_SIZE {
            return Err(Error::InvalidUserBuffer);
        }
        Ok(())
    }

    /// The device it names in `set`.
    fn device(data: GuestPtr<DevInfoData>, set: HDevInfo) -> Result<Device, Error> {
        DevInfoData::check(data)?;
        set.device(field!(data, DevInfoData.dev_inst).read())
    }

    fn fill(data: GuestPtr<DevInfoData>, device: &Device) {
        field!(data, DevInfoData.class_guid).write(device.kind().class());
        field!(data, DevInfoData.dev_inst).write(device.inst());
        field!(data, DevInfoData.reserved).write(0);
    }
}

/// Store `v` where the program wants it.
fn give(to: GuestPtr<u32>, v: u32) {
    if !to.is_null() {
        to.write(v);
    }
}

/// The devices that `SetupDiGetClassDevs*` finds: the monitors for the
/// monitor interface or setup class, the HID collections for the HID
/// interface or setup class (D942), both for all classes, else none; with an
/// enumerator only those of it, by its name or a device instance id (Learn;
/// D1359). An empty enumerator is none (inferred).
/// Unknown flags are `ERROR_INVALID_FLAGS`; no class without
/// `DIGCF_ALLCLASSES` (or with `DIGCF_DEVICEINTERFACE`, an interface class)
/// is `ERROR_INVALID_PARAMETER` (Learn: ClassGuid is required then).
fn find(class: GuestPtr<Guid>, enumerator: Chars, flags: u32) -> Result<Devices, Error> {
    if flags & !DIGCF_ALL != 0 {
        return Err(Error::InvalidFlags);
    }
    if class.is_null() && flags & (DIGCF_ALLCLASSES | DIGCF_DEVICEINTERFACE) == 0 {
        return Err(Error::InvalidParameter);
    }
    let class = (!class.is_null()).then(|| class.read());
    let wanted = |kind: &Kind| {
        let of_kind = if flags & DIGCF_DEVICEINTERFACE != 0 { kind.interface() } else { kind.class() };
        flags & DIGCF_ALLCLASSES != 0 || class == Some(of_kind)
    };
    let mut found = Vec::new_in(ProcessHeap::new());
    let enumerator = if enumerator.is_null() { Some(Text::new()) } else { Text::read(enumerator) };
    // One too long to be an id is no device's.
    let Some(enumerator) = enumerator else { return Ok(found) };
    for kind in Kind::ALL.into_iter().filter(wanted) {
        for device in device::list(kind)? {
            if enumerator.is_empty() || device.instance_id().is_of(&enumerator) {
                device::add(&mut found, device)?;
            }
        }
    }
    Ok(found)
}

/// `HDEVINFO SetupDiGetClassDevsW(const GUID *ClassGuid, PCWSTR
/// Enumerator, HWND hwndParent, DWORD Flags)`: a set of what [`find`] finds.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetClassDevsW(
    class: GuestPtr<Guid>,
    enumerator: GuestPtr<u16>,
    _parent: Hwnd,
    flags: u32,
) -> HDevInfo {
    or(find(class, Chars::Wide(enumerator), flags).and_then(HDevInfo::with), HDevInfo::INVALID)
}

/// `HDEVINFO SetupDiGetClassDevsA(const GUID *ClassGuid, PCSTR Enumerator,
/// HWND hwndParent, DWORD Flags)` (D800): the W form with the enumerator in
/// bytes.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetClassDevsA(
    class: GuestPtr<Guid>,
    enumerator: GuestPtr<u8>,
    _parent: Hwnd,
    flags: u32,
) -> HDevInfo {
    or(find(class, Chars::Ansi(enumerator), flags).and_then(HDevInfo::with), HDevInfo::INVALID)
}

/// What minwine does not look at.
pub struct Unused;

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
pub extern "system" fn SetupDiGetClassDevsExW(
    class: GuestPtr<Guid>,
    enumerator: GuestPtr<u16>,
    _parent: Hwnd,
    flags: u32,
    existing: HDevInfo,
    machine: GuestPtr<u16>,
    reserved: GuestPtr<Unused>,
) -> HDevInfo {
    let get = || {
        if !reserved.is_null() {
            return Err(Error::InvalidParameter);
        }
        if !machine.is_null() && machine.read() != 0 {
            return Err(Error::InvalidMachineName);
        }
        if existing.is_null() || existing == HDevInfo::INVALID {
            return HDevInfo::with(find(class, Chars::Wide(enumerator), flags)?);
        }
        existing.check()?;
        existing.add(&find(class, Chars::Wide(enumerator), flags)?)?;
        Ok(existing)
    };
    or(get(), HDevInfo::INVALID)
}

/// `BOOL SetupDiDestroyDeviceInfoList(HDEVINFO DeviceInfoSet)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiDestroyDeviceInfoList(set: HDevInfo) -> u32 {
    bool_of(set.destroy())
}

/// `BOOL SetupDiEnumDeviceInterfaces(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, const GUID *InterfaceClassGuid, DWORD
/// MemberIndex, PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData)`: each
/// monitor's or HID collection's interface of that class (one per device;
/// with a device, that device's only).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInterfaces(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    class: GuestPtr<Guid>,
    index: u32,
    data: GuestPtr<InterfaceData>,
) -> u32 {
    let get = || {
        set.check()?;
        if class.is_null() {
            return Err(Error::InvalidParameter);
        }
        InterfaceData::check(data)?;
        let class = class.read();
        let kind = Kind::ALL.into_iter().find(|k| k.interface() == class);
        let found = if device.is_null() {
            set.nth(Some(kind.ok_or(Error::NoMoreItems)?), index)?
        } else {
            let device = DevInfoData::device(device, set)?;
            if index != 0 || kind != Some(device.kind()) {
                return Err(Error::NoMoreItems);
            }
            device
        };
        InterfaceData::fill(data, &found);
        Ok(())
    };
    bool_of(get())
}

/// `BOOL SetupDiGetDeviceInterfaceDetailW(HDEVINFO DeviceInfoSet,
/// PSP_DEVICE_INTERFACE_DATA DeviceInterfaceData,
/// PSP_DEVICE_INTERFACE_DETAIL_DATA_W DeviceInterfaceDetailData, DWORD
/// DeviceInterfaceDetailDataSize, PDWORD RequiredSize, PSP_DEVINFO_DATA
/// DeviceInfoData)`: the interface's device path and its device.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInterfaceDetailW(
    set: HDevInfo,
    data: GuestPtr<InterfaceData>,
    detail: GuestPtr<DetailW>,
    size: u32,
    required: GuestPtr<u32>,
    device: GuestPtr<DevInfoData>,
) -> u32 {
    let path = Chars::Wide(field!(detail, DetailW.path).cast());
    let head = field!(detail, DetailW.cb_size);
    bool_of(interface_detail(set, data, head, path, size, required, device))
}

/// `BOOL SetupDiGetDeviceInterfaceDetailA(...)` (D1230): the W form with the
/// path in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInterfaceDetailA(
    set: HDevInfo,
    data: GuestPtr<InterfaceData>,
    detail: GuestPtr<DetailA>,
    size: u32,
    required: GuestPtr<u32>,
    device: GuestPtr<DevInfoData>,
) -> u32 {
    let path = Chars::Ansi(field!(detail, DetailA.path).cast());
    let head = field!(detail, DetailA.cb_size);
    bool_of(interface_detail(set, data, head, path, size, required, device))
}

/// `SetupDiGetDeviceInterfaceDetailA/W`'s body: `head` is the detail's `cbSize`,
/// NULL if the program gave no detail, and `path` what follows it.
fn interface_detail(
    set: HDevInfo,
    data: GuestPtr<InterfaceData>,
    head: GuestPtr<u32>,
    path: Chars,
    size: u32,
    required: GuestPtr<u32>,
    device: GuestPtr<DevInfoData>,
) -> Result<(), Error> {
    set.check()?;
    InterfaceData::check(data)?;
    let found = set.device(InterfaceData::inst(data).ok_or(Error::InvalidParameter)?)?;
    let head_size = match path {
        Chars::Ansi(_) => DETAIL_SIZE_A,
        Chars::Wide(_) => DETAIL_SIZE_W,
    };
    if if head.is_null() { size != 0 } else { head.read() != head_size } {
        return Err(Error::InvalidUserBuffer);
    }
    if !device.is_null() {
        DevInfoData::check(device)?;
    }
    let text = found.path();
    let need = size_of::<u32>() as u32 + path.bytes(text.len() + 1);
    give(required, need);
    if !device.is_null() {
        DevInfoData::fill(device, &found);
    }
    if head.is_null() || size < need {
        return Err(Error::InsufficientBuffer);
    }
    path.write(text.terminated());
    Ok(())
}

/// `HKEY SetupDiOpenDevRegKey(HDEVINFO DeviceInfoSet, PSP_DEVINFO_DATA
/// DeviceInfoData, DWORD Scope, DWORD HwProfile, DWORD KeyType, REGSAM
/// samDesired)`: the device's hardware key, `Device Parameters` below its
/// `Enum` key, opened with `samDesired`; `INVALID_HANDLE_VALUE` on a
/// failure.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiOpenDevRegKey(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    scope: u32,
    _profile: u32,
    kind: u32,
    access: u32,
) -> HKey {
    let open = || {
        set.check()?;
        if !matches!(scope, DICS_FLAG_GLOBAL | DICS_FLAG_CONFIGSPECIFIC)
            || !matches!(kind, DIREG_DEV | DIREG_DRV | DIREG_BOTH)
        {
            return Err(Error::InvalidFlags);
        }
        let device = DevInfoData::device(device, set)?;
        if kind != DIREG_DEV {
            return Err(Error::KeyDoesNotExist);
        }
        let name = Text::from("\\REGISTRY\\MACHINE\\SYSTEM\\CurrentControlSet\\Enum\\")
            .and(device.instance_id().units().iter().copied())
            .and("\\Device Parameters".encode_utf16());
        let units = name.units();
        let mut name = UnicodeString::counted(BuffPtr::new(units.as_ptr() as u64), units.len());
        let mut attributes = ObjectAttributes::new(GuestPtr::of(&mut name).addr(), OBJ_CASE_INSENSITIVE);
        let mut key = HKey::NULL;
        match imports::NtOpenKey(GuestPtr::of(&mut key), access, GuestPtr::of(&mut attributes)) {
            0 => Ok(key),
            _ => Err(Error::KeyDoesNotExist),
        }
    };
    or(open(), HKey::INVALID)
}

/// `BOOL SetupDiEnumDeviceInfo(HDEVINFO DeviceInfoSet, DWORD MemberIndex,
/// PSP_DEVINFO_DATA DeviceInfoData)`: each monitor, then each HID
/// collection (D942), then
/// `ERROR_NO_MORE_ITEMS` (Learn's end of the enumeration). A `cbSize` that
/// is not the structure's is `ERROR_INVALID_USER_BUFFER` (inferred, as
/// `SetupDiEnumDeviceInterfaces`).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiEnumDeviceInfo(set: HDevInfo, index: u32, data: GuestPtr<DevInfoData>) -> u32 {
    let get = || {
        set.check()?;
        DevInfoData::check(data)?;
        DevInfoData::fill(data, &set.nth(None, index)?);
        Ok(())
    };
    bool_of(get())
}

/// `BOOL SetupDiGetDeviceRegistryPropertyA(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, DWORD Property, PDWORD
/// PropertyRegDataType, PBYTE PropertyBuffer, DWORD PropertyBufferSize,
/// PDWORD RequiredSize)` (D800).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceRegistryPropertyA(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    property: u32,
    kind: GuestPtr<u32>,
    buffer: GuestPtr<u8>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    bool_of(registry_property(set, device, property, kind, Chars::Ansi(buffer), size, required))
}

/// `BOOL SetupDiGetDeviceRegistryPropertyW(...)` (D800): as the A form, in
/// UTF-16.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceRegistryPropertyW(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    property: u32,
    kind: GuestPtr<u32>,
    buffer: GuestPtr<u8>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    bool_of(registry_property(set, device, property, kind, Chars::Wide(buffer.cast()), size, required))
}

/// `SetupDiGetDeviceRegistryPropertyA/W`'s body. A property the device does not
/// have is `ERROR_INVALID_DATA`.
fn registry_property(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    property: u32,
    kind: GuestPtr<u32>,
    buffer: Chars,
    size: u32,
    required: GuestPtr<u32>,
) -> Result<(), Error> {
    set.check()?;
    let device = DevInfoData::device(device, set)?;
    let value = Property::from_spdrp(property).and_then(|p| device.property(p)).ok_or(Error::InvalidData)?;
    let need = buffer.bytes(value.len());
    give(kind, if value.is_list { REG_MULTI_SZ } else { REG_SZ });
    give(required, need);
    if buffer.is_null() || size < need {
        return Err(Error::InsufficientBuffer);
    }
    buffer.write(value.units());
    Ok(())
}

/// `BOOL SetupDiSetDeviceRegistryPropertyA(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, DWORD Property, const BYTE *PropertyBuffer,
/// DWORD PropertyBufferSize)` (D1629): what is known of a device is the host's,
/// so there is no place to keep another value (`limit device-property-set`).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiSetDeviceRegistryPropertyA(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    _property: u32,
    _buffer: GuestPtr<u8>,
    _size: u32,
) -> u32 {
    bool_of(set.check().and_then(|()| DevInfoData::device(device, set)).and_then(|_| {
        guest_common::log::log(&[b"setupapi.dll: limit device-property-set: a device's property is not set"]);
        Err(Error::NotImplemented)
    }))
}

/// `SetupDiSetDeviceRegistryPropertyW`: as the A form.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiSetDeviceRegistryPropertyW(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    property: u32,
    buffer: GuestPtr<u8>,
    size: u32,
) -> u32 {
    SetupDiSetDeviceRegistryPropertyA(set, device, property, buffer, size)
}

/// `BOOL SetupDiGetDeviceInstanceIdW(HDEVINFO DeviceInfoSet,
/// PSP_DEVINFO_DATA DeviceInfoData, PWSTR DeviceInstanceId, DWORD
/// DeviceInstanceIdSize, PDWORD RequiredSize)` (D800): the device's
/// instance id; the size in characters, its NUL counted.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiGetDeviceInstanceIdW(
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    id: GuestPtr<u16>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    let get = || {
        set.check()?;
        let text = DevInfoData::device(device, set)?.instance_id();
        let need = text.len() as u32 + 1;
        give(required, need);
        if id.is_null() || size < need {
            return Err(Error::InsufficientBuffer);
        }
        Chars::Wide(id).write(text.terminated());
        Ok(())
    };
    bool_of(get())
}

/// `DEVPROPTYPE`s.
const DEVPROP_TYPE_GUID: u32 = 0x0D;
const DEVPROP_TYPE_STRING: u32 = 0x12;
const DEVPROP_TYPE_STRING_LIST: u32 = 0x2012;
/// `DEVPKEY_Device_*`'s format id and `DEVPKEY_Device_InstanceId`'s.
const DEVPKEY_DEVICE: Guid = guid(0xa45c_254e, 0xdf1c, 0x4efd, [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0]);
const DEVPKEY_INSTANCE: Guid = guid(0x78c3_4fc8, 0x104a, 0x4aca, [0x9e, 0xa4, 0x52, 0x4d, 0x52, 0x99, 0x6e, 0x57]);

impl DevPropKey {
    fn is_instance_id(&self) -> bool {
        self.fmtid == DEVPKEY_INSTANCE && self.pid == 256
    }

    /// The registry property it names (devpkey.h: the property id is the
    /// `SPDRP_*` + 2 for these).
    fn property(&self) -> Option<Property> {
        let spdrp = self.pid.checked_sub(2)?;
        if self.fmtid == DEVPKEY_DEVICE { Property::from_spdrp(spdrp) } else { None }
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
    set: HDevInfo,
    device: GuestPtr<DevInfoData>,
    key: GuestPtr<DevPropKey>,
    kind: GuestPtr<u32>,
    buffer: GuestPtr<u8>,
    size: u32,
    required: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let get = || {
        set.check()?;
        if flags != 0 {
            return Err(Error::InvalidFlags);
        }
        if key.is_null() || kind.is_null() || (buffer.is_null() && size != 0) {
            return Err(Error::InvalidUserBuffer);
        }
        let device = DevInfoData::device(device, set)?;
        let key = key.read();
        let room = |ty: u32, need: u32| {
            kind.write(ty);
            give(required, need);
            if buffer.is_null() || size < need { Err(Error::InsufficientBuffer) } else { Ok(()) }
        };
        let text = Chars::Wide(buffer.cast());
        if key.is_instance_id() {
            let id = device.instance_id();
            room(DEVPROP_TYPE_STRING, text.bytes(id.len() + 1))?;
            text.write(id.terminated());
        } else if key.property() == Some(Property::ClassGuid) {
            room(DEVPROP_TYPE_GUID, size_of::<Guid>() as u32)?;
            buffer.cast().write(device.kind().class());
        } else {
            let value = key.property().and_then(|p| device.property(p)).ok_or(Error::NotFound)?;
            let ty = if value.is_list { DEVPROP_TYPE_STRING_LIST } else { DEVPROP_TYPE_STRING };
            room(ty, text.bytes(value.len()))?;
            text.write(value.units());
        }
        Ok(())
    };
    bool_of(get())
}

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
    name: GuestPtr<u16>,
    _platform: GuestPtr<Unused>,
    _locale: GuestPtr<u16>,
    buffer: GuestPtr<u16>,
    size: u32,
    _required: GuestPtr<u32>,
) -> u32 {
    let given = !name.is_null() && name.read() != 0 && (!buffer.is_null() || size == 0);
    bool_of(Err(if given { Error::FileNotFound } else { Error::InvalidParameter }))
}
