//! A table of the live objects behind the handles a DLL hands out (D673
//! item 6, the plan's §2.5). It replaces each DLL's fixed `LIVE` arrays of
//! raw addresses.
//!
//! The table owns each object through its owner `O`, a pointer that owns
//! its target on the heap (a `Box<T, ProcessHeap>`), and the handle the
//! guest sees is the target's address, as a heap-allocated Windows handle
//! is. A handle is checked against the live owners before anything reads
//! the object, so a stale, foreign or forged value finds nothing; the
//! object is reached only under the table's lock, so `remove` cannot free
//! it while another thread uses it. Nothing here turns a guest value back
//! into a pointer.

use core::ops::Deref;

use crate::sync::SpinLock;

/// Up to `N` live owners.
pub struct Table<O, const N: usize> {
    slots: SpinLock<[Option<O>; N]>,
}

impl<O, const N: usize> core::fmt::Debug for Table<O, N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("handles::Table")
    }
}

impl<O, const N: usize> Default for Table<O, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<O, const N: usize> Table<O, N> {
    pub const fn new() -> Table<O, N> {
        Table { slots: SpinLock::new([const { None }; N]) }
    }
}

impl<O: Deref, const N: usize> Table<O, N>
where
    O::Target: Sized,
{
    /// The handle of an owner: its target's address.
    fn handle(owner: &O) -> u64 {
        core::ptr::from_ref::<O::Target>(owner) as u64
    }

    fn slot(slots: &[Option<O>; N], h: u64) -> Option<usize> {
        if h == 0 {
            return None;
        }
        slots.iter().position(|s| s.as_ref().is_some_and(|o| Self::handle(o) == h))
    }

    /// Register `owner`; its handle, or the owner back when the table is
    /// full.
    pub fn insert(&self, owner: O) -> Result<u64, O> {
        let mut slots = self.slots.lock();
        match slots.iter_mut().find(|s| s.is_none()) {
            Some(free) => Ok(Self::handle(free.insert(owner))),
            None => Err(owner),
        }
    }

    /// Whether `h` is a live handle of this table.
    pub fn contains(&self, h: u64) -> bool {
        Self::slot(&self.slots.lock(), h).is_some()
    }

    /// Run `f` on the object behind `h`, the table locked (so keep `f`
    /// short: no call into the program, no wait); `None` if `h` is not live.
    pub fn with<R>(&self, h: u64, f: impl FnOnce(&mut O) -> R) -> Option<R> {
        let mut slots = self.slots.lock();
        let i = Self::slot(&slots, h)?;
        slots[i].as_mut().map(f)
    }

    /// Unregister `h`; its owner, or `None` if `h` is not live.
    pub fn remove(&self, h: u64) -> Option<O> {
        let mut slots = self.slots.lock();
        let i = Self::slot(&slots, h)?;
        slots[i].take()
    }
}
