//! winmm's COM client of our mmdevapi.dll (D500, D513 items 1, 2 and 5).
//! Everything here runs on the worker thread ([`crate::worker`]), which is
//! in the MTA: the device enumerator, the endpoint list and the clients'
//! activation (fixed through `IMMDevice::Activate`, following through
//! `ActivateAudioInterfaceAsync`).
//!
//! combase and mmdevapi are loaded by the worker's first call (D500 item
//! 7); nothing is imported statically.

use guest_common::com::{
    Guid, IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler, IAudioClient, IMMDevice,
    IMMDeviceCollection, IMMDeviceEnumerator, IPropertyStore, IUnknown, given, guid_at,
};
use guest_common::field;
use guest_common::heap::{Block, Family};
use nt_types::abi::{IActivateAudioInterfaceCompletionHandlerVtbl, IUnknownVtbl, PropVariant};
use wasapi::guid as g;
use wasapi::hr;
use wasapi::props::PKEY_DEVICE_FRIENDLYNAME;

use crate::imports::{self as k, HeapBlock, RwLock};
use crate::ptr::{GuestFn, GuestPtr, Signature};
use crate::{Handle, base, f, strings};

/// The longest endpoint ID kept (minwine's are 55 units, D480).
pub const ID_UNITS: usize = 64;
/// The friendly name kept: `szPname` takes 31 characters.
pub const NAME_UNITS: usize = 32;

const COINIT_MULTITHREADED: u32 = 0;
const CLSCTX_ALL: u32 = 0x17;
const E_RENDER: u32 = 0;
const E_CONSOLE: u32 = 0;
const DEVICE_STATE_ACTIVE: u32 = 1;
const STGM_READ: u32 = 0;
const VT_LPWSTR: u16 = 31;

