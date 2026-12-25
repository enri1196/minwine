//! mfplat's guest-pointer boundary: guest_common's helpers and the owner of
//! an attribute store, a box of the DLL's own on the process heap whose
//! address an object holds behind its lock.

use alloc::boxed::Box;

use guest_common::locked_field;
pub use guest_common::ptr::*;

use crate::attrs::Items;
use crate::imports::{GuestMutexGuard, ProcessHeap};
use crate::store::Store;

/// A new empty store on the process heap: its address, `None` without
/// memory.
pub fn store_new() -> Option<u64> {
    let b = guest_common::try_box!(Store::default(), ProcessHeap::new()).ok()?;
    Some(Box::into_raw_with_allocator(b).0 as u64)
}

/// The locked object's store. It borrows the guard, so it cannot be used
/// after the lock is released.
pub fn store(items: &mut GuestMutexGuard<Items>) -> &mut Store {
    let raw = locked_field!(items, Items.store).read();
    // SAFETY: `raw` is a box `store_new` leaked, owned by this one object
    // until `store_take`, which runs only after its last reference is gone.
    // The guard, borrowed for as long as the reference lives, keeps other
    // threads out, and its own thread runs nothing meanwhile that comes back
    // to the store: at most the AddRef of an interface that is in it.
    unsafe { &mut *(raw as *mut Store) }
}

/// The store of an object whose last reference is gone, to clear and free.
pub fn store_take(items: &mut GuestMutexGuard<Items>) -> Box<Store, ProcessHeap> {
    let raw = locked_field!(items, Items.store).read();
    locked_field!(items, Items.store).write(0);
    // SAFETY: `raw` came from `store_new`'s `Box::into_raw_with_allocator`
    // with the same allocator, the object no longer holds it, and nothing
    // else refers to it any more.
    unsafe { Box::from_raw_in(raw as *mut Store, ProcessHeap::new()) }
}

/// Free a store no object holds yet.
pub fn store_free(raw: u64) {
    // SAFETY: as for `store_take`: `store_new` made it, and only its maker
    // knows the address.
    drop(unsafe { Box::from_raw_in(raw as *mut Store, ProcessHeap::new()) });
}
