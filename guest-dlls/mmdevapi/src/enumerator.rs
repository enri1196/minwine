//! IMMDeviceEnumerator (D480 item 4): enumeration, the defaults, GetDevice
//! and the notification registrations (D481).
//!
//! Layout (heap): the vtable at 0, the reference count at 8, the aggregated
//! free-threaded marshaler's inner IUnknown at 16.

use core::sync::atomic::{AtomicU64, Ordering};

use wasapi::device;
use wasapi::guid::{Guid, IID_IMARSHAL, IID_IMMDEVICEENUMERATOR, IID_IUNKNOWN};
use wasapi::hr;
use wasapi::id;

use crate::base::{self, read_guid};
use crate::ptr::{self, read_u16, read_u64, write_u32, write_u64};
use crate::table::Table;
use crate::{collection, dev, f, notify};

const REFS: u64 = 8;
const FTM: u64 = 16;
const SIZE: u64 = 24;

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// A new enumerator answering `iid` into `out` (`*out` is already NULL).
pub fn create(iid: &Guid, out: u64) -> u32 {
    if *iid != IID_IUNKNOWN && *iid != IID_IMMDEVICEENUMERATOR {
        return hr::E_NOINTERFACE;
    }
    let o = base::alloc(SIZE);
    if o == 0 {
        return hr::E_OUTOFMEMORY;
    }
    write_u64(o, VTABLE.load(Ordering::Acquire));
    write_u32(o + REFS, 1);
    let inner = base::ftm(o);
    if inner == 0 {
        base::free(o);
        return hr::E_OUTOFMEMORY;
    }
    write_u64(o + FTM, inner);
    base::object_made();
    write_u64(out, o);
    hr::S_OK
}

extern "system" fn query_interface(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_u64(out, 0);
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IMARSHAL {
        return base::ftm_marshal(read_u64(this + FTM), iid, out);
    }
    if g != IID_IUNKNOWN && g != IID_IMMDEVICEENUMERATOR {
        write_u64(out, 0);
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    write_u64(out, this);
    hr::S_OK
}

extern "system" fn add_ref(this: u64) -> u32 {
    ptr::fetch_add_u32(this + REFS, 1).wrapping_add(1)
}

extern "system" fn release(this: u64) -> u32 {
    let n = ptr::fetch_add_u32(this + REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::release(read_u64(this + FTM));
        base::free(this);
        base::object_freed();
    }
    n
}

/// `HRESULT EnumAudioEndpoints(EDataFlow, DWORD dwStateMask,
/// IMMDeviceCollection **)`.
extern "system" fn enum_audio_endpoints(_this: u64, flow: u32, mask: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    let filter = match device::enum_args(flow, mask) {
        Ok(f) => f,
        Err(h) => return h,
    };
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    collection::create(&t, &filter, out)
}

/// `HRESULT GetDefaultAudioEndpoint(EDataFlow, ERole, IMMDevice **)`.
extern "system" fn get_default_audio_endpoint(_this: u64, flow: u32, role: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    let flow = match device::default_args(flow, role) {
        Ok(f) => f,
        Err(h) => return h,
    };
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    match t.default(flow) {
        Some(e) => dev::create(e.flow, &e.guid, out),
        None => hr::E_NOTFOUND,
    }
}

/// `HRESULT GetDevice(LPCWSTR pwstrId, IMMDevice **)`.
extern "system" fn get_device(_this: u64, id_text: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    if id_text == 0 {
        return hr::E_POINTER;
    }
    let Some((flow, guid)) = id::parse(|i| read_u16(id_text + 2 * i as u64)) else { return hr::E_NOTFOUND };
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    match t.find(flow, &guid) {
        Some(_) => dev::create(flow, &guid, out),
        None => hr::E_NOTFOUND,
    }
}

/// `HRESULT RegisterEndpointNotificationCallback(IMMNotificationClient *)`.
extern "system" fn register(_this: u64, client: u64) -> u32 {
    notify::register(client)
}

/// `HRESULT UnregisterEndpointNotificationCallback(IMMNotificationClient *)`.
extern "system" fn unregister(_this: u64, client: u64) -> u32 {
    notify::unregister(client)
}

pub fn init() -> bool {
    let v = base::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(enum_audio_endpoints),
        f!(get_default_audio_endpoint),
        f!(get_device),
        f!(register),
        f!(unregister),
    ]);
    VTABLE.store(v, Ordering::Release);
    v != 0
}
