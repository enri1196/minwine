//! IMMDevice and IMMEndpoint (D480 item 6): two interface pointers of one
//! object with one reference count; IUnknown is the IMMDevice pointer.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{IMMDevice, IMMEndpoint, IPropertyStore, IUnknown};
use guest_common::field;
use nt_types::abi::{IMMDeviceVtbl, PropVariant};
use wasapi::device::{self, Activation, Flow};
use wasapi::guid::{Guid, IID_IMARSHAL, IID_IMMDEVICE, IID_IMMENDPOINT, IID_IUNKNOWN};
use wasapi::{hr, id};

use crate::base;
use crate::imports::{CoTaskBlock, HeapBlock};
use crate::ptr::{self, GuestPtr};
use crate::table::Table;
use crate::{client, f, sessobj, store};

/// A device: a zeroed 48-byte process-heap block whose address plus 0
/// and plus 8 the program holds as its IMMDevice and IMMEndpoint
/// pointers (the head, in this order: [`object`] finds the device at
/// `this - 8`). The program may hold it, so it is reached only through
/// `GuestPtr` projections; `refs` changes only atomically, through its
/// field's address, and the rest is set before the program has it.
#[repr(C)]
pub struct Device {
    /// The IMMDevice vtable (the IMMDevice pointer, IUnknown).
    pub vt_device: u64,
    /// The IMMEndpoint vtable (the IMMEndpoint pointer).
    pub vt_endpoint: u64,
    pub refs: u32,
    /// The endpoint's `EDataFlow`.
    pub flow: u32,
    /// The endpoint's GUID.
    pub guid: Guid,
    /// The aggregated free-threaded marshaler's inner IUnknown.
    pub ftm: GuestPtr<IUnknown>,
    /// Keeps the block's size, from when the pointer took 8 bytes.
    #[cfg(target_arch = "x86")]
    pub _pad: u32,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<Device>() == 48);

/// The IMMEndpoint pointer's offset in the head.
const ENDPOINT: u64 = offset_of!(Device, vt_endpoint) as u64;

static VT_DEVICE: AtomicU64 = AtomicU64::new(0);
static VT_ENDPOINT: AtomicU64 = AtomicU64::new(0);

/// The reference count's address, for its atomic updates.
fn refs(o: GuestPtr<Device>) -> u64 {
    field!(o, Device.refs).addr()
}

/// A new IMMDevice for endpoint `guid` of `flow`, into `out`.
pub fn create(flow: Flow, guid: &Guid, out: GuestPtr<GuestPtr<IMMDevice>>) -> u32 {
    let Some(object) = HeapBlock::new_zeroed(size_of::<Device>() as u64) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = GuestPtr::<Device>::new(object.addr());
    field!(o, Device.vt_device).write(VT_DEVICE.load(Ordering::Acquire));
    field!(o, Device.vt_endpoint).write(VT_ENDPOINT.load(Ordering::Acquire));
    field!(o, Device.refs).write(1);
    field!(o, Device.flow).write(flow.edataflow());
    field!(o, Device.guid).write(*guid);
    let inner = base::ftm(o.cast());
    if inner.is_null() {
        return hr::E_OUTOFMEMORY;
    }
    field!(o, Device.ftm).write(inner);
    out.write(base::counted(object));
    hr::S_OK
}

/// The device that `this`, either of its interface pointers, belongs to.
fn object<I>(this: GuestPtr<I>) -> GuestPtr<Device> {
    if this.cast::<u64>().read() == VT_ENDPOINT.load(Ordering::Acquire) {
        GuestPtr::new(this.addr() - ENDPOINT)
    } else {
        this.cast()
    }
}

fn flow_of(o: GuestPtr<Device>) -> Flow {
    Flow::from_direction(field!(o, Device.flow).read()).unwrap_or(Flow::Render)
}

/// The endpoint's GUID.
fn guid_of(o: GuestPtr<Device>) -> Guid {
    field!(o, Device.guid).read()
}

/// The endpoint's device state now (D480 item 2); not present if the table
/// cannot be read or no longer lists it.
fn state_of(o: GuestPtr<Device>) -> u32 {
    let guid = guid_of(o);
    Table::read()
        .and_then(|t| t.find(flow_of(o), &guid).and_then(|i| t.get(i)))
        .map_or(device::DEVICE_STATE_NOTPRESENT, |e| e.state)
}

