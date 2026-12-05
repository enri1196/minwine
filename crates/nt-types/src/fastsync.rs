//! The guest-side fast path for process-local events and semaphores (D421).
//!
//! Each fast object has a 64-bit **state word** in an arena at
//! [`BASE`] that guest code and the sync engine both change with atomic
//! read-modify-writes, and each handle to one has an **entry** in the
//! arena's handle table, written by the NT layer. Guest code changes a
//! word only with a compare-and-swap that requires [`WAITERS`] and [`SLOW`]
//! clear and the word's tag equal to the entry's; anything else takes the
//! gateway, which computes the exact result in the engine.
//!
//! - [`SLOW`]: the object is no longer fast (promoted to a family object,
//!   D272) or its slot is free.
//! - [`WAITERS`]: the engine *pins* the word: a waiter is queued on the
//!   object, or an engine operation on it is in progress. The engine sets
//!   it with an atomic OR *before* it reads the state, so a guest CAS and
//!   an engine waiter can never miss each other: either the engine's OR
//!   sees the guest's change, or the guest's CAS fails and it calls the
//!   gateway. A guest signal therefore never has to wake anybody.
//! - The tag: the slot's generation, bumped each time the slot is given to
//!   a new object. A handle entry carries the tag it was published with,
//!   so a stale entry (a handle used while another thread closes it) fails
//!   its CAS instead of changing an unrelated object.
//! - The state: an event's 0 or 1, a semaphore's count.
//!
//! The algorithms here are the ones guest code runs (`guest-common`
//! implements [`Memory`] over the arena's guest addresses) and the ones the
//! host's tests run against the engine (over its own mapping of the same
//! memory): one copy of the protocol.

use crate::NtStatus;

/// The arena's fixed guest address: 64 KiB aligned, below the gate page
/// (`layout::GATE_PAGE`), mapped before any image (D421).
pub const BASE: u64 = 0x7FF0_0000;

/// Handle-table entries: one per handle index (`handle / 4 - 1`). Handle
/// tables hold at most 4096 live handles, and inherited handles keep their
/// values below four times that (`HandleTable::insert_at`).
pub const MAX_HANDLES: usize = 16384;
/// Fast objects alive at once. An object created when every slot is taken
/// is an ordinary engine object.
pub const MAX_SLOTS: usize = 4096;

/// The handle table, at the start of the arena: `MAX_HANDLES` `u64`s.
pub const ENTRIES: u64 = 0;
/// The slots: one per fast object, a cache line each so that unrelated
/// objects never share one.
pub const SLOTS: u64 = ENTRIES + 8 * MAX_HANDLES as u64;
pub const SLOT_STRIDE: u64 = 64;
/// A slot's state word (`u64`).
pub const SLOT_WORD: u64 = 0;
/// A semaphore slot's maximum count (`u32`), written before the word that
/// gives the slot its tag.
pub const SLOT_MAX: u64 = 8;
/// Thread alert words (D423): one per thread, at index
/// [`alert_index`]`(tid)`, a cache line each.
pub const ALERTS: u64 = SLOTS + SLOT_STRIDE * MAX_SLOTS as u64;
pub const MAX_ALERTS: usize = 4096;
pub const ALERT_STRIDE: u64 = 64;
/// The arena's size, a multiple of the allocation granularity.
pub const SIZE: u64 = ALERTS + ALERT_STRIDE * MAX_ALERTS as u64;

/// The word: the engine took the object back, or the slot is free.
pub const SLOW: u64 = 1 << 63;
/// The word: the engine has it pinned (a queued waiter, or an engine
/// operation in progress).
pub const WAITERS: u64 = 1 << 62;
pub const TAG_SHIFT: u32 = 32;
/// The tag's 30 bits, in place.
pub const TAG_MASK: u64 = 0x3FFF_FFFF << TAG_SHIFT;
pub const STATE_MASK: u64 = 0xFFFF_FFFF;

/// The tag of `word`.
pub const fn tag_of(word: u64) -> u32 {
    ((word & TAG_MASK) >> TAG_SHIFT) as u32
}

/// The state of `word`.
pub const fn state_of(word: u64) -> u32 {
    word as u32
}

