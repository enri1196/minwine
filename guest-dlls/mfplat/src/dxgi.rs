//! IMFDXGIDeviceManager (MFCreateDXGIDeviceManager): the program's Direct3D
//! 11 device, the handles opened on it and its lock. A handle is
//! `generation << 8 | slot + 1`: ResetDevice starts a new generation, and a
//! handle of an older one answers MF_E_DXGI_NEW_VIDEO_DEVICE (the SDK's
//! description; not observed on Windows yet).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use mfcore::ids::{IID_ID3D11DEVICE, IID_IMFDXGIDEVICEMANAGER, IID_IUNKNOWN};
use mfcore::{Guid, hr};

use crate::com;
use crate::f;
use crate::imports::{self as k, GuestMutex, GuestMutexGuard, HeapBlock};
use crate::ptr::{self, GuestPtr};
use guest_common::com::{ID3D11Device, IMFDXGIDeviceManager, IUnknown};
use guest_common::{field, locked_field};
use nt_types::{Ptr, narrow, wide};

/// What of a device manager changes after the program has it.
#[repr(C)]
pub struct State {
    /// The device, with our reference, NULL before ResetDevice.
    pub device: GuestPtr<ID3D11Device>,
    pub generation: u32,
    pub _pad: u32,
    /// Open handles, one bit per slot.
    pub open: u64,
    /// The handle holding the device's lock, 0 for none, and its lock count.
    pub holder: u64,
    pub depth: u64,
}

/// A device manager: a zeroed process-heap block the program holds. `vtbl`
/// and `token` are set before the program has it and only read after, `refs`
/// changes atomically, and `state` needs its lock (D1331).
#[repr(C)]
pub struct Mgr {
    pub vtbl: u64,
    pub refs: u32,
    pub token: u32,
    pub state: GuestMutex<State>,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<Mgr>() == 96);

static VTBL: AtomicU64 = AtomicU64::new(0);
static TOKENS: AtomicU32 = AtomicU32::new(0x1d9_0000);

pub fn init() -> bool {
    let v = com::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(close_device_handle),
        f!(get_video_service),
        f!(lock_device),
        f!(open_device_handle),
        f!(reset_device),
        f!(test_device),
        f!(unlock_device),
    ]);
    VTBL.store(v, Ordering::Release);
    v != 0
}

/// `HRESULT MFCreateDXGIDeviceManager(UINT *resetToken,
/// IMFDXGIDeviceManager **ppDeviceManager)`.
pub fn create(token_out: GuestPtr<u32>, out: GuestPtr<GuestPtr<IMFDXGIDeviceManager>>) -> u32 {
    if token_out.is_null() || out.is_null() {
        return hr::E_POINTER;
    }
    let Some(o) = HeapBlock::new_zeroed(size_of::<Mgr>() as u64) else {
        out.write(GuestPtr::null());
        return hr::E_OUTOFMEMORY;
    };
    let this = GuestPtr::<Mgr>::new(o.into_raw());
    let token = TOKENS.fetch_add(0x10_0001, Ordering::AcqRel);
    ptr::write_ptr(this.addr(), VTBL.load(Ordering::Acquire));
    field!(this, Mgr.refs).write(1);
    field!(this, Mgr.token).write(token);
    field!(this, Mgr.state).init();
    let state = field!(this, Mgr.state).lock();
    locked_field!(state, State.generation).write(1);
    drop(state);
    token_out.write(token);
    out.write(this.cast());
    hr::S_OK
}

extern "system" fn query_interface(this: GuestPtr<Mgr>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFDXGIDEVICEMANAGER], add_ref)
}

extern "system" fn add_ref(this: GuestPtr<Mgr>) -> u32 {
    ptr::fetch_add_u32(field!(this, Mgr.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<Mgr>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Mgr.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let state = field!(this, Mgr.state).lock();
        let device = locked_field!(state, State.device).read();
        drop(state);
        device.release();
        field!(this, Mgr.state).delete();
        drop(HeapBlock::from_raw(this.addr()));
    }
    n
}

/// The state of handle `h`: S_OK when open on the current device.
fn check(state: &GuestMutexGuard<State>, h: u64) -> u32 {
    let slot = (h & 0xff).wrapping_sub(1);
    if h == 0 || slot >= 64 || locked_field!(state, State.open).read() & (1 << slot) == 0 {
        return hr::E_HANDLE;
    }
    if (h >> 8) as u32 != locked_field!(state, State.generation).read() {
        return hr::MF_E_DXGI_NEW_VIDEO_DEVICE;
    }
    hr::S_OK
}

extern "system" fn open_device_handle(this: GuestPtr<Mgr>, out: GuestPtr<Ptr>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Mgr.state).lock();
    if locked_field!(state, State.device).read().is_null() {
        return hr::MF_E_DXGI_DEVICE_NOT_INITIALIZED;
    }
    let open = locked_field!(state, State.open).read();
    if open == u64::MAX {
        com::once(4, &[b"mfplat: more than 64 device handles open at once (D1002)"]);
        return hr::E_OUTOFMEMORY;
    }
    let slot = (!open).trailing_zeros() as u64;
    locked_field!(state, State.open).write(open | 1 << slot);
    let generation = locked_field!(state, State.generation).read();
    out.write(narrow(u64::from(generation) << 8 | (slot + 1)));
    hr::S_OK
}

