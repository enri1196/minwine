//! The handles uxtheme uses, each as a type of its own (D1357), and the owner
//! of a device context's saved state.

pub use guest_common::handle::{HModule, Handle};
pub use guest_common::hwnd::Hwnd;

use crate::imports as im;

guest_common::handle_types! {
    /// `HTHEME`. OpenThemeData gives none, so only NULL is one that a function
    /// may take (D437).
    HTheme;
    /// `HANIMATIONBUFFER`: a live buffer's number and place (`buffer.rs`).
    HAnimationBuffer;
    /// `HDC`.
    HDc;
    /// `HBITMAP`.
    HBitmap;
    /// `HBRUSH`.
    HBrush;
    /// `HRGN`.
    HRgn;
    /// `HIMAGELIST`.
    HImageList;
    /// `HGDIOBJ`: any object a device context can hold.
    HGdiObj;
}

impl From<HBitmap> for HGdiObj {
    fn from(bitmap: HBitmap) -> HGdiObj {
        HGdiObj::from_wide(bitmap.wide())
    }
}

/// A device context whose clip and origins are to change for a while: they are
/// what they were again once this is dropped.
pub struct SavedDc {
    dc: HDc,
    level: i32,
}

impl SavedDc {
    /// `None` for a handle that is no device context's.
    pub fn save(dc: HDc) -> Option<SavedDc> {
        let level = im::SaveDC(dc);
        (level != 0).then(|| SavedDc { dc, level })
    }
}

impl Drop for SavedDc {
    fn drop(&mut self) {
        im::RestoreDC(self.dc, self.level);
    }
}