/// A word with `tag` and `state` and neither flag.
pub const fn word(tag: u32, state: u32) -> u64 {
    ((tag as u64) << TAG_SHIFT) & TAG_MASK | state as u64
}

/// The next tag after `tag` (30 bits, never 0).
pub const fn next_tag(tag: u32) -> u32 {
    let t = (tag + 1) & 0x3FFF_FFFF;
    if t == 0 { 1 } else { t }
}

/// An alert word (D423): bits 0..31 the thread id that owns it (0: none),
/// [`ALERTED`] and [`SLEEPING`] in the high half, which is the 32-bit word
/// the owner's host futex waits on.
///
/// An alert pending for the thread (`NtAlertThreadByThreadId` before its
/// `NtWaitForAlertByThreadId`).
pub const ALERTED: u64 = 1 << 32;
/// The thread sleeps on the word in the host: an alert must wake it, which
/// only the host can.
pub const SLEEPING: u64 = 1 << 33;
pub const ALERT_TID_MASK: u64 = 0xFFFF_FFFF;

crate::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// An alert word's two halves in memory (D423), little-endian: the
    /// word itself is one `u64` at the same address, changed whole; the
    /// host's futex waits on [`AlertWord::flags`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AlertWord {
        /// Bits 0..31: the owning thread id ([`ALERT_TID_MASK`]; 0: none).
        pub tid: u32 = 0,
        /// Bits 32..63: [`ALERTED`] and [`SLEEPING`], the 32-bit word the
        /// owner's host futex waits on.
        pub flags: u32 = 4,
    }
}

// The flags half holds the flags' bits, the low half the thread id.
const _: () = {
    let high = 8 * core::mem::offset_of!(AlertWord, flags) as u32;
    assert!(ALERTED >> high == 1 && SLEEPING >> high == 2 && ALERT_TID_MASK >> high == 0);
};

crate::abi_struct! {
    #[layout(size = 64)]
    /// A fast object's slot (D421, D720): a cache line, so that unrelated
    /// objects never share one. The rest of the line is never touched.
    #[repr(C, align(64))]
    #[derive(Debug)]
    pub struct Slot {
        /// The state word: [`SLOW`], [`WAITERS`], the tag and the state.
        pub word: u64 = 0,
        /// A semaphore's maximum count, written before the word that gives
        /// the slot its tag.
        pub max: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 64)]
    /// A thread's alert word (D423, D720), a cache line each, at index
    /// [`alert_index`]`(tid)`.
    #[repr(C, align(64))]
    #[derive(Debug)]
    pub struct Alert {
        /// The word, changed whole as one `u64`; [`AlertWord`] names its
        /// halves.
        pub word: AlertWord = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 0xA_0000, no_padding)]
    /// The fast-sync arena at [`BASE`] (D421, D423, D720). Shared between
    /// guest threads and the host, so no side forms a Rust value or
    /// reference over it: the guest projects `GuestPtr`s from it, the host
    /// takes `offset_of!` into its own mapping, and every word is reached
    /// with sequentially consistent atomics only.
    #[repr(C)]
    #[derive(Debug)]
    pub struct Arena {
        /// The handle table: one [`Entry`] (encoded) per handle index
        /// ([`handle_index`]); 0 is none.
        pub entries: [u64; MAX_HANDLES] = 0,
        /// One per fast object.
        pub slots: [Slot; MAX_SLOTS] = 0x2_0000,
        /// One per thread (D423).
        pub alerts: [Alert; MAX_ALERTS] = 0x6_0000,
    }
}

// The structs against the constants they describe (D688 rule 6).
const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(offset_of!(Arena, entries) as u64 == ENTRIES && size_of::<u64>() == 8);
    assert!(offset_of!(Arena, slots) as u64 == SLOTS && size_of::<Slot>() as u64 == SLOT_STRIDE);
    assert!(offset_of!(Slot, word) as u64 == SLOT_WORD && offset_of!(Slot, max) as u64 == SLOT_MAX);
    assert!(offset_of!(Arena, alerts) as u64 == ALERTS && size_of::<Alert>() as u64 == ALERT_STRIDE);
    assert!(size_of::<Arena>() as u64 == SIZE);
};

