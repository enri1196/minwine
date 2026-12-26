//! The IDirectInput objects (D460, D461): IDirectInput8 (W and A,
//! dinput8.dll) and the legacy IDirectInput, 2 and 7 (W and A,
//! dinput.dll). An object made by a class factory is uninitialized until
//! Initialize (digest 3).

use nt_types::Ptr;

use guest_common::com::IUnknown;
use guest_common::handle::HModule;
use guest_common::hwnd::Hwnd;
use nt_types::abi::{DiDeviceInstanceA, DiDeviceInstanceW};
use nt_types::window::dinput as sel;

use crate::base::{
    self, DEVICENOTREG, E_INVALIDARG, E_NOINTERFACE, E_POINTER, Guid, NOTINITIALIZED, S_OK, UNSUPPORTED, call,
};
use crate::device;
use crate::f;
use crate::imports as k;
use crate::obj::{self, IDirectInput, IDirectInputDevice, Kind, Object};
use crate::ptr::{self, GuestPtr};

/// The device paths FindDevice converts from ANSI (units with the NUL).
const PATH_UNITS: usize = 1024;

/// The IDirectInput object that a method was called on.
struct Called {
    object: Object,
    /// Through its W pointer.
    wide: bool,
    initialized: bool,
}

impl Called {
    fn on(this: GuestPtr<IDirectInput>) -> Called {
        let (object, wide) = Object::of(this);
        Called { object, wide, initialized: object.state() != 0 }
    }
}

/// A new IDirectInput object of `kind`: initialized with `version`, or
/// not (`version` 0, a class factory's).
pub fn new(kind: Kind, version: u32) -> Option<Object> {
    Object::new(kind, u32::from(version != 0), version)
}

/// Write the device that `made` gives to `out`: the method's HRESULT.
fn give_device(out: GuestPtr<GuestPtr<IDirectInputDevice>>, made: Result<GuestPtr<IDirectInputDevice>, u32>) -> u32 {
    match made {
        Ok(device) => {
            out.write(device);
            S_OK
        }
        Err(hr) => hr,
    }
}

/// `HRESULT CreateDevice(REFGUID, LPDIRECTINPUTDEVICE8 *, LPUNKNOWN)`: the
/// device of the pointer's character set; an outer object is ignored (r2
/// `cd8w-outer`).
extern "system" fn create_device(
    this: GuestPtr<IDirectInput>,
    guid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IDirectInputDevice>>,
    _outer: GuestPtr<IUnknown>,
) -> u32 {
    let Called { object, wide, initialized } = Called::on(this);
    if out.is_null() {
        return E_POINTER;
    }
    out.write(GuestPtr::null());
    if !initialized {
        return NOTINITIALIZED;
    }
    if guid.is_null() {
        return E_POINTER;
    }
    give_device(out, device::new_device(guid.read(), object.kind().legacy(), object.version(), wide))
}

/// `HRESULT CreateDeviceEx(REFGUID, REFIID, LPVOID *, LPUNKNOWN)`
/// (IDirectInput7): a legacy device's interfaces only (r2 `cdex7-*`).
extern "system" fn create_device_ex(
    this: GuestPtr<IDirectInput>,
    guid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IDirectInputDevice>>,
    _outer: GuestPtr<IUnknown>,
) -> u32 {
    let Called { object, initialized, .. } = Called::on(this);
    if out.is_null() {
        return E_POINTER;
    }
    out.write(GuestPtr::null());
    if iid.is_null() {
        return E_POINTER;
    }
    let Some(wide) = Kind::Dev.pointer_for(&iid.read()) else { return E_NOINTERFACE };
    if !initialized {
        return NOTINITIALIZED;
    }
    if guid.is_null() {
        return E_POINTER;
    }
    give_device(out, device::new_device(guid.read(), true, object.version(), wide))
}

/// `HRESULT EnumDevices(DWORD dwDevType, LPDIENUMDEVICESCALLBACK, LPVOID,
/// DWORD dwFlags)`: the program's callback for each device, until
/// DIENUM_STOP (digest 4).
extern "system" fn enum_devices(this: GuestPtr<IDirectInput>, ty: u32, callback: Ptr, context: Ptr, flags: u32) -> u32 {
    let Called { object, wide, initialized } = Called::on(this);
    if !initialized {
        return NOTINITIALIZED;
    }
    if callback == 0 {
        return E_INVALIDARG;
    }
    let legacy = object.kind().legacy();
    let devices = |records: u64, first: u32, capacity: u32| {
        let list = [records, first.into(), capacity.into()];
        call(&[sel::ENUM, ty.into(), flags.into(), legacy.into(), wide.into(), list[0], list[1], list[2]])
    };
    if wide {
        base::enumerate::<DiDeviceInstanceW>(callback, context, |p| devices(p.records.addr(), p.first, p.capacity))
    } else {
        base::enumerate::<DiDeviceInstanceA>(callback, context, |p| devices(p.records.addr(), p.first, p.capacity))
    }
}

/// `HRESULT GetDeviceStatus(REFGUID)`.
extern "system" fn get_device_status(this: GuestPtr<IDirectInput>, guid: GuestPtr<Guid>) -> u32 {
    if !Called::on(this).initialized {
        return NOTINITIALIZED;
    }
    if guid.is_null() {
        return E_POINTER;
    }
    let mut guid = guid.read();
    call(&[sel::STATUS, ptr::addr_of(&mut guid)]).hr
}

