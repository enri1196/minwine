//! The handles that ole32 takes, hands out and owns (D1482 to D1484).

pub use guest_common::com::{HDc, HMenu, HOleMenu};
pub use guest_common::handle::{HModule, Handle};
pub use guest_common::handles::Key as Number;
pub use guest_common::hwnd::Hwnd;

use com::hr;
use guest_common::message::{LParam, LResult, WParam};
use nt_types::abi::MetafilePict;

use crate::gdi;
use crate::imports::{self as k, GlobalBlock};
use crate::medium::Locked;

/// A window procedure.
pub type WndProc = extern "system" fn(Hwnd, u32, WParam, LParam) -> LResult;

guest_common::handle_types! {
    /// An `HGLOBAL`: moveable global memory.
    HGlobal;
    /// An `HKEY`: an open key of the registry, or one of the predefined ones.
    HKey;
    /// The handle a clipboard format has: of which kind, the format says.
    HData;
    /// An `HMETAFILEPICT`: global memory with the `METAFILEPICT` of a metafile
    /// that is its own.
    HPicture;
    /// An `HMETAFILE`.
    HMetafile;
    /// An `HENHMETAFILE`.
    HEnhMetafile;
    /// An `HGDIOBJ`: what `DeleteObject` deletes.
    HGdiObj;
    /// An `HBITMAP`.
    HBitmap;
    /// An `HPALETTE`.
    HPalette;
    /// An `HFONT`.
    HFont;
    /// An `HBRUSH`.
    HBrush;
    /// An `HICON`.
    HIcon;
    /// An `HCURSOR`.
    HCursor;
    /// An `HACCEL`.
    HAccel;
}

macro_rules! same_handle {
    ($($from:ident => $to:ident,)*) => { $(
        impl From<$from> for $to {
            fn from(h: $from) -> $to {
                $to::new(h.raw())
            }
        }
    )* };
}
same_handle! {
    HBitmap => HGdiObj, HPalette => HGdiObj, HFont => HGdiObj, HDc => HGdiObj,
    HGdiObj => HBitmap, HGdiObj => HPalette,
    HGlobal => HData, HGdiObj => HData, HPicture => HData, HEnhMetafile => HData,
    HData => HGlobal, HData => HGdiObj, HData => HPicture, HData => HEnhMetafile,
    HPicture => HGlobal, HGlobal => HPicture,
    HOleMenu => HGlobal, HGlobal => HOleMenu,
}

/// A handle of something that its owner frees.
pub trait Freed: Number {
    fn free(self);
}

/// What `h` names is this value's, which frees it. It is never NULL.
#[derive(Debug)]
pub struct Owned<H: Freed>(H);

impl<H: Freed> Owned<H> {
    /// `None` for NULL.
    pub fn new(h: H) -> Option<Owned<H>> {
        (h.wide() != 0).then_some(Owned(h))
    }

    /// What a function that makes one answers: NULL when it could not.
    pub fn made(h: H) -> Result<Owned<H>, u32> {
        Owned::new(h).ok_or(hr::E_OUTOFMEMORY)
    }

    pub fn get(&self) -> H {
        self.0
    }

    /// It is somebody else's from now on.
    pub fn into_handle(self) -> H {
        let h = self.0;
        core::mem::forget(self);
        h
    }
}

impl<H: Freed> Drop for Owned<H> {
    fn drop(&mut self) {
        self.0.free();
    }
}

impl Owned<HGlobal> {
    pub fn global(flags: u32, n: usize) -> Result<Owned<HGlobal>, u32> {
        let block = GlobalBlock::with_flags(flags, n as u64).ok_or(hr::E_OUTOFMEMORY)?;
        Ok(Owned(HGlobal::from_wide(block.into_raw())))
    }
}

impl Freed for HGlobal {
    fn free(self) {
        drop(GlobalBlock::from_raw(self.wide()));
    }
}

/// The metafile it names too.
impl Freed for HPicture {
    fn free(self) {
        let pict = Locked::of(self.into()).ok().and_then(|bytes| bytes.read::<MetafilePict>());
        drop(pict.and_then(|p| Owned::new(HMetafile::new(p.metafile))));
        HGlobal::from(self).free();
    }
}

// Without gdi32 there is nothing of its to free, and `gdi` has said so.
impl Freed for HMetafile {
    fn free(self) {
        let _ = gdi::DeleteMetaFile(self);
    }
}

impl Freed for HEnhMetafile {
    fn free(self) {
        let _ = gdi::DeleteEnhMetaFile(self);
    }
}

impl Freed for HGdiObj {
    fn free(self) {
        let _ = gdi::DeleteObject(self);
    }
}

impl Freed for HFont {
    fn free(self) {
        HGdiObj::from(self).free();
    }
}

impl Freed for HIcon {
    fn free(self) {
        k::DestroyIcon(self);
    }
}
