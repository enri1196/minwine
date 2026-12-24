//! The IDirectInput objects (D460, D461): IDirectInput8 (W and A,
//! dinput8.dll) and the legacy IDirectInput, 2 and 7 (W and A,
//! dinput.dll). An object made by a class factory is uninitialized until
//! Initialize (digest 3).

use core::mem::size_of;
use nt_types::{Ptr, SPtr};

use nt_types::abi::{DiDeviceInstanceA, DiDeviceInstanceW};
use nt_types::window::dinput as sel;

use crate::base::{
    self, DEVICENOTREG, E_INVALIDARG, E_NOINTERFACE, E_POINTER, ERROR_NOACCESS, Guid, NOTINITIALIZED, S_OK,
    UNSUPPORTED, call, code, high, read_guid,
};
use crate::device;
use crate::f;
use crate::imports as k;
use crate::obj::{self, Kind};
use crate::ptr::{self, GuestPtr, addr_of, write_ptr};
/// The device paths FindDevice converts from ANSI (units with the NUL).
const PATH_UNITS: usize = 1024;

/// An IDirectInput object, whether this is its W pointer, and whether it
/// is initialized.
fn di(this: u64) -> (u64, bool, bool) {
    let (o, wide) = obj::split(this);
    (o, wide, obj::state(o) != 0)
}

/// A new IDirectInput object of `kind`: initialized with `version`, or
/// not (`version` 0, a class factory's).
pub fn new(kind: Kind, version: u32) -> u64 {
    obj::new(kind, u32::from(version != 0), version)
}

/// `HRESULT CreateDevice(REFGUID, LPDIRECTINPUTDEVICE8 *, LPUNKNOWN)`: the
/// device of the pointer's character set; an outer object is ignored (r2
/// `cd8w-outer`).
extern "system" fn create_device(this: Ptr, guid: Ptr, out: Ptr, _outer: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let guid = nt_types::wide(guid);
    let out = nt_types::wide(out);
    let (o, wide, init) = di(this);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    if !init {
        return NOTINITIALIZED;
    }
    if guid == 0 {
        return E_POINTER;
    }
    match device::new_device(guid, obj::kind(o).legacy(), obj::version(o), wide) {
        Ok(p) => {
            write_ptr(out, p);
            S_OK
        }
        Err(hr) => hr,
    }
}

/// `HRESULT CreateDeviceEx(REFGUID, REFIID, LPVOID *, LPUNKNOWN)`
/// (IDirectInput7): a legacy device's interfaces only (r2 `cdex7-*`).
extern "system" fn create_device_ex(this: Ptr, guid: Ptr, iid: Ptr, out: Ptr, _outer: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let guid = nt_types::wide(guid);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    let (o, _, init) = di(this);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    if iid == 0 {
        return E_POINTER;
    }
    let Some(wide) = Kind::Dev.pointer_for(&read_guid(iid)) else { return E_NOINTERFACE };
    if !init {
        return NOTINITIALIZED;
    }
    if guid == 0 {
        return E_POINTER;
    }
    match device::new_device(guid, true, obj::version(o), wide) {
        Ok(p) => {
            write_ptr(out, p);
            S_OK
        }
        Err(hr) => hr,
    }
}

/// `HRESULT EnumDevices(DWORD dwDevType, LPDIENUMDEVICESCALLBACK, LPVOID,
/// DWORD dwFlags)`: the list a page at a time into this DLL's buffer,
/// then the program's callback for each device, with no host lock held,
/// until DIENUM_STOP (0) (digest 4).
extern "system" fn enum_devices(this: Ptr, ty: u32, callback: Ptr, context: Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let (o, wide, init) = di(this);
    if !init {
        return NOTINITIALIZED;
    }
    if callback == 0 {
        return E_INVALIDARG;
    }
    let legacy = obj::kind(o).legacy();
    let size = if wide { size_of::<DiDeviceInstanceW>() } else { size_of::<DiDeviceInstanceA>() };
    let mut buf = [0u8; 8 * size_of::<DiDeviceInstanceW>()];
    let capacity = buf.len() / size;
    let mut first = 0u32;
    loop {
        let at = buf.as_mut_ptr() as u64;
        let r = call(&[
            sel::ENUM,
            u64::from(ty),
            u64::from(flags),
            u64::from(legacy),
            u64::from(wide),
            at,
            u64::from(first),
            capacity as u64,
        ]);
        let hr = code(r);
        if hr != S_OK {
            return hr;
        }
        let total = high(r.unwrap_or(0));
        let n = total.saturating_sub(first).min(capacity as u32);
        for i in 0..n {
            if ptr::call2(callback, at + u64::from(i) * size as u64, context) as u32 == 0 {
                return S_OK;
            }
        }
        first += n;
        if n == 0 || first >= total {
            return S_OK;
        }
    }
}

