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
use nt_types::Ptr;

use guest_common::com::IUnknown;
use guest_common::field;
use guest_common::handle::{HModule, Handle};
use guest_common::hwnd::Hwnd;
use nt_types::abi::{
    DiDataFormat, DiDevCaps, DiDeviceInstanceW, DiDeviceObjectData, DiDeviceObjectInstanceA, DiDeviceObjectInstanceW,
    DiObjectDataFormat, DiPropHeader,
};
use nt_types::window::dinput as sel;

use crate::base::{
    self, DEVICENOTREG, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, Guid, Host, NOTINITIALIZED, S_FALSE, S_OK,
    UNSUPPORTED, call,
};
use crate::f;
use crate::imports::HeapBlock;
use crate::obj::{self, IDirectInputDevice, Kind, Object};
use crate::ptr::{self, GuestPtr};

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

    fn at(&mut self) -> GuestPtr<u8> {
        match &self.heap {
            Some(b) => GuestPtr::new(b.addr()),
            None => GuestPtr::of(&mut self.stack).cast(),
        }
    }
}

/// The device that a method was called on.
struct Called {
    object: Object,
    /// Through its W pointer.
    wide: bool,
    /// `None` while uninitialized.
    host: Option<Host>,
}

impl Called {
    fn on(this: GuestPtr<IDirectInputDevice>) -> Called {
        let (object, wide) = Object::of(this);
        Called { object, wide, host: Host::new(object.state()) }
    }
}

fn kind(legacy: bool) -> Kind {
    if legacy { Kind::Dev } else { Kind::Dev8 }
}

/// A new device for `guid`: its interface pointer (W or A), or the HRESULT
/// (D460: CreateDevice).
pub fn new_device(mut guid: Guid, legacy: bool, version: u32, wide: bool) -> Result<GuestPtr<IDirectInputDevice>, u32> {
    let made = call(&[sel::CREATE, ptr::addr_of(&mut guid), legacy.into(), 0]);
    if made.hr != S_OK {
        return Err(made.hr);
    }
    let Some(o) = Object::new(kind(legacy), made.high, version) else {
        if let Some(host) = Host::new(made.high) {
            host.close();
        }
        return Err(E_OUTOFMEMORY);
    };
    Ok(o.pointer(wide))
}

/// A device a class factory makes: uninitialized, no host device yet.
pub fn new_uninitialized(legacy: bool) -> Option<Object> {
    Object::new(kind(legacy), 0, 0)
}

/// Copy the answer in `room`, a struct of the `size` that the program said,
/// to `out` when the method answers S_OK.
fn give<T>(hr: u32, room: &[u8], size: u32, out: GuestPtr<T>) -> u32 {
    if hr == S_OK {
        ptr::write_bytes(out.cast(), &room[..room.len().min(size as usize)]);
    }
    hr
}

/// `HRESULT GetCapabilities(LPDIDEVCAPS)`: dwSize 24 or 44 (digest 5).
extern "system" fn get_capabilities(this: GuestPtr<IDirectInputDevice>, caps: GuestPtr<DiDevCaps>) -> u32 {
    let device = Called::on(this);
    if caps.is_null() {
        return E_POINTER;
    }
    let Some(host) = device.host else { return NOTINITIALIZED };
    let size = field!(caps, DiDevCaps.size).read();
    let mut room = [0u8; size_of::<DiDevCaps>()];
    let hr = host.call(sel::CAPS, &[size.into(), ptr::addr_of(&mut room)]).hr;
    give(hr, &room, size, caps)
}

/// `HRESULT GetDeviceInfo(LPDIDEVICEINSTANCE)`: the current and DirectX 3
/// sizes of the pointer's character set. `info` starts with its size, in
/// either set.
extern "system" fn get_device_info(this: GuestPtr<IDirectInputDevice>, info: GuestPtr<u32>) -> u32 {
    let device = Called::on(this);
    if info.is_null() {
        return E_POINTER;
    }
    let Some(host) = device.host else { return NOTINITIALIZED };
    let size = info.read();
    // DIDEVICEINSTANCEW: the larger of the two the operation writes.
    let mut room = [0u8; size_of::<DiDeviceInstanceW>()];
    let hr = host.call(sel::INFO, &[device.wide.into(), size.into(), ptr::addr_of(&mut room)]).hr;
    give(hr, &room, size, info)
}

