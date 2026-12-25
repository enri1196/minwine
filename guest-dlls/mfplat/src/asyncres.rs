//! IMFAsyncResult (MFCreateAsyncResult) in the SDK's `MFASYNCRESULT`
//! layout, whose `pCallback` and `hEvent` a program may read, and
//! MFInvokeCallback.
//!
//! MFInvokeCallback runs the callback's Invoke on a new thread rather than
//! on a Media Foundation work queue (a thread other than the caller's, as
//! native runs show, D1006); it fails with MF_E_SHUTDOWN before MFStartup.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use mfcore::ids::{IID_IMFASYNCRESULT, IID_IUNKNOWN};
use mfcore::{Guid, hr};

use crate::com;
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr};
use guest_common::field;
use nt_types::{Ptr, wide};

/// `OVERLAPPED`: 32 bytes on x64, 20 on x86.
#[repr(C)]
pub struct Overlapped {
    pub internal: [Ptr; 2],
    pub offset: [u32; 2],
    pub event: Ptr,
}

/// The SDK's `MFASYNCRESULT`: the vtable, an `OVERLAPPED`, `pCallback`,
/// `hrStatusResult`, `dwBytesTransferred`, `hEvent`; then ours. A zeroed
/// process-heap block the program holds. Its fields are set before the
/// program has it, except `refs`, which changes atomically, and `status`,
/// one word that SetStatus stores.
#[repr(C)]
pub struct Res {
    pub vtbl: Ptr,
    pub overlapped: Overlapped,
    pub callback: Ptr,
    pub status: u32,
    pub bytes: u32,
    pub event: Ptr,
    pub refs: u32,
    pub object: Ptr,
    pub state: Ptr,
}

static VTBL: AtomicU64 = AtomicU64::new(0);

/// MFStartup calls not yet matched by MFShutdown (D1006).
pub static STARTED: AtomicU32 = AtomicU32::new(0);

const MF_E_SHUTDOWN: u32 = 0xC00D_3E85;

pub fn init() -> bool {
    let v = com::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(get_state),
        f!(get_status),
        f!(set_status),
        f!(get_object),
        f!(get_state_no_add_ref),
    ]);
    VTBL.store(v, Ordering::Release);
    v != 0
}

/// `HRESULT MFCreateAsyncResult(IUnknown *punkObject, IMFAsyncCallback
/// *pCallback, IUnknown *punkState, IMFAsyncResult **ppAsyncResult)`.
pub fn create(object: Ptr, callback: Ptr, state: Ptr, out: GuestPtr<Ptr>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let Some(o) = HeapBlock::new_zeroed(size_of::<Res>() as u64) else {
        out.write(0);
        return hr::E_OUTOFMEMORY;
    };
    let this = GuestPtr::<Res>::new(o.into_raw());
    ptr::write_ptr(this.addr(), VTBL.load(Ordering::Acquire));
    field!(this, Res.refs).write(1);
    for p in [callback, object, state] {
        com::add_ref(wide(p));
    }
    field!(this, Res.callback).write(callback);
    field!(this, Res.object).write(object);
    field!(this, Res.state).write(state);
    out.write(this.arg());
    hr::S_OK
}

extern "system" fn query_interface(this: GuestPtr<Res>, iid: GuestPtr<Guid>, out: GuestPtr<Ptr>) -> u32 {
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFASYNCRESULT], add_ref)
}

extern "system" fn add_ref(this: GuestPtr<Res>) -> u32 {
    ptr::fetch_add_u32(field!(this, Res.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<Res>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Res.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        for p in [field!(this, Res.callback).read(), field!(this, Res.object).read(), field!(this, Res.state).read()] {
            com::release(wide(p));
        }
        drop(HeapBlock::from_raw(this.addr()));
    }
    n
}

/// Hand out the interface `p` with a reference; E_POINTER when there is
/// none.
fn hand_out(p: Ptr, out: GuestPtr<Ptr>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(p);
    if p == 0 {
        return hr::E_POINTER;
    }
    com::add_ref(wide(p));
    hr::S_OK
}

extern "system" fn get_state(this: GuestPtr<Res>, out: GuestPtr<Ptr>) -> u32 {
    hand_out(field!(this, Res.state).read(), out)
}

extern "system" fn get_status(this: GuestPtr<Res>) -> u32 {
    field!(this, Res.status).read()
}

extern "system" fn set_status(this: GuestPtr<Res>, status: u32) -> u32 {
    field!(this, Res.status).write(status);
    hr::S_OK
}

extern "system" fn get_object(this: GuestPtr<Res>, out: GuestPtr<Ptr>) -> u32 {
    hand_out(field!(this, Res.object).read(), out)
}

extern "system" fn get_state_no_add_ref(this: GuestPtr<Res>) -> Ptr {
    field!(this, Res.state).read()
}

/// `HRESULT MFInvokeCallback(IMFAsyncResult *pAsyncResult)`.
pub fn invoke(result: Ptr) -> u32 {
    // Before MFStartup, even for NULL (D1006, native run 50536350875).
    if STARTED.load(Ordering::Acquire) == 0 {
        return MF_E_SHUTDOWN;
    }
    if result == 0 {
        return hr::E_POINTER;
    }
    let result = wide(result);
    com::add_ref(result);
    let t = k::CreateThread(0, 0, f!(worker), result, 0, 0);
    if t == 0 {
        com::release(result);
        return hr::E_OUTOFMEMORY;
    }
    k::CloseHandle(t);
    hr::S_OK
}

/// The thread MFInvokeCallback starts: IMFAsyncCallback::Invoke. `hEvent`
/// is not set (D1006: native runs 50536350875 and 50537807182 see it
/// unsignalled after Invoke). Only our own results carry the MFASYNCRESULT fields we read.
extern "system" fn worker(result: Ptr) -> u32 {
    let result = wide(result);
    let ours = ptr::read_ptr(result) == VTBL.load(Ordering::Acquire);
    if ours {
        let cb = wide(field!(GuestPtr::<Res>::new(result), Res.callback).read());
        if cb != 0 {
            ptr::call2(com::method(cb, 4), cb, result);
        }
    } else {
        com::once(8, &[b"mfplat: MFInvokeCallback on a result that is not mfplat's; nothing to call (D1002)"]);
    }
    com::release(result);
    0
}
