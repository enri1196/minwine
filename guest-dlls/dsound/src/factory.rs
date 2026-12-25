//! `DllGetClassObject` and the class factories of `CLSID_DirectSound` and
//! `CLSID_DirectSound8` (D1188): `CoCreateInstance` gives an object without a
//! device, and the program's `Initialize` picks one, as Microsoft's
//! `IDirectSound8::Initialize` page describes.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use ds::guid::{CLSID_DIRECTSOUND, CLSID_DIRECTSOUND8, IID_ICLASSFACTORY, IID_IUNKNOWN};
use ds::hr::{DSERR_NOAGGREGATION, DSERR_OUTOFMEMORY};
use nt_types::abi::{IClassFactoryVtbl, IUnknownVtbl};
use wasapi::hr::{CLASS_E_CLASSNOTAVAILABLE, E_NOINTERFACE, E_POINTER, S_FALSE, S_OK};

use crate::device::{self, read_guid};
use crate::ptr::write_ptr;
use crate::{base, f};

/// A class factory: static, one for each class; its references are not
/// counted (it is never freed). Its first word is its vtable's address, in
/// either width.
#[repr(C)]
struct Factory {
    vtbl: AtomicU64,
}

static DS: Factory = Factory { vtbl: AtomicU64::new(0) };
static DS8: Factory = Factory { vtbl: AtomicU64::new(0) };

/// The factories' vtable (at attach); false without memory.
pub fn init() -> bool {
    let v = base::vtable_of(IClassFactoryVtbl {
        unknown: IUnknownVtbl {
            query_interface: nt_types::narrow(f!(query_interface)),
            add_ref: nt_types::narrow(f!(add_ref)),
            release: nt_types::narrow(f!(release)),
        },
        create_instance: nt_types::narrow(f!(create_instance)),
        lock_server: nt_types::narrow(f!(lock_server)),
    });
    DS.vtbl.store(v, Ordering::Release);
    DS8.vtbl.store(v, Ordering::Release);
    v != 0
}

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 || iid == 0 {
        return E_POINTER;
    }
    let known = [IID_IUNKNOWN, IID_ICLASSFACTORY].contains(&read_guid(iid));
    write_ptr(out, if known { this } else { 0 });
    if known { S_OK } else { E_NOINTERFACE }
}

extern "system" fn add_ref(_this: Ptr) -> u32 {
    2
}

extern "system" fn release(_this: Ptr) -> u32 {
    1
}

/// `HRESULT CreateInstance(IUnknown *pUnkOuter, REFIID, void **)`.
extern "system" fn create_instance(this: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (nt_types::wide(iid), nt_types::wide(out));
    if out == 0 || iid == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    if nt_types::wide(outer) != 0 {
        return DSERR_NOAGGREGATION;
    }
    device::create_uninitialized(nt_types::wide(this) == &raw const DS8 as u64, iid, out)
}

/// Locks change nothing: dsound is never unloaded.
extern "system" fn lock_server(_this: Ptr, _lock: u32) -> u32 {
    S_OK
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`.
pub fn get_class_object(clsid: u64, iid: u64, out: u64) -> u32 {
    if clsid == 0 || iid == 0 || out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let factory = match read_guid(clsid) {
        CLSID_DIRECTSOUND => &DS,
        CLSID_DIRECTSOUND8 => &DS8,
        _ => return CLASS_E_CLASSNOTAVAILABLE,
    };
    if factory.vtbl.load(Ordering::Acquire) == 0 {
        return DSERR_OUTOFMEMORY;
    }
    query_interface(nt_types::narrow(factory as *const Factory as u64), nt_types::narrow(iid), nt_types::narrow(out))
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always (inferred to be safe: a
/// program only keeps the DLL longer).
pub fn can_unload_now() -> u32 {
    S_FALSE
}
