//! The device objects (D460, D461): IDirectInputDevice8 (W and A) and the
//! legacy IDirectInputDevice, 2 and 7 (W and A), thin shells over a host
//! device id. Every method that needs state goes to operation 113; the
//! answers that need none (the force-feedback methods, Escape, the action
//! mapping) are given here, as D461 and digest 5 say.
//!
//! Outputs follow D457's design: the operation writes into this DLL's own
//! buffer, copied to the caller's only when the HRESULT says the method
//! wrote. Inputs the operation reads where the caller's pointer points (a
//! data format, a property header); when it could not read them
//! (ERROR_NOACCESS) the same reads are made here, so the access violation
//! is the caller's, in its thread.

use core::mem::size_of;
use nt_types::{Ptr, SPtr};

use guest_common::field;
use nt_types::abi::{
    DiDataFormat, DiDevCaps, DiDeviceInstanceW, DiDeviceObjectData, DiDeviceObjectInstanceA, DiDeviceObjectInstanceW,
    DiObjectDataFormat, DiPropHeader,
};
use nt_types::window::dinput as sel;

use crate::base::{
    self, DEVICENOTREG, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, ERROR_NOACCESS, Guid, NOTINITIALIZED,
    S_FALSE, S_OK, UNSUPPORTED, call, code, high, read_guid,
};
use crate::f;
use crate::imports::HeapBlock;
use crate::obj::{self, Kind};
use crate::ptr::{self, GuestPtr, addr_of, read_u32, write_ptr, write_u32};

/// The most bytes GetProperty writes: a bound over every property's
/// structure (DIPROPGUIDANDPATH's 552 the largest), not one of them.
const PROPERTY_MAX: usize = 600;
/// DIPROPHEADER, which every property's structure starts with.
const HEADER: usize = size_of::<DiPropHeader>();
/// DIDEVICEOBJECTDATA, and DIDEVICEOBJECTDATA_DX3.
const RECORD: u32 = size_of::<DiDeviceObjectData>() as u32;
const RECORD_DX3: u32 = DiDeviceObjectData::DX3_SIZE as u32;

/// A buffer of the DLL's own for an answer: on the stack when small, else
/// on the heap.
struct Scratch {
    heap: Option<HeapBlock>,
    stack: [u8; 2048],
}

impl Scratch {
    fn new(n: u64) -> Option<Scratch> {
        let heap = if n > 2048 { Some(HeapBlock::new_zeroed(n)?) } else { None };
        Some(Scratch { heap, stack: [0; 2048] })
    }

    fn addr(&mut self) -> u64 {
        match &self.heap {
            Some(b) => b.addr(),
            None => self.stack.as_mut_ptr() as u64,
        }
    }
}

/// A device's object, whether this is its W pointer, and its host id (0
/// while uninitialized).
fn dev(this: u64) -> (u64, bool, u32) {
    let (o, wide) = obj::split(this);
    (o, wide, obj::state(o))
}

/// A new device for the GUID at `guid` (a copy is passed): its interface
/// pointer (W or A), or the HRESULT (D460: CreateDevice).
pub fn new_device(guid: u64, legacy: bool, version: u32, wide: bool) -> Result<u64, u32> {
    let mut g = read_guid(guid);
    let r = call(&[sel::CREATE, addr_of(&mut g), u64::from(legacy), 0]);
    let hr = code(r);
    if hr != S_OK {
        return Err(hr);
    }
    let id = high(r.unwrap_or(0));
    let o = obj::new(if legacy { Kind::Dev } else { Kind::Dev8 }, id, version);
    if o == 0 {
        let _ = call(&[sel::CLOSE, u64::from(id)]);
        return Err(E_OUTOFMEMORY);
    }
    Ok(obj::pointer(o, wide))
}

/// A device a class factory makes: uninitialized, no host device yet.
pub fn new_uninitialized(legacy: bool) -> u64 {
    obj::new(if legacy { Kind::Dev } else { Kind::Dev8 }, 0, 0)
}

/// A query into the DLL's buffer of `size` bytes, copied to `out` when it
/// answers S_OK.
fn query(args: &[u64], size: u32, buf: &mut [u8], out: u64) -> u32 {
    let mut a = [0u64; 8];
    a[..args.len()].copy_from_slice(args);
    a[args.len()] = buf.as_mut_ptr() as u64;
    let hr = code(call(&a[..=args.len()]));
    if hr == S_OK {
        ptr::copy(out, buf.as_ptr() as u64, u64::from(size).min(buf.len() as u64));
    }
    hr
}