/// `HRESULT GetObjectInfo(LPDIDEVICEOBJECTINSTANCE, DWORD dwObj, DWORD
/// dwHow)`. `info` starts with its size, in either character set.
extern "system" fn get_object_info(this: GuestPtr<IDirectInputDevice>, info: GuestPtr<u32>, obj: u32, how: u32) -> u32 {
    let device = Called::on(this);
    if info.is_null() {
        return E_POINTER;
    }
    let Some(host) = device.host else { return NOTINITIALIZED };
    let size = info.read();
    // DIDEVICEOBJECTINSTANCEW: the larger of the two the operation writes.
    let mut room = [0u8; size_of::<DiDeviceObjectInstanceW>()];
    let args = [obj.into(), how.into(), device.wide.into(), size.into(), ptr::addr_of(&mut room)];
    let hr = host.call(sel::OBJECT_INFO, &args).hr;
    give(hr, &room, size, info)
}

/// `HRESULT EnumObjects(LPDIENUMDEVICEOBJECTSCALLBACK, LPVOID, DWORD
/// dwFlags)`: the program's callback for each object, until DIENUM_STOP.
extern "system" fn enum_objects(this: GuestPtr<IDirectInputDevice>, callback: Ptr, context: Ptr, flags: u32) -> u32 {
    let device = Called::on(this);
    if callback == 0 {
        return E_INVALIDARG;
    }
    let Some(host) = device.host else { return NOTINITIALIZED };
    let objects = |records: u64, first: u32, capacity: u32| {
        host.call(sel::OBJECTS, &[flags.into(), device.wide.into(), records, first.into(), capacity.into()])
    };
    if device.wide {
        base::enumerate::<DiDeviceObjectInstanceW>(callback, context, |p| {
            objects(p.records.addr(), p.first, p.capacity)
        })
    } else {
        base::enumerate::<DiDeviceObjectInstanceA>(callback, context, |p| {
            objects(p.records.addr(), p.first, p.capacity)
        })
    }
}

/// `HRESULT GetProperty(REFGUID rguidProp, LPDIPROPHEADER pdiph)`: the
/// operation checks the header and writes it and the value into this DLL's
/// buffer; the value is copied to the caller's (S_OK, or S_FALSE for
/// USERNAME's empty string). `property` can also be a `MAKEDIPROP` number,
/// which the operation tells from an address.
extern "system" fn get_property(
    this: GuestPtr<IDirectInputDevice>,
    property: GuestPtr<Guid>,
    header: GuestPtr<DiPropHeader>,
) -> u32 {
    let Some(host) = Called::on(this).host else { return NOTINITIALIZED };
    let mut room = [0u8; PROPERTY_MAX];
    let got = host.call(sel::GET_PROP, &[property.addr(), header.addr(), ptr::addr_of(&mut room)]);
    if got.unread {
        base::touch_one(header);
        return E_POINTER;
    }
    if got.hr == S_OK || got.hr == S_FALSE {
        // The value, after the header, to the caller's.
        let size = (field!(header, DiPropHeader.size).read() as usize).min(PROPERTY_MAX);
        if size > HEADER {
            ptr::write_bytes(header.add(1).cast(), &room[HEADER..size]);
        }
    }
    got.hr
}

/// `HRESULT SetProperty(REFGUID rguidProp, LPCDIPROPHEADER pdiph)`:
/// `property` as [`get_property`]'s.
extern "system" fn set_property(
    this: GuestPtr<IDirectInputDevice>,
    property: GuestPtr<Guid>,
    header: GuestPtr<DiPropHeader>,
) -> u32 {
    let Some(host) = Called::on(this).host else { return NOTINITIALIZED };
    let set = host.call(sel::SET_PROP, &[property.addr(), header.addr()]);
    if set.unread {
        base::touch_one(header);
        base::touch(header.cast(), field!(header, DiPropHeader.size).read() as usize);
        return E_POINTER;
    }
    set.hr
}

/// `HRESULT Acquire(void)`: an uninitialized device answers E_INVALIDARG
/// (r2 `cfdev8-acquire-uninit`).
extern "system" fn acquire(this: GuestPtr<IDirectInputDevice>) -> u32 {
    Called::on(this).host.map_or(E_INVALIDARG, |host| host.call(sel::ACQUIRE, &[]).hr)
}

