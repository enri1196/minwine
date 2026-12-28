//! The handles that shcore takes and owns (D1466).

pub use guest_common::handle::{FileHandle, HKey, HModule, Handle};
pub use guest_common::win32::Win32;

use crate::imports as k;

guest_common::handle_types! {
    /// An `HMONITOR`.
    HMonitor;
    /// An `HKL`: a keyboard layout.
    Hkl;
}

/// The own process (`GetCurrentProcess()`).
pub const THIS_PROCESS: Handle = Handle::from_wide(u64::MAX);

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

impl Freed for FileHandle {
    const NONE: FileHandle = FileHandle::INVALID;
    fn free(self) {
        k::CloseHandle(self.into());
    }
}

impl Freed for HKey {
    const NONE: HKey = HKey::NULL;
    fn free(self) {
        k::RegCloseKey(self);
    }
}

impl Freed for HModule {
    const NONE: HModule = HModule::NULL;
    fn free(self) {
        k::FreeLibrary(self);
    }
}

/// An open registry key.
pub type RegKey = Owned<HKey>;

impl RegKey {
    /// The key that `open` puts into its argument.
    pub fn opened(open: impl FnOnce(crate::ptr::GuestPtr<HKey>) -> Win32) -> Result<RegKey, Win32> {
        let mut key = HKey::NULL;
        open(crate::ptr::GuestPtr::of(&mut key)).ok()?;
        Owned::new(key).ok_or(Win32::INVALID_HANDLE)
    }
}
