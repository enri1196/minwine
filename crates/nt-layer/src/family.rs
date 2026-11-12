//! The family arena (M9 Task 13, D272): the state a process and its
//! descendants share. One memfd, mapped `MAP_SHARED` by every member, holds
//! the authoritative state of every exported event, mutex and semaphore, the
//! family's process/thread id allocator, its member table and its name
//! catalog (D273). One process-shared robust mutex guards it.
//!
//! - **Locking.** [`Family::lock`] takes the arena lock; a dead owner's
//!   `EOWNERDEAD` makes the lock consistent and runs a sweep first. The arena
//!   lock comes before an engine lock, never after (D272).
//! - **Wakeup.** A change to an object pokes every waiter slot registered on
//!   it: the slot's word is incremented and woken with a shared futex. The
//!   waiter takes what it needs itself, under the lock ([`crate::sync`]).
//! - **Liveness.** Each member holds an OFD write lock on its liveness byte
//!   through a private description of the arena; a parent holds a reserved
//!   child's reservation byte until the child is up. A member with neither
//!   byte locked is dead, and [`Family::sweep`] reaps it: its mutexes are
//!   abandoned, its references dropped, its waiter slots freed.
//! - **References.** Each object slot has one reference bit per member; a
//!   slot is freed (and its generation advanced) when none is left.
//!
//! The arena never holds a descriptor number.

use std::collections::HashSet;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use nt_types::NtStatus;
use sys::shm::SharedMap;

use crate::sync::{MutexState, SyncError};

/// `MWFAMLY1`.
const MAGIC: u64 = u64::from_le_bytes(*b"MWFAMLY1");
/// The arena layout version (D272).
pub const VERSION: u32 = 1;

pub const MEMBER_CAP: usize = 64;
pub const OBJECT_CAP: usize = 4096;
pub const WAITER_CAP: usize = 1024;
pub const NAME_CAP: usize = 4096;
/// Most UTF-16 units of a catalog name, its directory included (D273: 255
/// units of the name after a directory of at most 29).
pub const NAME_UNITS: usize = 300;

// Header (page 0).
const H_MAGIC: usize = 0;
const H_VERSION: usize = 8;
const H_MEMBERS: usize = 12;
const H_OBJECTS: usize = 16;
const H_WAITERS: usize = 20;
const H_NAMES: usize = 24;
const H_NEXT_ID: usize = 32;
const H_LAST_SWEEP: usize = 40;
const H_SWEEPS: usize = 48;
const H_LOCK: usize = 64;

// Members.
const MEMBERS: usize = 4096;
const MEMBER_SIZE: usize = 32;
const M_STATE: usize = 0;
const M_GEN: usize = 4;
const M_PID: usize = 8;
const M_HOST_PID: usize = 12;
const M_PARENT: usize = 16;

// Objects.
const OBJECTS: usize = 8192;
const OBJECT_SIZE: usize = 192;
const O_GEN: usize = 0;
const O_KIND: usize = 4;
const O_A: usize = 8;
const O_B: usize = 12;
const O_C: usize = 16;
const O_D: usize = 20;
const O_NAME: usize = 24;
const O_REFS: usize = 32;
const O_WAITERS: usize = 64;
const WAITER_WORDS: usize = WAITER_CAP / 64;

// Waiters.
const WAITERS: usize = OBJECTS + OBJECT_CAP * OBJECT_SIZE;
const WAITER_SIZE: usize = 16;
const W_STATE: usize = 0;
const W_MEMBER: usize = 4;
const W_WORD: usize = 8;
const W_TID: usize = 12;

// Names.
const NAMES: usize = WAITERS + WAITER_CAP * WAITER_SIZE;
const NAME_SIZE: usize = 32 + 2 * NAME_UNITS;
const N_STATE: usize = 0;
const N_OBJECT: usize = 4;
const N_GEN: usize = 8;
const N_HASH: usize = 12;
const N_LEN: usize = 16;
const N_UNITS: usize = 32;

