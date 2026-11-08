//! The sync engine (D69): Windows' semaphores, mutexes and events, and
//! waits for one or all of up to 64 of them, modelled one for one on the
//! object model of Linux's ntsync driver (`<linux/ntsync.h>`).
//!
//! - **Its own lock.** Every object's state and every waiter live behind
//!   the engine's one mutex, never the broker's. The broker resolves
//!   handles to [`SyncObject`]s under its own lock and releases it before a
//!   worker blocks here, so a wait never holds the broker lock. One lock
//!   over all objects makes a wait-all atomic by construction.
//! - **Waiters** are queued FIFO on each object they wait for, with their
//!   own condvar. When an object changes, the wait-all waiters queued on it
//!   are tried first, then its wait-any waiters in order, as ntsync does;
//!   a wait-all waiter takes all its objects in one step, only when every
//!   one is signaled for it.
//! - **Waking.** The thread that satisfies a waiter dequeues it and
//!   publishes its outcome in a word the waiter reads without the lock. On
//!   a multiprocessor a waiter polls that word for about 2 µs before it
//!   sleeps, and only a sleeping waiter is woken (D110).
//! - **Mutex owners** are the synthetic thread ids the slots carry (D65).
//!   [`Engine::abandon`] kills a dead thread's mutexes: the next owner gets
//!   `abandoned` (`STATUS_ABANDONED_WAIT_0 + i`).
//! - **Cancellation** is per owner, the counterpart of ntsync's alert: set
//!   at process exit for every thread but the exiting one, and for all of
//!   them when the guest child dies (D72). A cancelled owner's waits end at
//!   once with [`SyncError::Cancelled`], and so do its later ones.
//! - **Timeouts** are relative (monotonic clock) or absolute system time.
//!
//! [`SyncBackend`] is the object model as a trait. The engine is its one
//! implementation. The operations and error values follow ntsync's
//! interface (`<linux/ntsync.h>`); no kernel device is opened, at run time
//! or in tests (D69, D239).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Most objects one wait takes (`MAXIMUM_WAIT_OBJECTS`, ntsync's
/// `NTSYNC_MAX_WAIT_COUNT`).
pub const MAX_WAIT_OBJECTS: usize = 64;

/// Longest single sleep of a waiter: an absolute timeout is re-checked at
/// least this often, so a change of the system clock is noticed.
const MAX_SLEEP: Duration = Duration::from_millis(250);

/// How long a waiter polls its outcome before it sleeps, on a
/// multiprocessor: about what a sleep and wake-up cost (D110). Windows
/// does not spin on dispatcher objects; this is a bounded timing
/// difference only.
const SPIN: Duration = Duration::from_micros(2);

/// Why an operation failed, with ntsync's error for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncError {
    /// Bad arguments, or the wrong kind of object (`EINVAL`).
    Invalid,
    /// A semaphore past its maximum (`EOVERFLOW`).
    Overflow,
    /// A mutex the caller does not own (`EPERM`).
    NotOwner,
    /// The wait timed out (`ETIMEDOUT`).
    Timeout,
    /// The waiter's owner was cancelled (ntsync's alert).
    Cancelled,
}

/// A wait that succeeded: which object (for a wait-all, 0), and whether a
/// mutex it took was abandoned (`EOWNERDEAD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Woken {
    pub index: u32,
    pub abandoned: bool,
}

/// When a wait gives up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timeout {
    Infinite,
    /// From the start of the wait, on the monotonic clock.
    Relative(Duration),
    /// System time, in nanoseconds since the Unix epoch.
    Absolute(u64),
}

/// A mutex's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MutexState {
    /// 0 when nobody owns it.
    pub owner: u32,
    pub count: u32,
    /// Its owner died holding it, and nobody has taken it since.
    pub abandoned: bool,
}

