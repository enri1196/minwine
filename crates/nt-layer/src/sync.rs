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
//! - **Cancellation** is per owner: set at process exit for every thread
//!   but the exiting one (D72). Cancelling dequeues the owner's waits under
//!   the lock, so no signaller can satisfy them afterwards; they end with
//!   [`SyncError::Cancelled`], and so do the owner's later waits.
//! - **Alerts** are a separate, one-shot channel per owner (ntsync's alert
//!   event; Task 07's APCs): an alertable wait that no object satisfies
//!   ends with [`SyncError::Alerted`], and an alert that finds no alertable
//!   wait stays pending for the next one (D243).
//! - **Readiness sources** ([`ReadySource`]) are runtime notifications
//!   (message queues, completion ports, exits, timers) as engine state: a
//!   generation and a notification sequence, signaled while a notification
//!   is unconsumed. A wait observes one without consuming it (D243).
//! - **Signal and wait** ([`WaitSpec::signal`]) signals its object and
//!   queues the wait in one step under the lock, so a wake it causes cannot
//!   be lost (D243).
//! - **Timeouts** are relative (monotonic clock) or absolute system time.
//! - **Completion ports** (D267) are engine objects too: a FIFO of packets,
//!   a LIFO stack of removers, a concurrency value and the number of
//!   *active* threads, those associated with the port that are not
//!   waiting. A thread's association, its waits elsewhere (which stop it
//!   counting and may release a remover), its exit and the port's close
//!   all change under the one engine lock, so no packet can be lost
//!   between a post and a remover. A plain wait on a port observes it
//!   (signalled while a packet is queued) and never takes a packet.
//!
//! [`SyncBackend`] is the object model as a trait. The engine is its one
//! implementation. The operations and error values follow ntsync's
//! interface (`<linux/ntsync.h>`); no kernel device is opened, at run time
//! or in tests (D69, D239).

use std::collections::{HashMap, HashSet, VecDeque};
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
    /// The waiter's owner was cancelled (process exit, D72).
    Cancelled,
    /// An alertable wait was alerted before an object satisfied it.
    Alerted,
    /// The completion port was closed (D267): a removal it ended, or a
    /// post to it.
    Abandoned,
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

/// What [`WaitSpec::signal`] does to its object: an event is set, a
/// semaphore released once, a mutex released once by the waiting owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    SetEvent,
    ReleaseSemaphore,
    UnlockMutex,
}

/// A wait with the options [`SyncBackend::wait`] leaves out.
#[derive(Clone, Copy, Debug)]
pub struct WaitSpec<'a> {
    pub objs: &'a [&'a SyncObject],
    pub all: bool,
    pub owner: u32,
    pub timeout: Timeout,
    /// An alert ends the wait with [`SyncError::Alerted`], unless an object
    /// satisfies it first; queued user APCs end it before any object is
    /// tried (D247).
    pub alertable: bool,
    /// Signalled under the engine lock in the same step that starts the
    /// wait. Its error ends the call before any wait.
    pub signal: Option<(&'a SyncObject, Signal)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Semaphore {
        count: u32,
        max: u32,
    },
    Mutex {
        owner: u32,
        count: u32,
        dead: bool,
    },
    Event {
        manual: bool,
        signaled: bool,
    },
    /// A [`ReadySource`]: signaled while `seq` is ahead of `consumed`, or
    /// for good once closed. A wait takes nothing from it.
    Ready {
        seq: u64,
        consumed: u64,
        closed: bool,
    },
    /// A completion port (D267): its state is [`Obj::port`]. Signalled
    /// while a packet is queued; a wait takes nothing from it.
    Port,
}

/// A completion packet (D267): the key, the `ApcContext` (an
/// `OVERLAPPED`), the status and the information, all full width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    pub key: u64,
    pub context: u64,
    pub status: u32,
    pub information: u64,
}

/// A completion port's queue (D267).
#[derive(Debug, Default)]
struct Port {
    /// FIFO.
    packets: VecDeque<Packet>,
    /// The most associated threads that may be active at once.
    concurrency: u32,
    /// Associated threads that are not waiting.
    active: u32,
    /// Waiting removers, the most recent last (released LIFO).
    waiters: Vec<u64>,
    /// Its last handle closed: no packet is queued or removed any more.
    closed: bool,
}

