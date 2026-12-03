//! IMMDevice and IMMEndpoint (D480 item 6): two interface pointers of one
//! object with one reference count; IUnknown is the IMMDevice pointer.
//!
//! Layout (heap): the IMMDevice vtable at 0, the IMMEndpoint vtable at 8,
//! the reference count at 16, the flow at 20, the endpoint's GUID at 24,
//! the aggregated free-threaded marshaler's inner IUnknown at 40.

use core::sync::atomic::{AtomicU64, Ordering};

use wasapi::device::{self, Activation, Flow};
use wasapi::guid::{Guid, IID_IMARSHAL, IID_IMMDEVICE, IID_IMMENDPOINT, IID_IUNKNOWN};
use wasapi::{hr, id};

use crate::base::{self, read_guid};
use crate::imports::{CoTaskBlock, HeapBlock};
use crate::ptr::{self, read_u32, read_u64, write_u32, write_u64};
use crate::table::Table;
use crate::{client, f, sessobj, store};

const ENDPOINT: u64 = 8;
const REFS: u64 = 16;
const FLOW: u64 = 20;
const GUID: u64 = 24;
const FTM: u64 = 40;
const SIZE: u64 = 48;

static VT_DEVICE: AtomicU64 = AtomicU64::new(0);
static VT_ENDPOINT: AtomicU64 = AtomicU64::new(0);

/// A new IMMDevice for endpoint `guid` of `flow`, into `out`.
pub fn create(flow: Flow, guid: &Guid, out: u64) -> u32 {
    let Some(object) = HeapBlock::new_zeroed(SIZE) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    write_u64(o, VT_DEVICE.load(Ordering::Acquire));
    write_u64(o + ENDPOINT, VT_ENDPOINT.load(Ordering::Acquire));
    write_u32(o + REFS, 1);
    write_u32(o + FLOW, flow.edataflow());
    for (j, &b) in guid.iter().enumerate() {
        ptr::write_u8(o + GUID + j as u64, b);
    }
    let inner = base::ftm(o);
    if inner == 0 {
        return hr::E_OUTOFMEMORY;
    }
    write_u64(o + FTM, inner);
    write_u64(out, base::counted(object));
    hr::S_OK
}

/// The object an interface pointer belongs to.
fn object(this: u64) -> u64 {
    if read_u64(this) == VT_ENDPOINT.load(Ordering::Acquire) { this - ENDPOINT } else { this }
}

fn flow_of(o: u64) -> Flow {
    Flow::from_direction(read_u32(o + FLOW)).unwrap_or(Flow::Render)
}

/// The endpoint's device state now (D480 item 2); not present if the table
/// cannot be read or no longer lists it.
fn state_of(o: u64) -> u32 {
    let guid = read_guid(o + GUID);
    Table::read()
        .and_then(|t| t.find(flow_of(o), &guid).and_then(|i| t.get(i)))
        .map_or(device::DEVICE_STATE_NOTPRESENT, |e| e.state)
}

extern "system" fn query_interface(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_u64(out, 0);
        return hr::E_POINTER;
    }
    let o = object(this);
    let g = read_guid(iid);
    let p = match g {
        x if x == IID_IUNKNOWN || x == IID_IMMDEVICE => o,
        x if x == IID_IMMENDPOINT => o + ENDPOINT,
        x if x == IID_IMARSHAL => return base::ftm_marshal(read_u64(o + FTM), iid, out),
        _ => {
            write_u64(out, 0);
            return hr::E_NOINTERFACE;
        }
    };
    ptr::fetch_add_u32(o + REFS, 1);
    write_u64(out, p);
    hr::S_OK
}

extern "system" fn add_ref(this: u64) -> u32 {
    ptr::fetch_add_u32(object(this) + REFS, 1).wrapping_add(1)
}

extern "system" fn release(this: u64) -> u32 {
    let o = object(this);
    let n = ptr::fetch_add_u32(o + REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::release(read_u64(o + FTM));
        base::free_object(o);
    }
    n
}

/// `HRESULT Activate(REFIID, DWORD dwClsCtx, PROPVARIANT
/// *pActivationParams, void **ppInterface)`: IAudioClient, IAudioClient2
/// and IAudioClient3 make a client (D483 item 1), IAudioSessionManager and
/// IAudioSessionManager2 a session manager (D489 item 8).
extern "system" fn activate(this: u64, iid: u64, _ctx: u32, _params: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    // A NULL IID faults in the caller, as on Windows (D516: native run r4's
    // device family ended with `family-exception-device 0xc0000005` at
    // `Activate(NULL, ...)`). Its last field first, so NULL faults at
    // address 12, never at a debug build's NULL check; black_box keeps the
    // read (as ActivateAudioInterfaceAsync's IID, D507).
    core::hint::black_box(read_u32(iid + 12));
    write_u64(out, 0);
    let what = device::activation(&read_guid(iid));
    let o = object(this);
    let h = device::activate(state_of(o), what);
    if h != hr::S_OK {
        return h;
    }
    match what {
        Activation::Client => client::create(flow_of(o), &read_guid(o + GUID), out),
        Activation::SessionManager => sessobj::manager(flow_of(o), &read_guid(o + GUID), out),
        Activation::LeftOut | Activation::Unknown => hr::E_NOINTERFACE,
    }
}

/// `HRESULT OpenPropertyStore(DWORD stgmAccess, IPropertyStore **)`.
extern "system" fn open_property_store(this: u64, stgm: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    if let Err(h) = wasapi::props::open_mode(stgm) {
        return h;
    }
    let o = object(this);
    store::create(flow_of(o), &read_guid(o + GUID), out)
}

/// `HRESULT GetId(LPWSTR *ppstrId)`: a CoTaskMem copy.
extern "system" fn get_id(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let o = object(this);
    let text = id::format(flow_of(o), &read_guid(o + GUID));
    let p = CoTaskBlock::from_units(text[..id::UNITS].iter().copied());
    let ok = p.is_some();
    write_u64(out, p.map_or(0, CoTaskBlock::into_raw));
    if ok { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

/// `HRESULT GetState(DWORD *pdwState)`.
extern "system" fn get_state(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, state_of(object(this)));
    hr::S_OK
}

/// `HRESULT IMMEndpoint::GetDataFlow(EDataFlow *pDataFlow)`.
extern "system" fn get_data_flow(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, flow_of(object(this)).edataflow());
    hr::S_OK
}

pub fn init() -> bool {
    let d = base::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(activate),
        f!(open_property_store),
        f!(get_id),
        f!(get_state),
    ]);
    let e = base::vtable(&[f!(query_interface), f!(add_ref), f!(release), f!(get_data_flow)]);
    VT_DEVICE.store(d, Ordering::Release);
    VT_ENDPOINT.store(e, Ordering::Release);
    d != 0 && e != 0
}
