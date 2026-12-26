//! shell32's handles, and the others it passes on, each as a type of its own
//! (D1343), and the owners of what it opens itself.

pub use guest_common::handle::{HModule, Handle};
pub use guest_common::hwnd::Hwnd;

use nt_types::abi::Win32FindDataW;

use crate::imports as k;
use crate::ptr::GuestPtr;

guest_common::handle_types! {
    /// `HDROP`: a global memory handle that holds a
    /// [`DropFiles`](nt_types::abi::DropFiles) block.
    HDrop;
    /// `HICON`.
    HIcon;
}

/// `INVALID_HANDLE_VALUE`; as a token, the default user.
pub const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);
pub const HKEY_CLASSES_ROOT: Handle = Handle::from_wide(0xFFFF_FFFF_8000_0000);
pub const HKEY_CURRENT_USER: Handle = Handle::from_wide(0xFFFF_FFFF_8000_0001);
pub const HKEY_LOCAL_MACHINE: Handle = Handle::from_wide(0xFFFF_FFFF_8000_0002);

/// An open file, process or thread, closed when dropped.
pub struct Owned(Handle);

impl Owned {
    /// What `CreateFileW` answered: `None` for a file it did not open.
    pub fn file(h: Handle) -> Option<Owned> {
        // `then`, not `then_some`: that would make, and drop, an owner of the
        // invalid handle, and closing it changes the last error.
        (h != INVALID_HANDLE_VALUE).then(|| Owned(h))
    }

    /// A process or a thread that `CreateProcessW` gave.
    pub fn of_process(h: Handle) -> Owned {
        Owned(h)
    }

    pub fn handle(&self) -> Handle {
        self.0
    }

    /// Hand the handle over: the program closes it.
    pub fn into_raw(self) -> Handle {
        let h = self.0;
        core::mem::forget(self);
        h
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// An open registry key, closed when dropped.
pub struct RegKey(pub Handle);

impl Drop for RegKey {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

/// A search for files, closed when dropped.
pub struct Search(Handle);

impl Search {
    /// Look for `pattern`: the first match goes into `data`. `None` when there
    /// is none, with the reason as the last error.
    pub fn first(pattern: GuestPtr<u16>, data: &mut Win32FindDataW) -> Option<Search> {
        let h = k::FindFirstFileW(pattern, GuestPtr::of(data));
        (h != INVALID_HANDLE_VALUE).then(|| Search(h))
    }

    /// The next match into `data`; false when there is none.
    pub fn next(&self, data: &mut Win32FindDataW) -> bool {
        k::FindNextFileW(self.0, GuestPtr::of(data)) != 0
    }

    /// A search that [`into_raw`](Self::into_raw) handed out.
    pub fn from_raw(h: Handle) -> Search {
        Search(h)
    }

    /// Hand the search over, for [`from_raw`](Self::from_raw) to take back.
    pub fn into_raw(self) -> Handle {
        let h = self.0;
        core::mem::forget(self);
        h
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        k::FindClose(self.0);
    }
}
