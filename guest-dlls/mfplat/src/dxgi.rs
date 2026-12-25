//! IMFDXGIDeviceManager (MFCreateDXGIDeviceManager): the program's Direct3D
//! 11 device, the handles opened on it and its lock. A handle is
//! `generation << 8 | slot + 1`: ResetDevice starts a new generation, and a
//! handle of an older one answers MF_E_DXGI_NEW_VIDEO_DEVICE (the SDK's
//! description; not observed on Windows yet).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use mfcore::hr;
use mfcore::ids::{IID_ID3D11DEVICE, IID_IMFDXGIDEVICEMANAGER, IID_IUNKNOWN};

use crate::com;
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr;
use crate::ptr::GuestPtr;
use guest_common::field;
use nt_types::narrow;

/// A device manager, a zeroed process-heap block whose address the
/// program holds; reached only through `GuestPtr` projections.
#[repr(C)]
pub struct Mgr {
    pub vtbl: u64,
    pub refs: u32,
    pub _pad: u32,
    /// The ID3D11Device, with our reference, 0 before ResetDevice.
    pub device: u64,
    pub token: u32,
    pub generation: u32,
    /// Open handles, one bit per slot.
    pub open: u64,
    /// The handle holding the lock, 0 for none, and its lock count.
    pub holder: u64,
    pub depth: u64,
    pub cs: [u8; 40],
}

fn at(o: u64) -> GuestPtr<Mgr> {
    GuestPtr::new(o)
}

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
pub fn create(token_out: u64, out: u64) -> u32 {
    if token_out == 0 || out == 0 {
        return hr::E_POINTER;
    }
    let Some(o) = HeapBlock::new_zeroed(size_of::<Mgr>() as u64) else {
        ptr::write_ptr(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    let o = o.into_raw();
    let token = TOKENS.fetch_add(0x10_0001, Ordering::AcqRel);
    ptr::write_ptr(o, VTBL.load(Ordering::Acquire));
    field!(at(o), Mgr.refs).write(1);
    field!(at(o), Mgr.token).write(token);
    field!(at(o), Mgr.generation).write(1);
    com::cs_init(field!(at(o), Mgr.cs).addr());
    ptr::write_u32(token_out, token);
    ptr::write_ptr(out, o);
    hr::S_OK
}

extern "system" fn query_interface(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFDXGIDEVICEMANAGER], add_ref)
}