/// The alert word index of thread `tid` (thread ids are multiples of 4).
pub const fn alert_index(tid: u32) -> usize {
    (tid as usize >> 2) % MAX_ALERTS
}

/// The guest address of alert word `i`.
pub const fn alert_addr(i: usize) -> u64 {
    BASE + ALERTS + ALERT_STRIDE * i as u64
}

/// The alert words as an algorithm sees them; sequentially consistent.
pub trait AlertMemory {
    fn alert_word(&self, i: usize) -> u64;
    /// Compare-and-swap alert word `i`: `Err` with what it held.
    fn alert_cas(&self, i: usize, old: u64, new: u64) -> Result<(), u64>;
}

/// The calling thread `tid` takes an alert already pending on its word
/// (D423): true if it took one, so that `NtWaitForAlertByThreadId` would
/// have returned at once; false for the gateway.
pub fn take_alert<M: AlertMemory + ?Sized>(m: &M, tid: u32) -> bool {
    if tid == 0 {
        return false;
    }
    let i = alert_index(tid);
    let mut w = m.alert_word(i);
    loop {
        if w & ALERT_TID_MASK != tid as u64 || w & ALERTED == 0 {
            return false;
        }
        match m.alert_cas(i, w, w & !(ALERTED | SLEEPING)) {
            Ok(()) => return true,
            Err(now) => w = now,
        }
    }
}

/// What a fast object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    ManualEvent = 1,
    AutoEvent = 2,
    Semaphore = 3,
}

/// A handle's entry. `0` is no entry.
///
/// - bits 0..1: [`Kind`];
/// - bit 2: the handle grants `MODIFY_STATE` (events and semaphores share
///   the bit);
/// - bit 3: it grants `SYNCHRONIZE`;
/// - bits 4..19: the slot index;
/// - bits 32..61: the slot's tag when the entry was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    pub modify: bool,
    pub synchronize: bool,
    pub slot: u32,
    pub tag: u32,
}

const ENTRY_MODIFY: u64 = 1 << 2;
const ENTRY_SYNCHRONIZE: u64 = 1 << 3;
const ENTRY_SLOT_SHIFT: u32 = 4;
const ENTRY_SLOT_MASK: u64 = 0xFFFF;

impl Entry {
    pub const fn encode(self) -> u64 {
        self.kind as u64
            | if self.modify { ENTRY_MODIFY } else { 0 }
            | if self.synchronize { ENTRY_SYNCHRONIZE } else { 0 }
            | ((self.slot as u64) & ENTRY_SLOT_MASK) << ENTRY_SLOT_SHIFT
            | ((self.tag as u64) << TAG_SHIFT) & TAG_MASK
    }

    /// `None` for no entry and for a slot past the arena.
    pub const fn decode(v: u64) -> Option<Entry> {
        let kind = match v & 3 {
            1 => Kind::ManualEvent,
            2 => Kind::AutoEvent,
            3 => Kind::Semaphore,
            _ => return None,
        };
        let slot = ((v >> ENTRY_SLOT_SHIFT) & ENTRY_SLOT_MASK) as u32;
        if slot as usize >= MAX_SLOTS {
            return None;
        }
        Some(Entry {
            kind,
            modify: v & ENTRY_MODIFY != 0,
            synchronize: v & ENTRY_SYNCHRONIZE != 0,
            slot,
            tag: tag_of(v),
        })
    }
}

/// The handle-table index of a handle value, as the NT layer's table
/// computes it (the low two bits are tag bits); `None` for NULL, the
/// pseudo-handles, negative values and values past the arena's table.
pub const fn handle_index(h: u64) -> Option<usize> {
    if (h as i64) < 4 {
        return None;
    }
    let i = ((h & !3) / 4 - 1) as usize;
    if i < MAX_HANDLES { Some(i) } else { None }
}

/// The guest address of the entry of handle index `i`.
pub const fn entry_addr(i: usize) -> u64 {
    BASE + ENTRIES + 8 * i as u64
}

/// The guest address of slot `s`'s word.
pub const fn word_addr(s: u32) -> u64 {
    BASE + SLOTS + SLOT_STRIDE * s as u64 + SLOT_WORD
}

