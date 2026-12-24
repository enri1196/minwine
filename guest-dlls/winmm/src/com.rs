//! winmm's COM client of our mmdevapi.dll (D500, D513 items 1, 2 and 5).
//! Everything here runs on the worker thread ([`crate::worker`]), which is
//! in the MTA: the device enumerator, the endpoint list, the clients'
//! activation (fixed through `IMMDevice::Activate`, following through
//! `ActivateAudioInterfaceAsync`), and the vtable calls.
//!
//! combase and mmdevapi are loaded by the worker's first call (D500 item
//! 7); nothing is imported statically.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use guest_common::heap::{Block, Family};
use nt_types::abi::{
    IActivateAudioInterfaceAsyncOperationVtbl, IActivateAudioInterfaceCompletionHandlerVtbl, IMMDeviceCollectionVtbl,
    IMMDeviceEnumeratorVtbl, IMMDeviceVtbl, IPropertyStoreVtbl, IUnknownVtbl, PropVariant,
};
use wasapi::guid::{self as g, Guid};
use wasapi::hr;
use wasapi::props::PKEY_DEVICE_FRIENDLYNAME;

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, call1, call2, call3, call4, call5, vtbl, write_ptr};
use crate::{base, f};

/// The longest endpoint ID kept (minwine's are 55 units, D480).
pub const ID_UNITS: usize = 64;
/// The friendly name kept: `szPname` takes 31 characters.
pub const NAME_UNITS: usize = 32;

const COINIT_MULTITHREADED: u64 = 0;
const CLSCTX_ALL: u64 = 0x17;
const E_RENDER: u64 = 0;
const E_CONSOLE: u64 = 0;
const DEVICE_STATE_ACTIVE: u64 = 1;
const VT_LPWSTR: u16 = 31;

static CO_TASK_MEM_FREE: AtomicU64 = AtomicU64::new(0);
static PROP_VARIANT_CLEAR: AtomicU64 = AtomicU64::new(0);
static ACTIVATE_ASYNC: AtomicU64 = AtomicU64::new(0);
static ENUMERATOR: AtomicU64 = AtomicU64::new(0);
/// The completion handler (a static object) and the event it sets.
static HANDLER: AtomicU64 = AtomicU64::new(0);
static ACTIVATED: AtomicU64 = AtomicU64::new(0);

/// `name` as a NUL-terminated UTF-16 string.
fn wide<const N: usize>(name: &str) -> [u16; N] {
    let mut w = [0u16; N];
    for (d, s) in w.iter_mut().zip(name.bytes()) {
        *d = u16::from(s);
    }
    w
}

/// Export `name` of `dll`, loading it (0 when either is missing).
pub fn proc(dll: &str, name: &core::ffi::CStr) -> u64 {
    let w: [u16; 24] = wide(dll);
    let module = k::LoadLibraryW(w.as_ptr() as u64);
    if module == 0 { 0 } else { k::GetProcAddress(module, name.as_ptr() as u64) }
}

/// `IUnknown::Release` on `o` (0: nothing).
pub fn release(o: u64) {
    if o != 0 {
        call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(o), IUnknownVtbl.release).read()), o);
    }
}

fn guid_at(g: &Guid) -> u64 {
    g.as_ptr() as u64
}

