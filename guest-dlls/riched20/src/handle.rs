//! The handles riched20 uses, each as a type of its own (D1355), and the
//! owner of a window's device context.

pub(crate) use guest_common::handle::HModule;
pub(crate) use guest_common::hwnd::Hwnd;

use nt_types::abi::LogFontW;

use crate::imports as im;
use crate::ptr::GuestPtr;

guest_common::handle_types! {
    /// `HDC`.
    HDc;
    /// `HFONT`.
    HFont;
    /// `HGDIOBJ`.
    HGdiObj;
    /// `HCURSOR`.
    HCursor;
}

impl From<HFont> for HGdiObj {
    fn from(font: HFont) -> HGdiObj {
        HGdiObj::from_wide(font.wide())
    }
}

const SYSTEM_FONT: i32 = 13;
const IDC_IBEAM: u64 = 32513;

impl HFont {
    /// A new font like `lf`; NULL without memory. The caller deletes it.
    pub(crate) fn like(mut lf: LogFontW) -> HFont {
        im::CreateFontIndirectW(GuestPtr::of(&mut lf))
    }

    /// What it was made from; NULL stands for the system font.
    pub(crate) fn logfont(self) -> LogFontW {
        let font = if self.is_null() { im::GetStockObject(SYSTEM_FONT) } else { self.into() };
        let mut lf = LogFontW::default();
        im::GetObjectW(font, size_of::<LogFontW>() as i32, GuestPtr::of(&mut lf).cast());
        lf
    }

    /// Delete it, if there is one.
    pub(crate) fn delete(self) {
        if !self.is_null() {
            im::DeleteObject(self.into());
        }
    }
}

impl HCursor {
    pub(crate) fn ibeam() -> HCursor {
        im::LoadCursorW(HModule::NULL, GuestPtr::new(IDC_IBEAM))
    }
}

/// A window's device context, released when dropped.
pub(crate) struct WindowDc {
    window: Hwnd,
    pub(crate) hdc: HDc,
}

impl WindowDc {
    pub(crate) fn of(window: Hwnd) -> WindowDc {
        WindowDc { window, hdc: im::GetDC(window) }
    }
}

impl Drop for WindowDc {
    fn drop(&mut self) {
        im::ReleaseDC(self.window, self.hdc);
    }
}
