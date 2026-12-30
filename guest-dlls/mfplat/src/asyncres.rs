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
use guest_common::com::{IMFAsyncCallback, IMFAsyncResult, IUnknown};
use guest_common::field;
use nt_types::Ptr;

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
    pub callback: GuestPtr<IMFAsyncCallback>,
    pub status: u32,
    pub bytes: u32,
    pub event: Ptr,
    pub refs: u32,
    pub object: GuestPtr<IUnknown>,
    pub state: GuestPtr<IUnknown>,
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
pub fn create(
    object: GuestPtr<IUnknown>,
    callback: GuestPtr<IMFAsyncCallback>,
    state: GuestPtr<IUnknown>,
    out: GuestPtr<GuestPtr<IMFAsyncResult>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let Some(o) = HeapBlock::new_zeroed(size_of::<Res>() as u64) else {
        out.write(GuestPtr::null());
        return hr::E_OUTOFMEMORY;
    };
    let this = GuestPtr::<Res>::new(o.into_raw());
    ptr::write_ptr(this.addr(), VTBL.load(Ordering::Acquire));
    field!(this, Res.refs).write(1);
    callback.add_ref();
    object.add_ref();
    state.add_ref();
    field!(this, Res.callback).write(callback);
    field!(this, Res.object).write(object);
    field!(this, Res.state).write(state);
    out.write(this.cast());
    hr::S_OK
}

extern "system" fn query_interface(this: GuestPtr<Res>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFASYNCRESULT], add_ref)
}

extern "system" fn add_ref(this: GuestPtr<Res>) -> u32 {
    ptr::fetch_add_u32(field!(this, Res.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<Res>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Res.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        field!(this, Res.callback).read().release();
        field!(this, Res.object).read().release();
        field!(this, Res.state).read().release();
        drop(HeapBlock::from_raw(this.addr()));
    }
    n
}

/// Hand out the interface `p` with a reference; E_POINTER when there is
/// none.
fn hand_out(p: GuestPtr<IUnknown>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(p);
    if p.is_null() {
        return hr::E_POINTER;
    }
    p.add_ref();
    hr::S_OK
}

extern "system" fn get_state(this: GuestPtr<Res>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    hand_out(field!(this, Res.state).read(), out)
}

extern "system" fn get_status(this: GuestPtr<Res>) -> u32 {
    field!(this, Res.status).read()
}

extern "system" fn set_status(this: GuestPtr<Res>, status: u32) -> u32 {
    field!(this, Res.status).write(status);
    hr::S_OK
}

extern "system" fn get_object(this: GuestPtr<Res>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    hand_out(field!(this, Res.object).read(), out)
}

extern "system" fn get_state_no_add_ref(this: GuestPtr<Res>) -> GuestPtr<IUnknown> {
    field!(this, Res.state).read()
}

/// `HRESULT MFInvokeCallback(IMFAsyncResult *pAsyncResult)`.
pub fn invoke(result: GuestPtr<IMFAsyncResult>) -> u32 {
    // Before MFStartup, even for NULL (D1006, native run 50536350875).
    if STARTED.load(Ordering::Acquire) == 0 {
        return MF_E_SHUTDOWN;
    }
    if result.is_null() {
        return hr::E_POINTER;
    }
    result.add_ref();
    let t = k::CreateThread(0, 0, f!(worker), result.addr(), 0, 0);
    if t == 0 {
        result.release();
        return hr::E_OUTOFMEMORY;
    }
    k::CloseHandle(t);
    hr::S_OK
}

/// Run `callback` for an operation on `object` that is done: `bytes` of it with
/// `status`, which [`outcome`] gives back (D1640).
pub fn complete(
    object: GuestPtr<IUnknown>,
    callback: GuestPtr<IMFAsyncCallback>,
    state: GuestPtr<IUnknown>,
    status: u32,
    bytes: u32,
) -> u32 {
    let mut result = GuestPtr::<IMFAsyncResult>::null();
    let made = create(object, callback, state, GuestPtr::of(&mut result));
    if made != hr::S_OK {
        return made;
    }
    field!(result.cast::<Res>(), Res.status).write(status);
    field!(result.cast::<Res>(), Res.bytes).write(bytes);
    let started = invoke(result);
    result.release();
    started
}

/// The status and the bytes of an operation on `object`; `None` when `result` is
/// not one of [`complete`]'s for it.
pub fn outcome(object: GuestPtr<IUnknown>, result: GuestPtr<IMFAsyncResult>) -> Option<(u32, u32)> {
    let result = result.cast::<Res>();
    if result.is_null() {
        return None;
    }
    let table = nt_types::wide(field!(result, Res.vtbl).read()); // raw-address: com::vtable gives the table by its number
    if table != VTBL.load(Ordering::Acquire) {
        return None;
    }
    let same = field!(result, Res.object).read() == object;
    same.then(|| (field!(result, Res.status).read(), field!(result, Res.bytes).read()))
}

/// The thread MFInvokeCallback starts: IMFAsyncCallback::Invoke. `hEvent`
/// is not set (D1006: native runs 50536350875 and 50537807182 see it
/// unsignalled after Invoke). Only our own results carry the MFASYNCRESULT fields we read.
extern "system" fn worker(result: GuestPtr<IMFAsyncResult>) -> u32 {
    let ours = ptr::read_ptr(result.addr()) == VTBL.load(Ordering::Acquire);
    if ours {
        let callback = field!(result.cast::<Res>(), Res.callback).read();
        if !callback.is_null() {
            callback.invoke(result);
        }
    } else {
        com::once(8, &[b"mfplat: MFInvokeCallback on a result that is not mfplat's; nothing to call (D1002)"]);
    }
    result.release();
    0
}