/// The arena's size in bytes.
pub const SIZE: usize = (NAMES + NAME_CAP * NAME_SIZE).next_multiple_of(4096);

/// Liveness bytes, far past the end of the file (OFD locks need no data).
const LIVENESS: u64 = 1 << 40;

const FREE: u32 = 0;
const RESERVED: u32 = 1;
const LIVE: u32 = 2;

/// `d` of an unowned mutex.
const NO_MEMBER: u32 = u32::MAX;

/// Windows ids are 32-bit values in a pointer-sized field (`ClientIds`).
const LAST_ID: u64 = u32::MAX as u64 & !3;

/// How often a sweep runs at most, per family.
const SWEEP_INTERVAL_NS: u64 = 100_000_000;

/// The longest a family waiter sleeps before it looks again (and sweeps).
pub const MAX_SLEEP: Duration = Duration::from_millis(250);

/// The kind of a family object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjKind {
    Semaphore = 1,
    Mutex = 2,
    Event = 3,
}

impl ObjKind {
    fn of(v: u32) -> Option<ObjKind> {
        match v {
            1 => Some(ObjKind::Semaphore),
            2 => Some(ObjKind::Mutex),
            3 => Some(ObjKind::Event),
            _ => None,
        }
    }
}

/// A family object's state, as an engine object's is (`sync::Kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjState {
    Semaphore { count: u32, max: u32 },
    Mutex { owner: u32, count: u32, dead: bool },
    Event { manual: bool, signaled: bool },
}

/// A family object: its slot and generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjId {
    pub slot: u32,
    pub generation: u32,
}

/// The arena of a family, as one member maps it.
#[derive(Debug)]
pub struct Family {
    fd: OwnedFd,
    map: SharedMap,
    /// A private open file description of the arena: the liveness locks.
    live: OwnedFd,
    member: u32,
    /// Children's reservation bytes this member's description holds.
    reserved: Mutex<HashSet<u32>>,
}

/// The arena lock, held.
#[derive(Debug)]
pub struct Guard<'a> {
    f: &'a Family,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.f.map.mutex_unlock(H_LOCK);
    }
}

fn io_status(e: io::Error) -> NtStatus {
    match e.raw_os_error() {
        Some(12) => NtStatus::NO_MEMORY,
        Some(23 | 24) => NtStatus::TOO_MANY_OPENED_FILES,
        _ => NtStatus::INSUFFICIENT_RESOURCES,
    }
}

/// The upcased hash of a name (FNV-1a over upcased units).
fn name_hash(units: &[u16]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &u in units {
        let u = rtl::case::upcase(u);
        h = (h ^ u as u32).wrapping_mul(0x0100_0193);
    }
    h
}

impl Family {
    /// A new arena with this process as member 0. `pid` is its Windows
    /// process id; `next_id` the next id its own allocator would give.
    pub fn create(pid: u32, next_id: u64) -> Result<Family, NtStatus> {
        let (fd, map) = SharedMap::create("minwine-family", SIZE).map_err(io_status)?;
        map.u64_at(H_MAGIC).store(MAGIC, Ordering::Relaxed);
        map.u32_at(H_VERSION).store(VERSION, Ordering::Relaxed);
        map.u32_at(H_MEMBERS).store(MEMBER_CAP as u32, Ordering::Relaxed);
        map.u32_at(H_OBJECTS).store(OBJECT_CAP as u32, Ordering::Relaxed);
        map.u32_at(H_WAITERS).store(WAITER_CAP as u32, Ordering::Relaxed);
        map.u32_at(H_NAMES).store(NAME_CAP as u32, Ordering::Relaxed);
        map.u64_at(H_NEXT_ID).store(next_id, Ordering::Relaxed);
        map.mutex_init(H_LOCK).map_err(io_status)?;
        let live = sys::shm::reopen(fd.as_fd()).map_err(io_status)?;
        let f = Family { fd, map, live, member: 0, reserved: Mutex::new(HashSet::new()) };
        f.take_liveness(0)?;
        let m = f.member_off(0);
        f.map.u32_at(m + M_PID).store(pid, Ordering::Relaxed);
        f.map.u32_at(m + M_HOST_PID).store(sys::shm::host_pid(), Ordering::Relaxed);
        f.map.u32_at(m + M_PARENT).store(NO_MEMBER, Ordering::Relaxed);
        f.map.u32_at(m + M_STATE).store(LIVE, Ordering::Release);
        Ok(f)
    }

