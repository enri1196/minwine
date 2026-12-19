//! IMFAsyncResult (MFCreateAsyncResult) in the SDK's `MFASYNCRESULT`
//! layout, whose `pCallback` and `hEvent` a program may read, and
//! MFInvokeCallback.
//!
//! MFInvokeCallback runs the callback's Invoke on a new thread rather than
//! on a Media Foundation work queue (a thread other than the caller's, as
//! native runs show, D1006); it fails with MF_E_SHUTDOWN before MFStartup.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use mfcore::hr;
use mfcore::ids::{IID_IMFASYNCRESULT, IID_IUNKNOWN};

use crate::com;
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr;
use crate::ptr::GuestPtr;
use guest_common::field;

/// The SDK's `MFASYNCRESULT`: the vtable, an `OVERLAPPED`, `pCallback`,
/// `hrStatusResult`, `dwBytesTransferred`, `hEvent`; then ours. A zeroed
/// process-heap block whose address the program holds; reached only
/// through `GuestPtr` projections.
#[repr(C)]
pub struct Res {
    pub vtbl: u64,
    pub overlapped: [u64; 4],
    pub callback: u64,
    pub status: u32,
    pub bytes: u32,
    pub event: u64,
    pub refs: u32,
    pub _pad: u32,
    pub object: u64,
    pub state: u64,
}

fn at(o: u64) -> GuestPtr<Res> {
    GuestPtr::new(o)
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
pub fn create(object: u64, callback: u64, state: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let Some(o) = HeapBlock::new_zeroed(size_of::<Res>() as u64) else {
        ptr::write_u64(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    let o = o.into_raw();
    ptr::write_u64(o, VTBL.load(Ordering::Acquire));
    field!(at(o), Res.refs).write(1);
    for p in [callback, object, state] {
        com::add_ref(p);
    }
    field!(at(o), Res.callback).write(callback);
    field!(at(o), Res.object).write(object);
    field!(at(o), Res.state).write(state);
    ptr::write_u64(out, o);
    hr::S_OK
}

extern "system" fn query_interface(this: u64, iid: u64, out: u64) -> u32 {
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFASYNCRESULT], add_ref)
}

extern "system" fn add_ref(this: u64) -> u32 {
    ptr::fetch_add_u32(field!(at(this), Res.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: u64) -> u32 {
    let n = ptr::fetch_add_u32(field!(at(this), Res.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let r = at(this);
        for p in [field!(r, Res.callback).read(), field!(r, Res.object).read(), field!(r, Res.state).read()] {
            com::release(p);
        }
        drop(HeapBlock::from_raw(this));
    }
    n
}

/// Hand out the interface `p` with a reference; E_POINTER when there is
/// none.
fn hand_out(p: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u64(out, p);
    if p == 0 {
        return hr::E_POINTER;
    }
    com::add_ref(p);
    hr::S_OK
}

extern "system" fn get_state(this: u64, out: u64) -> u32 {
    hand_out(field!(at(this), Res.state).read(), out)
}

extern "system" fn get_status(this: u64) -> u32 {
    field!(at(this), Res.status).read()
}

extern "system" fn set_status(this: u64, status: u32) -> u32 {
    field!(at(this), Res.status).write(status);
    hr::S_OK
}

extern "system" fn get_object(this: u64, out: u64) -> u32 {
    hand_out(field!(at(this), Res.object).read(), out)
}

extern "system" fn get_state_no_add_ref(this: u64) -> u64 {
    field!(at(this), Res.state).read()
}

/// `HRESULT MFInvokeCallback(IMFAsyncResult *pAsyncResult)`.
pub fn invoke(result: u64) -> u32 {
    // Before MFStartup, even for NULL (D1006, native run 50536350875).
    if STARTED.load(Ordering::Acquire) == 0 {
        return MF_E_SHUTDOWN;
    }
    if result == 0 {
        return hr::E_POINTER;
    }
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
extern "system" fn worker(result: u64) -> u32 {
    let ours = ptr::read_u64(result) == VTBL.load(Ordering::Acquire);
    if ours {
        let cb = field!(at(result), Res.callback).read();
        if cb != 0 {
            ptr::call2(com::method(cb, 4), cb, result);
        }
    } else {
        com::once(8, &[b"mfplat: MFInvokeCallback on a result that is not mfplat's; nothing to call (D1002)"]);
    }
    com::release(result);
    0
}
