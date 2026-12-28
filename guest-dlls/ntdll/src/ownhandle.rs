//! A kernel object's handle that ntdll owns (D1427).

use nt_types::{NtStatus, Ptr};

use guest_common::handle::Handle;

use crate::ptr::GuestPtr;
use crate::stubs;

/// It is closed on drop, unless [`into_raw`](Self::into_raw) gave it away.
pub(crate) struct OwnedHandle(Handle);

impl OwnedHandle {
    /// The handle that `make` puts at the address it is given, if it answers
    /// success.
    pub(crate) fn made(make: impl FnOnce(Ptr) -> u32) -> Result<OwnedHandle, NtStatus> {
        let mut handle = Handle::NULL;
        match NtStatus(make(GuestPtr::of(&mut handle).arg())) {
            NtStatus::SUCCESS => Ok(OwnedHandle(handle)),
            status => Err(status),
        }
    }

    pub(crate) fn get(&self) -> Handle {
        self.0
    }

    pub(crate) fn into_raw(self) -> Handle {
        let handle = self.0;
        core::mem::forget(self);
        handle
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        stubs::NtClose(self.0.arg());
    }
}