extern "system" fn add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(field!(at(this), Mgr.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(field!(at(this), Mgr.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        com::release(field!(at(this), Mgr.device).read());
        com::cs_delete(field!(at(this), Mgr.cs).addr());
        drop(HeapBlock::from_raw(this));
    }
    n
}

fn locked<R>(this: u64, f: impl FnOnce() -> R) -> R {
    com::cs_enter(field!(at(this), Mgr.cs).addr());
    let r = f();
    com::cs_leave(field!(at(this), Mgr.cs).addr());
    r
}

/// The state of handle `h`: S_OK when open on the current device.
fn check(this: u64, h: u64) -> u32 {
    let slot = (h & 0xff).wrapping_sub(1);
    if h == 0 || slot >= 64 || field!(at(this), Mgr.open).read() & (1 << slot) == 0 {
        return hr::E_HANDLE;
    }
    if (h >> 8) as u32 != field!(at(this), Mgr.generation).read() {
        return hr::MF_E_DXGI_NEW_VIDEO_DEVICE;
    }
    hr::S_OK
}

extern "system" fn open_device_handle(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    locked(this, || {
        if field!(at(this), Mgr.device).read() == 0 {
            return hr::MF_E_DXGI_DEVICE_NOT_INITIALIZED;
        }
        let open = field!(at(this), Mgr.open).read();
        if open == u64::MAX {
            com::once(4, &[b"mfplat: more than 64 device handles open at once (D1002)"]);
            return hr::E_OUTOFMEMORY;
        }
        let slot = (!open).trailing_zeros() as u64;
        field!(at(this), Mgr.open).write(open | 1 << slot);
        ptr::write_ptr(out, u64::from(field!(at(this), Mgr.generation).read()) << 8 | (slot + 1));
        hr::S_OK
    })
}

extern "system" fn close_device_handle(this: nt_types::Ptr, h: nt_types::Ptr) -> u32 {
    let (this, h) = (nt_types::wide(this), nt_types::wide(h));
    locked(this, || {
        let r = check(this, h);
        if r == hr::E_HANDLE {
            return r;
        }
        let slot = (h & 0xff) - 1;
        field!(at(this), Mgr.open).write(field!(at(this), Mgr.open).read() & !(1 << slot));
        if field!(at(this), Mgr.holder).read() == h {
            field!(at(this), Mgr.holder).write(0);
            field!(at(this), Mgr.depth).write(0);
        }
        hr::S_OK
    })
}

extern "system" fn test_device(this: nt_types::Ptr, h: nt_types::Ptr) -> u32 {
    let (this, h) = (nt_types::wide(this), nt_types::wide(h));
    locked(this, || check(this, h))
}

/// The device, with a reference, if `h` is good.
fn device_for(this: u64, h: u64) -> Result<u64, u32> {
    locked(this, || {
        let r = check(this, h);
        if r != hr::S_OK {
            return Err(r);
        }
        let d = field!(at(this), Mgr.device).read();
        com::add_ref(d);
        Ok(d)
    })
}

extern "system" fn get_video_service(
    this: nt_types::Ptr,
    h: nt_types::Ptr,
    iid: nt_types::Ptr,
    out: nt_types::Ptr,
) -> u32 {
    let (this, h, iid, out) = (nt_types::wide(this), nt_types::wide(h), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    match device_for(this, h) {
        Ok(d) => {
            let r = com::query_interface(d, iid, out);
            com::release(d);
            r
        }
        Err(e) => {
            ptr::write_ptr(out, 0);
            e
        }
    }
}

extern "system" fn lock_device(
    this: nt_types::Ptr,
    h: nt_types::Ptr,
    iid: nt_types::Ptr,
    out: nt_types::Ptr,
    block: u32,
) -> u32 {
    let (this, h, iid, out) = (nt_types::wide(this), nt_types::wide(h), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    loop {
        let r = locked(this, || {
            let r = check(this, h);
            if r != hr::S_OK {
                return Some(r);
            }
            let holder = field!(at(this), Mgr.holder).read();
            if holder != 0 && holder != h {
                return if block == 0 { Some(hr::MF_E_DXGI_VIDEO_DEVICE_LOCKED) } else { None };
            }
            field!(at(this), Mgr.holder).write(h);
            field!(at(this), Mgr.depth).write(field!(at(this), Mgr.depth).read() + 1);
            Some(hr::S_OK)
        });
        match r {
            Some(hr::S_OK) => break,
            Some(e) => {
                ptr::write_ptr(out, 0);
                return e;
            }
            None => k::Sleep(1),
        }
    }
    let r = get_video_service(narrow(this), narrow(h), narrow(iid), narrow(out));
    if r != hr::S_OK {
        unlock_device(narrow(this), narrow(h), 0);
    }
    r
}

extern "system" fn unlock_device(this: nt_types::Ptr, h: nt_types::Ptr, _save_state: u32) -> u32 {
    let (this, h) = (nt_types::wide(this), nt_types::wide(h));
    locked(this, || {
        if field!(at(this), Mgr.holder).read() != h || h == 0 {
            return hr::E_INVALIDARG;
        }
        let d = field!(at(this), Mgr.depth).read() - 1;
        field!(at(this), Mgr.depth).write(d);
        if d == 0 {
            field!(at(this), Mgr.holder).write(0);
        }
        hr::S_OK
    })
}

/// ResetDevice: `device` must be a Direct3D 11 device and `token` this
/// manager's. The old handles go stale.
extern "system" fn reset_device(this: nt_types::Ptr, device: nt_types::Ptr, token: u32) -> u32 {
    let (this, device) = (nt_types::wide(this), nt_types::wide(device));
    if device == 0 || token != field!(at(this), Mgr.token).read() {
        return hr::E_INVALIDARG;
    }
    let mut iid = IID_ID3D11DEVICE;
    let mut d3d = 0u64;
    if com::query_interface(device, ptr::addr_of(&mut iid), ptr::addr_of(&mut d3d)) != hr::S_OK || d3d == 0 {
        return hr::E_INVALIDARG;
    }
    let old = locked(this, || {
        let old = field!(at(this), Mgr.device).read();
        field!(at(this), Mgr.device).write(d3d);
        field!(at(this), Mgr.generation).write(field!(at(this), Mgr.generation).read().wrapping_add(1) & 0xff_ffff);
        field!(at(this), Mgr.holder).write(0);
        field!(at(this), Mgr.depth).write(0);
        old
    });
    com::release(old);
    hr::S_OK
}
