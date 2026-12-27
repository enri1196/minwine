//! `MSIHANDLE` and the other handles msi.dll passes on, each as a type of its
//! own (D1350), and the owners of what it opens itself.

pub(crate) use guest_common::handle::{HModule, Handle};

use nt_types::abi::Win32FindDataW;

use crate::imports as k;
use crate::install::last_error;
use crate::ptr::GuestPtr;

/// An `MSIHANDLE`: 32 bits in both widths, 0 for none. It names an object of
/// [`OBJECTS`](crate::object::OBJECTS), whose lookups say of which kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct MsiHandle(u32);

impl MsiHandle {
    pub(crate) const NULL: MsiHandle = MsiHandle(0);

    /// The handle of the table's slot `i`.
    pub(crate) const fn of_slot(i: usize) -> MsiHandle {
        MsiHandle(i as u32 + 1)
    }

    /// The slot it names; the table may have none there.
    pub(crate) fn slot(self) -> Option<usize> {
        (self.0 as usize).checked_sub(1)
    }

    pub(crate) const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for MsiHandle {}

guest_common::handle_types! {
    /// What `Wow64DisableWow64FsRedirection` gives, for
    /// `Wow64RevertWow64FsRedirection` to take back.
    RedirectionState;
}

/// `INVALID_HANDLE_VALUE`.
const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);

/// An open file, pipe end, process or token, closed when dropped.
pub(crate) struct Owned(Handle);

impl Owned {
    pub(crate) const fn new(h: Handle) -> Owned {
        Owned(h)
    }

    /// What `CreateFileW` answered: the file, or the error.
    pub(crate) fn file(h: Handle) -> Result<Owned, u32> {
        if h == INVALID_HANDLE_VALUE || h.is_null() { Err(last_error()) } else { Ok(Owned(h)) }
    }

    pub(crate) fn handle(&self) -> Handle {
        self.0
    }

    /// Hand the handle over, for [`new`](Self::new) to take back.
    pub(crate) fn into_raw(self) -> Handle {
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
pub(crate) struct RegKey(pub(crate) Handle);

impl Drop for RegKey {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

/// A search for files, closed when dropped.
pub(crate) struct Search(Handle);

impl Search {
    /// Look for `pattern`: the first match goes into `data`.
    pub(crate) fn first(pattern: GuestPtr<u16>, data: &mut Win32FindDataW) -> Option<Search> {
        let h = k::FindFirstFileW(pattern, GuestPtr::of(data));
        // `then`, not `then_some`: that would close the invalid handle.
        (h != INVALID_HANDLE_VALUE && !h.is_null()).then(|| Search(h))
    }

    /// The next match into `data`; false when there is none.
    pub(crate) fn next(&self, data: &mut Win32FindDataW) -> bool {
        k::FindNextFileW(self.0, GuestPtr::of(data)) != 0
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        k::FindClose(self.0);
    }
}

/// A DLL that this one loaded, let go when dropped.
pub(crate) struct Module(HModule);

impl Module {
    /// Load DLL `name`: `LoadLibraryExW` with `flags`.
    pub(crate) fn load(name: GuestPtr<u16>, flags: u32) -> Result<Module, u32> {
        let module = k::LoadLibraryExW(name, Handle::NULL, flags);
        if module.is_null() { Err(last_error()) } else { Ok(Module(module)) }
    }

    pub(crate) fn handle(&self) -> HModule {
        self.0
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        k::FreeLibrary(self.0);
    }
}
