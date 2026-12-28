//! The handles user32 takes and gives, each as a type of its own (D1499).

use nt_types::abi::Point;

pub(crate) use guest_common::handle::{HModule, Handle};
pub(crate) use guest_common::hwnd::Hwnd;

guest_common::handle_types! {
    /// `HDC`.
    HDc;
    /// `HRGN`.
    HRgn;
    /// `HBRUSH`, or a `COLOR_*` number and 1 in its place.
    HBrush;
    /// `HMENU`, or a child window's ID in its place.
    HMenu;
    /// `HHOOK`.
    HHook;
    /// `HWINEVENTHOOK`.
    HWinEventHook;
    /// `HMONITOR`.
    HMonitor;
    /// `HANDLE` of a window property: whatever the program keeps there.
    HProp;
    /// `HGDIOBJ`: a drawing object of any kind.
    HGdiObj;
    /// `HGLOBAL`.
    HGlobal;
    /// `HMETAFILE`.
    HMetafile;
    /// `HENHMETAFILE`.
    HEnhMetafile;
    /// `HBITMAP`.
    HBitmap;
}

/// `DPI_AWARENESS_CONTEXT`: a handle, or one of the negative numbers of
/// `windef.h`, so it widens with its sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct DpiContext(nt_types::SPtr);

impl DpiContext {
    pub(crate) const fn from_wide(c: u64) -> DpiContext {
        DpiContext(nt_types::narrow(c))
    }

    pub(crate) const fn wide(self) -> u64 {
        nt_types::wide_s(self.0)
    }

    pub(crate) const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for DpiContext {}

/// A `POINT` passed by value: both coordinates in one 64-bit argument.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct PointArg(u64);

impl PointArg {
    pub(crate) const fn point(self) -> Point {
        Point { x: self.0 as i32, y: (self.0 >> 32) as i32 }
    }

    pub(crate) const fn raw(self) -> u64 {
        self.0
    }
}

/// The desktop window's stand-ins in a parent's place.
pub(crate) const HWND_MESSAGE: Hwnd = Hwnd::from_wide(-3i64 as u64);