/// `HRESULT Unacquire(void)`.
extern "system" fn unacquire(this: GuestPtr<IDirectInputDevice>) -> u32 {
    Called::on(this).host.map_or(NOTINITIALIZED, |host| host.call(sel::UNACQUIRE, &[]).hr)
}

/// `HRESULT Poll(void)`.
extern "system" fn poll(this: GuestPtr<IDirectInputDevice>) -> u32 {
    Called::on(this).host.map_or(NOTINITIALIZED, |host| host.call(sel::POLL, &[]).hr)
}

/// `HRESULT GetDeviceState(DWORD cbData, LPVOID lpvData)`: exactly the
/// format's size, copied when the answer is S_OK.
extern "system" fn get_device_state(this: GuestPtr<IDirectInputDevice>, size: u32, data: GuestPtr<u8>) -> u32 {
    let device = Called::on(this);
    if data.is_null() {
        return E_POINTER;
    }
    let Some(host) = device.host else { return NOTINITIALIZED };
    // A size beyond minwine's largest format is never the format's: the
    // operation refuses it without writing.
    let n = u64::from(size).min(0x10_0000);
    let Some(mut s) = Scratch::new(n) else { return E_OUTOFMEMORY };
    let state = s.at();
    let hr = host.call(sel::STATE, &[size.into(), state.addr()]).hr;
    if hr == S_OK {
        ptr::copy(data.addr(), state.addr(), n);
    }
    hr
}

/// `HRESULT GetDeviceData(DWORD cbObjectData, LPDIDEVICEOBJECTDATA rgdod,
/// LPDWORD pdwInOut, DWORD dwFlags)`: the records into this DLL's buffer,
/// then the caller's buffer and count (digest 9, 13.3, 13.7).
extern "system" fn get_device_data(
    this: GuestPtr<IDirectInputDevice>,
    size: u32,
    records: GuestPtr<DiDeviceObjectData>,
    in_out: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let device = Called::on(this);
    if in_out.is_null() {
        return E_POINTER;
    }
    let Some(host) = device.host else { return NOTINITIALIZED };
    let count = in_out.read();
    let record = if device.object.kind().legacy() { RECORD_DX3 } else { RECORD };
    let wanted = if records.is_null() { 0 } else { u64::from(count.min(sel::MAX_RECORDS)) * u64::from(sel::RECORD) };
    let Some(mut s) = Scratch::new(wanted) else { return E_OUTOFMEMORY };
    let read = if records.is_null() { GuestPtr::null() } else { s.at() };
    // The operation knows the x64 record: this width's is asked for as that
    // one, and that one's size, if it is not this width's, as none.
    let asked = if size == RECORD {
        sel::RECORD
    } else if size == sel::RECORD {
        0
    } else {
        size
    };
    let got = host.call(sel::DATA, &[asked.into(), read.addr(), count.into(), flags.into()]);
    if got.hr == S_OK || got.hr == S_FALSE {
        // A legacy device answers a record size other than 16 with S_OK
        // and writes nothing (r3 `ld3-cb24-*`).
        if !records.is_null() && size == record {
            let n = got.high.min(count) as usize;
            if size == RECORD && RECORD != sel::RECORD {
                // Each without the high half of `uAppData`, its last field.
                for i in 0..n {
                    let theirs = read.add(i * sel::RECORD as usize);
                    ptr::copy(records.add(i).addr(), theirs.addr(), RECORD.into());
                }
            } else {
                ptr::copy(records.addr(), read.addr(), n as u64 * u64::from(size));
            }
        }
        in_out.write(got.high);
    }
    got.hr
}