/// Most packets [`Engine::post`] queues on a port when it is bounded (user
/// packets, D267 item 6).
pub const MAX_USER_PACKETS: usize = 1 << 20;

/// What [`Engine::remove`] takes at most per call (D267 item 7).
pub const MAX_REMOVE: usize = nt_types::sync::io_completion::MAX_REMOVE;

/// A removal from a completion port (D267 item 7).
#[derive(Clone, Copy, Debug)]
pub struct RemoveSpec<'a> {
    pub port: &'a SyncObject,
    pub owner: u32,
    /// At most this many packets (1 for `NtRemoveIoCompletion`).
    pub max: usize,
    pub timeout: Timeout,
    pub alertable: bool,
}

/// A thread that stopped counting as active on its port while it blocks
/// outside the engine ([`Engine::begin_blocking`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocked {
    owner: u32,
    port: Option<u64>,
}

fn release(k: &mut Kind, n: u32) -> Result<u32, SyncError> {
    match k {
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
    }
}

fn unlock(k: &mut Kind, by: u32) -> Result<u32, SyncError> {
    match k {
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
    }
}

fn set(k: &mut Kind) -> Result<bool, SyncError> {
    match k {
        Kind::Event { signaled, .. } => Ok(std::mem::replace(signaled, true)),
        _ => Err(SyncError::Invalid),
    }
}

#[derive(Debug)]
struct Obj {
    kind: Kind,
    /// Waiter ids, in the order they queued.
    any: Vec<u64>,
    all: Vec<u64>,
    /// A completion port's queue (`Kind::Port`).
    port: Option<Box<Port>>,
}

#[derive(Debug)]
struct Waiter {
    objs: Vec<u64>,
    owner: u32,
    outcome: Arc<Outcome>,
    alertable: bool,
    /// The waiter sleeps on `outcome.cv` (it only polls the word while
    /// this is false, and then needs no wake).
    sleeping: bool,
    /// A removal from this port, of at most this many packets; it waits in
    /// the port's stack, not in an object's queue.
    remove: Option<(u64, usize)>,
    /// The port its owner stopped counting on when it began to wait: it
    /// counts again when the wait ends, unless a post already counted it.
    counted: Option<u64>,
}

/// How a wait ended, published by the thread that satisfied it, so that
/// the waiter can take it without the engine lock (D110).
#[derive(Debug, Default)]
struct Outcome {
    /// 0 while pending, else `DONE | abandoned << 32 | index`. Written only
    /// under the engine lock.
    word: AtomicU64,
    cv: Condvar,
    /// The packets a post gave a removal, written before the word.
    packets: Mutex<Vec<Packet>>,
}

impl Outcome {
    const DONE: u64 = 1 << 63;
    const ALERTED: u64 = 1 << 62;
    const CANCELLED: u64 = 1 << 61;
    const ABANDONED: u64 = 1 << 60;

    fn publish(&self, r: Result<Woken, SyncError>) {
        let w = match r {
            Ok(r) => Self::DONE | (r.abandoned as u64) << 32 | r.index as u64,
            Err(SyncError::Alerted) => Self::DONE | Self::ALERTED,
            Err(SyncError::Abandoned) => Self::DONE | Self::ABANDONED,
            Err(_) => Self::DONE | Self::CANCELLED,
        };
        self.word.store(w, Ordering::Release);
    }

    fn get(&self) -> Option<Result<Woken, SyncError>> {
        let w = self.word.load(Ordering::Acquire);
        if w & Self::DONE == 0 {
            return None;
        }
        Some(if w & Self::ALERTED != 0 {
            Err(SyncError::Alerted)
        } else if w & Self::ABANDONED != 0 {
            Err(SyncError::Abandoned)
        } else if w & Self::CANCELLED != 0 {
            Err(SyncError::Cancelled)
        } else {
            Ok(Woken { index: w as u32, abandoned: w & 1 << 32 != 0 })
        })
    }