/// `HRESULT GetDeviceStatus(REFGUID)`.
extern "system" fn get_device_status(this: Ptr, guid: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let guid = nt_types::wide(guid);
    let (_, _, init) = di(this);
    if !init {
        return NOTINITIALIZED;
    }
    if guid == 0 {
        return E_POINTER;
    }
    let mut g = read_guid(guid);
    code(call(&[sel::STATUS, addr_of(&mut g)]))
}

/// `HRESULT RunControlPanel(HWND, DWORD)`: no control panel (D461).
extern "system" fn run_control_panel(_this: Ptr, _hwnd: SPtr, _flags: u32) -> u32 {
    UNSUPPORTED
}

/// `HRESULT Initialize(HINSTANCE, DWORD dwVersion)`: the creation rules;
/// a failed call leaves an initialized object initialized (r2
/// `init8-twice-*`).
extern "system" fn initialize(this: Ptr, hinst: Ptr, version: u32) -> u32 {
    let this = nt_types::wide(this);
    let hinst = nt_types::wide(hinst);
    let (o, _, _) = di(this);
    if !base::is_module(hinst) {
        return E_INVALIDARG;
    }
    let v = if obj::kind(o).legacy() { base::version_legacy(version) } else { base::version8(version) };
    if v != S_OK {
        return v;
    }
    obj::set_version(o, version);
    obj::set_state(o, 1);
    S_OK
}

/// `HRESULT FindDevice(REFGUID rguidClass, LPCTSTR ptszName, LPGUID
/// pguidInstance)`: uninitialized, DIERR_DEVICENOTREG (r2
/// `cf8-uninit-finddevice`). An A pointer's name is converted to UTF-16;
/// the instance GUID is written into this DLL's buffer and copied on S_OK.
extern "system" fn find_device(this: Ptr, class: Ptr, name: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let class = nt_types::wide(class);
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    let (_, wide, init) = di(this);
    if !init {
        return DEVICENOTREG;
    }
    let mut g = if class != 0 { read_guid(class) } else { Guid::default() };
    let class_at = if class != 0 { addr_of(&mut g) } else { 0 };
    let mut units = [0u16; PATH_UNITS];
    let name_at = if name == 0 || wide {
        name
    } else {
        // CP_ACP; a name too long for the buffer converts to "" (no device
        // has such a path).
        let n = k::MultiByteToWideChar(0, 0, name, -1, units.as_mut_ptr() as u64, PATH_UNITS as i32);
        if n <= 0 {
            units[0] = 0;
        }
        units.as_mut_ptr() as u64
    };
    let mut found = Guid::default();
    let out_at = if out != 0 { addr_of(&mut found) } else { 0 };
    let r = call(&[sel::FIND, class_at, name_at, out_at]);
    if r == Err(ERROR_NOACCESS) {
        // The class GUID is a copy and an A name converted here: only a W
        // name is read where the caller's pointer points.
        if wide && name != 0 {
            base::touch(name, 2 * (ptr::wcslen(name) as u64 + 1));
        }
        return E_POINTER;
    }
    let hr = code(r);
    if hr == S_OK && out != 0 {
        GuestPtr::<Guid>::new(out).write(found);
    }
    hr
}

/// `HRESULT EnumDevicesBySemantics(LPCTSTR, LPDIACTIONFORMAT,
/// LPDIENUMDEVICESBYSEMANTICSCB, LPVOID, DWORD)`: r2's E_INVALIDARG for a
/// NULL format or callback or a bad flag, else DIERR_UNSUPPORTED with the
/// restriction line (D461).
extern "system" fn enum_devices_by_semantics(
    this: Ptr,
    _user: Ptr,
    format: Ptr,
    callback: Ptr,
    _context: Ptr,
    flags: u32,
) -> u32 {
    let this = nt_types::wide(this);
    let format = nt_types::wide(format);
    let callback = nt_types::wide(callback);
    /// DIEDBSFL_VALID.
    const VALID: u32 = 0x7110;
    let (_, _, init) = di(this);
    if !init {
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
extern "system" fn configure_devices(_this: Ptr, _callback: Ptr, params: Ptr, _flags: u32, _context: Ptr) -> u32 {
    let params = nt_types::wide(params);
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
        f!(obj::add_ref_this),
        f!(obj::release_this),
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
        f!(obj::add_ref_this),
        f!(obj::release_this),
        f!(create_device),
        f!(enum_devices),
        f!(get_device_status),
        f!(run_control_panel),
        f!(initialize),
        f!(find_device),
        f!(create_device_ex),
    ]
}