/// The sync object model, following ntsync's interface (`<linux/ntsync.h>`).
pub trait SyncBackend {
    type Obj;
    /// A semaphore; `count` above `max` is `Invalid`.
    fn create_semaphore(&self, count: u32, max: u32) -> Result<Self::Obj, SyncError>;
    /// A mutex owned `count` times by `owner`; both or neither must be 0.
    fn create_mutex(&self, owner: u32, count: u32) -> Result<Self::Obj, SyncError>;
    fn create_event(&self, manual: bool, signaled: bool) -> Result<Self::Obj, SyncError>;
    /// Add `count`; returns the previous count.
    fn release_semaphore(&self, o: &Self::Obj, count: u32) -> Result<u32, SyncError>;
    /// Release once; returns the previous recursion count.
    fn unlock_mutex(&self, o: &Self::Obj, owner: u32) -> Result<u32, SyncError>;
    /// `owner` died holding the mutex.
    fn kill_mutex(&self, o: &Self::Obj, owner: u32) -> Result<(), SyncError>;
    /// The event operations return the previous state.
    fn set_event(&self, o: &Self::Obj) -> Result<bool, SyncError>;
    fn reset_event(&self, o: &Self::Obj) -> Result<bool, SyncError>;
    fn pulse_event(&self, o: &Self::Obj) -> Result<bool, SyncError>;
    /// `(count, max)`.
    fn read_semaphore(&self, o: &Self::Obj) -> Result<(u32, u32), SyncError>;
    fn read_mutex(&self, o: &Self::Obj) -> Result<MutexState, SyncError>;
    /// `(manual, signaled)`.
    fn read_event(&self, o: &Self::Obj) -> Result<(bool, bool), SyncError>;
    /// Wait for one (`all` false) or all of `objs` as `owner`.
    fn wait(&self, objs: &[&Self::Obj], all: bool, owner: u32, timeout: Timeout) -> Result<Woken, SyncError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Semaphore { count: u32, max: u32 },
    Mutex { owner: u32, count: u32, dead: bool },
    Event { manual: bool, signaled: bool },
}

#[derive(Debug)]
struct Obj {
    kind: Kind,
    /// Waiter ids, in the order they queued.
    any: Vec<u64>,
    all: Vec<u64>,
}

#[derive(Debug)]
struct Waiter {
    objs: Vec<u64>,
    owner: u32,
    outcome: Arc<Outcome>,
    /// The waiter sleeps on `outcome.cv` (it only polls the word while
    /// this is false, and then needs no wake).
    sleeping: bool,
}

/// How a wait ended, published by the thread that satisfied it, so that
/// the waiter can take it without the engine lock (D110).
#[derive(Debug, Default)]
struct Outcome {
    /// 0 while pending, else `DONE | abandoned << 32 | index`. Written only
    /// under the engine lock.
    word: AtomicU64,
    cv: Condvar,
}

impl Outcome {
    const DONE: u64 = 1 << 63;

    fn publish(&self, r: Woken) {
        self.word.store(Self::DONE | (r.abandoned as u64) << 32 | r.index as u64, Ordering::Release);
    }

    fn get(&self) -> Option<Woken> {
        let w = self.word.load(Ordering::Acquire);
        (w & Self::DONE != 0).then_some(Woken { index: w as u32, abandoned: w & 1 << 32 != 0 })
    }

    /// Poll for up to [`SPIN`]; the outcome if it came.
    fn spin(&self) -> Option<Woken> {
        let start = Instant::now();
        loop {
            for _ in 0..32 {
                if let Some(r) = self.get() {
                    return Some(r);
                }
                std::hint::spin_loop();
            }
            if start.elapsed() >= SPIN {
                return self.get();
            }
        }
    }
}

/// Is there more than one processor to spin on?
fn multiprocessor() -> bool {
    static MP: OnceLock<bool> = OnceLock::new();
    *MP.get_or_init(|| std::thread::available_parallelism().is_ok_and(|n| n.get() > 1))
}

