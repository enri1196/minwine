//! [`Block`]: memory of the calling runtime's `malloc` with an owner.

use guest_common::ptr::GuestPtr;

use crate::Crt;

/// Room for some `T`s from `malloc` in `st`, given back to `free` when this
/// goes, unless [`into_raw`](Block::into_raw) hands it on.
pub struct Block<S: Crt, T> {
    st: S,
    at: GuestPtr<T>,
}

impl<S: Crt, T> Block<S, T> {
    /// Room for `n` `T`s, or `None` with `ENOMEM` in `st`.
    pub fn new(st: S, n: usize) -> Option<Block<S, T>> {
        Block::allocate(st, n, false)
    }

    /// [`new`](Block::new), zeroed.
    pub fn zeroed(st: S, n: usize) -> Option<Block<S, T>> {
        Block::allocate(st, n, true)
    }

    fn allocate(st: S, n: usize, zero: bool) -> Option<Block<S, T>> {
        // No heap has room for a product too large for a `size_t`.
        let at = st.alloc(n.saturating_mul(size_of::<T>()), zero).cast();
        (!at.is_null()).then_some(Block { st, at })
    }

    pub fn ptr(&self) -> GuestPtr<T> {
        self.at
    }

    /// The runtime it belongs to.
    pub fn runtime(&self) -> S {
        self.st
    }

    /// The block for the program, or for a table that owns it from here.
    pub fn into_raw(self) -> GuestPtr<T> {
        let at = self.at;
        core::mem::forget(self);
        at
    }
}

impl<S: Crt, T> Drop for Block<S, T> {
    fn drop(&mut self) {
        self.st.free(self.at.cast());
    }
}