    /// Map an arena a parent sent, as the member it reserved (`member`).
    /// Refuses anything that is not a version-1 arena with that member
    /// reserved.
    pub fn attach(fd: OwnedFd, member: u32) -> Result<Family, NtStatus> {
        let bad = NtStatus::INVALID_PARAMETER;
        if member as usize >= MEMBER_CAP {
            return Err(bad);
        }
        let map = SharedMap::map(fd.as_fd(), SIZE).map_err(|_| bad)?;
        let header = [
            (H_VERSION, VERSION),
            (H_MEMBERS, MEMBER_CAP as u32),
            (H_OBJECTS, OBJECT_CAP as u32),
            (H_WAITERS, WAITER_CAP as u32),
            (H_NAMES, NAME_CAP as u32),
        ];
        if map.u64_at(H_MAGIC).load(Ordering::Acquire) != MAGIC
            || header.iter().any(|&(off, v)| map.u32_at(off).load(Ordering::Relaxed) != v)
        {
            return Err(bad);
        }
        let live = sys::shm::reopen(fd.as_fd()).map_err(io_status)?;
        let f = Family { fd, map, live, member, reserved: Mutex::new(HashSet::new()) };
        f.take_liveness(member)?;
        let g = f.lock();
        let m = f.member_off(member);
        if f.map.u32_at(m + M_STATE).load(Ordering::Relaxed) != RESERVED {
            drop(g);
            return Err(bad);
        }
        f.map.u32_at(m + M_HOST_PID).store(sys::shm::host_pid(), Ordering::Relaxed);
        f.map.u32_at(m + M_STATE).store(LIVE, Ordering::Release);
        drop(g);
        Ok(f)
    }

    fn take_liveness(&self, member: u32) -> Result<(), NtStatus> {
        match sys::shm::ofd_lock(self.live.as_fd(), LIVENESS + 2 * member as u64 + 1, true) {
            Ok(true) => Ok(()),
            Ok(false) => Err(NtStatus::INVALID_PARAMETER),
            Err(e) => Err(io_status(e)),
        }
    }

    /// The arena descriptor, to send to a child (D271 tag 8).
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    /// This process's member index.
    pub fn member(&self) -> u32 {
        self.member
    }

    fn member_off(&self, i: u32) -> usize {
        MEMBERS + i as usize * MEMBER_SIZE
    }

    fn obj_off(&self, slot: u32) -> usize {
        OBJECTS + slot as usize * OBJECT_SIZE
    }

    fn waiter_off(&self, w: u32) -> usize {
        WAITERS + w as usize * WAITER_SIZE
    }

    fn name_off(&self, n: u32) -> usize {
        NAMES + n as usize * NAME_SIZE
    }

    fn w32(&self, off: usize) -> &AtomicU32 {
        self.map.u32_at(off)
    }

    fn w64(&self, off: usize) -> &AtomicU64 {
        self.map.u64_at(off)
    }

    fn get(&self, off: usize) -> u32 {
        self.w32(off).load(Ordering::Relaxed)
    }

    fn put(&self, off: usize, v: u32) {
        self.w32(off).store(v, Ordering::Relaxed)
    }

