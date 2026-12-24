//! The class factory and DllGetClassObject (D479): CLSID_MMDeviceEnumerator
//! only, no aggregation, a new enumerator for each CreateInstance.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use nt_types::abi::IClassFactoryVtbl;
use wasapi::guid::{CLSID_MMDEVICEENUMERATOR, IID_ICLASSFACTORY, IID_IUNKNOWN};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, write_ptr};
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
fn refs(o: u64) -> u64 {
    field!(GuestPtr::<ClassFactory>::new(o), ClassFactory.refs).addr()
}

extern "system" fn cf_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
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
    let g = read_guid(iid);
    if g != IID_IUNKNOWN && g != IID_ICLASSFACTORY {
        write_ptr(out, 0);
        return hr::E_NOINTERFACE;
    }
    cf_add_ref(nt_types::narrow(this));
    write_ptr(out, this);
    hr::S_OK
}

extern "system" fn cf_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

extern "system" fn cf_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT CreateInstance(IUnknown *pUnkOuter, REFIID, void **)`.
extern "system" fn cf_create_instance(_this: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let outer = nt_types::wide(outer);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    if outer != 0 {
        return hr::CLASS_E_NOAGGREGATION;
    }
    if iid == 0 {
        return hr::E_POINTER;
    }
    enumerator::create(&read_guid(iid), out)
}

/// `HRESULT LockServer(BOOL fLock)`.
extern "system" fn cf_lock_server(_this: Ptr, lock: u32) -> u32 {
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
pub fn get_class_object(clsid: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    if clsid == 0 || iid == 0 {
        write_ptr(out, 0);
        return hr::E_POINTER;
    }
    if read_guid(clsid) != CLSID_MMDEVICEENUMERATOR {
        write_ptr(out, 0);
        return hr::CLASS_E_CLASSNOTAVAILABLE;
    }
    let i = read_guid(iid);
    if i != IID_ICLASSFACTORY && i != IID_IUNKNOWN {
        write_ptr(out, 0);
        return hr::E_NOINTERFACE;
    }
    let Some(factory) = HeapBlock::new_zeroed(size_of::<ClassFactory>() as u64) else {
        write_ptr(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    let o = GuestPtr::<ClassFactory>::new(factory.addr());
    field!(o, ClassFactory.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, ClassFactory.refs).write(1);
    write_ptr(out, base::counted(factory));
    hr::S_OK
}
