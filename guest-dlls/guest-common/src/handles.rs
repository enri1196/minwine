//! A table of the live objects behind the handles a DLL hands out (D682
//! item 6, the plan's §2.5). It replaces each DLL's fixed `LIVE` arrays of
//! raw addresses.
//!
//! The table owns each object through its [`Owner`] `O`, a pointer that
//! owns its target on the heap (a `Box<T, ProcessHeap>`, or a
//! [`HeapBlock`](crate::heap::HeapBlock) holding a byte layout), and the
//! handle the guest sees is the target's address, as a heap-allocated
//! Windows handle is. A handle is checked against the live owners before anything reads
//! the object, so a stale, foreign or forged value finds nothing; the
//! object is reached only under the table's lock, so `remove` cannot free
//! it while another thread uses it. Nothing here turns a guest value back
//! into a pointer.

use core::ops::Deref;

use crate::heap::{Block, Family};
use crate::sync::SpinLock;

/// An owner of an object at a stable address, which is its handle.
pub trait Owner {
    /// The object's address.
    fn handle(&self) -> u64;
}

impl<O: Deref> Owner for O
where
    O::Target: Sized,
{
    fn handle(&self) -> u64 {
        core::ptr::from_ref::<O::Target>(self) as u64
    }
}

impl<F: Family> Owner for Block<F> {
    fn handle(&self) -> u64 {
        self.addr()
    }
}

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

impl<O: Owner, const N: usize> Table<O, N> {
    fn slot(slots: &[Option<O>; N], h: u64) -> Option<usize> {
        if h == 0 {
            return None;
        }
        slots.iter().position(|s| s.as_ref().is_some_and(|o| <O as Owner>::handle(o) == h))
    }

    /// Register `owner`; its handle, or the owner back when the table is
    /// full.
    pub fn insert(&self, owner: O) -> Result<u64, O> {
        let mut slots = self.slots.lock();
        match slots.iter_mut().find(|s| s.is_none()) {
            // `<O as Owner>`, not `.handle()` on the `&mut O` that
            // `Option::insert` gives: the blanket impl matches `&mut O`
            // (a `Deref` to `O`) first, and would hand out the slot's
            // address, which no lookup finds (the PR 18 merge's m9_resupdate
            // and png_icons failures).
            Some(free) => Ok(<O as Owner>::handle(free.insert(owner))),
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

    /// Unregister the owner for which `key` gives the least value, `None`
    /// for one that stays (as short as [`with`](Self::with)'s `f`): room in
    /// a full table, from objects the program can no longer use.
    pub fn remove_least(&self, key: impl Fn(&O) -> Option<u32>) -> Option<O> {
        let mut slots = self.slots.lock();
        let least = slots.iter().enumerate().filter_map(|(i, s)| Some((key(s.as_ref()?)?, i))).min();
        slots[least?.1].take()
    }
}