/// The worker's COM: the MTA, the enumerator, the completion handler. An
/// HRESULT when any part failed (the device calls then see no device).
pub fn init() -> Result<(), u32> {
    let co_init = proc("combase.dll", c"CoInitializeEx");
    let co_create = proc("combase.dll", c"CoCreateInstance");
    CO_TASK_MEM_FREE.store(proc("combase.dll", c"CoTaskMemFree"), Ordering::Release);
    PROP_VARIANT_CLEAR.store(proc("combase.dll", c"PropVariantClear"), Ordering::Release);
    ACTIVATE_ASYNC.store(proc("mmdevapi.dll", c"ActivateAudioInterfaceAsync"), Ordering::Release);
    if co_init == 0 || co_create == 0 {
        return Err(hr::E_FAIL);
    }
    // minwine's own thread: its MTA is not the program's (D561).
    let internal = proc("combase.dll", c"minwine_com_internal_thread");
    if internal != 0 {
        ptr::call0(internal);
    }
    call2(co_init, 0, COINIT_MULTITHREADED);
    let mut e = 0u64;
    let h = call5(
        co_create,
        guid_at(&g::CLSID_MMDEVICEENUMERATOR),
        0,
        CLSCTX_ALL,
        guid_at(&g::IID_IMMDEVICEENUMERATOR),
        ptr::addr_of(&mut e),
    ) as u32;
    if h != hr::S_OK || e == 0 {
        return Err(if h == hr::S_OK { hr::E_FAIL } else { h });
    }
    ENUMERATOR.store(e, Ordering::Release);
    make_handler();
    Ok(())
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
        let f = CO_TASK_MEM_FREE.load(Ordering::Acquire);
        if f != 0 {
            call1(f, block);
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

/// Copy the NUL-terminated string at `p` into `d`, cut to `d.len() - 1`:
/// one unit at a time, none read past the NUL.
fn copy_str(p: u64, d: &mut [u16]) {
    let p = GuestPtr::<u16>::new(p);
    let mut i = 0;
    while i + 1 < d.len() {
        let c = p.add(i).read();
        if c == 0 {
            break;
        }
        d[i] = c;
        i += 1;
    }
    d[i] = 0;
}

/// IMMDevice::GetId into `d`.
fn device_id(dev: u64, d: &mut [u16]) -> bool {
    let mut s = 0u64;
    let h = call2(
        nt_types::wide(field!(vtbl::<IMMDeviceVtbl>(dev), IMMDeviceVtbl.get_id).read()),
        dev,
        ptr::addr_of(&mut s),
    ) as u32;
    if h != hr::S_OK {
        return false;
    }
    let Some(id) = CoTaskBlock::from_raw(s) else { return false };
    copy_str(id.addr(), d);
    true
}

/// The friendly name of `dev` into `d` (empty when it has none).
fn friendly_name(dev: u64, d: &mut [u16]) {
    d[0] = 0;
    let mut store = 0u64;
    let open = nt_types::wide(field!(vtbl::<IMMDeviceVtbl>(dev), IMMDeviceVtbl.open_property_store).read());
    if call3(open, dev, 0, ptr::addr_of(&mut store)) as u32 != hr::S_OK || store == 0 {
        return;
    }
    let mut pv = PropVariant::default();
    let mut key = PKEY_DEVICE_FRIENDLYNAME;
    let get = nt_types::wide(field!(vtbl::<IPropertyStoreVtbl>(store), IPropertyStoreVtbl.get_value).read());
    let pvp = GuestPtr::of(&mut pv);
    if call3(get, store, GuestPtr::of(&mut key).addr(), pvp.addr()) as u32 == hr::S_OK {
        // The store wrote `pv` through its address: read it back the same
        // way.
        let v = pvp.read();
        if v.vt == VT_LPWSTR && v.value != 0 {
            copy_str(nt_types::wide(v.value), d);
        }
        let pvp = pvp.addr();
        let clear = PROP_VARIANT_CLEAR.load(Ordering::Acquire);
        if clear != 0 {
            call1(clear, pvp);
        }
    }
    release(store);
}

/// The active render endpoints in the enumeration's order into `out`
/// (D513 item 1); the count (at most `out.len()`).
pub fn endpoints(out: &mut [Endpoint]) -> usize {
    let e = ENUMERATOR.load(Ordering::Acquire);
    if e == 0 {
        return 0;
    }
    let mut coll = 0u64;
    let enumerate =
        nt_types::wide(field!(vtbl::<IMMDeviceEnumeratorVtbl>(e), IMMDeviceEnumeratorVtbl.enum_audio_endpoints).read());
    if call4(enumerate, e, E_RENDER, DEVICE_STATE_ACTIVE, ptr::addr_of(&mut coll)) as u32 != hr::S_OK || coll == 0 {
        return 0;
    }
    let mut count = 0u32;
    call2(
        nt_types::wide(field!(vtbl::<IMMDeviceCollectionVtbl>(coll), IMMDeviceCollectionVtbl.get_count).read()),
        coll,
        ptr::addr_of(&mut count),
    );
    let mut n = 0;
    for i in 0..count {
        if n == out.len() {
            base::once(512, &[b"winmm: more render endpoints than waveOut keeps; the others are left out (D513)"]);
            break;
        }
        let mut dev = 0u64;
        let item = nt_types::wide(field!(vtbl::<IMMDeviceCollectionVtbl>(coll), IMMDeviceCollectionVtbl.item).read());
        if call3(item, coll, u64::from(i), ptr::addr_of(&mut dev)) as u32 != hr::S_OK || dev == 0 {
            continue;
        }
        let mut ep = Endpoint::empty();
        if device_id(dev, &mut ep.id) {
            friendly_name(dev, &mut ep.name);
            out[n] = ep;
            n += 1;
        }
        release(dev);
    }
    release(coll);
    n
}

/// The default render endpoint's ID into `d` (eConsole: minwine has one
/// default for every role, D480); false with none.
pub fn default_id(d: &mut [u16; ID_UNITS]) -> bool {
    let e = ENUMERATOR.load(Ordering::Acquire);
    if e == 0 {
        return false;
    }
    let mut dev = 0u64;
    let default = nt_types::wide(
        field!(vtbl::<IMMDeviceEnumeratorVtbl>(e), IMMDeviceEnumeratorVtbl.get_default_audio_endpoint).read(),
    );
    if call4(default, e, E_RENDER, E_CONSOLE, ptr::addr_of(&mut dev)) as u32 != hr::S_OK || dev == 0 {
        return false;
    }
    let ok = device_id(dev, d);
    release(dev);
    ok
}

/// A fixed client on endpoint `id` (NUL-terminated): IMMDeviceEnumerator::
/// GetDevice, then IMMDevice::Activate (D483 item 1, D497).
pub fn activate_fixed(id: &[u16; ID_UNITS]) -> Result<u64, u32> {
    let e = ENUMERATOR.load(Ordering::Acquire);
    if e == 0 {
        return Err(hr::E_FAIL);
    }
    let mut dev = 0u64;
    let get = nt_types::wide(field!(vtbl::<IMMDeviceEnumeratorVtbl>(e), IMMDeviceEnumeratorVtbl.get_device).read());
    let h = call3(get, e, id.as_ptr() as u64, ptr::addr_of(&mut dev)) as u32;
    if h != hr::S_OK || dev == 0 {
        return Err(h);
    }
    let mut c = 0u64;
    let activate = nt_types::wide(field!(vtbl::<IMMDeviceVtbl>(dev), IMMDeviceVtbl.activate).read());
    let h = call5(activate, dev, guid_at(&g::IID_IAUDIOCLIENT), CLSCTX_ALL, 0, ptr::addr_of(&mut c)) as u32;
    release(dev);
    if h == hr::S_OK && c != 0 { Ok(c) } else { Err(h) }
}

/// A following client on the render default: ActivateAudioInterfaceAsync
/// with `DEVINTERFACE_AUDIO_RENDER`'s GUID text (D494, D500 item 2), its
/// completion awaited here.
pub fn activate_following() -> Result<u64, u32> {
    let f = ACTIVATE_ASYNC.load(Ordering::Acquire);
    let handler = HANDLER.load(Ordering::Acquire);
    let ev = ACTIVATED.load(Ordering::Acquire);
    if f == 0 || handler == 0 || ev == 0 {
        return Err(hr::E_FAIL);
    }
    let mut path = [0u16; wasapi::id::GUID_TEXT + 1];
    path[..wasapi::id::GUID_TEXT].copy_from_slice(&wasapi::id::guid_text(&g::DEVINTERFACE_AUDIO_RENDER));
    let mut op = 0u64;
    let h = call5(f, path.as_ptr() as u64, guid_at(&g::IID_IAUDIOCLIENT), 0, handler, ptr::addr_of(&mut op)) as u32;
    if h != hr::S_OK || op == 0 {
        return Err(h);
    }
    k::WaitForSingleObject(ev, u32::MAX);
    let mut result = 0u32;
    let mut c = 0u64;
    let get = nt_types::wide(
        field!(
            vtbl::<IActivateAudioInterfaceAsyncOperationVtbl>(op),
            IActivateAudioInterfaceAsyncOperationVtbl.get_activate_result
        )
        .read(),
    );
    call3(get, op, ptr::addr_of(&mut result), ptr::addr_of(&mut c));
    release(op);
    if result == hr::S_OK && c != 0 {
        Ok(c)
    } else {
        release(c);
        Err(if result == hr::S_OK { hr::E_FAIL } else { result })
    }
}

// ------------------------------------------------------------ the completion handler

/// `IActivateAudioInterfaceCompletionHandler`, agile (D493 item 5): one
/// static object; the worker makes one activation at a time.
fn make_handler() {
    type Vtbl = IActivateAudioInterfaceCompletionHandlerVtbl;
    let ev = k::CreateEventW(0, 0, 0, 0);
    let (Some(vt), Some(o)) = (HeapBlock::new_zeroed(size_of::<Vtbl>() as u64), HeapBlock::new_zeroed(8)) else {
        return;
    };
    if ev == 0 {
        return;
    }
    let unknown = IUnknownVtbl {
        query_interface: nt_types::narrow(f!(qi)),
        add_ref: nt_types::narrow(f!(add_ref)),
        release: nt_types::narrow(f!(release_m)),
    };
    GuestPtr::<Vtbl>::new(vt.addr())
        .write(Vtbl { unknown, activate_completed: nt_types::narrow(f!(activate_completed)) });
    write_ptr(o.addr(), vt.addr());
    ACTIVATED.store(ev, Ordering::Release);
    // The static object and its vtable live as long as the process.
    let _ = vt.into_raw();
    HANDLER.store(o.into_raw(), Ordering::Release);
}

extern "system" fn qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    let want = GuestPtr::<Guid>::new(iid).read();
    let known = [g::IID_IUNKNOWN, g::IID_IACTIVATEAUDIOINTERFACECOMPLETIONHANDLER, g::IID_IAGILEOBJECT];
    if known.contains(&want) {
        write_ptr(out, this);
        hr::S_OK
    } else {
        write_ptr(out, 0);
        hr::E_NOINTERFACE
    }
}

extern "system" fn add_ref(_this: Ptr) -> u32 {
    1
}

extern "system" fn release_m(_this: Ptr) -> u32 {
    1
}

extern "system" fn activate_completed(_this: Ptr, _op: Ptr) -> u32 {
    k::SetEvent(ACTIVATED.load(Ordering::Acquire));
    hr::S_OK
}
