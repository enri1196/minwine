//! kernel32.dll's guest-memory boundary: guest_common's helpers. A bad pointer
//! of the program's faults in the guest, as on Windows (D14).

pub use guest_common::ptr::*;

use core::ffi::c_void;

use crate::backup::Context;
use crate::legacy::HTimer;
use crate::toolhelp::HeapId;
use crate::{nls_a, uilang};

// SAFETY: numbers; every value of them is one.
unsafe impl Pod for HTimer {}
// SAFETY: as above.
unsafe impl Pod for Context {}
// SAFETY: as above.
unsafe impl Pod for HeapId {}
// SAFETY: two addresses and a number.
unsafe impl Pod for nls_a::Caller {}
// SAFETY: an address and a number.
unsafe impl<F: Copy> Pod for uilang::Caller<F> {}

unsafe extern "C" {
    fn BaseThreadInitThunk();
}

/// `BaseThreadInitThunk`'s address (thread.rs), for ntdll, which calls it.
pub fn base_thread_init_thunk() -> GuestPtr<c_void> {
    GuestPtr::new(BaseThreadInitThunk as unsafe extern "C" fn() as usize as u64) // raw-address: a label's.
}