/// `HRESULT SetDataFormat(LPCDIDATAFORMAT lpdf)`.
extern "system" fn set_data_format(this: GuestPtr<IDirectInputDevice>, format: GuestPtr<DiDataFormat>) -> u32 {
    let Some(host) = Called::on(this).host else { return NOTINITIALIZED };
    let set = host.call(sel::SET_FORMAT, &[format.addr()]);
    if set.unread {
        // The operation's reads, in its order: the header, the object
        // array, each object's GUID.
        base::touch_one(format);
        let count = field!(format, DiDataFormat.num_objs).read() as usize;
        let objects = nt_types::wide(field!(format, DiDataFormat.objects).read());
        let objects = GuestPtr::<DiObjectDataFormat>::new(objects);
        base::touch(objects.cast(), count * size_of::<DiObjectDataFormat>());
        for i in 0..count {
            let guid = nt_types::wide(field!(objects.add(i), DiObjectDataFormat.guid).read());
            let guid = GuestPtr::<Guid>::new(guid);
            if !guid.is_null() {
                base::touch_one(guid);
            }
        }
        return E_POINTER;
    }
    set.hr
}

/// `HRESULT SetEventNotification(HANDLE hEvent)`.
extern "system" fn set_event_notification(this: GuestPtr<IDirectInputDevice>, event: Handle) -> u32 {
    Called::on(this).host.map_or(NOTINITIALIZED, |host| host.call(sel::NOTIFY, &[event.wide()]).hr)
}

/// `HRESULT SetCooperativeLevel(HWND hwnd, DWORD dwFlags)`.
extern "system" fn set_cooperative_level(this: GuestPtr<IDirectInputDevice>, hwnd: Hwnd, flags: u32) -> u32 {
    let Some(host) = Called::on(this).host else { return NOTINITIALIZED };
    host.call(sel::SET_COOP, &[hwnd.wide(), flags.into()]).hr
}

/// `HRESULT RunControlPanel(HWND, DWORD)`: no control panel (D461).
extern "system" fn run_control_panel(_this: GuestPtr<IDirectInputDevice>, _hwnd: Hwnd, _flags: u32) -> u32 {
    UNSUPPORTED
}

/// `HRESULT Initialize(HINSTANCE hinst, DWORD dwVersion, REFGUID rguid)`:
/// the creation rules, then the GUID; again on an initialized device it
/// becomes the GUID's device (D460).
extern "system" fn initialize(
    this: GuestPtr<IDirectInputDevice>,
    hinst: HModule,
    version: u32,
    guid: GuestPtr<Guid>,
) -> u32 {
    let Called { object, host, .. } = Called::on(this);
    let legacy = object.kind().legacy();
    if let Err(hr) = base::check_creation(legacy, hinst, version) {
        return hr;
    }
    if guid.is_null() {
        return E_POINTER;
    }
    let mut guid = guid.read();
    let replaced = host.map_or(0, Host::id);
    let made = call(&[sel::CREATE, ptr::addr_of(&mut guid), legacy.into(), replaced.into()]);
    if made.hr == S_OK {
        object.set_state(made.high);
        object.set_version(version);
    }
    made.hr
}

// ------------------------------------------------------------ the answers that need no state (D461)

/// `HRESULT CreateEffect(REFGUID, LPCDIEFFECT, LPDIRECTINPUTEFFECT *,
/// LPUNKNOWN)`: no effects (D459 item 4); the output is NULL.
extern "system" fn create_effect(
    _this: GuestPtr<IDirectInputDevice>,
    _guid: GuestPtr<Guid>,
    _effect: Ptr,
    out: GuestPtr<GuestPtr<IUnknown>>,
    _outer: GuestPtr<IUnknown>,
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    out.write(GuestPtr::null());
    E_NOTIMPL
}

/// `HRESULT EnumEffects(LPDIENUMEFFECTSCALLBACK, LPVOID, DWORD)`: S_OK
/// with no callback.
extern "system" fn enum_effects(_this: GuestPtr<IDirectInputDevice>, callback: Ptr, _context: Ptr, _ty: u32) -> u32 {
    if callback == 0 { E_INVALIDARG } else { S_OK }
}

/// `HRESULT GetEffectInfo(LPDIEFFECTINFO, REFGUID)`: DIERR_DEVICENOTREG.
extern "system" fn get_effect_info(_this: GuestPtr<IDirectInputDevice>, info: Ptr, guid: GuestPtr<Guid>) -> u32 {
    if info == 0 || guid.is_null() { E_POINTER } else { DEVICENOTREG }
}

