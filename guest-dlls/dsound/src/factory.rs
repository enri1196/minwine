//! `DllGetClassObject` and the class factories of `CLSID_DirectSound` and
//! `CLSID_DirectSound8` (D1188): `CoCreateInstance` gives an object without a
//! device, and the program's `Initialize` picks one, as Microsoft's
//! `IDirectSound8::Initialize` page describes.

use core::sync::atomic::{AtomicU64, Ordering};

use ds::guid::{CLSID_DIRECTSOUND, CLSID_DIRECTSOUND8, Guid, IID_ICLASSFACTORY, IID_IUNKNOWN};
use ds::hr::{DSERR_NOAGGREGATION, DSERR_OUTOFMEMORY};
use guest_common::com::IUnknown;
use nt_types::abi::{IClassFactoryVtbl, IUnknownVtbl};
use wasapi::hr::{CLASS_E_CLASSNOTAVAILABLE, E_NOINTERFACE, E_POINTER, S_FALSE, S_OK};

use crate::device;
use crate::ptr::GuestPtr;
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

impl Factory {
    /// Its address, as the program holds it.
    fn pointer(&'static self) -> GuestPtr<Factory> {
        GuestPtr::new(core::ptr::from_ref(self) as u64)
    }
}

extern "system" fn query_interface(
    this: GuestPtr<Factory>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    let known = [IID_IUNKNOWN, IID_ICLASSFACTORY].contains(&iid.read());
    out.write(if known { this.cast() } else { GuestPtr::null() });
    if known { S_OK } else { E_NOINTERFACE }
}

extern "system" fn add_ref(_this: GuestPtr<Factory>) -> u32 {
    2
}

extern "system" fn release(_this: GuestPtr<Factory>) -> u32 {
    1
}

/// `HRESULT CreateInstance(IUnknown *pUnkOuter, REFIID, void **)`.
extern "system" fn create_instance(
    this: GuestPtr<Factory>,
    outer: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    out.write(GuestPtr::null());
    if !outer.is_null() {
        return DSERR_NOAGGREGATION;
    }
    device::create_uninitialized(this == DS8.pointer(), iid, out)
}

/// Locks change nothing: dsound is never unloaded.
extern "system" fn lock_server(_this: GuestPtr<Factory>, _lock: u32) -> u32 {
    S_OK
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`.
pub fn get_class_object(clsid: GuestPtr<Guid>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    out.write(GuestPtr::null());
    let factory = match clsid.read() {
        CLSID_DIRECTSOUND => &DS,
        CLSID_DIRECTSOUND8 => &DS8,
        _ => return CLASS_E_CLASSNOTAVAILABLE,
    };
    if factory.vtbl.load(Ordering::Acquire) == 0 {
        return DSERR_OUTOFMEMORY;
    }
    query_interface(factory.pointer(), iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always (inferred to be safe: a
/// program only keeps the DLL longer).
pub fn can_unload_now() -> u32 {
    S_FALSE
}