/// The guest address of slot `s`'s semaphore maximum.
pub const fn max_addr(s: u32) -> u64 {
    BASE + SLOTS + SLOT_STRIDE * s as u64 + SLOT_MAX
}

/// The arena as an algorithm sees it. Every access is atomic and
/// sequentially consistent.
pub trait Memory {
    /// Handle index `i`'s entry (`i < MAX_HANDLES`).
    fn entry(&self, i: usize) -> u64;
    /// Slot `s`'s word (`s < MAX_SLOTS`).
    fn word(&self, s: u32) -> u64;
    /// Slot `s`'s semaphore maximum.
    fn max(&self, s: u32) -> u32;
    /// Compare-and-swap slot `s`'s word: `Ok` if it held `old` and now
    /// holds `new`, else `Err` with what it held.
    fn cas(&self, s: u32, old: u64, new: u64) -> Result<(), u64>;
}

/// Is `w` a word the guest may change for an entry with `tag`?
pub const fn clean(w: u64, tag: u32) -> bool {
    w & (SLOW | WAITERS) == 0 && tag_of(w) == tag
}

/// The entry of handle `h`, if it is fast and grants what `modify` and
/// `synchronize` ask for.
pub fn resolve<M: Memory + ?Sized>(m: &M, h: u64, modify: bool, synchronize: bool) -> Option<Entry> {
    let e = Entry::decode(m.entry(handle_index(h)?))?;
    if (modify && !e.modify) || (synchronize && !e.synchronize) {
        return None;
    }
    Some(e)
}

/// Change an event's state to `to`: the previous state, or `None` for the
/// gateway. Always a locked CAS, even when the state does not change, so
/// that `SetEvent` orders the caller's earlier writes before whoever
/// consumes the event next, as the kernel's dispatcher lock does.
fn event_store<M: Memory + ?Sized>(m: &M, h: u64, to: u32) -> Option<u32> {
    let e = resolve(m, h, true, false)?;
    if e.kind == Kind::Semaphore {
        return None;
    }
    let mut w = m.word(e.slot);
    loop {
        if !clean(w, e.tag) {
            return None;
        }
        match m.cas(e.slot, w, word(e.tag, to)) {
            Ok(()) => return Some((state_of(w) != 0) as u32),
            Err(now) => w = now,
        }
    }
}

/// `NtSetEvent` with no `PreviousState`: the previous state, or `None`
/// for the gateway.
pub fn set_event<M: Memory + ?Sized>(m: &M, h: u64) -> Option<u32> {
    event_store(m, h, 1)
}

/// `NtResetEvent` with no `PreviousState`: the previous state, or `None`
/// for the gateway.
pub fn reset_event<M: Memory + ?Sized>(m: &M, h: u64) -> Option<u32> {
    event_store(m, h, 0)
}

/// `NtReleaseSemaphore` with no `PreviousCount`: the previous count, or
/// the limit's status; `None` for the gateway (a count that is not
/// positive among the cases, whose status the gateway gives).
pub fn release_semaphore<M: Memory + ?Sized>(m: &M, h: u64, count: i32) -> Option<Result<u32, NtStatus>> {
    if count <= 0 {
        return None;
    }
    let e = resolve(m, h, true, false)?;
    if e.kind != Kind::Semaphore {
        return None;
    }
    // The maximum first, then the word: it is the slot's while the word
    // still carries the entry's tag (it is rewritten only after the slot
    // is freed, which sets SLOW).
    let max = m.max(e.slot) as u64;
    let mut w = m.word(e.slot);
    loop {
        if !clean(w, e.tag) {
            return None;
        }
        let c = state_of(w) as u64;
        let n = c + count as u64;
        if n > max {
            // Linearised at the read of `w`: nothing changes.
            return Some(Err(NtStatus::SEMAPHORE_LIMIT_EXCEEDED));
        }
        match m.cas(e.slot, w, word(e.tag, n as u32)) {
            Ok(()) => return Some(Ok(c as u32)),
            Err(now) => w = now,
        }
    }
}

/// How a fast wait ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited {
    /// `STATUS_WAIT_0 + index`: that object was signalled and taken.
    Object(u32),
    /// `STATUS_TIMEOUT`: a zero timeout, and none was signalled.
    Timeout,
}

