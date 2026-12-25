//! The DXGI surface buffer (`MFCreateDXGISurfaceBuffer`, D1006): an
//! IMFMediaBuffer over one subresource of a Direct3D 11 texture, with
//! IMFDXGIBuffer as a second interface at offset 8.
//!
//! Locking it for CPU access (a map of the texture) is not served yet: Lock
//! fails visibly with E_NOTIMPL. GetUnknown and SetUnknown keep nothing.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};

use mfcore::Guid;
use mfcore::hr;
use mfcore::ids::IID_IUNKNOWN;

use crate::com;
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr};
use crate::sample::IID_IMFMEDIABUFFER;
use guest_common::com::{ID3D11Texture2D, IMFMediaBuffer, IUnknown};
use guest_common::field;

pub const IID_IMFDXGIBUFFER: Guid =
    mfcore::guid(0xe7174cfa, 0x1c9e, 0x48b1, [0x88, 0x66, 0x62, 0x62, 0x26, 0xbf, 0xc2, 0x58]);
const IID_ID3D11TEXTURE2D: Guid =
    mfcore::guid(0x6f15aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);
const MF_E_ATTRIBUTENOTFOUND: u32 = 0xC00D_36E6;

/// The IMFDXGIBuffer interface of a [`Dxgi`]: what its methods get as `this`.
#[repr(C)]
pub struct Face {
    pub vtbl: u64,
}

/// A surface buffer: a zeroed process-heap block the program holds. Its
/// fields are set before the program has it, except `refs`, which changes
/// atomically, and the two lengths, which SetCurrentLength stores.
#[repr(C)]
pub struct Dxgi {
    pub vtbl: u64,
    pub face: Face,
    pub refs: u32,
    pub cur: u32,
    pub max: u32,
    pub sub: u32,
    /// The texture, with our reference.
    pub texture: GuestPtr<ID3D11Texture2D>,
}

/// The buffer whose IMFDXGIBuffer interface is at `face`.
fn owner(face: GuestPtr<Face>) -> GuestPtr<Dxgi> {
    GuestPtr::new(face.addr() - offset_of!(Dxgi, face) as u64)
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
pub fn create(
    riid: GuestPtr<Guid>,
    surface: GuestPtr<IUnknown>,
    sub: u32,
    _bottom_up: u32,
    out: GuestPtr<GuestPtr<IMFMediaBuffer>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    if riid.is_null() || surface.is_null() {
        return hr::E_INVALIDARG;
    }
    if riid.read() != IID_ID3D11TEXTURE2D {
        com::once(1 << 20, &[b"mfplat: MFCreateDXGISurfaceBuffer for a surface that is not ID3D11Texture2D (D1006)"]);
        return hr::E_INVALIDARG;
    }
    let mut iid = IID_ID3D11TEXTURE2D;
    let mut texture = GuestPtr::<ID3D11Texture2D>::null();
    if surface.query_interface(GuestPtr::of(&mut iid), GuestPtr::of(&mut texture)) != hr::S_OK || texture.is_null() {
        return hr::E_INVALIDARG;
    }
    let Some(o) = HeapBlock::new_zeroed(size_of::<Dxgi>() as u64) else {
        texture.release();
        return hr::E_OUTOFMEMORY;
    };
    let this = GuestPtr::<Dxgi>::new(o.into_raw());
    ptr::write_ptr(this.addr(), VTBL.load(Ordering::Acquire));
    ptr::write_ptr(field!(this, Dxgi.face).addr(), DXGI_VTBL.load(Ordering::Acquire));
    field!(this, Dxgi.refs).write(1);
    field!(this, Dxgi.sub).write(sub);
    field!(this, Dxgi.texture).write(texture);
    out.write(this.cast());
    hr::S_OK
}

extern "system" fn qi(this: GuestPtr<Dxgi>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    if iid.read() == IID_IMFDXGIBUFFER {
        add_ref(this);
        out.write(field!(this, Dxgi.face).cast());
        return hr::S_OK;
    }
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFMEDIABUFFER], add_ref)
}

extern "system" fn add_ref(this: GuestPtr<Dxgi>) -> u32 {
    ptr::fetch_add_u32(field!(this, Dxgi.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<Dxgi>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Dxgi.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        field!(this, Dxgi.texture).read().release();
        drop(HeapBlock::from_raw(this.addr()));
    }
    n
}

extern "system" fn lock(
    _this: GuestPtr<Dxgi>,
    data: GuestPtr<GuestPtr<u8>>,
    _max: GuestPtr<u32>,
    _cur: GuestPtr<u32>,
) -> u32 {
    com::once(1 << 21, &[b"mfplat: Lock on a DXGI surface buffer (a CPU map of the texture) is not served (D1006)"]);
    if !data.is_null() {
        data.write(GuestPtr::null());
    }
    hr::E_NOTIMPL
}

extern "system" fn unlock(_this: GuestPtr<Dxgi>) -> u32 {
    hr::E_NOTIMPL
}

extern "system" fn get_current_length(this: GuestPtr<Dxgi>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(field!(this, Dxgi.cur).read());
    hr::S_OK
}

extern "system" fn set_current_length(this: GuestPtr<Dxgi>, len: u32) -> u32 {
    field!(this, Dxgi.cur).write(len);
    if len > field!(this, Dxgi.max).read() {
        field!(this, Dxgi.max).write(len);
    }
    hr::S_OK
}

extern "system" fn get_max_length(this: GuestPtr<Dxgi>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(field!(this, Dxgi.max).read());
    hr::S_OK
}

extern "system" fn d_qi(this: GuestPtr<Face>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    qi(owner(this), iid, out)
}

extern "system" fn d_add_ref(this: GuestPtr<Face>) -> u32 {
    add_ref(owner(this))
}

extern "system" fn d_release(this: GuestPtr<Face>) -> u32 {
    release(owner(this))
}

extern "system" fn get_resource(this: GuestPtr<Face>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    field!(owner(this), Dxgi.texture).read().query_interface(iid, out)
}

extern "system" fn get_subresource_index(this: GuestPtr<Face>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(field!(owner(this), Dxgi.sub).read());
    hr::S_OK
}

extern "system" fn get_unknown(
    _this: GuestPtr<Face>,
    _key: GuestPtr<Guid>,
    _iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if !out.is_null() {
        out.write(GuestPtr::null());
    }
    MF_E_ATTRIBUTENOTFOUND
}

extern "system" fn set_unknown(_this: GuestPtr<Face>, _key: GuestPtr<Guid>, _unk: GuestPtr<IUnknown>) -> u32 {
    com::once(1 << 22, &[b"mfplat: IMFDXGIBuffer::SetUnknown keeps nothing (D1006)"]);
    hr::E_NOTIMPL
}
