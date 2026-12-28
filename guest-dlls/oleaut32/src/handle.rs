//! The handles that oleaut32 takes, hands out, passes on and owns (D1489,
//! D1491).

pub use guest_common::com::{HDc, HFont};
pub use guest_common::handle::{FileHandle, HKey, HModule, Handle};
pub use guest_common::handles::Key as Number;
pub use guest_common::hwnd::Hwnd;

use com::hr;
use guest_common::ptr::start_of;

use crate::base::with_nul;
use crate::imports as k;
use crate::late::{gdi32, user32};

guest_common::handle_types! {
    /// An `HGLOBAL`: moveable global memory.
    HGlobal;
    /// An `HRSRC`: where a resource of a module is.
    HRsrc;
    /// The `HGLOBAL` that `LoadResource` gives: a resource's data.
    HResData;
    /// An `HGDIOBJ`: what `SelectObject` selects and `DeleteObject` deletes.
    HGdiObj;
    /// An `HBITMAP`.
    HBitmap;
    /// An `HPALETTE`.
    HPalette;
    /// An `HMETAFILE`.
    HMetafile;
    /// An `HENHMETAFILE`.
    HEnhMetafile;
    /// An `HBRUSH`.
    HBrush;
    /// An `HICON`.
    HIcon;
    /// An `HCURSOR`.
    HCursor;
    /// What `CopyImage` copies: a bitmap, an icon or a cursor, as its second
    /// argument says.
    HImage;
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
    HBitmap => HGdiObj, HPalette => HGdiObj, HFont => HGdiObj,
    HGdiObj => HBitmap,
}

/// The `OLE_HANDLE` of `h`, which has 32 bits.
pub fn ole_handle(h: impl Number) -> u32 {
    h.wide() as u32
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

    /// What a function that makes one answers; `error` when it could not, or when
    /// there is no such function.
    pub fn made(h: Option<H>, error: u32) -> Result<Owned<H>, u32> {
        h.and_then(Owned::new).ok_or(error)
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

/// A DLL or a program that this keeps loaded.
#[derive(Debug)]
pub struct Loaded(HModule);

impl Loaded {
    /// `LoadLibraryExW`; `None` when there is no such module.
    pub fn new(name: &[u16], flags: u32) -> Result<Option<Loaded>, u32> {
        let module = k::LoadLibraryExW(start_of(&with_nul(name)?), Handle::NULL, flags);
        Ok((!module.is_null()).then_some(Loaded(module)))
    }

    pub fn get(&self) -> HModule {
        self.0
    }

    /// It stays for as long as the process.
    pub fn keep(self) {
        core::mem::forget(self);
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        k::FreeLibrary(self.0);
    }
}

impl Freed for HGdiObj {
    fn free(self) {
        gdi32::DeleteObject(self);
    }
}

impl Freed for HBitmap {
    fn free(self) {
        HGdiObj::from(self).free();
    }
}

impl Freed for HPalette {
    fn free(self) {
        HGdiObj::from(self).free();
    }
}

impl Freed for HFont {
    fn free(self) {
        HGdiObj::from(self).free();
    }
}

impl Freed for HMetafile {
    fn free(self) {
        gdi32::DeleteMetaFile(self);
    }
}

impl Freed for HEnhMetafile {
    fn free(self) {
        gdi32::DeleteEnhMetaFile(self);
    }
}

impl Freed for HIcon {
    fn free(self) {
        user32::DestroyIcon(self);
    }
}

impl Freed for HDc {
    fn free(self) {
        gdi32::DeleteDC(self);
    }
}

/// A device context in memory.
pub fn memory_dc() -> Result<Owned<HDc>, u32> {
    Owned::made(gdi32::CreateCompatibleDC(HDc::NULL), hr::E_OUTOFMEMORY)
}

/// What is selected in a device context until this drops, and what was before.
#[derive(Debug)]
#[must_use = "it is selected for as long as this lives"]
pub struct Selected {
    dc: HDc,
    before: HGdiObj,
}

impl Selected {
    /// `E_UNEXPECTED` when it cannot be selected there: a bitmap is in one device
    /// context at a time.
    pub fn new(dc: HDc, h: impl Into<HGdiObj>) -> Result<Selected, u32> {
        let before = gdi32::SelectObject(dc, h.into()).filter(|b| !b.is_null()).ok_or(hr::E_UNEXPECTED)?;
        Ok(Selected { dc, before })
    }
}

impl Drop for Selected {
    fn drop(&mut self) {
        gdi32::SelectObject(self.dc, self.before);
    }
}