    /// Poll for up to [`SPIN`]; the outcome if it came.
    fn spin(&self) -> Option<Result<Woken, SyncError>> {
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
    /// Owners with an alert no alertable wait has taken yet.
    alerts: HashSet<u32>,
    /// Owners with user APCs queued (D247): their alertable waits end
    /// before any object is tried.
    user_apcs: HashSet<u32>,
    /// The last [`ReadySource`] generation handed out; never reused.
    generation: u64,
    /// Each thread's completion port (D267): at most one.
    assoc: HashMap<u32, u64>,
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
        let Some(obj) = self.objs.get(&id) else { return false };
        match Some(obj.kind) {
            Some(Kind::Semaphore { count, .. }) => count > 0,
            Some(Kind::Mutex { owner: o, count, .. }) => (o == 0 || o == owner) && count < u32::MAX,
            Some(Kind::Event { signaled, .. }) => signaled,
            Some(Kind::Ready { seq, consumed, closed }) => seq != consumed || closed,
            Some(Kind::Port) => obj.port.as_ref().is_some_and(|p| !p.packets.is_empty()),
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
            // Observed, never consumed: its consumer drains it. A port's
            // packets go only to removals (D267 item 2).
            Kind::Ready { .. } | Kind::Port => false,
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
        if let Some((p, _)) = w.remove
            && let Some(port) = self.port_mut(p)
        {
            port.waiters.retain(|&x| x != wid);
        }
        // The wait is over: its owner runs, and counts on its port again.
        if let Some(p) = w.counted {
            self.reactivate(w.owner, p);
        }
        Some(w)
    }

    fn port_mut(&mut self, id: u64) -> Option<&mut Port> {
        self.objs.get_mut(&id).and_then(|o| o.port.as_deref_mut())
    }

    /// `owner` begins to wait: it stops counting as active on its port,
    /// which may release a remover there. The port, if it has one.
    fn deactivate(&mut self, owner: u32) -> Option<u64> {
        let p = *self.assoc.get(&owner)?;
        if let Some(port) = self.port_mut(p) {
            port.active = port.active.saturating_sub(1);
        }
        self.release_removers(p);
        Some(p)
    }

    /// `owner` runs again: it counts on port `p` if it is still associated
    /// with it (it may exceed the concurrency value for a while, D267).
    fn reactivate(&mut self, owner: u32, p: u64) {
        if self.assoc.get(&owner) == Some(&p)
            && let Some(port) = self.port_mut(p)
        {
            port.active += 1;
        }
    }

    /// Give queued packets to waiting removers, the most recent first,
    /// while the port's active threads are below its concurrency value.
    fn release_removers(&mut self, p: u64) {
        loop {
            let Some(port) = self.port_mut(p) else { return };
            if port.closed || port.packets.is_empty() || port.active >= port.concurrency {
                return;
            }
            let Some(wid) = port.waiters.pop() else { return };
            let max = self.waiters.get(&wid).and_then(|w| w.remove).map_or(1, |(_, m)| m);
            let Some(port) = self.port_mut(p) else { return };
            let n = max.clamp(1, MAX_REMOVE).min(port.packets.len());
            let packets: Vec<Packet> = port.packets.drain(..n).collect();
            // The released thread counts as active from now on; its own end
            // of the wait must not count it again.
            port.active += 1;
            if let Some(w) = self.waiters.get_mut(&wid) {
                w.counted = None;
                *w.outcome.packets.lock().unwrap_or_else(|e| e.into_inner()) = packets;
            }
            self.finish(wid, Ok(Woken { index: 0, abandoned: false }));
        }
    }

    /// Take up to `max` packets of port `p` for a running thread, if the
    /// port allows another active thread.
    fn take_packets(&mut self, p: u64, max: usize) -> Option<Vec<Packet>> {
        let port = self.port_mut(p)?;
        if port.packets.is_empty() || port.active >= port.concurrency {
            return None;
        }
        let n = max.clamp(1, MAX_REMOVE).min(port.packets.len());
        Some(port.packets.drain(..n).collect())
    }

    /// The waiter `wid` is done: it leaves every queue, and gets its
    /// outcome (and a wake, if it sleeps).
    fn finish(&mut self, wid: u64, result: Result<Woken, SyncError>) {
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
                self.finish(wid, Ok(r));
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
            self.finish(wid, Ok(Woken { index, abandoned }));
        }
    }