extern "system" fn query_interface(
    this: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    if iid.is_null() {
        out.write(GuestPtr::null());
        return hr::E_POINTER;
    }
    let o = object(this);
    let g = iid.read();
    let p = match g {
        x if x == IID_IUNKNOWN || x == IID_IMMDEVICE => o.cast(),
        x if x == IID_IMMENDPOINT => field!(o, Device.vt_endpoint).cast(),
        x if x == IID_IMARSHAL => return field!(o, Device.ftm).read().query_interface(iid, out),
        _ => {
            out.write(GuestPtr::null());
            return hr::E_NOINTERFACE;
        }
    };
    ptr::fetch_add_u32(refs(o), 1);
    out.write(p);
    hr::S_OK
}

extern "system" fn add_ref(this: GuestPtr<IUnknown>) -> u32 {
    ptr::fetch_add_u32(refs(object(this)), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<IUnknown>) -> u32 {
    let o = object(this);
    let n = ptr::fetch_add_u32(refs(o), u32::MAX).wrapping_sub(1);
    if n == 0 {
        field!(o, Device.ftm).read().release();
        base::free_object(o);
    }
    n
}

/// `HRESULT Activate(REFIID, DWORD dwClsCtx, PROPVARIANT
/// *pActivationParams, void **ppInterface)`: IAudioClient, IAudioClient2
/// and IAudioClient3 make a client (D483 item 1), IAudioSessionManager and
/// IAudioSessionManager2 a session manager (D489 item 8).
extern "system" fn activate(
    this: GuestPtr<IMMDevice>,
    iid: GuestPtr<Guid>,
    _ctx: u32,
    _params: GuestPtr<PropVariant>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    // A NULL IID faults in the caller, as on Windows (D516: native run r4's
    // device family ended with `family-exception-device 0xc0000005` at
    // `Activate(NULL, ...)`). Its last field first, so NULL faults at
    // address 12, never at a debug build's NULL check (as
    // ActivateAudioInterfaceAsync's IID, D507).
    base::touch_iid(iid);
    out.write(GuestPtr::null());
    let what = device::activation(&iid.read());
    let o = object(this);
    let h = device::activate(state_of(o), what);
    if h != hr::S_OK {
        return h;
    }
    match what {
        Activation::Client => client::create(flow_of(o), &guid_of(o), out.cast()),
        Activation::SessionManager => sessobj::manager(flow_of(o), &guid_of(o), out.cast()),
        Activation::LeftOut | Activation::Unknown => hr::E_NOINTERFACE,
    }
}

/// `HRESULT OpenPropertyStore(DWORD stgmAccess, IPropertyStore **)`.
extern "system" fn open_property_store(
    this: GuestPtr<IMMDevice>,
    stgm: u32,
    out: GuestPtr<GuestPtr<IPropertyStore>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    if let Err(h) = wasapi::props::open_mode(stgm) {
        return h;
    }
    let o = object(this);
    store::create(flow_of(o), &guid_of(o), out)
}

/// `HRESULT GetId(LPWSTR *ppstrId)`: a CoTaskMem copy.
extern "system" fn get_id(this: GuestPtr<IMMDevice>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let o = object(this);
    let text = id::format(flow_of(o), &guid_of(o));
    let p = CoTaskBlock::from_units(text[..id::UNITS].iter().copied());
    let ok = p.is_some();
    out.write(GuestPtr::new(p.map_or(0, CoTaskBlock::into_raw)));
    if ok { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

/// `HRESULT GetState(DWORD *pdwState)`.
extern "system" fn get_state(this: GuestPtr<IMMDevice>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(state_of(object(this)));
    hr::S_OK
}

/// `HRESULT IMMEndpoint::GetDataFlow(EDataFlow *pDataFlow)`.
extern "system" fn get_data_flow(this: GuestPtr<IMMEndpoint>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(flow_of(object(this)).edataflow());
    hr::S_OK
}

pub fn init() -> bool {
    let d = base::vtable_of(IMMDeviceVtbl {
        unknown: base::unknown(f!(query_interface), f!(add_ref), f!(release)),
        activate: nt_types::narrow(f!(activate)),
        open_property_store: nt_types::narrow(f!(open_property_store)),
        get_id: nt_types::narrow(f!(get_id)),
        get_state: nt_types::narrow(f!(get_state)),
    });
    let e = base::vtable(&[f!(query_interface), f!(add_ref), f!(release), f!(get_data_flow)]);
    VT_DEVICE.store(d, Ordering::Release);
    VT_ENDPOINT.store(e, Ordering::Release);
    d != 0 && e != 0
}