/// `HRESULT GetCapabilities(LPDIDEVCAPS)`: dwSize 24 or 44 (digest 5).
extern "system" fn get_capabilities(this: Ptr, caps: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let caps = nt_types::wide(caps);
    let (_, _, id) = dev(this);
    if caps == 0 {
        return E_POINTER;
    }
    if id == 0 {
        return NOTINITIALIZED;
    }
    let size = read_u32(caps);
    let mut b = [0u8; size_of::<DiDevCaps>()];
    query(&[sel::CAPS, u64::from(id), u64::from(size)], size, &mut b, caps)
}

/// `HRESULT GetDeviceInfo(LPDIDEVICEINSTANCE)`: the current and DirectX 3
/// sizes of the pointer's character set.
extern "system" fn get_device_info(this: Ptr, info: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let info = nt_types::wide(info);
    let (_, wide, id) = dev(this);
    if info == 0 {
        return E_POINTER;
    }
    if id == 0 {
        return NOTINITIALIZED;
    }
    let size = read_u32(info);
    // DIDEVICEINSTANCEW: the larger of the two the operation writes.
    let mut b = [0u8; size_of::<DiDeviceInstanceW>()];
    query(&[sel::INFO, u64::from(id), u64::from(wide), u64::from(size)], size, &mut b, info)
}

/// `HRESULT GetObjectInfo(LPDIDEVICEOBJECTINSTANCE, DWORD dwObj, DWORD
/// dwHow)`.
extern "system" fn get_object_info(this: Ptr, info: Ptr, obj: u32, how: u32) -> u32 {
    let this = nt_types::wide(this);
    let info = nt_types::wide(info);
    let (_, wide, id) = dev(this);
    if info == 0 {
        return E_POINTER;
    }
    if id == 0 {
        return NOTINITIALIZED;
    }
    let size = read_u32(info);
    // DIDEVICEOBJECTINSTANCEW: the larger of the two the operation writes.
    let mut b = [0u8; size_of::<DiDeviceObjectInstanceW>()];
    let args = [sel::OBJECT_INFO, u64::from(id), u64::from(obj), u64::from(how), u64::from(wide), u64::from(size)];
    query(&args, size, &mut b, info)
}