    /// Take the arena lock. If its last owner died holding it, the lock is
    /// made consistent and every dead member is reaped before this returns.
    pub fn lock(&self) -> Guard<'_> {
        let died = self.map.mutex_lock(H_LOCK).expect("the family lock is initialised");
        let g = Guard { f: self };
        if died {
            self.map.mutex_consistent(H_LOCK).expect("the family lock is held");
            self.reap_dead(&g);
        }
        g
    }

    // ----- members and ids -----

    /// Reserve a member slot for a child about to be created, with its
    /// Windows process id. This member's description holds the child's
    /// reservation byte until [`release_reservation`](Self::release_reservation)
    /// or [`abort_member`](Self::abort_member).
    pub fn reserve_member(&self, pid: u32) -> Result<u32, NtStatus> {
        let g = self.lock();
        let i = (0..MEMBER_CAP as u32)
            .find(|&i| self.get(self.member_off(i) + M_STATE) == FREE)
            .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        match sys::shm::ofd_lock(self.live.as_fd(), LIVENESS + 2 * i as u64, true) {
            Ok(true) => {}
            Ok(false) => return Err(NtStatus::INSUFFICIENT_RESOURCES),
            Err(e) => return Err(io_status(e)),
        }
        self.reserved.lock().unwrap_or_else(|p| p.into_inner()).insert(i);
        let m = self.member_off(i);
        self.put(m + M_PID, pid);
        self.put(m + M_HOST_PID, 0);
        self.put(m + M_PARENT, self.member);
        self.w32(m + M_STATE).store(RESERVED, Ordering::Release);
        drop(g);
        Ok(i)
    }

    fn drop_reservation_lock(&self, i: u32) {
        let _ = sys::shm::ofd_lock(self.live.as_fd(), LIVENESS + 2 * i as u64, false);
        self.reserved.lock().unwrap_or_else(|p| p.into_inner()).remove(&i);
    }

    /// The child of member `i` is up (its ack arrived): its own liveness lock
    /// keeps it alive from now on.
    pub fn release_reservation(&self, i: u32) {
        self.drop_reservation_lock(i);
    }

    /// Roll back a reservation whose child never came up (D271): every
    /// reference reserved for it is dropped and the slot is freed.
    pub fn abort_member(&self, i: u32) {
        let g = self.lock();
        if self.get(self.member_off(i) + M_STATE) == RESERVED {
            self.reap(&g, i);
        }
        drop(g);
        self.drop_reservation_lock(i);
    }

    /// The member state of `i` (`None` if free): its Windows process id and
    /// whether it is up.
    pub fn member_info(&self, i: u32) -> Option<(u32, bool)> {
        if i as usize >= MEMBER_CAP {
            return None;
        }
        let m = self.member_off(i);
        match self.w32(m + M_STATE).load(Ordering::Acquire) {
            FREE => None,
            s => Some((self.get(m + M_PID), s == LIVE)),
        }
    }

    /// The member with Windows process id `pid`, if one is in the table.
    pub fn member_of_pid(&self, pid: u32) -> Option<u32> {
        let _g = self.lock();
        (0..MEMBER_CAP as u32)
            .find(|&i| self.get(self.member_off(i) + M_STATE) != FREE && self.get(self.member_off(i) + M_PID) == pid)
    }

    /// A new process or thread id (D272): never reused within the family.
    pub fn allocate_id(&self) -> Result<u64, NtStatus> {
        let _g = self.lock();
        let next = self.w64(H_NEXT_ID).load(Ordering::Relaxed);
        if next > LAST_ID {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        self.w64(H_NEXT_ID).store(next + 4, Ordering::Relaxed);
        Ok(next)
    }

    // ----- liveness and the sweep -----

    fn alive(&self, i: u32) -> bool {
        if i == self.member || self.reserved.lock().unwrap_or_else(|p| p.into_inner()).contains(&i) {
            return true;
        }
        let byte = LIVENESS + 2 * i as u64;
        // An error answers "alive": a member is never reaped on doubt.
        let held = |b| sys::shm::ofd_locked_elsewhere(self.live.as_fd(), b).unwrap_or(true);
        held(byte) || held(byte + 1)
    }

    /// Reap every dead member now (D272), whatever the interval.
    pub fn sweep(&self) {
        let g = self.lock();
        self.reap_dead(&g);
    }

    /// Reap dead members, at most once per sweep interval per family.
    pub fn sweep_if_due(&self) {
        let now = sys::shm::monotonic_ns();
        let last = self.w64(H_LAST_SWEEP).load(Ordering::Relaxed);
        if now.saturating_sub(last) < SWEEP_INTERVAL_NS {
            return;
        }
        let g = self.lock();
        let last = self.w64(H_LAST_SWEEP).load(Ordering::Relaxed);
        if now.saturating_sub(last) >= SWEEP_INTERVAL_NS {
            self.reap_dead(&g);
        }
    }

    /// Sweeps run so far (for tests).
    pub fn sweeps(&self) -> u64 {
        self.w64(H_SWEEPS).load(Ordering::Relaxed)
    }

    fn reap_dead(&self, g: &Guard<'_>) {
        self.w64(H_LAST_SWEEP).store(sys::shm::monotonic_ns(), Ordering::Relaxed);
        self.w64(H_SWEEPS).fetch_add(1, Ordering::Relaxed);
        for i in 0..MEMBER_CAP as u32 {
            if self.get(self.member_off(i) + M_STATE) != FREE && !self.alive(i) {
                self.reap(g, i);
            }
        }
    }

    /// Member `i` is gone: abandon its mutexes, drop its references and
    /// waiter slots, free its slot.
    fn reap(&self, g: &Guard<'_>, i: u32) {
        for w in 0..WAITER_CAP as u32 {
            let off = self.waiter_off(w);
            if self.get(off + W_STATE) != FREE && self.get(off + W_MEMBER) == i {
                self.free_waiter_slot(g, w);
            }
        }
        for slot in 0..OBJECT_CAP as u32 {
            let o = self.obj_off(slot);
            if self.get(o + O_KIND) == 0 {
                continue;
            }
            if self.get(o + O_KIND) == ObjKind::Mutex as u32 && self.get(o + O_D) == i && self.get(o + O_A) != 0 {
                self.put(o + O_A, 0);
                self.put(o + O_B, 0);
                self.put(o + O_C, 1);
                self.put(o + O_D, NO_MEMBER);
                self.poke_object(g, slot);
            }
            self.drop_ref(g, slot, i);
        }
        let m = self.member_off(i);
        self.put(m + M_GEN, self.get(m + M_GEN).wrapping_add(1));
        self.put(m + M_PID, 0);
        self.w32(m + M_STATE).store(FREE, Ordering::Release);
    }

    // ----- objects -----

    /// A new family object with `state`, referenced by this member.
    pub fn create_object(&self, g: &Guard<'_>, state: ObjState) -> Result<ObjId, NtStatus> {
        let slot = (0..OBJECT_CAP as u32)
            .find(|&s| self.get(self.obj_off(s) + O_KIND) == 0)
            .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        let o = self.obj_off(slot);
        for w in 0..WAITER_WORDS {
            self.w64(o + O_WAITERS + 8 * w).store(0, Ordering::Relaxed);
        }
        self.put(o + O_NAME, 0);
        self.w64(o + O_REFS).store(1 << self.member, Ordering::Relaxed);
        self.write_state(g, slot, state);
        Ok(ObjId { slot, generation: self.get(o + O_GEN) })
    }

    fn write_state(&self, _g: &Guard<'_>, slot: u32, state: ObjState) {
        let o = self.obj_off(slot);
        let (kind, a, b, c, d) = match state {
            ObjState::Semaphore { count, max } => (ObjKind::Semaphore, count, max, 0, NO_MEMBER),
            ObjState::Mutex { owner, count, dead } => {
                let d = if owner == 0 { NO_MEMBER } else { self.member };
                (ObjKind::Mutex, owner, count, dead as u32, d)
            }
            ObjState::Event { manual, signaled } => (ObjKind::Event, manual as u32, signaled as u32, 0, NO_MEMBER),
        };
        self.put(o + O_A, a);
        self.put(o + O_B, b);
        self.put(o + O_C, c);
        self.put(o + O_D, d);
        self.put(o + O_KIND, kind as u32);
    }

    /// The live object `id`, or `None` if its slot was freed or reused.
    fn valid(&self, id: ObjId) -> Option<usize> {
        if id.slot as usize >= OBJECT_CAP {
            return None;
        }
        let o = self.obj_off(id.slot);
        (self.get(o + O_KIND) != 0 && self.get(o + O_GEN) == id.generation).then_some(o)
    }

    /// The state of `id`.
    pub fn state(&self, _g: &Guard<'_>, id: ObjId) -> Result<ObjState, SyncError> {
        let o = self.valid(id).ok_or(SyncError::Invalid)?;
        let (a, b, c) = (self.get(o + O_A), self.get(o + O_B), self.get(o + O_C));
        Ok(match ObjKind::of(self.get(o + O_KIND)).ok_or(SyncError::Invalid)? {
            ObjKind::Semaphore => ObjState::Semaphore { count: a, max: b },
            ObjKind::Mutex => ObjState::Mutex { owner: a, count: b, dead: c != 0 },
            ObjKind::Event => ObjState::Event { manual: a != 0, signaled: b != 0 },
        })
    }

    /// Replace the state of `id` and poke its waiters.
    pub fn set_state(&self, g: &Guard<'_>, id: ObjId, state: ObjState) -> Result<(), SyncError> {
        self.valid(id).ok_or(SyncError::Invalid)?;
        self.write_state(g, id.slot, state);
        self.poke_object(g, id.slot);
        Ok(())
    }

    /// Replace the state of `id` without poking (a change no waiter can use).
    pub fn set_state_quiet(&self, g: &Guard<'_>, id: ObjId, state: ObjState) -> Result<(), SyncError> {
        self.valid(id).ok_or(SyncError::Invalid)?;
        self.write_state(g, id.slot, state);
        Ok(())
    }

    /// Does `id` satisfy a wait by `owner` now?
    pub fn signaled(&self, g: &Guard<'_>, id: ObjId, owner: u32) -> bool {
        match self.state(g, id) {
            Ok(ObjState::Semaphore { count, .. }) => count > 0,
            Ok(ObjState::Mutex { owner: o, count, .. }) => (o == 0 || o == owner) && count < u32::MAX,
            Ok(ObjState::Event { signaled, .. }) => signaled,
            Err(_) => false,
        }
    }

    /// Take `id` (signalled for `owner`) for `owner`; true if it was an
    /// abandoned mutex. A mutex's owner member becomes this member.
    pub fn acquire(&self, g: &Guard<'_>, id: ObjId, owner: u32) -> bool {
        let Ok(s) = self.state(g, id) else { return false };
        let (next, abandoned) = match s {
            ObjState::Semaphore { count, max } => (ObjState::Semaphore { count: count - 1, max }, false),
            ObjState::Mutex { count, dead, .. } => (ObjState::Mutex { owner, count: count + 1, dead: false }, dead),
            ObjState::Event { manual, signaled } => (ObjState::Event { manual, signaled: signaled && manual }, false),
        };
        // Taking never satisfies anybody else.
        let _ = self.set_state_quiet(g, id, next);
        abandoned
    }

    /// Abandon every family mutex thread `tid` owns (its exit, D272).
    pub fn abandon_owner(&self, tid: u32) {
        let g = self.lock();
        for slot in 0..OBJECT_CAP as u32 {
            let o = self.obj_off(slot);
            if self.get(o + O_KIND) == ObjKind::Mutex as u32 && self.get(o + O_A) == tid {
                self.put(o + O_A, 0);
                self.put(o + O_B, 0);
                self.put(o + O_C, 1);
                self.put(o + O_D, NO_MEMBER);
                self.poke_object(&g, slot);
            }
        }
    }

    /// The read side of a mutex, for `NtQueryMutant`.
    pub fn mutex_state(&self, g: &Guard<'_>, id: ObjId) -> Result<MutexState, SyncError> {
        match self.state(g, id)? {
            ObjState::Mutex { owner, count, dead } => Ok(MutexState { owner, count, abandoned: dead }),
            _ => Err(SyncError::Invalid),
        }
    }

    /// Give `member` a reference to `id` (an export to a child, or an open by
    /// name). False if `id` is gone.
    pub fn add_ref(&self, _g: &Guard<'_>, id: ObjId, member: u32) -> bool {
        let Some(o) = self.valid(id) else { return false };
        self.w64(o + O_REFS).fetch_or(1 << member, Ordering::Relaxed);
        true
    }

    /// Does `member` hold a reference to `id`?
    pub fn has_ref(&self, _g: &Guard<'_>, id: ObjId, member: u32) -> bool {
        self.valid(id).is_some_and(|o| self.w64(o + O_REFS).load(Ordering::Relaxed) & (1 << member) != 0)
    }

    /// This member's last proxy of `id` is gone.
    pub fn release(&self, id: ObjId) {
        let g = self.lock();
        if self.valid(id).is_some() {
            self.drop_ref(&g, id.slot, self.member);
        }
    }

    /// As [`release`](Self::release), under a lock the caller holds.
    pub fn release_with(&self, g: &Guard<'_>, id: ObjId) {
        if self.valid(id).is_some() {
            self.drop_ref(g, id.slot, self.member);
        }
    }

    fn drop_ref(&self, _g: &Guard<'_>, slot: u32, member: u32) {
        let o = self.obj_off(slot);
        let refs = self.w64(o + O_REFS).fetch_and(!(1 << member), Ordering::Relaxed) & !(1 << member);
        if refs == 0 && self.get(o + O_KIND) != 0 {
            let name = self.get(o + O_NAME);
            if name != 0 {
                self.put(self.name_off(name - 1) + N_STATE, FREE);
            }
            self.put(o + O_KIND, 0);
            self.put(o + O_GEN, self.get(o + O_GEN).wrapping_add(1));
            self.put(o + O_NAME, 0);
        }
    }

    /// Objects in use (for tests).
    pub fn objects_in_use(&self) -> usize {
        let _g = self.lock();
        (0..OBJECT_CAP as u32).filter(|&s| self.get(self.obj_off(s) + O_KIND) != 0).count()
    }

    // ----- waiters -----

    /// A waiter slot for thread `tid` of this member, or `None` if all are
    /// in use.
    pub fn register_waiter(&self, _g: &Guard<'_>, tid: u32) -> Option<u32> {
        let w = (0..WAITER_CAP as u32).find(|&w| self.get(self.waiter_off(w) + W_STATE) == FREE)?;
        let off = self.waiter_off(w);
        self.put(off + W_MEMBER, self.member);
        self.put(off + W_TID, tid);
        self.put(off + W_STATE, LIVE);
        Some(w)
    }

    /// Waiter `w` waits on `id`: a change of `id` pokes it.
    pub fn watch(&self, _g: &Guard<'_>, w: u32, id: ObjId) {
        if let Some(o) = self.valid(id) {
            self.w64(o + O_WAITERS + 8 * (w as usize / 64)).fetch_or(1 << (w % 64), Ordering::Relaxed);
        }
    }

    /// Free waiter slot `w`, which watched `ids` (its wait is over).
    pub fn unregister_waiter(&self, _g: &Guard<'_>, w: u32, ids: &[ObjId]) {
        for id in ids {
            self.unwatch(id.slot, w);
        }
        self.put(self.waiter_off(w) + W_STATE, FREE);
    }

    fn unwatch(&self, slot: u32, w: u32) {
        let o = self.obj_off(slot);
        self.w64(o + O_WAITERS + 8 * (w as usize / 64)).fetch_and(!(1 << (w % 64)), Ordering::Relaxed);
    }

    /// A dead member's waiter slot: its objects are unknown, so every
    /// object forgets it.
    fn free_waiter_slot(&self, _g: &Guard<'_>, w: u32) {
        for slot in 0..OBJECT_CAP as u32 {
            self.unwatch(slot, w);
        }
        self.put(self.waiter_off(w) + W_STATE, FREE);
    }

    /// The word waiter `w` sleeps on.
    pub fn waiter_word(&self, w: u32) -> &AtomicU32 {
        self.w32(self.waiter_off(w) + W_WORD)
    }

    /// Wake waiter `w` to look again. Needs no lock.
    pub fn poke(&self, w: u32) {
        let word = self.waiter_word(w);
        word.fetch_add(1, Ordering::Release);
        sys::shm::futex_wake(word, u32::MAX);
    }

    fn poke_object(&self, _g: &Guard<'_>, slot: u32) {
        let o = self.obj_off(slot);
        for i in 0..WAITER_WORDS {
            let mut bits = self.w64(o + O_WAITERS + 8 * i).load(Ordering::Relaxed);
            while bits != 0 {
                let b = bits.trailing_zeros();
                bits &= bits - 1;
                self.poke((i * 64) as u32 + b);
            }
        }
    }

    /// Waiter slots in use (for tests).
    pub fn waiters_in_use(&self) -> usize {
        let _g = self.lock();
        (0..WAITER_CAP as u32).filter(|&w| self.get(self.waiter_off(w) + W_STATE) != FREE).count()
    }

    // ----- names (D273) -----

    /// The family object named `name` (a full NT name), with a reference
    /// for this member. `case_insensitive` compares upcased units.
    pub fn find_name(&self, g: &Guard<'_>, name: &[u16], case_insensitive: bool) -> Option<ObjId> {
        let id = self.lookup_name(g, name, case_insensitive)?;
        self.add_ref(g, id, self.member).then_some(id)
    }

    /// The family object named `name`, without taking a reference.
    pub fn lookup_name(&self, _g: &Guard<'_>, name: &[u16], case_insensitive: bool) -> Option<ObjId> {
        if name.len() > NAME_UNITS {
            return None;
        }
        let hash = name_hash(name);
        for n in 0..NAME_CAP as u32 {
            let off = self.name_off(n);
            if self.get(off + N_STATE) == FREE
                || self.get(off + N_HASH) != hash
                || self.get(off + N_LEN) as usize != name.len()
            {
                continue;
            }
            let same = name.iter().enumerate().all(|(i, &u)| {
                let v = self.unit(off, i);
                if case_insensitive { rtl::case::upcase(u) == rtl::case::upcase(v) } else { u == v }
            });
            if !same {
                continue;
            }
            let id = ObjId { slot: self.get(off + N_OBJECT), generation: self.get(off + N_GEN) };
            if self.valid(id).is_some() {
                return Some(id);
            }
        }
        None
    }

    fn unit(&self, off: usize, i: usize) -> u16 {
        let w = self.get(off + N_UNITS + (i & !1) * 2);
        if i.is_multiple_of(2) { w as u16 } else { (w >> 16) as u16 }
    }

    /// Enter `name` for `id` in the catalog. `STATUS_INSUFFICIENT_RESOURCES`
    /// for a name that does not fit or a full catalog (D273).
    pub fn insert_name(&self, _g: &Guard<'_>, name: &[u16], id: ObjId) -> Result<(), NtStatus> {
        if name.len() > NAME_UNITS {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let o = self.valid(id).ok_or(NtStatus::INVALID_HANDLE)?;
        if self.get(o + O_NAME) != 0 {
            // Named already (a second export of a named object).
            return Ok(());
        }
        let n = (0..NAME_CAP as u32)
            .find(|&n| self.get(self.name_off(n) + N_STATE) == FREE)
            .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        let off = self.name_off(n);
        for (i, pair) in name.chunks(2).enumerate() {
            let w = pair[0] as u32 | (pair.get(1).copied().unwrap_or(0) as u32) << 16;
            self.put(off + N_UNITS + 4 * i, w);
        }
        self.put(off + N_LEN, name.len() as u32);
        self.put(off + N_HASH, name_hash(name));
        self.put(off + N_OBJECT, id.slot);
        self.put(off + N_GEN, id.generation);
        self.put(off + N_STATE, LIVE);
        self.put(o + O_NAME, n + 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
