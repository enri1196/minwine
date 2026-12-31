//! The handles that gdi32 takes and hands out, and the objects it makes for
//! itself (D1468). A handle of a drawing object widens with its sign (D1127),
//! which `bridge` sees to.

pub use guest_common::handle::Handle;

use crate::bridge::{host, host_dc};
use crate::ptr::GuestPtr;
use nt_types::window::{self as op, FreeBits, gdi_dc as d};

guest_common::handle_types! {
    /// An `HDC`.
    HDc;
    /// An `HGDIOBJ`: any drawing object, which `DeleteObject` deletes.
    HGdiObj;
    /// An `HBITMAP`.
    HBitmap;
    /// An `HBRUSH`.
    HBrush;
    /// An `HPEN`.
    HPen;
    /// An `HFONT`.
    HFont;
    /// An `HPALETTE`.
    HPalette;
    /// An `HRGN`.
    HRgn;
    /// An `HCOLORSPACE`.
    HColorSpace;
    /// An `HENHMETAFILE`.
    HEnhMetafile;
    /// An `HMETAFILE`.
    HMetafile;
    /// The handle of the fonts that `AddFontMemResourceEx` added.
    HFontMemory;
}

macro_rules! objects {
    ($($name:ident)*) => { $(
        impl From<$name> for HGdiObj {
            fn from(h: $name) -> HGdiObj {
                HGdiObj::new(h.raw())
            }
        }
        impl From<HGdiObj> for $name {
            fn from(h: HGdiObj) -> $name {
                $name::new(h.raw())
            }
        }
    )* };
}
objects! { HDc HBitmap HBrush HPen HFont HPalette HRgn HColorSpace HEnhMetafile }

impl HDc {
    /// The handle types of a DC that records an EMF and of one for a WMF.
    const EMF_DC: u64 = 0x21;
    const WMF_DC: u64 = 0x66;

    /// Whether what is drawn on it becomes records.
    pub fn is_meta(self) -> bool {
        matches!((self.wide() >> 16) & 0x7F, HDc::EMF_DC | HDc::WMF_DC)
    }
}

/// An object that this DLL made for itself, never NULL, which goes with this.
/// Nobody else has its handle, so no recorder is told.
#[derive(Debug)]
pub struct Owned<H: Copy + Into<HGdiObj>>(H);

impl<H: Copy + Into<HGdiObj>> Owned<H> {
    /// `None` for NULL.
    pub fn new(h: H) -> Option<Owned<H>> {
        (!h.into().is_null()).then_some(Owned(h))
    }

    pub fn get(&self) -> H {
        self.0
    }

    /// It is the program's from now on.
    pub fn into_handle(self) -> H {
        let h = self.0;
        core::mem::forget(self);
        h
    }
}

impl<H: Copy + Into<HGdiObj>> Drop for Owned<H> {
    fn drop(&mut self) {
        let mut free = FreeBits::default();
        let _: u32 = host(op::GDI_DELETE, (self.0.into(), GuestPtr::of(&mut free))).value();
        crate::section::free_bits(&free);
    }
}

/// An empty region of this DLL's own.
pub fn region() -> Option<Owned<HRgn>> {
    Owned::new(host(op::GDI_RECT_RGN, (0i32, 0i32, 0i32, 0i32)).value())
}

/// A DC that this DLL made and deletes: one for itself, or the one that a
/// metafile is recorded on.
#[derive(Debug)]
pub struct OwnDc(HDc);

impl OwnDc {
    /// `None` for NULL.
    pub fn new(hdc: HDc) -> Option<OwnDc> {
        (!hdc.is_null()).then_some(OwnDc(hdc))
    }

    /// A DC of memory like the display's.
    pub fn memory() -> Option<OwnDc> {
        OwnDc::new(host(op::GDI_CREATE_DC, (HDc::NULL,)).value())
    }

    pub fn get(&self) -> HDc {
        self.0
    }

    /// SelectObject; what was there before.
    pub fn select(&self, object: HGdiObj) -> HGdiObj {
        let mut free = FreeBits::default();
        let was = host(op::GDI_SELECT, (self.0, object, GuestPtr::of(&mut free))).value();
        crate::section::free_bits(&free);
        was
    }

    /// Set one of the DC's values ([`d::STATE`]).
    pub fn set(&self, which: u64, value: u32) {
        let _: u32 = host_dc(d::STATE, (self.0, which, true, value)).value();
    }
}

impl Drop for OwnDc {
    fn drop(&mut self) {
        let _: u32 = delete_dc(self.0).value();
    }
}

/// The host's part of DeleteDC.
pub fn delete_dc(hdc: HDc) -> crate::bridge::Reply {
    let mut free = FreeBits::default();
    let reply = host(op::GDI_DELETE_DC, (hdc, GuestPtr::of(&mut free)));
    crate::section::free_bits(&free);
    reply
}