/// `HRESULT EnumObjects(LPDIENUMDEVICEOBJECTSCALLBACK, LPVOID, DWORD
/// dwFlags)`: the list a page at a time into this DLL's buffer, then the
/// program's callback for each entry, with no host lock held, until
/// DIENUM_STOP (0).
extern "system" fn enum_objects(this: Ptr, callback: Ptr, context: Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let (_, wide, id) = dev(this);
    if callback == 0 {
        return E_INVALIDARG;
    }
    if id == 0 {
        return NOTINITIALIZED;
    }
    let size = if wide { size_of::<DiDeviceObjectInstanceW>() } else { size_of::<DiDeviceObjectInstanceA>() };
    let mut buf = [0u8; 16 * size_of::<DiDeviceObjectInstanceW>()];
    let capacity = buf.len() / size;
    let mut first = 0u32;
    loop {
        let at = buf.as_mut_ptr() as u64;
        let r = call(&[
            sel::OBJECTS,
            u64::from(id),
            u64::from(flags),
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

/// `HRESULT GetProperty(REFGUID rguidProp, LPDIPROPHEADER pdiph)`: the
/// operation checks the header and writes it and the value into this DLL's
/// buffer; the value is copied to the caller's (S_OK, or S_FALSE for
/// USERNAME's empty string).
extern "system" fn get_property(this: Ptr, property: Ptr, header: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let property = nt_types::wide(property);
    let header = nt_types::wide(header);
    let (_, _, id) = dev(this);
    if id == 0 {
        return NOTINITIALIZED;
    }
    let mut b = [0u8; PROPERTY_MAX];
    let r = call(&[sel::GET_PROP, u64::from(id), property, header, b.as_mut_ptr() as u64]);
    let h = GuestPtr::<DiPropHeader>::new(header);
    if r == Err(ERROR_NOACCESS) {
        base::touch_one(h);
        return E_POINTER;
    }
    let hr = code(r);
    if hr == S_OK || hr == S_FALSE {
        // The value, after the header, to the caller's.
        let size = (field!(h, DiPropHeader.size).read() as usize).min(PROPERTY_MAX);
        if size > HEADER {
            ptr::copy(h.add(1).addr(), b[HEADER..].as_ptr() as u64, (size - HEADER) as u64);
        }
    }
    hr
}

/// `HRESULT SetProperty(REFGUID rguidProp, LPCDIPROPHEADER pdiph)`.
extern "system" fn set_property(this: Ptr, property: Ptr, header: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let property = nt_types::wide(property);
    let header = nt_types::wide(header);
    let (_, _, id) = dev(this);
    if id == 0 {
        return NOTINITIALIZED;
    }
    let r = call(&[sel::SET_PROP, u64::from(id), property, header]);
    if r == Err(ERROR_NOACCESS) {
        let h = GuestPtr::<DiPropHeader>::new(header);
        base::touch_one(h);
        base::touch(header, u64::from(field!(h, DiPropHeader.size).read()));
        return E_POINTER;
    }
    code(r)
}

/// `HRESULT Acquire(void)`: an uninitialized device answers E_INVALIDARG
/// (r2 `cfdev8-acquire-uninit`).
extern "system" fn acquire(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let (_, _, id) = dev(this);
    if id == 0 {
        return E_INVALIDARG;
    }
    code(call(&[sel::ACQUIRE, u64::from(id)]))
}

/// `HRESULT Unacquire(void)`.
extern "system" fn unacquire(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    simple(this, sel::UNACQUIRE)
}

/// `HRESULT Poll(void)`.
extern "system" fn poll(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    simple(this, sel::POLL)
}

fn simple(this: u64, selector: u64) -> u32 {
    let (_, _, id) = dev(this);
    if id == 0 {
        return NOTINITIALIZED;
    }
    code(call(&[selector, u64::from(id)]))
}

/// `HRESULT GetDeviceState(DWORD cbData, LPVOID lpvData)`: exactly the
/// format's size, copied when the answer is S_OK.
extern "system" fn get_device_state(this: Ptr, size: u32, data: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let data = nt_types::wide(data);
    let (_, _, id) = dev(this);
    if data == 0 {
        return E_POINTER;
    }
    if id == 0 {
        return NOTINITIALIZED;
    }
    // A size beyond minwine's largest format is never the format's: the
    // operation refuses it without writing.
    let n = u64::from(size).min(0x10_0000);
    let Some(mut s) = Scratch::new(n) else { return E_OUTOFMEMORY };
    let at = s.addr();
    let hr = code(call(&[sel::STATE, u64::from(id), u64::from(size), at]));
    if hr == S_OK {
        ptr::copy(data, at, n);
    }
    hr
}

/// `HRESULT GetDeviceData(DWORD cbObjectData, LPDIDEVICEOBJECTDATA rgdod,
/// LPDWORD pdwInOut, DWORD dwFlags)`: the records into this DLL's buffer,
/// then the caller's buffer and count (digest 9, 13.3, 13.7).
extern "system" fn get_device_data(this: Ptr, size: u32, records: Ptr, in_out: Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let records = nt_types::wide(records);
    let in_out = nt_types::wide(in_out);
    let (o, _, id) = dev(this);
    if in_out == 0 {
        return E_POINTER;
    }
    if id == 0 {
        return NOTINITIALIZED;
    }
    let count = read_u32(in_out);
    let record = if obj::kind(o).legacy() { RECORD_DX3 } else { RECORD };
    let wanted = if records == 0 { 0 } else { u64::from(count.min(sel::MAX_RECORDS)) * u64::from(sel::RECORD) };
    let Some(mut s) = Scratch::new(wanted) else { return E_OUTOFMEMORY };
    let at = if records == 0 { 0 } else { s.addr() };
    // The operation knows the x64 record: this width's is asked for as that
    // one, and that one's size, if it is not this width's, as none.
    let asked = if size == RECORD {
        sel::RECORD
    } else if size == sel::RECORD {
        0
    } else {
        size
    };
    let r = call(&[sel::DATA, u64::from(id), u64::from(asked), at, u64::from(count), u64::from(flags)]);
    let hr = code(r);
    if hr == S_OK || hr == S_FALSE {
        let n = high(r.unwrap_or(0));
        // A legacy device answers a record size other than 16 with S_OK
        // and writes nothing (r3 `ld3-cb24-*`).
        if records != 0 && size == record {
            let n = u64::from(n.min(count));
            if size == RECORD && RECORD != sel::RECORD {
                // Each without the high half of `uAppData`, its last field.
                for i in 0..n {
                    ptr::copy(records + i * u64::from(RECORD), at + i * u64::from(sel::RECORD), u64::from(RECORD));
                }
            } else {
                ptr::copy(records, at, n * u64::from(size));
            }
        }
        write_u32(in_out, n);
    }
    hr
}

/// `HRESULT SetDataFormat(LPCDIDATAFORMAT lpdf)`.
extern "system" fn set_data_format(this: Ptr, format: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let format = nt_types::wide(format);
    let (_, _, id) = dev(this);
    if id == 0 {
        return NOTINITIALIZED;
    }
    let r = call(&[sel::SET_FORMAT, u64::from(id), format]);
    if r == Err(ERROR_NOACCESS) {
        // The operation's reads, in its order: the header, the object
        // array, each object's GUID.
        let f = GuestPtr::<DiDataFormat>::new(format);
        base::touch_one(f);
        let count = field!(f, DiDataFormat.num_objs).read() as usize;
        let array = GuestPtr::<DiObjectDataFormat>::new(nt_types::wide(field!(f, DiDataFormat.objects).read()));
        base::touch(array.addr(), (count * size_of::<DiObjectDataFormat>()) as u64);
        for i in 0..count {
            let g = field!(array.add(i), DiObjectDataFormat.guid).read();
            if g != 0 {
                base::touch_one(GuestPtr::<Guid>::new(nt_types::wide(g)));
            }
        }
        return E_POINTER;
    }
    code(r)
}

/// `HRESULT SetEventNotification(HANDLE hEvent)`.
extern "system" fn set_event_notification(this: Ptr, event: SPtr) -> u32 {
    let this = nt_types::wide(this);
    let event = nt_types::wide_s(event);
    let (_, _, id) = dev(this);
    if id == 0 {
        return NOTINITIALIZED;
    }
    code(call(&[sel::NOTIFY, u64::from(id), event]))
}

/// `HRESULT SetCooperativeLevel(HWND hwnd, DWORD dwFlags)`.
extern "system" fn set_cooperative_level(this: Ptr, hwnd: SPtr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let hwnd = nt_types::wide_s(hwnd);
    let (_, _, id) = dev(this);
    if id == 0 {
        return NOTINITIALIZED;
    }
    code(call(&[sel::SET_COOP, u64::from(id), hwnd, u64::from(flags)]))
}

/// `HRESULT RunControlPanel(HWND, DWORD)`: no control panel (D461).
extern "system" fn run_control_panel(_this: Ptr, _hwnd: SPtr, _flags: u32) -> u32 {
    UNSUPPORTED
}

/// `HRESULT Initialize(HINSTANCE hinst, DWORD dwVersion, REFGUID rguid)`:
/// the creation rules, then the GUID; again on an initialized device it
/// becomes the GUID's device (D460).
extern "system" fn initialize(this: Ptr, hinst: Ptr, version: u32, guid: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let hinst = nt_types::wide(hinst);
    let guid = nt_types::wide(guid);
    let (o, _, id) = dev(this);
    let legacy = obj::kind(o).legacy();
    if !base::is_module(hinst) {
        return E_INVALIDARG;
    }
    let v = if legacy { base::version_legacy(version) } else { base::version8(version) };
    if v != S_OK {
        return v;
    }
    if guid == 0 {
        return E_POINTER;
    }
    let mut g = read_guid(guid);
    let r = call(&[sel::CREATE, addr_of(&mut g), u64::from(legacy), u64::from(id)]);
    let hr = code(r);
    if hr == S_OK {
        obj::set_state(o, high(r.unwrap_or(0)));
        obj::set_version(o, version);
    }
    hr
}

// ------------------------------------------------------------ the answers that need no state (D461)

/// `HRESULT CreateEffect(REFGUID, LPCDIEFFECT, LPDIRECTINPUTEFFECT *,
/// LPUNKNOWN)`: no effects (D459 item 4); the output is NULL.
extern "system" fn create_effect(_this: Ptr, _guid: Ptr, _effect: Ptr, out: Ptr, _outer: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    E_NOTIMPL
}

/// `HRESULT EnumEffects(LPDIENUMEFFECTSCALLBACK, LPVOID, DWORD)`: S_OK
/// with no callback.
extern "system" fn enum_effects(_this: Ptr, callback: Ptr, _context: Ptr, _ty: u32) -> u32 {
    let callback = nt_types::wide(callback);
    if callback == 0 { E_INVALIDARG } else { S_OK }
}

/// `HRESULT GetEffectInfo(LPDIEFFECTINFO, REFGUID)`: DIERR_DEVICENOTREG.
extern "system" fn get_effect_info(_this: Ptr, info: Ptr, guid: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let guid = nt_types::wide(guid);
    if info == 0 || guid == 0 { E_POINTER } else { DEVICENOTREG }
}

/// `HRESULT GetForceFeedbackState(LPDWORD)`: E_NOTIMPL, and the state
/// written as 0 (digest 5).
extern "system" fn get_force_feedback_state(_this: Ptr, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_u32(out, 0);
    E_NOTIMPL
}

/// `HRESULT SendForceFeedbackCommand(DWORD)`.
extern "system" fn send_force_feedback_command(_this: Ptr, _flags: u32) -> u32 {
    E_NOTIMPL
}

/// `HRESULT EnumCreatedEffectObjects(LPDIENUMCREATEDEFFECTOBJECTSCALLBACK,
/// LPVOID, DWORD)`: none was created.
extern "system" fn enum_created_effect_objects(_this: Ptr, callback: Ptr, _context: Ptr, flags: u32) -> u32 {
    let callback = nt_types::wide(callback);
    if callback == 0 || flags != 0 { E_INVALIDARG } else { S_OK }
}

/// `HRESULT Escape(LPDIEFFESCAPE)`.
extern "system" fn escape(_this: Ptr, _escape: Ptr) -> u32 {
    E_NOTIMPL
}

/// `HRESULT SendDeviceData(DWORD, LPCDIDEVICEOBJECTDATA, LPDWORD, DWORD)`:
/// the operation's answer; E_NOTIMPL sets the count to 0 (digest 13.6).
extern "system" fn send_device_data(this: Ptr, _size: u32, _records: Ptr, in_out: Ptr, _flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let in_out = nt_types::wide(in_out);
    let (_, _, id) = dev(this);
    if in_out == 0 {
        return E_POINTER;
    }
    if id == 0 {
        return NOTINITIALIZED;
    }
    let hr = code(call(&[sel::SEND, u64::from(id)]));
    if hr == E_NOTIMPL {
        write_u32(in_out, 0);
    }
    hr
}

/// `HRESULT EnumEffectsInFile(LPCTSTR, ...)` and `WriteEffectToFile`: no
/// effects (D459 item 4).
extern "system" fn enum_effects_in_file(_this: Ptr, _name: Ptr, _callback: Ptr, _context: Ptr, _flags: u32) -> u32 {
    UNSUPPORTED
}

extern "system" fn write_effect_to_file(_this: Ptr, _name: Ptr, _n: u32, _effects: Ptr, _flags: u32) -> u32 {
    UNSUPPORTED
}

/// `HRESULT BuildActionMap(LPDIACTIONFORMAT, LPCTSTR, DWORD)` and
/// SetActionMap: r2's E_INVALIDARG for a NULL format, else
/// DIERR_UNSUPPORTED with the restriction line (D461).
extern "system" fn build_action_map(_this: Ptr, format: Ptr, _user: Ptr, _flags: u32) -> u32 {
    let format = nt_types::wide(format);
    if format == 0 {
        return E_INVALIDARG;
    }
    base::action_mapping_absent("BuildActionMap");
    UNSUPPORTED
}

extern "system" fn set_action_map(_this: Ptr, format: Ptr, _user: Ptr, _flags: u32) -> u32 {
    let format = nt_types::wide(format);
    if format == 0 {
        return E_INVALIDARG;
    }
    base::action_mapping_absent("SetActionMap");
    UNSUPPORTED
}

/// `HRESULT GetImageInfo(LPDIDEVICEIMAGEINFOHEADER)`: r2's E_POINTER for
/// NULL, else DIERR_UNSUPPORTED.
extern "system" fn get_image_info(_this: Ptr, header: Ptr) -> u32 {
    let header = nt_types::wide(header);
    if header == 0 {
        return E_POINTER;
    }
    base::action_mapping_absent("GetImageInfo");
    UNSUPPORTED
}

/// IDirectInputDevice8's vtable; a legacy device's is its first 29 slots
/// (IDirectInputDevice7's).
pub fn methods() -> [u64; 32] {
    [
        f!(obj::query_interface),
        f!(obj::add_ref_this),
        f!(obj::release_this),
        f!(get_capabilities),
        f!(enum_objects),
        f!(get_property),
        f!(set_property),
        f!(acquire),
        f!(unacquire),
        f!(get_device_state),
        f!(get_device_data),
        f!(set_data_format),
        f!(set_event_notification),
        f!(set_cooperative_level),
        f!(get_object_info),
        f!(get_device_info),
        f!(run_control_panel),
        f!(initialize),
        // IDirectInputDevice2.
        f!(create_effect),
        f!(enum_effects),
        f!(get_effect_info),
        f!(get_force_feedback_state),
        f!(send_force_feedback_command),
        f!(enum_created_effect_objects),
        f!(escape),
        f!(poll),
        f!(send_device_data),
        // IDirectInputDevice7.
        f!(enum_effects_in_file),
        f!(write_effect_to_file),
        // IDirectInputDevice8.
        f!(build_action_map),
        f!(set_action_map),
        f!(get_image_info),
    ]
}
