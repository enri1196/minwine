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

use core::marker::PhantomData;
use core::ops::Deref;

use crate::heap::{Block, Family};
use crate::ptr::GuestPtr;
use crate::sync::{SpinGuard, SpinLock};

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

/// What a [`HandleTable`]'s handles are to the DLL: a type of
/// [`handle_types!`](crate::handle_types), or a `GuestPtr` to the block that
/// the program reads through its handle.
pub trait Key: Copy {
    fn from_wide(h: u64) -> Self;
    fn wide(self) -> u64;
}

impl<T> Key for GuestPtr<T> {
    fn from_wide(h: u64) -> GuestPtr<T> {
        GuestPtr::new(h)
    }

    fn wide(self) -> u64 {
        self.addr()
    }
}

/// A [`Table`] whose handles are of the type `H`, and which is locked in the
/// open: `let mut stores = STORES.lock();`, then `stores.get(store)` (D1340).
pub struct HandleTable<O, const N: usize, H> {
    table: Table<O, N>,
    handle: PhantomData<fn(H) -> H>,
}

impl<O, const N: usize, H> core::fmt::Debug for HandleTable<O, N, H> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("handles::HandleTable")
    }
}

impl<O, const N: usize, H> Default for HandleTable<O, N, H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<O, const N: usize, H> HandleTable<O, N, H> {
    pub const fn new() -> HandleTable<O, N, H> {
        HandleTable { table: Table::new(), handle: PhantomData }
    }
}

impl<O: Owner, const N: usize, H: Key> HandleTable<O, N, H> {
    /// As [`Table::insert`].
    pub fn insert(&self, owner: O) -> Result<H, O> {
        self.table.insert(owner).map(H::from_wide)
    }

    pub fn contains(&self, h: H) -> bool {
        self.table.contains(h.wide())
    }

    /// As [`Table::remove`].
    pub fn remove(&self, h: H) -> Option<O> {
        self.table.remove(h.wide())
    }

    /// As [`Table::remove_least`].
    pub fn remove_least(&self, key: impl Fn(&O) -> Option<u32>) -> Option<O> {
        self.table.remove_least(key)
    }

    /// Lock the table, to reach its objects by their handles.
    pub fn lock(&self) -> Locked<'_, O, N, H> {
        Locked { slots: self.table.slots.lock(), handle: PhantomData }
    }
}

/// A locked [`HandleTable`]. No other thread reaches or removes an object
/// until this drops, so keep it short: no call into the program, no wait, and
/// nothing that locks the table again.
#[must_use = "the table is unlocked when the guard drops"]
pub struct Locked<'a, O, const N: usize, H> {
    slots: SpinGuard<'a, [Option<O>; N]>,
    handle: PhantomData<fn(H) -> H>,
}

impl<O, const N: usize, H> core::fmt::Debug for Locked<'_, O, N, H> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("handles::Locked")
    }
}

impl<O: Owner, const N: usize, H: Key> Locked<'_, O, N, H> {
    /// The object behind `h`, or `None` if `h` is not live.
    pub fn get(&mut self, h: H) -> Option<&mut O> {
        let i = Table::<O, N>::slot(&self.slots, h.wide())?;
        self.slots[i].as_mut()
    }

    /// As [`Table::insert`], in the step that this lock makes (D1352).
    pub fn insert(&mut self, owner: O) -> Result<H, O> {
        match self.slots.iter_mut().find(|s| s.is_none()) {
            Some(free) => Ok(H::from_wide(<O as Owner>::handle(free.insert(owner)))),
            None => Err(owner),
        }
    }

    /// The live objects, each to look at or to change (D1421).
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut O> {
        self.slots.iter_mut().flatten()
    }

    /// Take out the first object that `f` picks. Its handle is not live any
    /// more; drop it once the table is unlocked (D1352).
    pub fn take(&mut self, mut f: impl FnMut(&O) -> bool) -> Option<O> {
        self.slots.iter_mut().find(|s| s.as_ref().is_some_and(&mut f))?.take()
    }
}