/// Most handles a fast wait takes (`MAXIMUM_WAIT_OBJECTS`).
pub const MAX_WAIT: usize = 64;

/// A non-alertable wait for any of `handles` (one for
/// `NtWaitForSingleObject`): the lowest index whose object is signalled is
/// taken. With `zero_timeout`, a wait that finds none signalled ends with
/// [`Waited::Timeout`]. `None` for the gateway: a handle that is not fast
/// or lacks `SYNCHRONIZE`, an object the engine has pinned (a waiter is
/// queued on it) before a signalled one, or a wait that would block.
///
/// Every handle is resolved before any object is taken: as Windows
/// references every object before it waits, a wait with a handle that is
/// not fast or lacks `SYNCHRONIZE` at any index (a closed or garbage
/// handle, a narrowed duplicate, another type) takes nothing here and gets
/// its status from the gateway. The handles after a signalled object are
/// resolved once, when it is found.
///
/// Objects are tried in index order and an earlier one may be signalled by
/// another thread after it was tried; the index returned is that of an
/// object that was signalled and taken (D421). A timeout is returned only
/// when a second read of every word finds it unchanged.
pub fn wait_any<M: Memory + ?Sized>(m: &M, handles: &[u64], zero_timeout: bool) -> Option<Waited> {
    let mut seen = Seen::new();
    match scan(m, handles, &mut seen) {
        Scan::Took(i) => Some(Waited::Object(i)),
        Scan::Gateway => None,
        Scan::Nothing if !zero_timeout => None,
        Scan::Nothing => {
            // A second collect: every word as the first one found it, so
            // there was an instant (the end of the first collect) when none
            // was signalled, unless a word went away and came back to the
            // same value meanwhile.
            for i in 0..handles.len() {
                if m.word(seen.slots[i]) != seen.words[i] {
                    return None;
                }
            }
            Some(Waited::Timeout)
        }
    }
}

/// A non-alertable wait-any that would block, before it takes the gateway
/// (D422): scan the objects again, up to `rounds` times, calling `relax`
/// between scans, while every word stays clean. Only reads until an object
/// is signalled, then the same CAS as [`wait_any`]; so nothing is queued
/// while it spins, and a signaller's CAS succeeds. `None` once `relax`
/// returns false, the rounds run out, or a word is pinned (a waiter queued
/// in the engine: the gateway serves it with the others), for the gateway.
pub fn wait_any_spinning<M: Memory + ?Sized>(
    m: &M,
    handles: &[u64],
    rounds: u32,
    mut relax: impl FnMut() -> bool,
) -> Option<Waited> {
    let mut seen = Seen::new();
    for _ in 0..rounds {
        match scan(m, handles, &mut seen) {
            Scan::Took(i) => return Some(Waited::Object(i)),
            Scan::Gateway => return None,
            Scan::Nothing => {
                if !relax() {
                    return None;
                }
            }
        }
    }
    None
}

/// What one scan of a wait-any found.
enum Scan {
    /// It took this index.
    Took(u32),
    /// Every word clean, none signalled (as recorded in the [`Seen`]).
    Nothing,
    /// A handle or a word the guest may not use.
    Gateway,
}

/// The words a scan saw, and their slots.
struct Seen {
    words: [u64; MAX_WAIT],
    slots: [u32; MAX_WAIT],
}

impl Seen {
    fn new() -> Seen {
        Seen { words: [0; MAX_WAIT], slots: [0; MAX_WAIT] }
    }
}