    fn kind_mut(&mut self, id: u64) -> Result<&mut Kind, SyncError> {
        self.objs.get_mut(&id).map(|o| &mut o.kind).ok_or(SyncError::Invalid)
    }

    /// End `owner`'s queued alertable waits with an alert, or leave the
    /// alert pending if it has none. True if a wait ended.
    fn alert(&mut self, owner: u32) -> bool {
        let ended: Vec<u64> =
            self.waiters.iter().filter(|(_, w)| w.owner == owner && w.alertable).map(|(&wid, _)| wid).collect();
        if ended.is_empty() {
            self.alerts.insert(owner);
            return false;
        }
        for wid in ended {
            self.finish(wid, Err(SyncError::Alerted));
        }
        true
    }

    /// End every queued wait of a cancelled owner: dequeued here, under the
    /// lock, no signaller can satisfy it any more.
    fn end_cancelled(&mut self) {
        let ended: Vec<u64> =
            self.waiters.iter().filter(|(_, w)| self.cancelled(w.owner)).map(|(&wid, _)| wid).collect();
        for wid in ended {
            self.finish(wid, Err(SyncError::Cancelled));
        }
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
        let port = matches!(kind, Kind::Port).then(Box::default);
        st.objs.insert(id, Obj { kind, any: Vec::new(), all: Vec::new(), port });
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

    /// Kill every mutex `owner` holds: `owner` (a thread) has exited. It
    /// also leaves its completion port (D267 item 8), which may release a
    /// remover there.
    pub fn abandon(&self, owner: u32) {
        let mut st = lock(&self.shared);
        if st.assoc.contains_key(&owner) {
            st.deactivate(owner);
            st.assoc.remove(&owner);
        }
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

    /// Cancel `owner`'s waits, now and later.
    pub fn cancel(&self, owner: u32) {
        let mut st = lock(&self.shared);
        st.cancelled.insert(owner);
        st.end_cancelled();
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
        st.end_cancelled();
    }

    /// Is `owner` cancelled?
    pub fn is_cancelled(&self, owner: u32) -> bool {
        lock(&self.shared).cancelled(owner)
    }

    /// Alert `owner`: its alertable waits that no object has satisfied end
    /// with [`SyncError::Alerted`]; if it has none, the alert stays pending
    /// for its next alertable wait. A non-alertable wait never sees it.
    /// True if a wait ended.
    pub fn alert(&self, owner: u32) -> bool {
        lock(&self.shared).alert(owner)
    }

    /// Take `owner`'s pending alert, if any (`NtTestAlert`'s counterpart).
    pub fn take_alert(&self, owner: u32) -> bool {
        lock(&self.shared).alerts.remove(&owner)
    }

    /// Mark whether `owner` has user APCs queued (D247). While it has, an
    /// alertable wait it starts ends with [`SyncError::Alerted`] before any
    /// object is tried, taking nothing. Marking also alerts `owner` in the
    /// same step, as [`alert`](Self::alert) does; true if that ended a
    /// queued wait. Clearing leaves the pending alert as it is.
    pub fn set_user_apcs(&self, owner: u32, queued: bool) -> bool {
        let mut st = lock(&self.shared);
        if !queued {
            st.user_apcs.remove(&owner);
            return false;
        }
        st.user_apcs.insert(owner);
        st.alert(owner)
    }

    /// Does `owner` have user APCs queued, as the NT layer last marked it?
    pub fn has_user_apcs(&self, owner: u32) -> bool {
        lock(&self.shared).user_apcs.contains(&owner)
    }

    /// The lowest index of `objs` a wait-any by `owner` would take now,
    /// without taking it: an auto-reset event stays set, a semaphore keeps
    /// its count.
    pub fn observe(&self, objs: &[&SyncObject], owner: u32) -> Result<Option<u32>, SyncError> {
        let ids = objs.iter().map(|o| self.id(o)).collect::<Result<Vec<u64>, _>>()?;
        let st = lock(&self.shared);
        Ok(ids.iter().position(|&id| st.signaled(id, owner)).map(|i| i as u32))
    }

    /// A new readiness source, not ready, with a fresh generation.
    pub fn ready_source(&self) -> ReadySource {
        let mut st = lock(&self.shared);
        st.generation += 1;
        let generation = st.generation;
        drop(st);
        let obj = self.create(Kind::Ready { seq: 0, consumed: 0, closed: false });
        ReadySource { obj, generation }
    }

    /// Threads waiting right now (for tests).
    pub fn waiters(&self) -> usize {
        lock(&self.shared).waiters.len()
    }

    /// Wait as `w` says. [`SyncBackend::wait`] is this with no alert and
    /// no signal.
    pub fn wait_with(&self, w: WaitSpec<'_>) -> Result<Woken, SyncError> {
        let WaitSpec { objs, all, owner, timeout, alertable, signal } = w;
        if objs.len() > MAX_WAIT_OBJECTS {
            return Err(SyncError::Invalid);
        }
        let ids = objs.iter().map(|o| self.id(o)).collect::<Result<Vec<u64>, _>>()?;
        if all && ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
            return Err(SyncError::Invalid);
        }
        let signal = signal.map(|(o, s)| self.id(o).map(|id| (id, s))).transpose()?;
        let deadline = Deadline::new(timeout);
        let mut st = lock(&self.shared);
        if st.cancelled(owner) {
            return Err(SyncError::Cancelled);
        }
        if let Some((id, s)) = signal {
            let k = st.kind_mut(id)?;
            match s {
                Signal::SetEvent => set(k).map(drop),
                Signal::ReleaseSemaphore => release(k, 1).map(drop),
                Signal::UnlockMutex if owner == 0 => Err(SyncError::Invalid),
                Signal::UnlockMutex => unlock(k, owner).map(drop),
            }?;
            st.wake(id);
        }
        // Queued user APCs win over a signalled object, which stays as it
        // is: Windows' order, observed natively (D247). The signal above
        // stays done.
        if alertable && st.user_apcs.contains(&owner) {
            st.alerts.remove(&owner);
            return Err(SyncError::Alerted);
        }
        if let Some(r) = st.try_acquire(&ids, all, owner) {
            return Ok(r);
        }
        // An object that satisfies the wait now wins over a pending alert
        // that is not a user APC (D243).
        if alertable && st.alerts.remove(&owner) {
            return Err(SyncError::Alerted);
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
        // A thread associated with a completion port stops counting as
        // active while it waits (D267 item 7).
        let counted = st.deactivate(owner);
        let waiter =
            Waiter { objs: ids, owner, outcome: outcome.clone(), alertable, sleeping: false, remove: None, counted };
        st.waiters.insert(wid, waiter);
        self.block(st, wid, &outcome, owner, deadline)
    }

    /// Sleep until waiter `wid` (queued under `st`) has its outcome, its
    /// owner is cancelled or its deadline passes.
    fn block<'a>(
        &'a self,
        mut st: MutexGuard<'a, State>,
        wid: u64,
        outcome: &Arc<Outcome>,
        owner: u32,
        deadline: Deadline,
    ) -> Result<Woken, SyncError> {
        if multiprocessor() {
            // Queued and visible to every signaller; poll before sleeping.
            // A satisfied waiter has been dequeued by its signaller.
            drop(st);
            if let Some(r) = outcome.spin() {
                return r;
            }
            st = lock(&self.shared);
        }
        loop {
            if let Some(r) = outcome.get() {
                return r;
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

    /// A new completion port (D267) with this concurrency value (at least
    /// 1: the caller maps 0 to the number of processors).
    pub fn create_port(&self, concurrency: u32) -> SyncObject {
        let o = self.create(Kind::Port);
        let id = o.0.id;
        if let Some(p) = lock(&self.shared).port_mut(id) {
            p.concurrency = concurrency.max(1);
        }
        o
    }

    /// Queue a packet on `port` (D267 items 5 and 6): a waiting remover gets
    /// it if the port allows another active thread, otherwise it waits in
    /// FIFO order. `bounded` refuses it (`Overflow`) once
    /// [`MAX_USER_PACKETS`] are queued. A closed port refuses it
    /// (`Abandoned`).
    pub fn post(&self, port: &SyncObject, packet: Packet, bounded: bool) -> Result<(), SyncError> {
        let id = self.id(port)?;
        let mut st = lock(&self.shared);
        let p = st.port_mut(id).ok_or(SyncError::Invalid)?;
        if p.closed {
            return Err(SyncError::Abandoned);
        }
        if bounded && p.packets.len() >= MAX_USER_PACKETS {
            return Err(SyncError::Overflow);
        }
        p.packets.push_back(packet);
        st.release_removers(id);
        // What is left wakes the waits that observe the port.
        st.wake(id);
        Ok(())
    }

    /// Remove packets as `r` says (D267 item 7): associate the caller with
    /// the port, take up to `r.max` packets FIFO if the port allows another
    /// active thread, else wait in its LIFO stack. `Timeout`, `Alerted`
    /// (alertable, user APCs queued or an alert), `Abandoned` (the port
    /// closed) or `Cancelled` (process exit) take none.
    pub fn remove(&self, r: RemoveSpec<'_>) -> Result<Vec<Packet>, SyncError> {
        let RemoveSpec { port, owner, max, timeout, alertable } = r;
        let id = self.id(port)?;
        let deadline = Deadline::new(timeout);
        let mut st = lock(&self.shared);
        if st.cancelled(owner) {
            return Err(SyncError::Cancelled);
        }
        match st.port_mut(id) {
            None => return Err(SyncError::Invalid),
            Some(p) if p.closed => return Err(SyncError::Abandoned),
            Some(_) => {}
        }
        // The caller stops counting where it counted: on another port it
        // leaves it (which may release a remover there); on this one it
        // only stops counting, and takes a packet itself below.
        match st.assoc.get(&owner).copied() {
            Some(q) if q != id => {
                st.deactivate(owner);
            }
            Some(_) => {
                if let Some(p) = st.port_mut(id) {
                    p.active = p.active.saturating_sub(1);
                }
            }
            None => {}
        }
        st.assoc.insert(owner, id);
        // Queued user APCs come first, as for waits (D247, D267 item 7).
        if alertable && st.user_apcs.contains(&owner) {
            st.alerts.remove(&owner);
            st.reactivate(owner, id);
            return Err(SyncError::Alerted);
        }
        if let Some(packets) = st.take_packets(id, max) {
            st.reactivate(owner, id);
            return Ok(packets);
        }
        if alertable && st.alerts.remove(&owner) {
            st.reactivate(owner, id);
            return Err(SyncError::Alerted);
        }
        if deadline.remaining().is_none() {
            st.reactivate(owner, id);
            return Err(SyncError::Timeout);
        }
        let wid = st.next_waiter;
        st.next_waiter += 1;
        let outcome = Arc::new(Outcome::default());
        let waiter = Waiter {
            objs: Vec::new(),
            owner,
            outcome: outcome.clone(),
            alertable,
            sleeping: false,
            remove: Some((id, max)),
            counted: Some(id),
        };
        st.waiters.insert(wid, waiter);
        if let Some(p) = st.port_mut(id) {
            p.waiters.push(wid);
        }
        self.block(st, wid, &outcome, owner, deadline)?;
        Ok(std::mem::take(&mut *outcome.packets.lock().unwrap_or_else(|e| e.into_inner())))
    }

    /// The port's last handle closed (D267 item 8): its removers end with
    /// `Abandoned`, its packets are discarded, no thread is associated
    /// with it any more, and later posts are refused.
    pub fn close_port(&self, port: &SyncObject) {
        let Ok(id) = self.id(port) else { return };
        let mut st = lock(&self.shared);
        let Some(p) = st.port_mut(id) else { return };
        p.closed = true;
        p.packets.clear();
        let removers = std::mem::take(&mut p.waiters);
        st.assoc.retain(|_, q| *q != id);
        for wid in removers {
            st.finish(wid, Err(SyncError::Abandoned));
        }
    }

    /// Packets queued on `port` (`NtQueryIoCompletion`'s `Depth`).
    pub fn port_depth(&self, port: &SyncObject) -> Result<usize, SyncError> {
        let id = self.id(port)?;
        lock(&self.shared).port_mut(id).map(|p| p.packets.len()).ok_or(SyncError::Invalid)
    }

    /// `(active threads, waiting removers)` of `port` (for tests).
    pub fn port_counts(&self, port: &SyncObject) -> Result<(u32, usize), SyncError> {
        let id = self.id(port)?;
        lock(&self.shared).port_mut(id).map(|p| (p.active, p.waiters.len())).ok_or(SyncError::Invalid)
    }

    /// `owner` is about to block outside the engine (a non-alertable delay):
    /// it stops counting as active on its port (D267 item 7), which may
    /// release a remover. [`end_blocking`](Self::end_blocking) counts it again.
    pub fn begin_blocking(&self, owner: u32) -> Blocked {
        Blocked { owner, port: lock(&self.shared).deactivate(owner) }
    }

    /// The thread of `b` runs again.
    pub fn end_blocking(&self, b: Blocked) {
        if let Some(p) = b.port {
            lock(&self.shared).reactivate(b.owner, p);
        }
    }
}

/// A runtime notification source as engine state (D243): a message queue,
/// a completion port's packets, a process or thread exit, a timer. The
/// producer [`notify`](Self::notify)s; the consumer observes the sequence,
/// drains what it covers and [`consume`](Self::consume)s up to it, so a
/// notification that races with the drain keeps the source ready. A wait
/// on [`object`](Self::object) never consumes it. The generation is unique
/// within the engine and never reused: it tells a recreated source from a
/// retired one (D234). Clones are the same source.
#[derive(Clone, Debug)]
pub struct ReadySource {
    obj: SyncObject,
    generation: u64,
}

/// A [`ReadySource`]'s state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Readiness {
    pub generation: u64,
    /// Notifications so far.
    pub seq: u64,
    /// Notifications the consumer has drained.
    pub consumed: u64,
    /// The producer is gone: ready for good.
    pub closed: bool,
}

impl Readiness {
    pub fn ready(&self) -> bool {
        self.seq != self.consumed || self.closed
    }
}

impl ReadySource {
    /// What a wait waits for. It is not an NT object: no handle reaches it
    /// unless its owning task gives it a Windows type (plan §4, waits).
    pub fn object(&self) -> &SyncObject {
        &self.obj
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Change the source's state under the engine lock, then wake what it
    /// satisfies.
    fn update<R>(&self, wake: bool, f: impl FnOnce(&mut u64, &mut u64, &mut bool) -> R) -> R {
        let id = self.obj.0.id;
        let mut st = lock(&self.obj.0.shared);
        let r = match st.kind_mut(id) {
            Ok(Kind::Ready { seq, consumed, closed }) => f(seq, consumed, closed),
            _ => unreachable!("a ready source is always Kind::Ready"),
        };
        if wake {
            st.wake(id);
        }
        r
    }

    /// The producer has something new: returns its sequence number. A
    /// closed source ignores it.
    pub fn notify(&self) -> u64 {
        self.update(true, |seq, _, closed| {
            if !*closed {
                *seq += 1;
            }
            *seq
        })
    }

    /// The state, without consuming anything.
    pub fn observe(&self) -> Readiness {
        let generation = self.generation;
        self.update(false, |&mut seq, &mut consumed, &mut closed| Readiness { generation, seq, consumed, closed })
    }

    /// The consumer drained every notification up to `seq` (from
    /// [`observe`](Self::observe) or [`notify`](Self::notify)); later ones
    /// keep the source ready. Returns whether it is still ready.
    pub fn consume(&self, upto: u64) -> bool {
        self.update(false, |seq, consumed, closed| {
            *consumed = (*consumed).max(upto.min(*seq));
            *seq != *consumed || *closed
        })
    }

    /// The producer is gone (a destroyed queue, a closed port): ready for
    /// good, so no waiter sleeps on it forever.
    pub fn close(&self) {
        self.update(true, |_, _, closed| *closed = true);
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
        self.modify(o, |k| release(k, n))
    }

    fn unlock_mutex(&self, o: &SyncObject, by: u32) -> Result<u32, SyncError> {
        if by == 0 {
            return Err(SyncError::Invalid);
        }
        self.modify(o, |k| unlock(k, by))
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
        self.modify(o, set)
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
        self.wait_with(WaitSpec { objs, all, owner, timeout, alertable: false, signal: None })
    }
}

#[cfg(test)]
mod tests;
