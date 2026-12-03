//! IMMDeviceCollection (D480 item 5): a snapshot of the endpoints an
//! EnumAudioEndpoints call admitted.
//!
//! Layout (heap): the vtable at 0, the reference count at 8, the count at
//! 12, then one 20-byte entry per endpoint from 16: its GUID, its flow.

use core::sync::atomic::{AtomicU64, Ordering};

use wasapi::device::{self, Filter, Flow};
use wasapi::guid::{IID_IMMDEVICECOLLECTION, IID_IUNKNOWN};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::HeapBlock;
use crate::ptr::{self, read_u32, write_u32, write_u64};
use crate::table::Table;
use crate::{dev, f};

const REFS: u64 = 8;
const COUNT: u64 = 12;
const ENTRIES: u64 = 16;
const ENTRY: u64 = 20;

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// A new collection of `t`'s endpoints that `filter` admits, into `out`.
pub fn create(t: &Table, filter: &Filter, out: u64) -> u32 {
    let admitted = || (0..t.count()).filter_map(|i| t.get(i)).filter(|e| filter.admits(e.flow, e.state));
    let n = admitted().count() as u64;
    let Some(object) = HeapBlock::new_zeroed(ENTRIES + ENTRY * n) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    write_u64(o, VTABLE.load(Ordering::Acquire));
    write_u32(o + REFS, 1);
    write_u32(o + COUNT, n as u32);
    for (k, e) in admitted().enumerate() {
        let at = o + ENTRIES + ENTRY * k as u64;
        for (j, &b) in e.guid.iter().enumerate() {
            ptr::write_u8(at + j as u64, b);
        }
        write_u32(at + 16, e.flow.edataflow());
    }
    write_u64(out, base::counted(object));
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
    if g != IID_IUNKNOWN && g != IID_IMMDEVICECOLLECTION {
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
        base::free_object(this);
    }
    n
}

/// `HRESULT GetCount(UINT *pcDevices)`.
extern "system" fn get_count(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, read_u32(this + COUNT));
    hr::S_OK
}

/// `HRESULT Item(UINT nDevice, IMMDevice **ppDevice)`.
extern "system" fn item(this: u64, n: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    let k = match device::item(n, read_u32(this + COUNT)) {
        Ok(k) => k as u64,
        Err(h) => return h,
    };
    let at = this + ENTRIES + ENTRY * k;
    let flow = Flow::from_direction(read_u32(at + 16)).unwrap_or(Flow::Render);
    dev::create(flow, &read_guid(at), out)
}

pub fn init() -> bool {
    let v = base::vtable(&[f!(query_interface), f!(add_ref), f!(release), f!(get_count), f!(item)]);
    VTABLE.store(v, Ordering::Release);
    v != 0
}