type CoInitializeEx = extern "system" fn(reserved: GuestPtr<u8>, coinit: u32) -> u32;
type CoCreateInstance = extern "system" fn(
    clsid: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    context: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32;
type CoTaskMemFree = extern "system" fn(block: GuestPtr<u8>);
type PropVariantClear = extern "system" fn(value: GuestPtr<PropVariant>) -> u32;
/// `minwine_com_internal_thread`.
type NoArguments = extern "system" fn();
type ActivateAudioInterfaceAsync = extern "system" fn(
    path: GuestPtr<u16>,
    iid: GuestPtr<Guid>,
    params: GuestPtr<PropVariant>,
    handler: GuestPtr<IActivateAudioInterfaceCompletionHandler>,
    operation: GuestPtr<GuestPtr<IActivateAudioInterfaceAsyncOperation>>,
) -> u32;

/// The functions that free what the endpoints return, once [`init`] looked
/// for them.
#[derive(Clone, Copy)]
struct Frees {
    co_task_mem: Option<GuestFn<CoTaskMemFree>>,
    prop_variant: Option<GuestFn<PropVariantClear>>,
}

/// The completion handler and the event it sets.
#[derive(Clone, Copy)]
struct Completion {
    handler: GuestPtr<CompletionHandler>,
    done: Handle,
}

/// What [`init`] makes and finds, once.
struct Com {
    frees: Frees,
    activate_async: Option<GuestFn<ActivateAudioInterfaceAsync>>,
    enumerator: GuestPtr<IMMDeviceEnumerator>,
    completion: Option<Completion>,
}

/// Only [`init`] writes it. It is read to copy one field out, never across a
/// call.
static COM: RwLock<Com> = RwLock::new(Com {
    frees: Frees { co_task_mem: None, prop_variant: None },
    activate_async: None,
    enumerator: GuestPtr::null(),
    completion: None,
});

/// The export `name` of `dll`, loading it.
fn export<F: Signature>(dll: &str, name: &core::ffi::CStr) -> Option<GuestFn<F>> {
    match base::proc(dll, name) {
        0 => None,
        addr => Some(GuestFn::new(addr)),
    }
}

/// The worker's COM: the MTA, the enumerator, the completion handler. An
/// HRESULT when any part failed (the device calls then see no device).
pub fn init() -> Result<(), u32> {
    let co_init = export::<CoInitializeEx>("combase.dll", c"CoInitializeEx");
    let co_create = export::<CoCreateInstance>("combase.dll", c"CoCreateInstance");
    let frees = Frees {
        co_task_mem: export("combase.dll", c"CoTaskMemFree"),
        prop_variant: export("combase.dll", c"PropVariantClear"),
    };
    let activate_async = export("mmdevapi.dll", c"ActivateAudioInterfaceAsync");
    let (Some(co_init), Some(co_create)) = (co_init, co_create) else { return Err(hr::E_FAIL) };
    // minwine's own thread: its MTA is not the program's (D561).
    if let Some(internal) = export::<NoArguments>("combase.dll", c"minwine_com_internal_thread") {
        internal.call(());
    }
    co_init.call((GuestPtr::null(), COINIT_MULTITHREADED));
    let mut enumerator = GuestPtr::<IMMDeviceEnumerator>::null();
    let h = co_create.call((
        guid_at(&g::CLSID_MMDEVICEENUMERATOR),
        GuestPtr::null(),
        CLSCTX_ALL,
        guid_at(&g::IID_IMMDEVICEENUMERATOR),
        GuestPtr::of(&mut enumerator).cast(),
    ));
    let enumerator = given(h, enumerator)?;
    let completion = make_handler();
    *COM.write() = Com { frees, activate_async, enumerator, completion };
    Ok(())
}

/// The device enumerator (NULL when [`init`] failed).
fn enumerator() -> GuestPtr<IMMDeviceEnumerator> {
    COM.read().enumerator
}

/// CoTaskMem through combase's export, resolved at run time (winmm does
/// not import combase): winmm only frees the strings endpoints return.
struct CoTaskMem;

impl Family for CoTaskMem {
    const NAME: &'static str = "CoTaskBlock";
    const ZEROED: u32 = 0;
    fn allocate(_flags: u32, _len: u64) -> u64 {
        0
    }
    fn reallocate(_block: u64, _flags: u32, _len: u64) -> u64 {
        0
    }
    fn free(block: u64) {
        let free = COM.read().frees.co_task_mem;
        if let Some(free) = free {
            free.call((GuestPtr::new(block),));
        }
    }
}

type CoTaskBlock = Block<CoTaskMem>;

/// An endpoint as winmm keeps it: its ID and its friendly name, each
/// NUL-terminated and cut to fit.
#[derive(Clone, Copy)]
pub struct Endpoint {
    pub id: [u16; ID_UNITS],
    pub name: [u16; NAME_UNITS],
}

impl Endpoint {
    pub const fn empty() -> Endpoint {
        Endpoint { id: [0; ID_UNITS], name: [0; NAME_UNITS] }
    }

    /// The ID's units without the NUL.
    pub fn id(&self) -> &[u16] {
        let n = self.id.iter().position(|&c| c == 0).unwrap_or(ID_UNITS);
        &self.id[..n]
    }

    pub fn name(&self) -> &[u16] {
        let n = self.name.iter().position(|&c| c == 0).unwrap_or(NAME_UNITS);
        &self.name[..n]
    }
}

/// Copy the NUL-terminated string at `p` into `d`, cut to `d.len() - 1`.
fn copy_str(p: GuestPtr<u16>, d: &mut [u16]) {
    let last = d.len() - 1;
    if strings::copy_in(p, &mut d[..last]).is_none() {
        d[last] = 0;
    }
}

/// `IMMDevice::GetId` into `d`.
fn device_id(device: GuestPtr<IMMDevice>, d: &mut [u16]) -> bool {
    let mut id = GuestPtr::<u16>::null();
    if device.get_id(GuestPtr::of(&mut id)) != hr::S_OK {
        return false;
    }
    let Some(id) = CoTaskBlock::from_raw(id.addr()) else { return false };
    copy_str(GuestPtr::new(id.addr()), d);
    true
}

/// The friendly name of `device` into `d` (empty when it has none).
fn friendly_name(device: GuestPtr<IMMDevice>, d: &mut [u16]) {
    d[0] = 0;
    let mut store = GuestPtr::<IPropertyStore>::null();
    let h = device.open_property_store(STGM_READ, GuestPtr::of(&mut store));
    let Ok(store) = given(h, store) else { return };
    let mut value = PropVariant::default();
    let mut key = PKEY_DEVICE_FRIENDLYNAME;
    let value = GuestPtr::of(&mut value);
    if store.get_value(GuestPtr::of(&mut key), value) == hr::S_OK {
        // The store wrote the value through its address: read it back the
        // same way.
        let v = value.read();
        if v.vt == VT_LPWSTR && v.value != 0 {
            copy_str(GuestPtr::new(nt_types::wide(v.value)), d);
        }
        let clear = COM.read().frees.prop_variant;
        if let Some(clear) = clear {
            clear.call((value,));
        }
    }
    store.release();
}

/// The active render endpoints in the enumeration's order into `out`
/// (D513 item 1); the count (at most `out.len()`).
pub fn endpoints(out: &mut [Endpoint]) -> usize {
    let enumerator = enumerator();
    if enumerator.is_null() {
        return 0;
    }
    let mut devices = GuestPtr::<IMMDeviceCollection>::null();
    let h = enumerator.enum_audio_endpoints(E_RENDER, DEVICE_STATE_ACTIVE, GuestPtr::of(&mut devices));
    let Ok(devices) = given(h, devices) else { return 0 };
    let mut count = 0u32;
    devices.get_count(GuestPtr::of(&mut count));
    let mut n = 0;
    for i in 0..count {
        if n == out.len() {
            base::once(512, &[b"winmm: more render endpoints than waveOut keeps; the others are left out (D513)"]);
            break;
        }
        let mut device = GuestPtr::<IMMDevice>::null();
        let h = devices.item(i, GuestPtr::of(&mut device));
        let Ok(device) = given(h, device) else { continue };
        let mut ep = Endpoint::empty();
        if device_id(device, &mut ep.id) {
            friendly_name(device, &mut ep.name);
            out[n] = ep;
            n += 1;
        }
        device.release();
    }
    devices.release();
    n
}

/// The default render endpoint's ID into `d` (eConsole: minwine has one
/// default for every role, D480); false with none.
pub fn default_id(d: &mut [u16; ID_UNITS]) -> bool {
    let enumerator = enumerator();
    if enumerator.is_null() {
        return false;
    }
    let mut device = GuestPtr::<IMMDevice>::null();
    let h = enumerator.get_default_audio_endpoint(E_RENDER, E_CONSOLE, GuestPtr::of(&mut device));
    let Ok(device) = given(h, device) else { return false };
    let ok = device_id(device, d);
    device.release();
    ok
}

/// A fixed client on endpoint `id` (NUL-terminated): IMMDeviceEnumerator::
/// GetDevice, then IMMDevice::Activate (D483 item 1, D497).
pub fn activate_fixed(mut id: [u16; ID_UNITS]) -> Result<GuestPtr<IAudioClient>, u32> {
    let enumerator = enumerator();
    if enumerator.is_null() {
        return Err(hr::E_FAIL);
    }
    let mut device = GuestPtr::<IMMDevice>::null();
    let h = enumerator.get_device(GuestPtr::of(&mut id).cast(), GuestPtr::of(&mut device));
    let device = given(h, device)?;
    let mut client = GuestPtr::<IAudioClient>::null();
    let iid = guid_at(&g::IID_IAUDIOCLIENT);
    let h = device.activate(iid, CLSCTX_ALL, GuestPtr::null(), GuestPtr::of(&mut client).cast());
    device.release();
    given(h, client)
}

/// A following client on the render default: ActivateAudioInterfaceAsync
/// with `DEVINTERFACE_AUDIO_RENDER`'s GUID text (D494, D500 item 2), its
/// completion awaited here.
pub fn activate_following() -> Result<GuestPtr<IAudioClient>, u32> {
    let (activate, completion) = {
        let com = COM.read();
        (com.activate_async.ok_or(hr::E_FAIL)?, com.completion.ok_or(hr::E_FAIL)?)
    };
    let mut path = [0u16; wasapi::id::GUID_TEXT + 1];
    path[..wasapi::id::GUID_TEXT].copy_from_slice(&wasapi::id::guid_text(&g::DEVINTERFACE_AUDIO_RENDER));
    let mut operation = GuestPtr::null();
    let h = activate.call((
        GuestPtr::of(&mut path).cast(),
        guid_at(&g::IID_IAUDIOCLIENT),
        GuestPtr::null(),
        completion.handler.cast(),
        GuestPtr::of(&mut operation),
    ));
    let operation = given(h, operation)?;
    k::WaitForSingleObject(completion.done, u32::MAX);
    let mut result = 0u32;
    let mut client = GuestPtr::<IAudioClient>::null();
    operation.get_activate_result(GuestPtr::of(&mut result), GuestPtr::of(&mut client).cast());
    operation.release();
    given(result, client).inspect_err(|_| client.release())
}

// ------------------------------------------------------------ the completion handler

/// `IActivateAudioInterfaceCompletionHandler`, agile (D493 item 5): one
/// object for the process; the worker makes one activation at a time.
#[repr(C)]
struct CompletionHandler {
    vtbl: GuestPtr<IActivateAudioInterfaceCompletionHandlerVtbl>,
}

/// Make the handler and its event; `None` when one of them cannot be.
fn make_handler() -> Option<Completion> {
    type Vtbl = IActivateAudioInterfaceCompletionHandlerVtbl;
    let done = Handle::from_wide(k::CreateEventW(0, 0, 0, 0));
    let vtbl = HeapBlock::new_zeroed(size_of::<Vtbl>() as u64)?;
    // 8 bytes on x86 too, where the pointer takes 4 (D688 rule 3).
    let object = HeapBlock::new_zeroed(8)?;
    if done.is_null() {
        return None;
    }
    let unknown = IUnknownVtbl {
        query_interface: nt_types::narrow(f!(query_interface)),
        add_ref: nt_types::narrow(f!(add_ref)),
        release: nt_types::narrow(f!(release)),
    };
    // The object and its vtable live as long as the process.
    let vtbl = GuestPtr::<Vtbl>::new(vtbl.into_raw());
    vtbl.write(Vtbl { unknown, activate_completed: nt_types::narrow(f!(activate_completed)) });
    let handler = GuestPtr::<CompletionHandler>::new(object.into_raw());
    field!(handler, CompletionHandler.vtbl).write(vtbl);
    Some(Completion { handler, done })
}

extern "system" fn query_interface(
    this: GuestPtr<CompletionHandler>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let known = [g::IID_IUNKNOWN, g::IID_IACTIVATEAUDIOINTERFACECOMPLETIONHANDLER, g::IID_IAGILEOBJECT];
    if known.contains(&iid.read()) {
        out.write(this.cast());
        hr::S_OK
    } else {
        out.write(GuestPtr::null());
        hr::E_NOINTERFACE
    }
}

extern "system" fn add_ref(_this: GuestPtr<CompletionHandler>) -> u32 {
    1
}

extern "system" fn release(_this: GuestPtr<CompletionHandler>) -> u32 {
    1
}

extern "system" fn activate_completed(
    _this: GuestPtr<CompletionHandler>,
    _operation: GuestPtr<IActivateAudioInterfaceAsyncOperation>,
) -> u32 {
    let completion = COM.read().completion;
    if let Some(completion) = completion {
        k::SetEvent(completion.done);
    }
    hr::S_OK
}
