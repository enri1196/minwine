//! The endpoint's read-only IPropertyStore (D480 item 7, D490 item 3). It
//! reads the endpoint at each call.
//!
//! Layout (heap): the vtable at 0, the reference count at 8, the flow at 12,
//! the endpoint's GUID at 16.

use core::sync::atomic::{AtomicU64, Ordering};

use wasapi::device::Flow;
use wasapi::guid::{Guid, IID_IPROPERTYSTORE, IID_IUNKNOWN};
use wasapi::props::{self, Key, Prop};
use wasapi::{format, hr, table};

use crate::base::{self, read_guid};
use crate::f;
use crate::imports::{CoTaskBlock, HeapBlock};
use crate::ptr::{self, read_u32, write_u16, write_u32, write_u64};
use crate::table::Table;

const REFS: u64 = 8;
const FLOW: u64 = 12;
const GUID: u64 = 16;
const SIZE: u64 = 32;
/// A PROPVARIANT's size, and its value's offset.
const PROPVARIANT: u64 = 24;
const VALUE: u64 = 8;
/// A `BLOB`'s data pointer in a PROPVARIANT (`cbSize` is at [`VALUE`]).
const BLOB_DATA: u64 = 16;

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// A new store for endpoint `guid` of `flow`, into `out`.
pub fn create(flow: Flow, guid: &Guid, out: u64) -> u32 {
    let Some(object) = HeapBlock::new_zeroed(SIZE) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    write_u64(o, VTABLE.load(Ordering::Acquire));
    write_u32(o + REFS, 1);
    write_u32(o + FLOW, flow.edataflow());
    for (j, &b) in guid.iter().enumerate() {
        ptr::write_u8(o + GUID + j as u64, b);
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
    if g != IID_IUNKNOWN && g != IID_IPROPERTYSTORE {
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

/// `HRESULT GetCount(DWORD *cProps)`.
extern "system" fn get_count(_this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, props::count());
    hr::S_OK
}

/// `HRESULT GetAt(DWORD iProp, PROPERTYKEY *pkey)`.
extern "system" fn get_at(_this: u64, i: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    match props::key_at(i) {
        Ok(k) => {
            for (j, &b) in k.iter().enumerate() {
                ptr::write_u8(out + j as u64, b);
            }
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT GetValue(REFPROPERTYKEY key, PROPVARIANT *pv)`: a key the
/// store lacks is S_OK with VT_EMPTY; a string is a CoTaskMem block, which
/// PropVariantClear frees.
extern "system" fn get_value(this: u64, key: u64, pv: u64) -> u32 {
    if key == 0 || pv == 0 {
        return hr::E_POINTER;
    }
    ptr::fill(pv, PROPVARIANT, 0);
    let mut k: Key = [0; 20];
    k.copy_from_slice(ptr::bytes(key, 20));
    let Some(prop) = props::lookup(&k) else { return hr::S_OK };
    match prop {
        Prop::FriendlyName => {
            let flow = Flow::from_direction(read_u32(this + FLOW)).unwrap_or(Flow::Render);
            let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
            let Some(i) = t.find(flow, &read_guid(this + GUID)) else { return hr::S_OK };
            let Some(s) = CoTaskBlock::from_units(t.name(i)) else {
                return hr::E_OUTOFMEMORY;
            };
            write_u16(pv, props::VT_LPWSTR);
            write_u64(pv + VALUE, s.into_raw());
            hr::S_OK
        }
        // The mix format as a VT_BLOB (D490 item 3); PropVariantClear frees
        // the CoTaskMem block.
        Prop::DeviceFormat => {
            let flow = Flow::from_direction(read_u32(this + FLOW)).unwrap_or(Flow::Render);
            let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
            let Some(i) = t.find(flow, &read_guid(this + GUID)) else { return hr::S_OK };
            let dev = table::device_format(ptr::bytes(t.rec(i), table::NAME));
            let blob = format::mix(dev.map_or(0, |d| d.channels)).extensible();
            let Some(p) = CoTaskBlock::from_bytes(&blob) else {
                return hr::E_OUTOFMEMORY;
            };
            write_u16(pv, props::VT_BLOB);
            write_u32(pv + VALUE, blob.len() as u32);
            write_u64(pv + BLOB_DATA, p.into_raw());
            hr::S_OK
        }
    }
}

/// `HRESULT SetValue(REFPROPERTYKEY, REFPROPVARIANT)`: read-only (D516).
extern "system" fn set_value(_this: u64, _key: u64, _pv: u64) -> u32 {
    props::SET_VALUE
}

/// `HRESULT Commit(void)`: nothing to write (D516).
extern "system" fn commit(_this: u64) -> u32 {
    props::COMMIT
}

pub fn init() -> bool {
    let v = base::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(get_count),
        f!(get_at),
        f!(get_value),
        f!(set_value),
        f!(commit),
    ]);
    VTABLE.store(v, Ordering::Release);
    v != 0
}
