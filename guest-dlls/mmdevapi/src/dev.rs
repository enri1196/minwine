//! IMMDevice and IMMEndpoint (D480 item 6): two interface pointers of one
//! object with one reference count; IUnknown is the IMMDevice pointer.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use nt_types::abi::{Guid as AbiGuid, IMMDeviceVtbl};
use wasapi::device::{self, Activation, Flow};
use wasapi::guid::{Guid, IID_IMARSHAL, IID_IMMDEVICE, IID_IMMENDPOINT, IID_IUNKNOWN};
use wasapi::{hr, id};

use crate::base::{self, read_guid};
use crate::imports::{CoTaskBlock, HeapBlock};
use crate::ptr::{self, GuestPtr, write_ptr, write_u32};
use crate::table::Table;
use crate::{client, f, sessobj, store};

nt_types::abi_struct! {
    // Before: `ENDPOINT` 8, `REFS` 16, `FLOW` 20, `GUID` 24, `FTM` 40 and
    // `SIZE` 48.
    #[layout(size = 48, no_padding)]
    /// A device: a zeroed 48-byte process-heap block whose address plus 0
    /// and plus 8 the program holds as its IMMDevice and IMMEndpoint
    /// pointers (the head, in this order: [`object`] finds the device at
    /// `this - 8`). The program may hold it, so it is reached only through
    /// `GuestPtr` projections; `refs` changes only atomically, through its
    /// field's address.
    #[repr(C)]
    pub struct Device {
        /// The IMMDevice vtable (the IMMDevice pointer, IUnknown).
        pub vt_device: u64 = 0,
        /// The IMMEndpoint vtable (the IMMEndpoint pointer).
        pub vt_endpoint: u64 = 8,
        pub refs: u32 = 16,
        /// The endpoint's `EDataFlow`.
        pub flow: u32 = 20,
        /// The endpoint's GUID.
        pub guid: AbiGuid = 24,
        /// The aggregated free-threaded marshaler's inner IUnknown.
        pub ftm: u64 = 40,
    }
}

/// The IMMEndpoint pointer's offset in the head.
const ENDPOINT: u64 = offset_of!(Device, vt_endpoint) as u64;

static VT_DEVICE: AtomicU64 = AtomicU64::new(0);
static VT_ENDPOINT: AtomicU64 = AtomicU64::new(0);

/// Device `o`'s fields.
fn at(o: u64) -> GuestPtr<Device> {
    GuestPtr::new(o)
}

/// The reference count's address, for its atomic updates.
fn refs(o: u64) -> u64 {
    field!(at(o), Device.refs).addr()
}

/// A new IMMDevice for endpoint `guid` of `flow`, into `out`.
pub fn create(flow: Flow, guid: &Guid, out: u64) -> u32 {
    let Some(object) = HeapBlock::new_zeroed(size_of::<Device>() as u64) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = at(object.addr());
    field!(o, Device.vt_device).write(VT_DEVICE.load(Ordering::Acquire));
    field!(o, Device.vt_endpoint).write(VT_ENDPOINT.load(Ordering::Acquire));
    field!(o, Device.refs).write(1);
    field!(o, Device.flow).write(flow.edataflow());
    field!(o, Device.guid).write(AbiGuid::from_bytes(*guid));
    let inner = base::ftm(o.addr());
    if inner == 0 {
        return hr::E_OUTOFMEMORY;
    }
    field!(o, Device.ftm).write(inner);
    write_ptr(out, base::counted(object));
    hr::S_OK
}

/// The object an interface pointer belongs to.
fn object(this: u64) -> u64 {
    if GuestPtr::<u64>::new(this).read() == VT_ENDPOINT.load(Ordering::Acquire) { this - ENDPOINT } else { this }
}

fn flow_of(o: u64) -> Flow {
    Flow::from_direction(field!(at(o), Device.flow).read()).unwrap_or(Flow::Render)
}

/// The endpoint's GUID.
fn guid_of(o: u64) -> Guid {
    field!(at(o), Device.guid).read().to_bytes()
}

/// The endpoint's device state now (D480 item 2); not present if the table
/// cannot be read or no longer lists it.
fn state_of(o: u64) -> u32 {
    let guid = guid_of(o);
    Table::read()
        .and_then(|t| t.find(flow_of(o), &guid).and_then(|i| t.get(i)))
        .map_or(device::DEVICE_STATE_NOTPRESENT, |e| e.state)
}

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_ptr(out, 0);
        return hr::E_POINTER;
    }
    let o = object(this);
    let g = read_guid(iid);
    let p = match g {
        x if x == IID_IUNKNOWN || x == IID_IMMDEVICE => o,
        x if x == IID_IMMENDPOINT => field!(at(o), Device.vt_endpoint).addr(),
        x if x == IID_IMARSHAL => return base::ftm_marshal(field!(at(o), Device.ftm).read(), iid, out),
        _ => {
            write_ptr(out, 0);
            return hr::E_NOINTERFACE;
        }
    };
    ptr::fetch_add_u32(refs(o), 1);
    write_ptr(out, p);
    hr::S_OK
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(object(this)), 1).wrapping_add(1)
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let o = object(this);
    let n = ptr::fetch_add_u32(refs(o), u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::release(field!(at(o), Device.ftm).read());
        base::free_object(o);
    }
    n
}

/// `HRESULT Activate(REFIID, DWORD dwClsCtx, PROPVARIANT
/// *pActivationParams, void **ppInterface)`: IAudioClient, IAudioClient2
/// and IAudioClient3 make a client (D483 item 1), IAudioSessionManager and
/// IAudioSessionManager2 a session manager (D489 item 8).
extern "system" fn activate(this: Ptr, iid: Ptr, _ctx: u32, _params: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    // A NULL IID faults in the caller, as on Windows (D516: native run r4's
    // device family ended with `family-exception-device 0xc0000005` at
    // `Activate(NULL, ...)`). Its last field first, so NULL faults at
    // address 12, never at a debug build's NULL check (as
    // ActivateAudioInterfaceAsync's IID, D507).
    base::touch_iid(iid);
    write_ptr(out, 0);
    let what = device::activation(&read_guid(iid));
    let o = object(this);
    let h = device::activate(state_of(o), what);
    if h != hr::S_OK {
        return h;
    }
    match what {
        Activation::Client => client::create(flow_of(o), &guid_of(o), out),
        Activation::SessionManager => sessobj::manager(flow_of(o), &guid_of(o), out),
        Activation::LeftOut | Activation::Unknown => hr::E_NOINTERFACE,
    }
}

/// `HRESULT OpenPropertyStore(DWORD stgmAccess, IPropertyStore **)`.
extern "system" fn open_property_store(this: Ptr, stgm: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    if let Err(h) = wasapi::props::open_mode(stgm) {
        return h;
    }
    let o = object(this);
    store::create(flow_of(o), &guid_of(o), out)
}

/// `HRESULT GetId(LPWSTR *ppstrId)`: a CoTaskMem copy.
extern "system" fn get_id(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    let o = object(this);
    let text = id::format(flow_of(o), &guid_of(o));
    let p = CoTaskBlock::from_units(text[..id::UNITS].iter().copied());
    let ok = p.is_some();
    write_ptr(out, p.map_or(0, CoTaskBlock::into_raw));
    if ok { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

/// `HRESULT GetState(DWORD *pdwState)`.
extern "system" fn get_state(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, state_of(object(this)));
    hr::S_OK
}

/// `HRESULT IMMEndpoint::GetDataFlow(EDataFlow *pDataFlow)`.
extern "system" fn get_data_flow(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, flow_of(object(this)).edataflow());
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