#[derive(Debug, Default)]
struct State {
    objs: HashMap<u64, Obj>,
    waiters: HashMap<u64, Waiter>,
    next_obj: u64,
    next_waiter: u64,
    cancelled: HashSet<u32>,
    /// Every owner but the one named (if any) is cancelled.
    cancel_all: Option<Option<u32>>,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
}

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    // A panic under the lock is an NT-layer panic, which ends the guest (plan
    // §8, invariant 10); the state is only read on the way out.
    s.state.lock().unwrap_or_else(|p| p.into_inner())
}

/// The engine of one guest process. Clones share it.
#[derive(Clone, Debug, Default)]
pub struct Engine {
    shared: Arc<Shared>,
}

/// An object of an [`Engine`]. Clones are the same object; it goes away
/// with its last clone (its last handle, or the last wait on it).
#[derive(Clone, Debug)]
pub struct SyncObject(Arc<ObjRef>);

#[derive(Debug)]
struct ObjRef {
    id: u64,
    shared: Arc<Shared>,
}

impl Drop for ObjRef {
    fn drop(&mut self) {
        // No waiter can be queued: a wait holds a clone of every object it
        // waits for.
        lock(&self.shared).objs.remove(&self.id);
    }
}

impl PartialEq for SyncObject {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Eq for SyncObject {}

impl State {
    fn cancelled(&self, owner: u32) -> bool {
        self.cancelled.contains(&owner) || self.cancel_all.is_some_and(|except| except != Some(owner))
    }

    fn signaled(&self, id: u64, owner: u32) -> bool {
        match self.objs.get(&id).map(|o| o.kind) {
            Some(Kind::Semaphore { count, .. }) => count > 0,
            Some(Kind::Mutex { owner: o, count, .. }) => (o == 0 || o == owner) && count < u32::MAX,
            Some(Kind::Event { signaled, .. }) => signaled,
            None => false,
        }
    }

    /// Take one signaled object for `owner`; true if it was abandoned.
    fn acquire(&mut self, id: u64, owner: u32) -> bool {
        let Some(o) = self.objs.get_mut(&id) else { return false };
        match &mut o.kind {
            Kind::Semaphore { count, .. } => {
                *count -= 1;
                false
            }
            Kind::Mutex { owner: o, count, dead } => {
                *o = owner;
                *count += 1;
                std::mem::replace(dead, false)
            }
            Kind::Event { manual, signaled } => {
                if !*manual {
                    *signaled = false;
                }
                false
            }
        }
    }

    /// The result `objs` give `owner` right now, taking what it needs.
    fn try_acquire(&mut self, objs: &[u64], all: bool, owner: u32) -> Option<Woken> {
        if all {
            if !objs.iter().all(|&id| self.signaled(id, owner)) {
                return None;
            }
            let mut abandoned = false;
            for &id in objs {
                abandoned |= self.acquire(id, owner);
            }
            return Some(Woken { index: 0, abandoned });
        }
        let i = objs.iter().position(|&id| self.signaled(id, owner))?;
        let abandoned = self.acquire(objs[i], owner);
        Some(Woken { index: i as u32, abandoned })
    }

    fn dequeue(&mut self, wid: u64) -> Option<Waiter> {
        let w = self.waiters.remove(&wid)?;
        for id in &w.objs {
            if let Some(o) = self.objs.get_mut(id) {
                o.any.retain(|&x| x != wid);
                o.all.retain(|&x| x != wid);
            }
        }
        Some(w)
    }

    /// The waiter `wid` is satisfied: it leaves every queue, and gets its
    /// outcome (and a wake, if it sleeps).
    fn finish(&mut self, wid: u64, result: Woken) {
        if let Some(w) = self.dequeue(wid) {
            w.outcome.publish(result);
            if w.sleeping {
                w.outcome.cv.notify_one();
            }
        }
    }

