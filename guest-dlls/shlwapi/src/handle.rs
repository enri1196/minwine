//! The handles that shlwapi takes and owns (D1467).

pub use guest_common::com::{HDc, HMenu};
pub use guest_common::handle::{HKey, HModule, Handle};
pub use guest_common::hwnd::Hwnd;
pub use guest_common::win32::Win32;

use guest_common::message::{LParam, WParam};

use crate::ptr::GuestPtr;
use crate::{imports as k, late};

guest_common::handle_types! {
    /// An `HUSKEY`: a user-specific key and the machine's, which kernelbase keeps.
    HUsKey;
    /// What `FindFirstFile` gives.
    FindHandle;
    /// An `HGDIOBJ`: here a font.
    HGdiObj;
    HIcon;
}

impl FindHandle {
    /// `INVALID_HANDLE_VALUE`.
    pub const INVALID: FindHandle = FindHandle::from_wide(u64::MAX);
}

/// A handle of something that its owner gives back.
pub trait Freed: Copy + PartialEq {
    /// What a function answers that has none to give.
    const NONE: Self;
    fn free(self);
}

/// What `h` names is this value's, which gives it back.
pub struct Owned<H: Freed>(H);

impl<H: Freed> Owned<H> {
    /// `None` when the function that gave `h` had none.
    pub fn new(h: H) -> Option<Owned<H>> {
        (h != H::NONE).then_some(Owned(h))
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

impl Freed for Handle {
    const NONE: Handle = Handle::NULL;
    fn free(self) {
        k::CloseHandle(self);
    }
}

impl Freed for FindHandle {
    const NONE: FindHandle = FindHandle::INVALID;
    fn free(self) {
        k::FindClose(self);
    }
}

impl Freed for HKey {
    const NONE: HKey = HKey::NULL;
    fn free(self) {
        k::RegCloseKey(self);
    }
}

/// An open registry key.
pub type RegKey = Owned<HKey>;

impl RegKey {
    /// The key that `open` puts into its argument.
    pub fn opened(open: impl FnOnce(GuestPtr<HKey>) -> Win32) -> Result<RegKey, Win32> {
        let mut key = HKey::NULL;
        open(GuestPtr::of(&mut key)).ok()?;
        Owned::new(key).ok_or(Win32::INVALID_HANDLE)
    }
}

/// The font that `window` says it writes in, NULL for the system's. Its procedure may be the
/// program's, and fault: nothing is held here that would be lost.
pub fn window_font(window: Hwnd) -> HGdiObj {
    const WM_GETFONT: u32 = 0x31;
    HGdiObj::from_wide(late::SendMessageW(window, WM_GETFONT, WParam::ZERO, LParam::ZERO).wide())
}

/// The DC of a window, or of the screen, with a font in it.
pub struct WindowDc {
    window: Hwnd,
    dc: HDc,
    /// The font that was there before.
    old: HGdiObj,
}

impl WindowDc {
    /// The screen's, with its own font.
    pub fn screen() -> WindowDc {
        WindowDc { window: Hwnd::NULL, dc: late::GetDC(Hwnd::NULL), old: HGdiObj::NULL }
    }

    /// `window`'s, with `font` in it.
    pub fn of(window: Hwnd, font: HGdiObj) -> WindowDc {
        let dc = late::GetDC(window);
        let old = if font.is_null() { font } else { late::SelectObject(dc, font) };
        WindowDc { window, dc, old }
    }

    pub fn get(&self) -> HDc {
        self.dc
    }
}

impl Drop for WindowDc {
    fn drop(&mut self) {
        if !self.old.is_null() {
            late::SelectObject(self.dc, self.old);
        }
        late::ReleaseDC(self.window, self.dc);
    }
}
