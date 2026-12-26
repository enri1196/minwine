//! The handles comctl32 uses, each as a type of its own (D1348), and the
//! owners of what it makes and lets go of itself.

pub(crate) use guest_common::handle::{HModule, Handle};
pub(crate) use guest_common::hwnd::Hwnd;

use nt_types::abi::LogFontW;

use crate::imports as im;
use crate::ptr::GuestPtr;

guest_common::handle_types! {
    /// `HDC`.
    HDc;
    /// `HBRUSH`.
    HBrush;
    /// `HPEN`.
    HPen;
    /// `HFONT`.
    HFont;
    /// `HBITMAP`.
    HBitmap;
    /// `HPALETTE`.
    HPalette;
    /// `HGDIOBJ`: any object a device context can hold.
    HGdiObj;
    /// `HICON`.
    HIcon;
    /// `HCURSOR`.
    HCursor;
    /// `HMENU`, or a child window's ID in its place.
    HMenu;
    /// `HMONITOR`.
    HMonitor;
    /// `HRSRC`: a resource found.
    HRes;
    /// `HGLOBAL`, as `LoadResource` gives it.
    HResData;
    /// `HIMAGELIST`.
    HImageList;
    /// `HTREEITEM`.
    HTreeItem;
}

macro_rules! gdi_objects {
    ($($name:ident),*) => { $(
        impl From<$name> for HGdiObj {
            fn from(h: $name) -> HGdiObj {
                HGdiObj::from_wide(h.wide())
            }
        }
    )* };
}
gdi_objects!(HBrush, HPen, HFont, HBitmap);

impl HMenu {
    /// A child window's ID, which `CreateWindowExW` takes in a menu's place.
    pub(crate) fn child(id: i32) -> HMenu {
        HMenu::from_wide(i64::from(id) as u64)
    }
}

/// An activation context's handle: `INVALID_HANDLE_VALUE` and the process's
/// own (NULL) are none to release.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct HActCtx(nt_types::Ptr);

impl HActCtx {
    pub(crate) const NULL: HActCtx = HActCtx(0);

    pub(crate) const fn new(h: nt_types::Ptr) -> HActCtx {
        HActCtx(h)
    }

    pub(crate) const fn is_null(self) -> bool {
        self.0 == 0
    }
}

/// An own GDI object, deleted when dropped.
pub(crate) struct Own<H: Copy + Into<HGdiObj>>(H);

impl<H: Copy + Into<HGdiObj>> Own<H> {
    pub(crate) const fn new(h: H) -> Own<H> {
        Own(h)
    }

    pub(crate) const fn get(&self) -> H {
        self.0
    }
}

impl<H: Copy + Into<HGdiObj>> Drop for Own<H> {
    fn drop(&mut self) {
        im::DeleteObject(self.0.into());
    }
}

impl Own<HBrush> {
    /// A brush of one colour.
    pub(crate) fn solid(rgb: u32) -> Own<HBrush> {
        Own(im::CreateSolidBrush(rgb))
    }

    /// One that repeats `bitmap`.
    pub(crate) fn pattern(bitmap: HBitmap) -> Own<HBrush> {
        Own::new(im::CreatePatternBrush(bitmap))
    }
}

impl Own<HPen> {
    /// A solid pen.
    pub(crate) fn pen(width: i32, rgb: u32) -> Own<HPen> {
        Own(im::CreatePen(0, width, rgb))
    }
}

impl HFont {
    /// A new font like `lf`; NULL without memory. The caller deletes it.
    pub(crate) fn like(mut lf: LogFontW) -> HFont {
        im::CreateFontIndirectW(GuestPtr::of(&mut lf))
    }

    /// What it was made from; `None` when it is no font.
    pub(crate) fn logfont(self) -> Option<LogFontW> {
        let mut lf = LogFontW::default();
        let read = im::GetObjectW(self.into(), size_of::<LogFontW>() as i32, GuestPtr::of(&mut lf).cast());
        (read != 0).then_some(lf)
    }

    /// Delete it, if there is one.
    pub(crate) fn delete(self) {
        if !self.is_null() {
            im::DeleteObject(self.into());
        }
    }
}

/// The pointers of Learn's `LoadCursorW` page.
pub(crate) const IDC_ARROW: u16 = 32512;
pub(crate) const IDC_SIZEWE: u16 = 32644;

impl HCursor {
    /// One of the system's pointers.
    pub(crate) fn system(id: u16) -> HCursor {
        im::LoadCursorW(HModule::NULL, GuestPtr::new(u64::from(id)))
    }

    /// Show it.
    pub(crate) fn set(self) {
        im::SetCursor(self);
    }
}