extern "system" fn close_device_handle(this: GuestPtr<Mgr>, h: Ptr) -> u32 {
    let h = wide(h);
    let state = field!(this, Mgr.state).lock();
    let r = check(&state, h);
    if r == hr::E_HANDLE {
        return r;
    }
    let slot = (h & 0xff) - 1;
    let open = locked_field!(state, State.open);
    open.write(open.read() & !(1 << slot));
    if locked_field!(state, State.holder).read() == h {
        locked_field!(state, State.holder).write(0);
        locked_field!(state, State.depth).write(0);
    }
    hr::S_OK
}

extern "system" fn test_device(this: GuestPtr<Mgr>, h: Ptr) -> u32 {
    let state = field!(this, Mgr.state).lock();
    check(&state, wide(h))
}

/// The device, with a reference, if `h` is good.
fn device_for(this: GuestPtr<Mgr>, h: Ptr) -> Result<GuestPtr<ID3D11Device>, u32> {
    let state = field!(this, Mgr.state).lock();
    let r = check(&state, wide(h));
    if r != hr::S_OK {
        return Err(r);
    }
    let device = locked_field!(state, State.device).read();
    device.add_ref();
    Ok(device)
}

extern "system" fn get_video_service(
    this: GuestPtr<Mgr>,
    h: Ptr,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    match device_for(this, h) {
        Ok(device) => {
            let r = device.query_interface(iid, out);
            device.release();
            r
        }
        Err(e) => {
            out.write(GuestPtr::null());
            e
        }
    }
}

/// Take the device's lock for handle `h` if no other handle has it: whether
/// it did. Err: `h` is not good.
fn try_hold(this: GuestPtr<Mgr>, h: u64) -> Result<bool, u32> {
    let state = field!(this, Mgr.state).lock();
    let r = check(&state, h);
    if r != hr::S_OK {
        return Err(r);
    }
    let holder = locked_field!(state, State.holder);
    if holder.read() != 0 && holder.read() != h {
        return Ok(false);
    }
    holder.write(h);
    let depth = locked_field!(state, State.depth);
    depth.write(depth.read() + 1);
    Ok(true)
}

extern "system" fn lock_device(
    this: GuestPtr<Mgr>,
    h: Ptr,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
    block: u32,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    loop {
        let r = match try_hold(this, wide(h)) {
            Ok(true) => break,
            Ok(false) if block != 0 => {
                k::Sleep(1);
                continue;
            }
            Ok(false) => hr::MF_E_DXGI_VIDEO_DEVICE_LOCKED,
            Err(e) => e,
        };
        out.write(GuestPtr::null());
        return r;
    }
    let r = get_video_service(this, h, iid, out);
    if r != hr::S_OK {
        unlock_device(this, h, 0);
    }
    r
}

extern "system" fn unlock_device(this: GuestPtr<Mgr>, h: Ptr, _save_state: u32) -> u32 {
    let h = wide(h);
    let state = field!(this, Mgr.state).lock();
    if locked_field!(state, State.holder).read() != h || h == 0 {
        return hr::E_INVALIDARG;
    }
    let depth = locked_field!(state, State.depth);
    let d = depth.read() - 1;
    depth.write(d);
    if d == 0 {
        locked_field!(state, State.holder).write(0);
    }
    hr::S_OK
}

/// ResetDevice: `device` must be a Direct3D 11 device and `token` this
/// manager's. The old handles go stale.
extern "system" fn reset_device(this: GuestPtr<Mgr>, device: GuestPtr<IUnknown>, token: u32) -> u32 {
    if device.is_null() || token != field!(this, Mgr.token).read() {
        return hr::E_INVALIDARG;
    }
    let mut iid = IID_ID3D11DEVICE;
    let mut d3d = GuestPtr::<ID3D11Device>::null();
    if device.query_interface(GuestPtr::of(&mut iid), GuestPtr::of(&mut d3d)) != hr::S_OK || d3d.is_null() {
        return hr::E_INVALIDARG;
    }
    let state = field!(this, Mgr.state).lock();
    let old = locked_field!(state, State.device).read();
    locked_field!(state, State.device).write(d3d);
    let generation = locked_field!(state, State.generation);
    generation.write(generation.read().wrapping_add(1) & 0xff_ffff);
    locked_field!(state, State.holder).write(0);
    locked_field!(state, State.depth).write(0);
    drop(state);
    old.release();
    hr::S_OK
}
