//! mfplat's guest-pointer boundary: guest_common's helpers and the owner of
//! an attribute store, a box of the DLL's own on the process heap that an
//! object holds by address.

use alloc::boxed::Box;

pub use guest_common::ptr::*;

use crate::imports::ProcessHeap;
use crate::store::Store;

/// A new empty store on the process heap: its address, 0 without memory.
pub fn store_new() -> u64 {
    match guest_common::try_box!(Store::default(), ProcessHeap::new()) {
        Ok(b) => Box::into_raw_with_allocator(b).0 as u64,
        Err(_) => 0,
    }
}

/// Run `f` on the store at `raw`. The caller holds the owning object's
/// critical section.
pub fn with_store<R>(raw: u64, f: impl FnOnce(&mut Store) -> R) -> R {
    // SAFETY: `raw` is a box `store_new` leaked, owned by one object until
    // `store_free`, which runs only after its last reference is gone. The
    // object's critical section, held by the caller for the whole call,
    // makes this the only reference; it does not outlive `f`.
    f(unsafe { &mut *(raw as *mut Store) })
}

/// Free the store at `raw` (its object's last reference gone).
pub fn store_free(raw: u64) {
    // SAFETY: `raw` came from `store_new`'s `Box::into_raw` with the same
    // allocator, and nothing refers to it any more.
    drop(unsafe { Box::from_raw_in(raw as *mut Store, ProcessHeap::new()) });
}