    /// Object `id` changed: wake what it now satisfies, wait-all waiters
    /// first, then wait-any waiters in queue order.
    fn wake(&mut self, id: u64) {
        let Some(o) = self.objs.get(&id) else { return };
        for wid in o.all.clone() {
            let Some(w) = self.waiters.get(&wid) else { continue };
            let (objs, owner) = (w.objs.clone(), w.owner);
            if let Some(r) = self.try_acquire(&objs, true, owner) {
                self.finish(wid, r);
            }
        }
        let any = self.objs.get(&id).map(|o| o.any.clone()).unwrap_or_default();
        for wid in any {
            // A waiter that is gone was satisfied already.
            let Some(w) = self.waiters.get(&wid) else { continue };
            let owner = w.owner;
            if !self.signaled(id, owner) {
                // Only a mutex owned by someone else can skip a waiter and
                // still satisfy a later one.
                if matches!(self.objs.get(&id).map(|o| o.kind), Some(Kind::Mutex { .. })) {
                    continue;
                }
                break;
            }
            let index = w.objs.iter().position(|&x| x == id).unwrap_or(0) as u32;
            let abandoned = self.acquire(id, owner);
            self.finish(wid, Woken { index, abandoned });
        }
    }

    fn kind_mut(&mut self, id: u64) -> Result<&mut Kind, SyncError> {
        self.objs.get_mut(&id).map(|o| &mut o.kind).ok_or(SyncError::Invalid)
    }
}

impl Engine {
    pub fn new() -> Engine {
        Engine::default()
    }

    fn create(&self, kind: Kind) -> SyncObject {
        let mut st = lock(&self.shared);
        let id = st.next_obj;
        st.next_obj += 1;
        st.objs.insert(id, Obj { kind, any: Vec::new(), all: Vec::new() });
        drop(st);
        SyncObject(Arc::new(ObjRef { id, shared: self.shared.clone() }))
    }

    fn id(&self, o: &SyncObject) -> Result<u64, SyncError> {
        if Arc::ptr_eq(&o.0.shared, &self.shared) { Ok(o.0.id) } else { Err(SyncError::Invalid) }
    }

    /// Change object `o` with `f`, then wake what it satisfies.
    fn modify<R>(&self, o: &SyncObject, f: impl FnOnce(&mut Kind) -> Result<R, SyncError>) -> Result<R, SyncError> {
        let id = self.id(o)?;
        let mut st = lock(&self.shared);
        let r = f(st.kind_mut(id)?)?;
        st.wake(id);
        Ok(r)
    }

    fn read<R>(&self, o: &SyncObject, f: impl FnOnce(&Kind) -> Result<R, SyncError>) -> Result<R, SyncError> {
        let id = self.id(o)?;
        let mut st = lock(&self.shared);
        f(st.kind_mut(id)?)
    }

    /// Kill every mutex `owner` holds: `owner` (a thread) has exited.
    pub fn abandon(&self, owner: u32) {
        let mut st = lock(&self.shared);
        let mut killed: Vec<u64> = st
            .objs
            .iter()
            .filter(|(_, o)| matches!(o.kind, Kind::Mutex { owner: x, .. } if x == owner))
            .map(|(&id, _)| id)
            .collect();
        killed.sort_unstable();
        for id in killed {
            if let Ok(k) = st.kind_mut(id) {
                *k = Kind::Mutex { owner: 0, count: 0, dead: true };
            }
            st.wake(id);
        }
    }

    /// Wake every waiter of the owners `cancelled` selects.
    fn wake_cancelled(st: &State) {
        for w in st.waiters.values().filter(|w| st.cancelled(w.owner)) {
            w.outcome.cv.notify_one();
        }
    }

    /// Cancel `owner`'s waits, now and later.
    pub fn cancel(&self, owner: u32) {
        let mut st = lock(&self.shared);
        st.cancelled.insert(owner);
        Self::wake_cancelled(&st);
    }

