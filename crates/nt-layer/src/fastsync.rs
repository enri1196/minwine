//! The host side of the fast-sync arena (D421): the slots of fast events
//! and semaphores and the guest-visible handle table that names them. The
//! protocol itself (word and entry layouts, what guest code does) is in
//! [`nt_types::fastsync`].
//!
//! - **Slots** are handed out by [`Arena::alloc`] when the engine creates a
//!   fast object and given back by [`Arena::free`] when the object goes.
//!   A freed slot's word is `SLOW` with its old tag; the next object to get
//!   the slot gets the next tag, so a stale handle entry fails its CAS. The
//!   tags are kept here too: a word is guest-writable, the host's copy is
//!   not.
//! - **Entries** are written by the handle table under the NT-layer lock
//!   ([`Arena::publish`]): one per handle to a fast object, cleared when the
//!   handle closes.
//! - **Alert words** (D423): one per thread, claimed by the runtime when the
//!   thread is registered, so `NtAlertThreadByThreadId` and an alert
//!   already pending reach a thread that is not asleep without the gateway.
//! - The region is a [`sys::mm::SharedRegion`]: the host only touches its
//!   own mapping, so nothing the guest does to its view can fault the host,
//!   and every value read from it is treated as untrusted.

use std::mem::{offset_of, size_of};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use nt_types::fastsync::{self as fs, Kind};

/// Where handle index `i`'s entry is in the arena ([`fs::Arena`], D720).
const fn entry_at(i: usize) -> u64 {
    (offset_of!(fs::Arena, entries) + size_of::<u64>() * i) as u64
}

/// Where `field` (an `offset_of!` in [`fs::Slot`]) of slot `s` is.
const fn slot_at(s: u32, field: usize) -> u64 {
    (offset_of!(fs::Arena, slots) + size_of::<fs::Slot>() * s as usize + field) as u64
}

/// Where `field` (an `offset_of!` in [`fs::Alert`]) of alert word `i` is.
const fn alert_at(i: usize, field: usize) -> u64 {
    (offset_of!(fs::Arena, alerts) + size_of::<fs::Alert>() * i + field) as u64
}

/// A fast object's slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub index: u32,
    pub tag: u32,
    pub kind: Kind,
}

#[derive(Debug, Default)]
struct Slots {
    free: Vec<u32>,
    /// Slots below this have been handed out at least once.
    next: u32,
    /// The last tag of each slot handed out.
    tags: Vec<u32>,
}

/// The arena of one process.
#[derive(Debug)]
pub struct Arena {
    region: sys::mm::SharedRegion,
    slots: Mutex<Slots>,
}

impl Arena {
    /// A new arena, not yet mapped into the guest: every entry empty.
    pub fn new() -> std::io::Result<Arc<Arena>> {
        let region = sys::mm::SharedRegion::new(fs::SIZE)?;
        Ok(Arc::new(Arena { region, slots: Mutex::default() }))
    }

    /// Map the arena at its fixed guest address ([`fs::BASE`]), over the
    /// reservation the caller made there.
    pub fn map_into_guest(&self) -> std::io::Result<()> {
        self.region.map_into_guest(fs::BASE)
    }

    /// Slot `index`'s word.
    pub(crate) fn word(&self, index: u32) -> &AtomicU64 {
        self.region.u64_at(slot_at(index, offset_of!(fs::Slot, word))).expect("a slot in the arena")
    }

    /// A slot for a new object of `kind` with `state` (and `max`, for a
    /// semaphore); `None` once every slot is taken.
    pub(crate) fn alloc(&self, kind: Kind, state: u32, max: u32) -> Option<Slot> {
        let mut s = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let index = match s.free.pop() {
            Some(i) => i,
            None if (s.next as usize) < fs::MAX_SLOTS => {
                s.next += 1;
                s.tags.push(0);
                s.next - 1
            }
            None => return None,
        };
        let tag = fs::next_tag(s.tags[index as usize]);
        s.tags[index as usize] = tag;
        drop(s);
        // The maximum before the word that carries the new tag (the guest
        // reads them in the other order, `fs::release_semaphore`).
        let max_at = slot_at(index, offset_of!(fs::Slot, max));
        self.region.u32_at(max_at).expect("a slot in the arena").store(max, Ordering::SeqCst);
        self.word(index).store(fs::word(tag, state), Ordering::SeqCst);
        Some(Slot { index, tag, kind })
    }

