//! The class factory and DllGetClassObject (D479): CLSID_MMDeviceEnumerator
//! only, no aggregation, a new enumerator for each CreateInstance.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::IUnknown;
use guest_common::field;
use nt_types::abi::IClassFactoryVtbl;
use wasapi::guid::{CLSID_MMDEVICEENUMERATOR, Guid, IID_ICLASSFACTORY, IID_IUNKNOWN};
use wasapi::hr;

use crate::base;
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr};
use crate::{enumerator, f};

nt_types::abi_struct! {
    // Before: `REFS` 8 and `SIZE` 16.
    #[layout(size = 16, no_padding)]
    /// A factory: a zeroed 16-byte process-heap block whose address the
    /// program holds as its IClassFactory pointer, reached only through
    /// `GuestPtr` projections; `refs` changes only atomically, through its
    /// field's address.
    #[repr(C)]
    pub struct ClassFactory {
        pub vtbl: u64 = 0,
        pub refs: u32 = 8,
        /// Never written (zero).
        pub _reserved: u32 = 12,
    }
}

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// The reference count's address, for its atomic updates.
fn refs(o: GuestPtr<ClassFactory>) -> u64 {
    field!(o, ClassFactory.refs).addr()
}

extern "system" fn cf_query_interface(
    this: GuestPtr<ClassFactory>,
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
    let g = iid.read();
    if g != IID_IUNKNOWN && g != IID_ICLASSFACTORY {
        out.write(GuestPtr::null());
        return hr::E_NOINTERFACE;
    }
    cf_add_ref(this);
    out.write(this.cast());
    hr::S_OK
}

extern "system" fn cf_add_ref(this: GuestPtr<ClassFactory>) -> u32 {
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

extern "system" fn cf_release(this: GuestPtr<ClassFactory>) -> u32 {
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT CreateInstance(IUnknown *pUnkOuter, REFIID, void **)`.
extern "system" fn cf_create_instance(
    _this: GuestPtr<ClassFactory>,
    outer: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    if !outer.is_null() {
        return hr::CLASS_E_NOAGGREGATION;
    }
    if iid.is_null() {
        return hr::E_POINTER;
    }
    enumerator::create(&iid.read(), out)
}

/// `HRESULT LockServer(BOOL fLock)`.
extern "system" fn cf_lock_server(_this: GuestPtr<ClassFactory>, lock: u32) -> u32 {
    base::lock_server(lock != 0);
    hr::S_OK
}

pub fn init() -> bool {
    let v = base::vtable_of(IClassFactoryVtbl {
        unknown: base::unknown(f!(cf_query_interface), f!(cf_add_ref), f!(cf_release)),
        create_instance: nt_types::narrow(f!(cf_create_instance)),
        lock_server: nt_types::narrow(f!(cf_lock_server)),
    });
    VTABLE.store(v, Ordering::Release);
    v != 0
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`: the CLSID is
/// checked before the IID, as dinput's (D479).
pub fn get_class_object(clsid: GuestPtr<Guid>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    if clsid.is_null() || iid.is_null() {
        out.write(GuestPtr::null());
        return hr::E_POINTER;
    }
    if clsid.read() != CLSID_MMDEVICEENUMERATOR {
        out.write(GuestPtr::null());
        return hr::CLASS_E_CLASSNOTAVAILABLE;
    }
    let i = iid.read();
    if i != IID_ICLASSFACTORY && i != IID_IUNKNOWN {
        out.write(GuestPtr::null());
        return hr::E_NOINTERFACE;
    }
    let Some(factory) = HeapBlock::new_zeroed(size_of::<ClassFactory>() as u64) else {
        out.write(GuestPtr::null());
        return hr::E_OUTOFMEMORY;
    };
    let o = GuestPtr::<ClassFactory>::new(factory.addr());
    field!(o, ClassFactory.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, ClassFactory.refs).write(1);
    out.write(base::counted(factory));
    hr::S_OK
}