    /// Cancel every owner's waits but `except`'s (process exit, D72), or
    /// everyone's.
    pub fn cancel_all(&self, except: Option<u32>) {
        let mut st = lock(&self.shared);
        st.cancel_all = Some(match st.cancel_all {
            // Once everyone is cancelled, nobody is spared again.
            Some(None) => None,
            _ => except,
        });
        Self::wake_cancelled(&st);
    }

    /// Is `owner` cancelled?
    pub fn is_cancelled(&self, owner: u32) -> bool {
        lock(&self.shared).cancelled(owner)
    }

    /// Threads waiting right now (for tests).
    pub fn waiters(&self) -> usize {
        lock(&self.shared).waiters.len()
    }
}

/// The deadline of a timeout, for the loop below.
#[derive(Clone, Copy)]
enum Deadline {
    Never,
    At(Instant),
    System(u64),
}

impl Deadline {
    fn new(t: Timeout) -> Deadline {
        match t {
            Timeout::Infinite => Deadline::Never,
            Timeout::Relative(d) => Instant::now().checked_add(d).map_or(Deadline::Never, Deadline::At),
            Timeout::Absolute(ns) => Deadline::System(ns),
        }
    }

    /// How long to sleep now; `None` once it has passed.
    fn remaining(self) -> Option<Duration> {
        match self {
            Deadline::Never => Some(MAX_SLEEP),
            Deadline::At(t) => t.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()),
            Deadline::System(ns) => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
                ns.checked_sub(now).filter(|&d| d > 0).map(|d| Duration::from_nanos(d).min(MAX_SLEEP))
            }
        }
    }
}

impl SyncBackend for Engine {
    type Obj = SyncObject;

    fn create_semaphore(&self, count: u32, max: u32) -> Result<SyncObject, SyncError> {
        if count > max {
            return Err(SyncError::Invalid);
        }
        Ok(self.create(Kind::Semaphore { count, max }))
    }

    fn create_mutex(&self, owner: u32, count: u32) -> Result<SyncObject, SyncError> {
        if (owner == 0) != (count == 0) {
            return Err(SyncError::Invalid);
        }
        Ok(self.create(Kind::Mutex { owner, count, dead: false }))
    }

    fn create_event(&self, manual: bool, signaled: bool) -> Result<SyncObject, SyncError> {
        Ok(self.create(Kind::Event { manual, signaled }))
    }

    fn release_semaphore(&self, o: &SyncObject, n: u32) -> Result<u32, SyncError> {
        self.modify(o, |k| match k {
            Kind::Semaphore { count, max } => {
                let prev = *count;
                match count.checked_add(n) {
                    Some(c) if c <= *max => {
                        *count = c;
                        Ok(prev)
                    }
                    _ => Err(SyncError::Overflow),
                }
            }
            _ => Err(SyncError::Invalid),
        })
    }

    fn unlock_mutex(&self, o: &SyncObject, by: u32) -> Result<u32, SyncError> {
        if by == 0 {
            return Err(SyncError::Invalid);
        }
        self.modify(o, |k| match k {
            Kind::Mutex { owner, count, .. } => {
                if *owner != by {
                    return Err(SyncError::NotOwner);
                }
                let prev = *count;
                *count -= 1;
                if *count == 0 {
                    *owner = 0;
                }
                Ok(prev)
            }
            _ => Err(SyncError::Invalid),
        })
    }

    fn kill_mutex(&self, o: &SyncObject, by: u32) -> Result<(), SyncError> {
        if by == 0 {
            return Err(SyncError::Invalid);
        }
        self.modify(o, |k| match k {
            Kind::Mutex { owner, count, dead } => {
                if *owner != by {
                    return Err(SyncError::NotOwner);
                }
                (*owner, *count, *dead) = (0, 0, true);
                Ok(())
            }
            _ => Err(SyncError::Invalid),
        })
    }

    fn set_event(&self, o: &SyncObject) -> Result<bool, SyncError> {
        self.modify(o, |k| match k {
            Kind::Event { signaled, .. } => Ok(std::mem::replace(signaled, true)),
            _ => Err(SyncError::Invalid),
        })
    }