    /// Give `slot` back: its word is `SLOW` from now on, until the slot's
    /// next object.
    pub(crate) fn free(&self, slot: Slot) {
        self.word(slot.index).store(fs::SLOW | fs::word(slot.tag, 0), Ordering::SeqCst);
        self.slots.lock().unwrap_or_else(|p| p.into_inner()).free.push(slot.index);
    }

    /// Write handle index `i`'s entry (0 clears it). Indexes past the
    /// arena's table have none.
    pub(crate) fn publish(&self, i: usize, entry: u64) {
        if i < fs::MAX_HANDLES {
            let e = self.region.u64_at(entry_at(i)).expect("an entry in the arena");
            e.store(entry, Ordering::SeqCst);
        }
    }

    /// Alert word `i` (D423).
    pub fn alert_word(&self, i: usize) -> &AtomicU64 {
        self.region.u64_at(alert_at(i, offset_of!(fs::Alert, word))).expect("an alert word in the arena")
    }

    /// The high half of alert word `i`, where [`fs::ALERTED`] and
    /// [`fs::SLEEPING`] are: what its owner's futex waits on. Only for the
    /// futex calls; the word itself changes through [`Arena::alert_word`].
    pub fn alert_futex(&self, i: usize) -> &AtomicU32 {
        self.region.u32_at(alert_at(i, offset_of!(fs::Alert, word.flags))).expect("an alert word in the arena")
    }

    /// Give thread `tid` its alert word (D423): its index, or `None` while a
    /// live thread holds the index (or a guest wrote it), and the thread
    /// keeps its alerts in the host. Its alerts then go through the word.
    pub fn claim_alert(&self, tid: u32) -> Option<usize> {
        let i = fs::alert_index(tid);
        (tid != 0 && self.alert_word(i).compare_exchange(0, tid as u64, Ordering::SeqCst, Ordering::SeqCst).is_ok())
            .then_some(i)
    }

    /// Thread `tid` has ended: its word is free again.
    pub fn release_alert(&self, i: usize, tid: u32) {
        let w = self.alert_word(i);
        let mut cur = w.load(Ordering::SeqCst);
        while cur & fs::ALERT_TID_MASK == tid as u64 {
            match w.compare_exchange(cur, 0, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => return,
                Err(now) => cur = now,
            }
        }
    }

    /// Slots in use (for tests).
    pub fn slots_in_use(&self) -> usize {
        let s = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        s.next as usize - s.free.len()
    }
}

/// The alert words as the guest sees them, through the host's mapping.
impl fs::AlertMemory for Arena {
    fn alert_word(&self, i: usize) -> u64 {
        Arena::alert_word(self, i).load(Ordering::SeqCst)
    }

    fn alert_cas(&self, i: usize, old: u64, new: u64) -> Result<(), u64> {
        Arena::alert_word(self, i).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).map(drop)
    }
}

/// The arena as the guest sees it, through the host's mapping: what the
/// tests run the guest's own algorithms over.
impl fs::Memory for Arena {
    fn entry(&self, i: usize) -> u64 {
        self.region.u64_at(entry_at(i)).map_or(0, |e| e.load(Ordering::SeqCst))
    }

    fn word(&self, s: u32) -> u64 {
        Arena::word(self, s).load(Ordering::SeqCst)
    }

    fn max(&self, s: u32) -> u32 {
        self.region.u32_at(slot_at(s, offset_of!(fs::Slot, max))).map_or(0, |m| m.load(Ordering::SeqCst))
    }

    fn cas(&self, s: u32, old: u64, new: u64) -> Result<(), u64> {
        Arena::word(self, s).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).map(drop)
    }
}

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;
