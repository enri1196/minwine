//! The class factory and DllGetClassObject (D479): CLSID_MMDeviceEnumerator
//! only, no aggregation, a new enumerator for each CreateInstance.

use core::sync::atomic::{AtomicU64, Ordering};

use wasapi::guid::{CLSID_MMDEVICEENUMERATOR, IID_ICLASSFACTORY, IID_IUNKNOWN};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::HeapBlock;
use crate::ptr::{self, write_u32, write_u64};
use crate::{enumerator, f};

/// A factory (heap): its vtable at 0, its reference count at 8.
const REFS: u64 = 8;
const SIZE: u64 = 16;

static VTABLE: AtomicU64 = AtomicU64::new(0);

extern "system" fn cf_query_interface(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_u64(out, 0);
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g != IID_IUNKNOWN && g != IID_ICLASSFACTORY {
        write_u64(out, 0);
        return hr::E_NOINTERFACE;
    }
    cf_add_ref(this);
    write_u64(out, this);
    hr::S_OK
}

extern "system" fn cf_add_ref(this: u64) -> u32 {
    ptr::fetch_add_u32(this + REFS, 1).wrapping_add(1)
}

extern "system" fn cf_release(this: u64) -> u32 {
    let n = ptr::fetch_add_u32(this + REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT CreateInstance(IUnknown *pUnkOuter, REFIID, void **)`.
extern "system" fn cf_create_instance(_this: u64, outer: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u64(out, 0);
    if outer != 0 {
        return hr::CLASS_E_NOAGGREGATION;
    }
    if iid == 0 {
        return hr::E_POINTER;
    }
    enumerator::create(&read_guid(iid), out)
}

/// `HRESULT LockServer(BOOL fLock)`.
extern "system" fn cf_lock_server(_this: u64, lock: u32) -> u32 {
    base::lock_server(lock != 0);
    hr::S_OK
}

pub fn init() -> bool {
    let v = base::vtable(&[
        f!(cf_query_interface),
        f!(cf_add_ref),
        f!(cf_release),
        f!(cf_create_instance),
        f!(cf_lock_server),
    ]);
    VTABLE.store(v, Ordering::Release);
    v != 0
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`: the CLSID is
/// checked before the IID, as dinput's (D479).
pub fn get_class_object(clsid: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    if clsid == 0 || iid == 0 {
        write_u64(out, 0);
        return hr::E_POINTER;
    }
    if read_guid(clsid) != CLSID_MMDEVICEENUMERATOR {
        write_u64(out, 0);
        return hr::CLASS_E_CLASSNOTAVAILABLE;
    }
    let i = read_guid(iid);
    if i != IID_ICLASSFACTORY && i != IID_IUNKNOWN {
        write_u64(out, 0);
        return hr::E_NOINTERFACE;
    }
    let Some(factory) = HeapBlock::new_zeroed(SIZE) else {
        write_u64(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    write_u64(factory.addr(), VTABLE.load(Ordering::Acquire));
    write_u32(factory.addr() + REFS, 1);
    write_u64(out, base::counted(factory));
    hr::S_OK
}