/// `HRESULT GetForceFeedbackState(LPDWORD)`: E_NOTIMPL, and the state
/// written as 0 (digest 5).
extern "system" fn get_force_feedback_state(_this: GuestPtr<IDirectInputDevice>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    out.write(0);
    E_NOTIMPL
}

/// `HRESULT SendForceFeedbackCommand(DWORD)`.
extern "system" fn send_force_feedback_command(_this: GuestPtr<IDirectInputDevice>, _flags: u32) -> u32 {
    E_NOTIMPL
}

/// `HRESULT EnumCreatedEffectObjects(LPDIENUMCREATEDEFFECTOBJECTSCALLBACK,
/// LPVOID, DWORD)`: none was created.
extern "system" fn enum_created_effect_objects(
    _this: GuestPtr<IDirectInputDevice>,
    callback: Ptr,
    _context: Ptr,
    flags: u32,
) -> u32 {
    if callback == 0 || flags != 0 { E_INVALIDARG } else { S_OK }
}

/// `HRESULT Escape(LPDIEFFESCAPE)`.
extern "system" fn escape(_this: GuestPtr<IDirectInputDevice>, _escape: Ptr) -> u32 {
    E_NOTIMPL
}

/// `HRESULT SendDeviceData(DWORD, LPCDIDEVICEOBJECTDATA, LPDWORD, DWORD)`:
/// the operation's answer; E_NOTIMPL sets the count to 0 (digest 13.6).
extern "system" fn send_device_data(
    this: GuestPtr<IDirectInputDevice>,
    _size: u32,
    _records: GuestPtr<DiDeviceObjectData>,
    in_out: GuestPtr<u32>,
    _flags: u32,
) -> u32 {
    let device = Called::on(this);
    if in_out.is_null() {
        return E_POINTER;
    }
    let Some(host) = device.host else { return NOTINITIALIZED };
    let hr = host.call(sel::SEND, &[]).hr;
    if hr == E_NOTIMPL {
        in_out.write(0);
    }
    hr
}

/// `HRESULT EnumEffectsInFile(LPCTSTR, ...)` and `WriteEffectToFile`: no
/// effects (D459 item 4).
extern "system" fn enum_effects_in_file(
    _this: GuestPtr<IDirectInputDevice>,
    _name: Ptr,
    _callback: Ptr,
    _context: Ptr,
    _flags: u32,
) -> u32 {
    UNSUPPORTED
}

extern "system" fn write_effect_to_file(
    _this: GuestPtr<IDirectInputDevice>,
    _name: Ptr,
    _n: u32,
    _effects: Ptr,
    _flags: u32,
) -> u32 {
    UNSUPPORTED
}

/// `HRESULT BuildActionMap(LPDIACTIONFORMAT, LPCTSTR, DWORD)` and
/// SetActionMap: r2's E_INVALIDARG for a NULL format, else
/// DIERR_UNSUPPORTED with the restriction line (D461).
extern "system" fn build_action_map(_this: GuestPtr<IDirectInputDevice>, format: Ptr, _user: Ptr, _flags: u32) -> u32 {
    if format == 0 {
        return E_INVALIDARG;
    }
    base::action_mapping_absent("BuildActionMap");
    UNSUPPORTED
}

extern "system" fn set_action_map(_this: GuestPtr<IDirectInputDevice>, format: Ptr, _user: Ptr, _flags: u32) -> u32 {
    if format == 0 {
        return E_INVALIDARG;
    }
    base::action_mapping_absent("SetActionMap");
    UNSUPPORTED
}

/// `HRESULT GetImageInfo(LPDIDEVICEIMAGEINFOHEADER)`: r2's E_POINTER for
/// NULL, else DIERR_UNSUPPORTED.
extern "system" fn get_image_info(_this: GuestPtr<IDirectInputDevice>, header: Ptr) -> u32 {
    if header == 0 {
        return E_POINTER;
    }
    base::action_mapping_absent("GetImageInfo");
    UNSUPPORTED
}

/// How many of [`methods`] a legacy device has: IDirectInputDevice7's.
pub const LEGACY_METHODS: usize = 29;

/// IDirectInputDevice8's vtable; a legacy device's is its first
/// [`LEGACY_METHODS`].
pub fn methods() -> [u64; 32] {
    [
        f!(obj::query_interface),
        f!(obj::add_ref),
        f!(obj::release),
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