    fn reset_event(&self, o: &SyncObject) -> Result<bool, SyncError> {
        let id = self.id(o)?;
        let mut st = lock(&self.shared);
        match st.kind_mut(id)? {
            Kind::Event { signaled, .. } => Ok(std::mem::replace(signaled, false)),
            _ => Err(SyncError::Invalid),
        }
    }

    fn pulse_event(&self, o: &SyncObject) -> Result<bool, SyncError> {
        let id = self.id(o)?;
        let mut st = lock(&self.shared);
        let prev = match st.kind_mut(id)? {
            Kind::Event { signaled, .. } => std::mem::replace(signaled, true),
            _ => return Err(SyncError::Invalid),
        };
        st.wake(id);
        if let Ok(Kind::Event { signaled, .. }) = st.kind_mut(id) {
            *signaled = false;
        }
        Ok(prev)
    }

    fn read_semaphore(&self, o: &SyncObject) -> Result<(u32, u32), SyncError> {
        self.read(o, |k| match *k {
            Kind::Semaphore { count, max } => Ok((count, max)),
            _ => Err(SyncError::Invalid),
        })
    }

    fn read_mutex(&self, o: &SyncObject) -> Result<MutexState, SyncError> {
        self.read(o, |k| match *k {
            Kind::Mutex { owner, count, dead } => Ok(MutexState { owner, count, abandoned: dead }),
            _ => Err(SyncError::Invalid),
        })
    }

    fn read_event(&self, o: &SyncObject) -> Result<(bool, bool), SyncError> {
        self.read(o, |k| match *k {
            Kind::Event { manual, signaled } => Ok((manual, signaled)),
            _ => Err(SyncError::Invalid),
        })
    }

    fn wait(&self, objs: &[&SyncObject], all: bool, owner: u32, timeout: Timeout) -> Result<Woken, SyncError> {
        if objs.len() > MAX_WAIT_OBJECTS {
            return Err(SyncError::Invalid);
        }
        let ids = objs.iter().map(|o| self.id(o)).collect::<Result<Vec<u64>, _>>()?;
        if all && ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
            return Err(SyncError::Invalid);
        }
        let deadline = Deadline::new(timeout);
        let mut st = lock(&self.shared);
        if st.cancelled(owner) {
            return Err(SyncError::Cancelled);
        }
        if let Some(r) = st.try_acquire(&ids, all, owner) {
            return Ok(r);
        }
        if deadline.remaining().is_none() {
            return Err(SyncError::Timeout);
        }
        let wid = st.next_waiter;
        st.next_waiter += 1;
        let outcome = Arc::new(Outcome::default());
        for id in &ids {
            if let Some(o) = st.objs.get_mut(id) {
                if all { o.all.push(wid) } else { o.any.push(wid) }
            }
        }
        st.waiters.insert(wid, Waiter { objs: ids, owner, outcome: outcome.clone(), sleeping: false });
        if multiprocessor() {
            // Queued and visible to every signaller; poll before sleeping.
            // A satisfied waiter has been dequeued by its signaller.
            drop(st);
            if let Some(r) = outcome.spin() {
                return Ok(r);
            }
            st = lock(&self.shared);
        }
        loop {
            if let Some(r) = outcome.get() {
                return Ok(r);
            }
            if st.cancelled(owner) {
                st.dequeue(wid);
                return Err(SyncError::Cancelled);
            }
            let Some(sleep) = deadline.remaining() else {
                st.dequeue(wid);
                return Err(SyncError::Timeout);
            };
            if let Some(w) = st.waiters.get_mut(&wid) {
                w.sleeping = true;
            }
            st = outcome.cv.wait_timeout(st, sleep).map_or_else(|p| p.into_inner().0, |(g, _)| g);
            if let Some(w) = st.waiters.get_mut(&wid) {
                w.sleeping = false;
            }
        }
    }
}

#[cfg(test)]
mod tests;