/// `HRESULT RunControlPanel(HWND, DWORD)`: no control panel (D461).
extern "system" fn run_control_panel(_this: GuestPtr<IDirectInput>, _hwnd: Hwnd, _flags: u32) -> u32 {
    UNSUPPORTED
}

/// `HRESULT Initialize(HINSTANCE, DWORD dwVersion)`: the creation rules;
/// a failed call leaves an initialized object initialized (r2
/// `init8-twice-*`).
extern "system" fn initialize(this: GuestPtr<IDirectInput>, hinst: HModule, version: u32) -> u32 {
    let object = Called::on(this).object;
    if let Err(hr) = base::check_creation(object.kind().legacy(), hinst, version) {
        return hr;
    }
    object.set_version(version);
    object.set_state(1);
    S_OK
}

/// `HRESULT FindDevice(REFGUID rguidClass, LPCTSTR ptszName, LPGUID
/// pguidInstance)`: uninitialized, DIERR_DEVICENOTREG (r2
/// `cf8-uninit-finddevice`). An A pointer's name is converted to UTF-16;
/// the instance GUID is written into this DLL's buffer and copied on S_OK.
/// `name` is in the character set of `this`: bytes, or UTF-16 units.
extern "system" fn find_device(
    this: GuestPtr<IDirectInput>,
    class: GuestPtr<Guid>,
    name: GuestPtr<u8>,
    out: GuestPtr<Guid>,
) -> u32 {
    let Called { wide, initialized, .. } = Called::on(this);
    if !initialized {
        return DEVICENOTREG;
    }
    let mut guid = if class.is_null() { Guid::default() } else { class.read() };
    let class_at = if class.is_null() { GuestPtr::null() } else { GuestPtr::of(&mut guid) };
    let mut units = [0u16; PATH_UNITS];
    let path = if name.is_null() || wide {
        name.cast::<u16>()
    } else {
        let converted = GuestPtr::of(&mut units).cast::<u16>();
        // CP_ACP; a name too long for the buffer converts to "" (no device
        // has such a path).
        if k::MultiByteToWideChar(0, 0, name, -1, converted, PATH_UNITS as i32) <= 0 {
            converted.write(0);
        }
        converted
    };
    let mut found = Guid::default();
    let found_at = if out.is_null() { GuestPtr::null() } else { GuestPtr::of(&mut found) };
    let find = call(&[sel::FIND, class_at.addr(), path.addr(), found_at.addr()]);
    if find.unread {
        // The class GUID is a copy and an A name converted here: only a W
        // name is read where the caller's pointer points.
        if wide && !path.is_null() {
            base::touch(path.cast(), 2 * (ptr::wcslen(path.addr()) + 1));
        }
        return E_POINTER;
    }
    if find.hr == S_OK && !out.is_null() {
        out.write(found);
    }
    find.hr
}

/// `HRESULT EnumDevicesBySemantics(LPCTSTR, LPDIACTIONFORMAT,
/// LPDIENUMDEVICESBYSEMANTICSCB, LPVOID, DWORD)`: r2's E_INVALIDARG for a
/// NULL format or callback or a bad flag, else DIERR_UNSUPPORTED with the
/// restriction line (D461).
extern "system" fn enum_devices_by_semantics(
    this: GuestPtr<IDirectInput>,
    _user: GuestPtr<u8>,
    format: Ptr,
    callback: Ptr,
    _context: Ptr,
    flags: u32,
) -> u32 {
    /// DIEDBSFL_VALID.
    const VALID: u32 = 0x7110;
    if !Called::on(this).initialized {
        return NOTINITIALIZED;
    }
    if format == 0 || callback == 0 || flags & !VALID != 0 {
        return E_INVALIDARG;
    }
    base::action_mapping_absent("EnumDevicesBySemantics");
    UNSUPPORTED
}

/// `HRESULT ConfigureDevices(LPDICONFIGUREDEVICESCALLBACK,
/// LPDICONFIGUREDEVICESPARAMS, DWORD, LPVOID)`: E_POINTER for NULL
/// parameters (r2 `configure-null`), else DIERR_UNSUPPORTED; never any UI.
extern "system" fn configure_devices(
    _this: GuestPtr<IDirectInput>,
    _callback: Ptr,
    params: Ptr,
    _flags: u32,
    _context: Ptr,
) -> u32 {
    if params == 0 {
        return E_POINTER;
    }
    base::action_mapping_absent("ConfigureDevices");
    UNSUPPORTED
}

/// IDirectInput8's vtable.
pub fn methods8() -> [u64; 11] {
    [
        f!(obj::query_interface),
        f!(obj::add_ref),
        f!(obj::release),
        f!(create_device),
        f!(enum_devices),
        f!(get_device_status),
        f!(run_control_panel),
        f!(initialize),
        f!(find_device),
        f!(enum_devices_by_semantics),
        f!(configure_devices),
    ]
}

/// IDirectInput7's vtable, which serves IDirectInput and IDirectInput2
/// too (each extends the one before).
pub fn methods7() -> [u64; 10] {
    [
        f!(obj::query_interface),
        f!(obj::add_ref),
        f!(obj::release),
        f!(create_device),
        f!(enum_devices),
        f!(get_device_status),
        f!(run_control_panel),
        f!(initialize),
        f!(find_device),
        f!(create_device_ex),
    ]
}
