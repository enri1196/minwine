//! The DXGI surface buffer (`MFCreateDXGISurfaceBuffer`, D1006): an
//! IMFMediaBuffer over one subresource of a Direct3D 11 texture, with
//! IMFDXGIBuffer as a second interface at offset 8.
//!
//! Locking it for CPU access (a map of the texture) is not served yet: Lock
//! fails visibly with E_NOTIMPL. GetUnknown and SetUnknown keep nothing.

use core::sync::atomic::{AtomicU64, Ordering};

use mfcore::Guid;
use mfcore::hr;
use mfcore::ids::IID_IUNKNOWN;

use crate::com;
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr;
use crate::ptr::GuestPtr;
use crate::sample::IID_IMFMEDIABUFFER;
use guest_common::field;
use nt_types::narrow;

pub const IID_IMFDXGIBUFFER: Guid =
    mfcore::guid(0xe7174cfa, 0x1c9e, 0x48b1, [0x88, 0x66, 0x62, 0x62, 0x26, 0xbf, 0xc2, 0x58]);
const IID_ID3D11TEXTURE2D: Guid =
    mfcore::guid(0x6f15aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);
const MF_E_ATTRIBUTENOTFOUND: u32 = 0xC00D_36E6;

#[repr(C)]
pub struct Dxgi {
    pub vtbl: u64,
    /// IMFDXGIBuffer's vtable: the interface pointer is `this + 8`.
    pub dxgi_vtbl: u64,
    pub refs: u32,
    pub cur: u32,
    pub max: u32,
    pub sub: u32,
    pub texture: u64,
}

fn at(o: u64) -> GuestPtr<Dxgi> {
    GuestPtr::new(o)
}

static VTBL: AtomicU64 = AtomicU64::new(0);
static DXGI_VTBL: AtomicU64 = AtomicU64::new(0);

pub fn init() -> bool {
    let b = com::vtable(&[
        f!(qi),
        f!(add_ref),
        f!(release),
        f!(lock),
        f!(unlock),
        f!(get_current_length),
        f!(set_current_length),
        f!(get_max_length),
    ]);
    let d = com::vtable(&[
        f!(d_qi),
        f!(d_add_ref),
        f!(d_release),
        f!(get_resource),
        f!(get_subresource_index),
        f!(get_unknown),
        f!(set_unknown),
    ]);
    VTBL.store(b, Ordering::Release);
    DXGI_VTBL.store(d, Ordering::Release);
    b != 0 && d != 0
}

/// `HRESULT MFCreateDXGISurfaceBuffer(REFIID riid, IUnknown *punkSurface,
/// UINT uSubresourceIndex, BOOL fBottomUpWhenLinear, IMFMediaBuffer
/// **ppBuffer)`: `riid` must be ID3D11Texture2D (the texture is queried
/// for it); the length is 0 until set.
pub fn create(riid: u64, surface: u64, sub: u32, _bottom_up: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_ptr(out, 0);
    if riid == 0 || surface == 0 {
        return hr::E_INVALIDARG;
    }
    if com::read_guid(riid) != IID_ID3D11TEXTURE2D {
        com::once(1 << 20, &[b"mfplat: MFCreateDXGISurfaceBuffer for a surface that is not ID3D11Texture2D (D1006)"]);
        return hr::E_INVALIDARG;
    }
    let mut iid = IID_ID3D11TEXTURE2D;
    let mut tex = 0u64;
    if com::query_interface(surface, ptr::addr_of(&mut iid), ptr::addr_of(&mut tex)) != hr::S_OK || tex == 0 {
        return hr::E_INVALIDARG;
    }
    let Some(o) = HeapBlock::new_zeroed(size_of::<Dxgi>() as u64) else {
        com::release(tex);
        return hr::E_OUTOFMEMORY;
    };
    let o = o.into_raw();
    ptr::write_ptr(o, VTBL.load(Ordering::Acquire));
    field!(at(o), Dxgi.dxgi_vtbl).write(DXGI_VTBL.load(Ordering::Acquire));
    field!(at(o), Dxgi.refs).write(1);
    field!(at(o), Dxgi.sub).write(sub);
    field!(at(o), Dxgi.texture).write(tex);
    ptr::write_ptr(out, o);
    hr::S_OK
}

extern "system" fn qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let want = com::read_guid(iid);
    if want == IID_IMFDXGIBUFFER {
        add_ref(narrow(this));
        ptr::write_ptr(out, this + 8);
        return hr::S_OK;
    }
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFMEDIABUFFER], add_ref)
}

extern "system" fn add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(field!(at(this), Dxgi.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(field!(at(this), Dxgi.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        com::release(field!(at(this), Dxgi.texture).read());
        drop(HeapBlock::from_raw(this));
    }
    n
}

extern "system" fn lock(_this: nt_types::Ptr, data: nt_types::Ptr, _max: nt_types::Ptr, _cur: nt_types::Ptr) -> u32 {
    let data = nt_types::wide(data);
    com::once(1 << 21, &[b"mfplat: Lock on a DXGI surface buffer (a CPU map of the texture) is not served (D1006)"]);
    if data != 0 {
        ptr::write_ptr(data, 0);
    }
    hr::E_NOTIMPL
}

extern "system" fn unlock(_this: nt_types::Ptr) -> u32 {
    hr::E_NOTIMPL
}

extern "system" fn get_current_length(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, field!(at(this), Dxgi.cur).read());
    hr::S_OK
}

extern "system" fn set_current_length(this: nt_types::Ptr, len: u32) -> u32 {
    let this = nt_types::wide(this);
    field!(at(this), Dxgi.cur).write(len);
    if len > field!(at(this), Dxgi.max).read() {
        field!(at(this), Dxgi.max).write(len);
    }
    hr::S_OK
}

extern "system" fn get_max_length(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, field!(at(this), Dxgi.max).read());
    hr::S_OK
}

extern "system" fn d_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    qi(narrow(this - 8), narrow(iid), narrow(out))
}

extern "system" fn d_add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    add_ref(narrow(this - 8))
}

extern "system" fn d_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    release(narrow(this - 8))
}

extern "system" fn get_resource(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    com::query_interface(field!(at(this - 8), Dxgi.texture).read(), iid, out)
}

extern "system" fn get_subresource_index(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, field!(at(this - 8), Dxgi.sub).read());
    hr::S_OK
}

extern "system" fn get_unknown(
    _this: nt_types::Ptr,
    _key: nt_types::Ptr,
    _iid: nt_types::Ptr,
    out: nt_types::Ptr,
) -> u32 {
    let out = nt_types::wide(out);
    if out != 0 {
        ptr::write_ptr(out, 0);
    }
    MF_E_ATTRIBUTENOTFOUND
}

extern "system" fn set_unknown(_this: nt_types::Ptr, _key: nt_types::Ptr, _unk: nt_types::Ptr) -> u32 {
    com::once(1 << 22, &[b"mfplat: IMFDXGIBuffer::SetUnknown keeps nothing (D1006)"]);
    hr::E_NOTIMPL
}