/// Try each object in index order: take the first signalled one with a CAS
/// (a manual event is not changed).
fn scan<M: Memory + ?Sized>(m: &M, handles: &[u64], seen: &mut Seen) -> Scan {
    if handles.is_empty() || handles.len() > MAX_WAIT {
        return Scan::Gateway;
    }
    for (i, &h) in handles.iter().enumerate() {
        let Some(e) = resolve(m, h, false, true) else { return Scan::Gateway };
        let mut w = m.word(e.slot);
        let mut rest_resolved = false;
        loop {
            if !clean(w, e.tag) {
                return Scan::Gateway;
            }
            let s = state_of(w);
            // The new state of a signalled object (a manual event's is not
            // changed); not signalled, the next one.
            let next = match (e.kind, s) {
                (_, 0) => break,
                (Kind::ManualEvent, _) => None,
                (Kind::AutoEvent, _) => Some(0),
                (Kind::Semaphore, s) => Some(s - 1),
            };
            // Nothing is taken before every handle has resolved (D421, as
            // in the wait that does not spin).
            if !rest_resolved {
                if handles[i + 1..].iter().any(|&later| resolve(m, later, false, true).is_none()) {
                    return Scan::Gateway;
                }
                rest_resolved = true;
            }
            let Some(next) = next else { return Scan::Took(i as u32) };
            match m.cas(e.slot, w, word(e.tag, next)) {
                Ok(()) => return Scan::Took(i as u32),
                Err(now) => w = now,
            }
        }
        seen.words[i] = w;
        seen.slots[i] = e.slot;
    }
    Scan::Nothing
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
    use std::vec::Vec;

    struct Mem {
        entries: Vec<AtomicU64>,
        words: Vec<AtomicU64>,
        maxes: Vec<AtomicU32>,
    }

    impl Mem {
        fn new() -> Mem {
            Mem {
                entries: (0..16).map(|_| AtomicU64::new(0)).collect(),
                words: (0..8).map(|_| AtomicU64::new(SLOW)).collect(),
                maxes: (0..8).map(|_| AtomicU32::new(0)).collect(),
            }
        }

        /// Handle `4 * (i + 1)` for slot `s`, tag 7, every right.
        fn object(&self, i: usize, s: u32, kind: Kind, state: u32, max: u32) -> u64 {
            self.maxes[s as usize].store(max, SeqCst);
            self.words[s as usize].store(word(7, state), SeqCst);
            let e = Entry { kind, modify: true, synchronize: true, slot: s, tag: 7 };
            self.entries[i].store(e.encode(), SeqCst);
            4 * (i as u64 + 1)
        }
    }

    impl Memory for Mem {
        fn entry(&self, i: usize) -> u64 {
            self.entries.get(i).map_or(0, |e| e.load(SeqCst))
        }
        fn word(&self, s: u32) -> u64 {
            self.words[s as usize].load(SeqCst)
        }
        fn max(&self, s: u32) -> u32 {
            self.maxes[s as usize].load(SeqCst)
        }
        fn cas(&self, s: u32, old: u64, new: u64) -> Result<(), u64> {
            self.words[s as usize].compare_exchange(old, new, SeqCst, SeqCst).map(drop)
        }
    }

    struct Alerts(Vec<AtomicU64>);

    impl AlertMemory for Alerts {
        fn alert_word(&self, i: usize) -> u64 {
            self.0[i].load(SeqCst)
        }
        fn alert_cas(&self, i: usize, old: u64, new: u64) -> Result<(), u64> {
            self.0[i].compare_exchange(old, new, SeqCst, SeqCst).map(drop)
        }
    }

    #[test]
    fn a_pending_alert_is_taken_once_by_its_thread() {
        let m = Alerts((0..MAX_ALERTS).map(|_| AtomicU64::new(0)).collect());
        let (tid, other) = (8u32, 8 + 4 * MAX_ALERTS as u32);
        let i = alert_index(tid);
        assert_eq!(i, alert_index(other), "two ids, one index");
        assert!(!take_alert(&m, tid), "no word: the gateway");
        m.0[i].store(tid as u64, SeqCst);
        assert!(!take_alert(&m, tid), "nothing pending");
        // The host's alert to a thread that is not asleep.
        m.0[i].store(tid as u64 | ALERTED, SeqCst);
        assert!(!take_alert(&m, other), "the index is another thread's");
        assert!(take_alert(&m, tid));
        assert_eq!(m.0[i].load(SeqCst), tid as u64, "taken");
        assert!(!take_alert(&m, tid), "taken once");
        m.0[i].store(tid as u64 | ALERTED | SLEEPING, SeqCst);
        assert!(take_alert(&m, tid));
        assert_eq!(m.0[i].load(SeqCst), tid as u64, "SLEEPING cleared with it");
        assert!(!take_alert(&m, 0));
    }

    #[test]
    fn layout_fits_below_the_gate_page() {
        const {
            assert!(BASE.is_multiple_of(0x1_0000));
            assert!(SIZE.is_multiple_of(0x1_0000));
            assert!(BASE + SIZE <= crate::layout::GATE_PAGE);
        }
        assert_eq!(word_addr(1) - word_addr(0), 64);
    }

    /// The guest addresses of every word the guest reads (`docs/abi.md`;
    /// D688 rule 13, written before the arena was typed), as literals.
    #[test]
    fn the_arena_s_guest_addresses_are_the_abi_s() {
        assert_eq!(SIZE, 0xA_0000);
        assert_eq!(
            (entry_addr(0), entry_addr(5), entry_addr(MAX_HANDLES - 1)),
            (0x7FF0_0000, 0x7FF0_0028, 0x7FF1_FFF8)
        );
        assert_eq!((word_addr(0), word_addr(1), word_addr(4095)), (0x7FF2_0000, 0x7FF2_0040, 0x7FF5_FFC0));
        assert_eq!((max_addr(0), max_addr(1), max_addr(4095)), (0x7FF2_0008, 0x7FF2_0048, 0x7FF5_FFC8));
        assert_eq!((alert_addr(0), alert_addr(1), alert_addr(4095)), (0x7FF6_0000, 0x7FF6_0040, 0x7FF9_FFC0));
    }

    #[test]
    fn entries_round_trip() {
        let e = Entry { kind: Kind::Semaphore, modify: false, synchronize: true, slot: 4095, tag: 0x3FFF_FFFF };
        assert_eq!(Entry::decode(e.encode()), Some(e));
        assert_eq!(Entry::decode(0), None);
        assert_eq!(next_tag(0x3FFF_FFFF), 1);
        assert_eq!(tag_of(word(5, 9) | WAITERS), 5);
    }

    #[test]
    fn handle_indexes_match_the_handle_table() {
        assert_eq!(handle_index(0), None);
        assert_eq!(handle_index(3), None);
        assert_eq!(handle_index(4), Some(0));
        assert_eq!(handle_index(7), Some(0), "tag bits are ignored");
        assert_eq!(handle_index(8), Some(1));
        assert_eq!(handle_index(u64::MAX), None);
        assert_eq!(handle_index(u64::MAX - 1), None);
        assert_eq!(handle_index(4 * MAX_HANDLES as u64), Some(MAX_HANDLES - 1));
        assert_eq!(handle_index(4 * MAX_HANDLES as u64 + 4), None);
    }

    #[test]
    fn events_set_reset_and_wait() {
        let m = Mem::new();
        let auto = m.object(0, 0, Kind::AutoEvent, 0, 0);
        let manual = m.object(1, 1, Kind::ManualEvent, 0, 0);
        assert_eq!(wait_any(&m, &[auto, manual], true), Some(Waited::Timeout));
        assert_eq!(wait_any(&m, &[auto], false), None, "would block");
        assert_eq!(set_event(&m, auto), Some(0));
        assert_eq!(set_event(&m, auto), Some(1));
        assert_eq!(set_event(&m, manual), Some(0));
        assert_eq!(wait_any(&m, &[auto, manual], true), Some(Waited::Object(0)));
        assert_eq!(wait_any(&m, &[auto, manual], true), Some(Waited::Object(1)));
        assert_eq!(wait_any(&m, &[auto, manual], true), Some(Waited::Object(1)), "manual stays set");
        assert_eq!(reset_event(&m, manual), Some(1));
        assert_eq!(reset_event(&m, manual), Some(0));
        assert_eq!(set_event(&m, 12), None, "no entry");
    }

    #[test]
    fn semaphores_release_and_wait() {
        let m = Mem::new();
        let s = m.object(0, 2, Kind::Semaphore, 1, 3);
        assert_eq!(release_semaphore(&m, s, 2), Some(Ok(1)));
        assert_eq!(release_semaphore(&m, s, 1), Some(Err(NtStatus::SEMAPHORE_LIMIT_EXCEEDED)));
        assert_eq!(release_semaphore(&m, s, 0), None);
        assert_eq!(release_semaphore(&m, s, -1), None);
        assert_eq!(set_event(&m, s), None, "the wrong type goes to the gateway");
        for _ in 0..3 {
            assert_eq!(wait_any(&m, &[s], true), Some(Waited::Object(0)));
        }
        assert_eq!(wait_any(&m, &[s], true), Some(Waited::Timeout));
        assert_eq!(release_semaphore(&m, s, i32::MAX), Some(Err(NtStatus::SEMAPHORE_LIMIT_EXCEEDED)));
    }

    #[test]
    fn spinning_waits_take_what_appears_and_give_up_on_pins() {
        let m = Mem::new();
        let e = m.object(0, 0, Kind::AutoEvent, 0, 0);
        let s = m.object(1, 1, Kind::Semaphore, 0, 2);
        // Signalled during the third relax: taken on the fourth scan.
        let mut n = 0;
        let r = wait_any_spinning(&m, &[e, s], 10, || {
            n += 1;
            if n == 3 {
                release_semaphore(&m, s, 1);
            }
            true
        });
        assert_eq!((r, n), (Some(Waited::Object(1)), 3));
        assert_eq!(wait_any(&m, &[s], true), Some(Waited::Timeout), "taken once");
        // Rounds run out, or relax says stop: the gateway.
        assert_eq!(wait_any_spinning(&m, &[e], 4, || true), None);
        assert_eq!(wait_any_spinning(&m, &[e], 4, || false), None);
        // A word pinned meanwhile: the gateway at once.
        let mut n = 0;
        let r = wait_any_spinning(&m, &[e], 100, || {
            n += 1;
            m.words[0].fetch_or(WAITERS, SeqCst);
            true
        });
        assert_eq!((r, n), (None, 1));
    }

    #[test]
    fn pinned_slow_retagged_and_unauthorized_go_to_the_gateway() {
        let m = Mem::new();
        let e = m.object(0, 0, Kind::AutoEvent, 1, 0);
        let other = m.object(1, 1, Kind::AutoEvent, 1, 0);
        m.words[0].fetch_or(WAITERS, SeqCst);
        assert_eq!(set_event(&m, e), None);
        assert_eq!(wait_any(&m, &[e, other], true), None, "a pinned object before a signalled one");
        assert_eq!(wait_any(&m, &[other, e], true), Some(Waited::Object(0)), "a pinned one after it");
        m.words[0].store(SLOW | word(7, 1), SeqCst);
        assert_eq!(set_event(&m, e), None);
        m.words[0].store(word(8, 1), SeqCst);
        assert_eq!(set_event(&m, e), None, "a new tag: a stale entry");
        let no_rights = Entry { kind: Kind::AutoEvent, modify: false, synchronize: false, slot: 1, tag: 7 };
        m.entries[1].store(no_rights.encode(), SeqCst);
        assert_eq!(set_event(&m, other), None);
        assert_eq!(wait_any(&m, &[other], true), None);
    }

    #[test]
    fn a_bad_handle_at_any_index_takes_nothing() {
        let m = Mem::new();
        let auto = m.object(0, 0, Kind::AutoEvent, 1, 0);
        let sem = m.object(1, 1, Kind::Semaphore, 1, 1);
        let manual = m.object(2, 2, Kind::ManualEvent, 1, 0);
        let narrowed = Entry { kind: Kind::AutoEvent, modify: true, synchronize: false, slot: 3, tag: 7 };
        m.words[3].store(word(7, 0), SeqCst);
        m.entries[3].store(narrowed.encode(), SeqCst);
        let no_synchronize = 16;
        let closed = 4 * 6;
        for bad in [closed, no_synchronize, 0, 2, u64::MAX] {
            for first in [auto, sem, manual] {
                assert_eq!(wait_any(&m, &[first, bad], true), None, "{bad:#x} after a signalled object");
                assert_eq!(wait_any(&m, &[first, bad], false), None);
                assert_eq!(wait_any(&m, &[first, manual, bad], true), None);
                assert_eq!(wait_any_spinning(&m, &[first, bad], 4, || true), None, "nor while spinning");
            }
        }
        assert_eq!((state_of(m.word(0)), state_of(m.word(1)), state_of(m.word(2))), (1, 1, 1), "nothing taken");
        assert_eq!(wait_any(&m, &[auto, sem], true), Some(Waited::Object(0)), "the same wait, every handle good");
    }
}
