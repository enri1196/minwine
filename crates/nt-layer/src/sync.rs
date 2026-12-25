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
//! - **Family objects** (D272): an object exported to a child process is
//!   *promoted*: its state moves into the family arena ([`crate::family`])
//!   and the engine keeps a proxy (`Kind::Shared`). Every operation on a
//!   proxy runs under the arena lock. A wait that involves one runs on the
//!   family path: the waiter holds the arena lock, then the engine lock,
//!   tests and takes its objects itself, and otherwise registers to be
//!   *poked* (a shared futex word) by any change of its objects, local or
//!   family. The arena lock always comes before the engine lock. A process
//!   with no family never takes the family path.
//!
//! - **Fast objects** (D421): a process-local event or semaphore made with
//!   [`Engine::create_event_fast`] or [`Engine::create_semaphore_fast`]
//!   keeps its state in a word of the fast-sync arena ([`crate::fastsync`]),
//!   which guest code changes with a CAS while the word is not *pinned*.
//!   Every engine operation on such an object pins it first
//!   ([`State::pin`]: an atomic OR of `WAITERS`, then the state is read
//!   from the word into the object's [`Kind`]) and gives it back after
//!   ([`State::unpin`]: the state is written back and `WAITERS` cleared),
//!   unless a waiter is queued on it: a queued waiter keeps it pinned, so
//!   the guest cannot change what the engine decides on. While an object is
//!   pinned its `Kind` is the state; while it is not, the word is.
//!
//! [`SyncBackend`] is the object model as a trait. The engine is its one
//! implementation. The operations and error values follow ntsync's
//! interface (`<linux/ntsync.h>`); no kernel device is opened, at run time
//! or in tests (D69, D239).

use std::collections::VecDeque;

use crate::idhash::{IdMap as HashMap, IdSet as HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};

use crate::family::{Family, ObjId, ObjState};
use crate::fastsync::{Arena, Slot};
use nt_types::fastsync as fs;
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
/// difference only. Family waits poll as long since D600;
/// [`Engine::wait_spinning`] takes another budget.
pub const SPIN: Duration = Duration::from_micros(2);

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
    /// A family wait found no free waiter slot (D272).
    Resources,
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
    /// A proxy of a family object (D272): its state is in the arena.
    Shared(ObjId),
}

/// A family object's state as an engine kind, and back.
fn kind_of(s: ObjState) -> Kind {
    match s {
        ObjState::Semaphore { count, max } => Kind::Semaphore { count, max },
        ObjState::Mutex { owner, count, dead } => Kind::Mutex { owner, count, dead },
        ObjState::Event { manual, signaled } => Kind::Event { manual, signaled },
        // Never an engine object's state: a family port lives in the arena.
        ObjState::Port { .. } => Kind::Port,
    }
}

fn state_of(k: Kind) -> Option<ObjState> {
    match k {
        Kind::Semaphore { count, max } => Some(ObjState::Semaphore { count, max }),
        Kind::Mutex { owner, count, dead } => Some(ObjState::Mutex { owner, count, dead }),
        Kind::Event { manual, signaled } => Some(ObjState::Event { manual, signaled }),
        Kind::Ready { .. } | Kind::Port | Kind::Shared(_) => None,
    }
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
    /// How many packets left the queue: the oldest one's number is one more.
    gone: u64,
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

/// A signal-and-wait signal applied to an object's state.
fn signal_kind(k: &mut Kind, s: Signal, owner: u32) -> Result<(), SyncError> {
    match s {
        Signal::SetEvent => set(k).map(drop),
        Signal::ReleaseSemaphore => release(k, 1).map(drop),
        Signal::UnlockMutex if owner == 0 => Err(SyncError::Invalid),
        Signal::UnlockMutex => unlock(k, owner).map(drop),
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
    /// Its fast-sync slot (D421), until it is promoted.
    fast: Option<Slot>,
    /// The engine has its word pinned (`WAITERS` set): its `kind` is the
    /// state, not the word.
    pinned: bool,
    /// Engine operations in progress on it (under the lock).
    holds: u32,
}

impl Obj {
    fn new(kind: Kind, port: Option<Box<Port>>, fast: Option<Slot>) -> Obj {
        Obj { kind, any: Vec::new(), all: Vec::new(), port, fast, pinned: false, holds: 0 }
    }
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
    /// A family waiter (D272): poked through its arena slot, never satisfied
    /// by a signaller here.
    poke: Option<(Arc<Family>, u32)>,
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
    /// When the signaller woke the sleeping waiter ([`clock_ns`]; 0: it did
    /// not), for the measure of what a wake-up costs (D601).
    woken_at: AtomicU64,
}

/// What waking a sleeping waiter costs on this host, as the woken waiters
/// measure it (D601): a moving average in nanoseconds, 0 before the first.
static WAKE_NS: AtomicU64 = AtomicU64::new(0);

/// The longest wake-up a sample counts: a longer one is a host too busy to
/// run the waiter, not the cost to learn (D601).
const WAKE_SAMPLE_MAX_NS: u64 = 200_000;

/// Nanoseconds on a clock all threads share.
fn clock_ns() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// A woken waiter's measure: from its signaller's wake to its return.
fn note_wake(sample_ns: u64) {
    let sample = sample_ns.clamp(1, WAKE_SAMPLE_MAX_NS);
    let average = |old: u64| Some(if old == 0 { sample } else { old - old / 8 + sample / 8 });
    let _ = WAKE_NS.try_update(Ordering::Relaxed, Ordering::Relaxed, average);
}

/// What waking a sleeping waiter costs on this host, measured by the waits
/// that slept (D601); `None` before any did. A poll longer than a few of
/// these saves less than it burns.
pub fn wake_cost() -> Option<Duration> {
    match WAKE_NS.load(Ordering::Relaxed) {
        0 => None,
        ns => Some(Duration::from_nanos(ns)),
    }
}

impl Outcome {
    const DONE: u64 = 1 << 63;
    const ALERTED: u64 = 1 << 62;
    const CANCELLED: u64 = 1 << 61;
    const ABANDONED: u64 = 1 << 60;
    /// The wait starts again (an object it waits on was promoted, D272).
    const RETRY: u64 = 1 << 59;

    fn publish_retry(&self) {
        self.word.store(Self::DONE | Self::RETRY, Ordering::Release);
    }

    /// How the wait ended, if it did.
    fn ended(&self) -> Option<Ended> {
        Self::decode(self.word.load(Ordering::Acquire))
    }

    fn publish(&self, r: Result<Woken, SyncError>) {
        let w = match r {
            Ok(r) => Self::DONE | (r.abandoned as u64) << 32 | r.index as u64,
            Err(SyncError::Alerted) => Self::DONE | Self::ALERTED,
            Err(SyncError::Abandoned) => Self::DONE | Self::ABANDONED,
            Err(_) => Self::DONE | Self::CANCELLED,
        };
        self.word.store(w, Ordering::Release);
    }

    fn decode(w: u64) -> Option<Ended> {
        if w & Self::DONE == 0 {
            return None;
        }
        if w & Self::RETRY != 0 {
            return Some(Ended::Retry);
        }
        Some(Ended::Done(if w & Self::ALERTED != 0 {
            Err(SyncError::Alerted)
        } else if w & Self::ABANDONED != 0 {
            Err(SyncError::Abandoned)
        } else if w & Self::CANCELLED != 0 {
            Err(SyncError::Cancelled)
        } else {
            Ok(Woken { index: w as u32, abandoned: w & 1 << 32 != 0 })
        }))
    }

    /// An outcome for a new wait: the calling thread's spare when nothing
    /// else holds it any more (the signaller that published into it last
    /// may still), reset; else a new one. Called without the engine lock.
    fn take_spare() -> Arc<Outcome> {
        if let Some(mut a) = SPARE_OUTCOME.with(std::cell::Cell::take)
            && let Some(o) = Arc::get_mut(&mut a)
        {
            *o.word.get_mut() = 0;
            *o.woken_at.get_mut() = 0;
            o.packets.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
            return a;
        }
        Arc::new(Outcome::default())
    }

    /// Keep `a` as the calling thread's spare.
    fn keep_spare(a: Arc<Outcome>) {
        SPARE_OUTCOME.with(|s| s.set(Some(a)));
    }

    /// Poll for up to `budget`; the outcome if it came.
    fn spin(&self, budget: Duration) -> Option<Ended> {
        let start = Instant::now();
        loop {
            for _ in 0..32 {
                if let Some(r) = self.ended() {
                    return Some(r);
                }
                std::hint::spin_loop();
            }
            if start.elapsed() >= budget {
                return self.ended();
            }
        }
    }
}

thread_local! {
    /// Each thread's outcome between its waits ([`Outcome::take_spare`]):
    /// a blocking wait allocates nothing under the engine lock (D323).
    static SPARE_OUTCOME: std::cell::Cell<Option<Arc<Outcome>>> = const { std::cell::Cell::new(None) };
}

/// How a queued wait ended.
#[derive(Debug)]
enum Ended {
    Done(Result<Woken, SyncError>),
    /// Start again: an object changed into a family proxy (D272).
    Retry,
}

/// The processors this process may use, at least 1: the host is asked once
/// (its answer reads the affinity mask and every level of the cgroup's CPU
/// quota, D1070).
pub fn host_processors() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// Is there more than one processor to spin on?
pub fn multiprocessor() -> bool {
    host_processors() > 1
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
    /// The proxy of each family object this process holds (D272): its local
    /// id, so that one family object has one proxy.
    proxies: HashMap<ObjId, (u64, Weak<ObjRef>)>,
    /// The family arena (D272), for the atomic active counts of family
    /// ports (D277).
    family: Option<Arc<Family>>,
    /// This member's association entry per family port proxy (D277).
    port_entries: HashMap<u64, u32>,
    /// The fast-sync arena (D421), once the NT layer has one.
    arena: Option<Arc<Arena>>,
    /// Suspended owners (D1106), each with the port it gave its active slot
    /// of up; `None` if it had none, or counts there no more anyway (it
    /// waits, or blocks outside the engine).
    suspended: HashMap<u32, Option<u64>>,
    /// Owners between [`Engine::begin_blocking`] and
    /// [`Engine::end_blocking`] that gave up a slot.
    blocking: HashSet<u32>,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    /// The family arena, once this process has one (D272). On its own
    /// cache line: every wait reads it, and the lock beside it is the
    /// engine's most contended line.
    family: Padded<OnceLock<Arc<Family>>>,
    /// The fast-sync arena (D421): objects made with the `_fast` calls
    /// get slots in it once it is set.
    fast: OnceLock<Arc<Arena>>,
    /// A suspended owner was resumed, or cancelled.
    resumed: Condvar,
}

/// A value alone on its cache lines (two, for the adjacent-line prefetcher).
#[derive(Debug, Default)]
#[repr(align(128))]
struct Padded<T>(T);

impl<T> std::ops::Deref for Padded<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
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
    /// The family object this is the proxy of, once promoted or imported.
    family: OnceLock<ObjId>,
    /// Its fast-sync slot (D421): fixed for its life, freed with it. Its
    /// word is `SLOW` once the object is promoted.
    fast: Option<Slot>,
}

impl Drop for ObjRef {
    fn drop(&mut self) {
        // No waiter can be queued: a wait holds a clone of every object it
        // waits for.
        let (Some(&fid), Some(fam)) = (self.family.get(), self.shared.family.get()) else {
            lock(&self.shared).objs.remove(&self.id);
            self.free_slot();
            return;
        };
        // The arena lock first (D272). A newer proxy of the same object (an
        // import racing with this drop) keeps the member's reference.
        let g = fam.lock();
        let mut st = lock(&self.shared);
        st.objs.remove(&self.id);
        if st.proxies.get(&fid).is_some_and(|&(id, _)| id == self.id) {
            st.proxies.remove(&fid);
            drop(st);
            fam.release_with(&g, fid);
        }
        drop(g);
        self.free_slot();
    }
}

impl ObjRef {
    /// Give the fast-sync slot back (D421): no handle names the object any
    /// more and no waiter holds it, so only a stale guest entry can still
    /// reach the word, and its CAS fails from now on.
    fn free_slot(&self) {
        if let (Some(slot), Some(arena)) = (self.fast, self.shared.fast.get()) {
            arena.free(slot);
        }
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
        debug_assert!(obj.fast.is_none() || obj.pinned, "a fast object read unpinned (D421)");
        match Some(obj.kind) {
            Some(Kind::Semaphore { count, .. }) => count > 0,
            Some(Kind::Mutex { owner: o, count, .. }) => (o == 0 || o == owner) && count < u32::MAX,
            Some(Kind::Event { signaled, .. }) => signaled,
            Some(Kind::Ready { seq, consumed, closed }) => seq != consumed || closed,
            Some(Kind::Port) => obj.port.as_ref().is_some_and(|p| !p.packets.is_empty()),
            Some(Kind::Shared(_)) | None => false,
        }
    }

    /// Take one signaled object for `owner`; true if it was abandoned.
    fn acquire(&mut self, id: u64, owner: u32) -> bool {
        let Some(o) = self.objs.get_mut(&id) else { return false };
        debug_assert!(o.fast.is_none() || o.pinned, "a fast object changed unpinned (D421)");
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
            Kind::Ready { .. } | Kind::Port | Kind::Shared(_) => false,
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

    /// Pin fast object `id` for an engine operation (D421): from the atomic
    /// OR of `WAITERS` on, no guest CAS can change its word, and its state
    /// is read from the word into its `kind`. Each pin is matched by an
    /// [`unpin`](Self::unpin) before the engine lock is released. Not a
    /// fast object: nothing.
    fn pin(&mut self, id: u64) {
        let Some(arena) = &self.arena else { return };
        let Some(o) = self.objs.get_mut(&id) else { return };
        let Some(slot) = o.fast else { return };
        o.holds += 1;
        if o.pinned {
            return;
        }
        let prev = arena.word(slot.index).fetch_or(fs::WAITERS, Ordering::SeqCst);
        o.pinned = true;
        // The word is guest-writable: whatever it holds is a state the
        // engine can live with.
        let s = fs::state_of(prev);
        match &mut o.kind {
            Kind::Event { signaled, .. } => *signaled = s != 0,
            Kind::Semaphore { count, max } => *count = s.min(*max),
            _ => {}
        }
    }

    /// End a [`pin`](Self::pin).
    fn unpin(&mut self, id: u64) {
        if let Some(o) = self.objs.get_mut(&id)
            && o.fast.is_some()
        {
            o.holds = o.holds.saturating_sub(1);
        }
        self.release_pin(id);
    }

    /// Give fast object `id` back to the guest if nothing keeps it pinned:
    /// no operation in progress and no waiter queued. Its state is written
    /// back with `WAITERS` clear, in one store: the engine is the word's
    /// only writer while it is pinned.
    fn release_pin(&mut self, id: u64) {
        let Some(arena) = &self.arena else { return };
        let Some(o) = self.objs.get_mut(&id) else { return };
        let Some(slot) = o.fast else { return };
        if !o.pinned || o.holds > 0 || !o.any.is_empty() || !o.all.is_empty() {
            return;
        }
        let s = match o.kind {
            Kind::Event { signaled, .. } => signaled as u32,
            Kind::Semaphore { count, .. } => count,
            _ => return,
        };
        arena.word(slot.index).store(fs::word(slot.tag, s), Ordering::SeqCst);
        o.pinned = false;
    }

    fn dequeue(&mut self, wid: u64) -> Option<Waiter> {
        let w = self.waiters.remove(&wid)?;
        for id in &w.objs {
            if let Some(o) = self.objs.get_mut(id) {
                o.any.retain(|&x| x != wid);
                o.all.retain(|&x| x != wid);
            }
            // Its last waiter gone, a fast object goes back to the guest.
            self.release_pin(*id);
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
        // A suspended owner has given its slot up already.
        if let Some(slot) = self.suspended.get_mut(&owner) {
            return slot.take();
        }
        // A family port: atomic counts in the arena, no arena lock (D277).
        if let (Some(&e), Some(fam)) = (self.port_entries.get(&p), &self.family) {
            fam.active_add(e, -1);
            return Some(p);
        }
        if let Some(port) = self.port_mut(p) {
            port.active = port.active.saturating_sub(1);
        }
        self.release_removers(p);
        Some(p)
    }

    /// `owner` runs again: it counts on port `p` if it is still associated
    /// with it (it may exceed the concurrency value for a while, D267).
    fn reactivate(&mut self, owner: u32, p: u64) {
        // A suspended owner counts again when it is resumed.
        if let Some(slot) = self.suspended.get_mut(&owner) {
            *slot = Some(p);
            return;
        }
        if self.assoc.get(&owner) == Some(&p)
            && let (Some(&e), Some(fam)) = (self.port_entries.get(&p), &self.family)
        {
            fam.active_add(e, 1);
            return;
        }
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
            port.gone += n as u64;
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
        port.gone += n as u64;
        Some(port.packets.drain(..n).collect())
    }

    /// The waiter `wid` is done: it leaves every queue, and gets its
    /// outcome (and a wake, if it sleeps).
    fn finish(&mut self, wid: u64, result: Result<Woken, SyncError>) {
        if let Some(w) = self.dequeue(wid) {
            w.outcome.publish(result);
            if w.sleeping {
                // The waiter measures its wake-up from here (D601).
                w.outcome.woken_at.store(clock_ns(), Ordering::Relaxed);
                w.outcome.cv.notify_one();
            }
            if let Some((fam, slot)) = &w.poke {
                fam.poke(*slot);
            }
        }
    }

    /// End waiter `wid` with a retry: it starts its wait again.
    fn finish_retry(&mut self, wid: u64) {
        if let Some(w) = self.dequeue(wid) {
            w.outcome.publish_retry();
            if w.sleeping {
                w.outcome.cv.notify_one();
            }
            if let Some((fam, slot)) = &w.poke {
                fam.poke(*slot);
            }
        }
    }

    /// Poke `w` if it is a family waiter (it takes what it needs itself,
    /// D272). True if it was one.
    fn poked(w: &Waiter) -> bool {
        match &w.poke {
            Some((fam, slot)) => {
                fam.poke(*slot);
                true
            }
            None => false,
        }
    }

    /// Object `id` changed: wake what it now satisfies, wait-all waiters
    /// first, then wait-any waiters in queue order.
    fn wake(&mut self, id: u64) {
        let Some(o) = self.objs.get(&id) else { return };
        for wid in o.all.clone() {
            let Some(w) = self.waiters.get(&wid) else { continue };
            if Self::poked(w) {
                continue;
            }
            let (objs, owner) = (w.objs.clone(), w.owner);
            if let Some(r) = self.try_acquire(&objs, true, owner) {
                self.finish(wid, Ok(r));
            }
        }
        let any = self.objs.get(&id).map(|o| o.any.clone()).unwrap_or_default();
        for wid in any {
            // A waiter that is gone was satisfied already. A family waiter is
            // only poked, as if it were not queued here (D272).
            let Some(w) = self.waiters.get(&wid) else { continue };
            if Self::poked(w) {
                continue;
            }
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

    /// Apply a signal-and-wait signal to object `id` for `owner`.
    fn apply_signal(&mut self, id: u64, s: Signal, owner: u32) -> Result<(), SyncError> {
        signal_kind(self.kind_mut(id)?, s, owner)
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
        self.create_with(kind, None)
    }

    fn create_with(&self, kind: Kind, fast: Option<Slot>) -> SyncObject {
        let mut st = lock(&self.shared);
        let id = st.next_obj;
        st.next_obj += 1;
        let port = matches!(kind, Kind::Port).then(Box::default);
        st.objs.insert(id, Obj::new(kind, port, fast));
        drop(st);
        SyncObject(Arc::new(ObjRef { id, shared: self.shared.clone(), family: OnceLock::new(), fast }))
    }

    /// Use `arena` for fast objects from now on (D421). Once only; a second
    /// call is refused.
    pub fn set_fast_arena(&self, arena: Arc<Arena>) -> Result<(), SyncError> {
        self.shared.fast.set(arena.clone()).map_err(|_| SyncError::Invalid)?;
        lock(&self.shared).arena = Some(arena);
        Ok(())
    }

    /// The fast-sync arena, if the engine has one.
    pub fn fast_arena(&self) -> Option<&Arc<Arena>> {
        self.shared.fast.get()
    }

    /// An event the guest can set, reset and wait for without a gateway call
    /// while no waiter is queued on it (D421); an ordinary one without an
    /// arena or a free slot.
    pub fn create_event_fast(&self, manual: bool, signaled: bool) -> SyncObject {
        let kind = if manual { fs::Kind::ManualEvent } else { fs::Kind::AutoEvent };
        let slot = self.shared.fast.get().and_then(|a| a.alloc(kind, signaled as u32, 0));
        self.create_with(Kind::Event { manual, signaled }, slot)
    }

    /// A semaphore as [`create_event_fast`](Self::create_event_fast) makes
    /// events; `count` above `max` is `Invalid`.
    pub fn create_semaphore_fast(&self, count: u32, max: u32) -> Result<SyncObject, SyncError> {
        if count > max {
            return Err(SyncError::Invalid);
        }
        let slot = self.shared.fast.get().and_then(|a| a.alloc(fs::Kind::Semaphore, count, max));
        Ok(self.create_with(Kind::Semaphore { count, max }, slot))
    }

    /// The fast-sync slot of `o`, while it is fast: not after it was
    /// promoted to a family object (D421).
    pub fn fast_slot(o: &SyncObject) -> Option<Slot> {
        o.0.fast.filter(|_| o.0.family.get().is_none())
    }

    /// The family arena and object behind `o`, if `o` is a family proxy.
    fn family_of<'a>(&'a self, o: &SyncObject) -> Option<(&'a Arc<Family>, ObjId)> {
        let fid = *o.0.family.get()?;
        Some((self.shared.family.get()?, fid))
    }

    /// The family arena of this process, if it has one (D272).
    pub fn family(&self) -> Option<&Arc<Family>> {
        self.shared.family.get()
    }

    /// Join `family` (D272): from now on objects can be promoted and
    /// imported. Once only; a second call is refused.
    pub fn set_family(&self, family: Arc<Family>) -> Result<(), SyncError> {
        self.shared.family.set(family.clone()).map_err(|_| SyncError::Invalid)?;
        lock(&self.shared).family = Some(family);
        Ok(())
    }

    /// Is `o` a proxy of a family object?
    pub fn is_family(o: &SyncObject) -> bool {
        o.0.family.get().is_some()
    }

    /// The family object `o` is a proxy of.
    pub fn family_id(o: &SyncObject) -> Option<ObjId> {
        o.0.family.get().copied()
    }

    /// Promote `o` to a family object (D272): its state moves into the arena
    /// and `o` becomes its proxy; waiters queued on it start again on the
    /// family path. Readiness sources and ports cannot be promoted.
    pub fn promote(&self, o: &SyncObject) -> Result<ObjId, nt_types::NtStatus> {
        use nt_types::NtStatus;
        let fam = self.shared.family.get().ok_or(NtStatus::INVALID_PARAMETER)?;
        let id = self.id(o).map_err(|_| NtStatus::INVALID_PARAMETER)?;
        let g = fam.lock();
        let mut st = lock(&self.shared);
        if let Some(&fid) = o.0.family.get() {
            return Ok(fid);
        }
        let kind = st.objs.get(&id).map(|x| x.kind).ok_or(NtStatus::INVALID_PARAMETER)?;
        if kind == Kind::Port {
            return Self::promote_port(fam, &g, &mut st, o, id);
        }
        // A fast object is taken back from the guest for good (D421): pinned
        // (its state read from the word), then its word made SLOW.
        st.pin(id);
        let kind = st.objs.get(&id).map(|x| x.kind).ok_or(NtStatus::INVALID_PARAMETER)?;
        let created = state_of(kind).ok_or(NtStatus::NOT_SUPPORTED).and_then(|state| fam.create_object(&g, state));
        let fid = match created {
            Ok(fid) => fid,
            Err(e) => {
                st.unpin(id);
                return Err(e);
            }
        };
        let arena = st.arena.clone();
        let obj = st.objs.get_mut(&id).expect("looked up above");
        if let (Some(slot), Some(arena)) = (obj.fast.take(), arena) {
            arena.word(slot.index).store(fs::SLOW | fs::word(slot.tag, 0), Ordering::SeqCst);
        }
        (obj.pinned, obj.holds) = (false, 0);
        obj.kind = Kind::Shared(fid);
        let queued: Vec<u64> = obj.all.drain(..).chain(obj.any.drain(..)).collect();
        let _ = o.0.family.set(fid);
        st.proxies.insert(fid, (id, Arc::downgrade(&o.0)));
        for wid in queued {
            st.finish_retry(wid);
        }
        Ok(fid)
    }

    /// Promote a completion port (D277): its concurrency, closed flag and
    /// queued packets move into the arena, its active threads become this
    /// member's association entry, and its removers start again on the
    /// family path.
    fn promote_port(
        fam: &Family,
        g: &crate::family::Guard<'_>,
        st: &mut State,
        o: &SyncObject,
        id: u64,
    ) -> Result<ObjId, nt_types::NtStatus> {
        let port = st.port_mut(id).ok_or(nt_types::NtStatus::INVALID_PARAMETER)?;
        let (concurrency, closed, active) = (port.concurrency, port.closed, port.active);
        let packets: Vec<Packet> = port.packets.drain(..).collect();
        let removers = std::mem::take(&mut port.waiters);
        let fid = fam.create_object(g, ObjState::Port { concurrency, closed: false })?;
        for p in packets {
            if fam.post(g, fid, p).is_err() {
                fam.release_with(g, fid);
                return Err(nt_types::NtStatus::INSUFFICIENT_RESOURCES);
            }
        }
        if closed {
            let _ = fam.set_state_quiet(g, fid, ObjState::Port { concurrency, closed: true });
        }
        let e = fam.assoc_entry(g, fid).map_err(|_| nt_types::NtStatus::INSUFFICIENT_RESOURCES)?;
        for _ in 0..active {
            fam.active_add(e, 1);
        }
        let obj = st.objs.get_mut(&id).expect("looked up above");
        obj.kind = Kind::Shared(fid);
        obj.port = None;
        let queued: Vec<u64> = obj.all.drain(..).chain(obj.any.drain(..)).chain(removers).collect();
        let _ = o.0.family.set(fid);
        st.proxies.insert(fid, (id, Arc::downgrade(&o.0)));
        st.port_entries.insert(id, e);
        for wid in queued {
            // A remover counted nowhere while it waited: it starts again.
            if let Some(w) = st.waiters.get_mut(&wid) {
                w.counted = None;
            }
            st.finish_retry(wid);
        }
        Ok(fid)
    }

    /// The proxy of family object `fid`, which this member holds a reference
    /// to (an import from a parent, or a name found). One family object has
    /// one proxy per process.
    pub fn import(&self, fid: ObjId) -> Result<SyncObject, SyncError> {
        let fam = self.shared.family.get().ok_or(SyncError::Invalid)?;
        self.import_with(&fam.lock(), fid)
    }

    /// As [`import`](Self::import), under the arena lock the caller holds. The
    /// proxy must not be dropped under it: its drop takes the lock.
    pub(crate) fn import_with(&self, g: &crate::family::Guard<'_>, fid: ObjId) -> Result<SyncObject, SyncError> {
        let fam = self.shared.family.get().ok_or(SyncError::Invalid)?;
        if !fam.has_ref(g, fid, fam.member()) {
            return Err(SyncError::Invalid);
        }
        let mut st = lock(&self.shared);
        if let Some(existing) = st.proxies.get(&fid).and_then(|(_, w)| w.upgrade()) {
            return Ok(SyncObject(existing));
        }
        let id = st.next_obj;
        st.next_obj += 1;
        st.objs.insert(id, Obj::new(Kind::Shared(fid), None, None));
        let r = Arc::new(ObjRef { id, shared: self.shared.clone(), family: OnceLock::new(), fast: None });
        let _ = r.family.set(fid);
        st.proxies.insert(fid, (id, Arc::downgrade(&r)));
        Ok(SyncObject(r))
    }

    /// A new family object with `state` and its proxy (a named object in a
    /// family member, D273).
    pub fn create_family_object(&self, state: ObjState) -> Result<SyncObject, nt_types::NtStatus> {
        let fam = self.shared.family.get().ok_or(nt_types::NtStatus::INVALID_PARAMETER)?;
        let fid = {
            let g = fam.lock();
            fam.create_object(&g, state)?
        };
        self.import(fid).map_err(|_| nt_types::NtStatus::INSUFFICIENT_RESOURCES)
    }

    /// Reset (`pulse` false) or pulse a family event (D272): `None` if `o`
    /// is not a family proxy. A pulse sets the event, pokes its waiters and
    /// resets it; a waiter that has not looked again by then misses it,
    /// which Windows documents as possible for `PulseEvent`.
    fn family_event(&self, o: &SyncObject, pulse: bool) -> Option<Result<bool, SyncError>> {
        let (fam, fid) = self.family_of(o)?;
        let g = fam.lock();
        Some(fam.state(&g, fid).and_then(|s| {
            let ObjState::Event { manual, signaled } = s else { return Err(SyncError::Invalid) };
            if pulse {
                fam.set_state(&g, fid, ObjState::Event { manual, signaled: true })?;
            }
            fam.set_state_quiet(&g, fid, ObjState::Event { manual, signaled: false })?;
            Ok(signaled)
        }))
    }

    /// Change family object `fid` with `f` under the arena lock, then poke
    /// its waiters.
    fn modify_family<R>(
        fam: &Family,
        fid: ObjId,
        f: impl FnOnce(&mut Kind) -> Result<R, SyncError>,
    ) -> Result<R, SyncError> {
        let g = fam.lock();
        let mut k = kind_of(fam.state(&g, fid)?);
        let r = f(&mut k)?;
        fam.set_state(&g, fid, state_of(k).ok_or(SyncError::Invalid)?)?;
        Ok(r)
    }

    fn id(&self, o: &SyncObject) -> Result<u64, SyncError> {
        if Arc::ptr_eq(&o.0.shared, &self.shared) { Ok(o.0.id) } else { Err(SyncError::Invalid) }
    }

    /// Change object `o` with `f`, then wake what it satisfies. A family
    /// proxy changes under the arena lock (D272).
    fn modify<R>(&self, o: &SyncObject, f: impl FnOnce(&mut Kind) -> Result<R, SyncError>) -> Result<R, SyncError> {
        let id = self.id(o)?;
        if let Some((fam, fid)) = self.family_of(o) {
            return Self::modify_family(fam, fid, f);
        }
        let mut st = lock(&self.shared);
        let k = st.kind_mut(id)?;
        if let Kind::Shared(fid) = *k {
            // Promoted since the check above.
            drop(st);
            let fam = self.shared.family.get().ok_or(SyncError::Invalid)?;
            return Self::modify_family(fam, fid, f);
        }
        st.pin(id);
        let r = st.kind_mut(id).and_then(f);
        if r.is_ok() {
            st.wake(id);
        }
        st.unpin(id);
        r
    }

    fn read<R>(&self, o: &SyncObject, f: impl FnOnce(&Kind) -> Result<R, SyncError>) -> Result<R, SyncError> {
        let id = self.id(o)?;
        let mut st = lock(&self.shared);
        let k = st.kind_mut(id)?;
        if let Kind::Shared(fid) = *k {
            drop(st);
            let fam = self.shared.family.get().ok_or(SyncError::Invalid)?;
            let g = fam.lock();
            return f(&kind_of(fam.state(&g, fid)?));
        }
        st.pin(id);
        let r = st.kind_mut(id).and_then(|k| f(k));
        st.unpin(id);
        r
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
        drop(st);
        // Its family mutexes too, after the engine lock (D272's order).
        if let Some(fam) = self.shared.family.get() {
            fam.abandon_owner(owner);
        }
    }

    /// Cancel `owner`'s waits, now and later.
    pub fn cancel(&self, owner: u32) {
        let mut st = lock(&self.shared);
        st.cancelled.insert(owner);
        st.end_cancelled();
        self.shared.resumed.notify_all();
    }

    /// `owner` is gone: a later owner of the same id waits again.
    pub fn uncancel(&self, owner: u32) {
        lock(&self.shared).cancelled.remove(&owner);
    }

    /// `owner` is suspended (D1106): until [`resume`](Self::resume) its
    /// waits take nothing. A queued wait leaves its queues and starts again
    /// then, with the deadline it had; one that has ended stays ended. It
    /// stops counting as active on its port, which may release a remover
    /// there (D270).
    pub fn suspend(&self, owner: u32) {
        let mut st = lock(&self.shared);
        if st.suspended.contains_key(&owner) {
            return;
        }
        let queued: Vec<u64> = st.waiters.iter().filter(|(_, w)| w.owner == owner).map(|(&wid, _)| wid).collect();
        let slot = if queued.is_empty() && !st.blocking.contains(&owner) { st.deactivate(owner) } else { None };
        st.suspended.insert(owner, slot);
        for wid in queued {
            st.finish_retry(wid);
        }
    }

    /// `owner` runs again: it counts on its port, and its waits go on.
    pub fn resume(&self, owner: u32) {
        let mut st = lock(&self.shared);
        if let Some(slot) = st.suspended.remove(&owner) {
            if let Some(p) = slot {
                st.reactivate(owner, p);
            }
            self.shared.resumed.notify_all();
        }
    }

    /// Sleep while `owner`, the calling thread, is suspended; at once if it
    /// is not, or is cancelled.
    fn while_suspended<'a>(&'a self, mut st: MutexGuard<'a, State>, owner: u32) -> MutexGuard<'a, State> {
        while !st.suspended.is_empty() && st.suspended.contains_key(&owner) && !st.cancelled(owner) {
            st = self.shared.resumed.wait(st).unwrap_or_else(|p| p.into_inner());
        }
        st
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
        self.shared.resumed.notify_all();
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
        let g = self.shared.family.get().map(|f| (f, f.lock()));
        let mut st = lock(&self.shared);
        for &id in &ids {
            st.pin(id);
        }
        let r = ids
            .iter()
            .position(|&id| match (st.objs.get(&id).map(|o| o.kind), &g) {
                (Some(Kind::Shared(fid)), Some((fam, g))) => fam.signaled(g, fid, owner),
                _ => st.signaled(id, owner),
            })
            .map(|i| i as u32);
        for &id in &ids {
            st.unpin(id);
        }
        Ok(r)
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
    /// no signal. A wait that involves a family proxy runs on the family
    /// path (D272).
    pub fn wait_with(&self, w: WaitSpec<'_>) -> Result<Woken, SyncError> {
        self.wait_spinning(w, SPIN)
    }

    /// [`wait_with`](Self::wait_with), polling for up to `spin` instead of
    /// [`SPIN`] before it sleeps (D600), on a multiprocessor: for a wait
    /// whose partner is expected to answer within it.
    pub fn wait_spinning(&self, w: WaitSpec<'_>, spin: Duration) -> Result<Woken, SyncError> {
        let spin = if multiprocessor() { spin } else { Duration::ZERO };
        let WaitSpec { objs, all, owner, timeout, alertable, signal } = w;
        if objs.len() > MAX_WAIT_OBJECTS {
            return Err(SyncError::Invalid);
        }
        // The ids on the stack: a wait that does not block allocates nothing.
        let mut id_buf = [0u64; MAX_WAIT_OBJECTS];
        for (slot, o) in id_buf.iter_mut().zip(objs) {
            *slot = self.id(o)?;
        }
        let ids = &id_buf[..objs.len()];
        if all && ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
            return Err(SyncError::Invalid);
        }
        let mut signal = signal.map(|(o, s)| self.id(o).map(|id| (o, id, s))).transpose()?;
        let deadline = Deadline::new(timeout);
        loop {
            if let Some(fam) = self.shared.family.get()
                && (objs.iter().any(|o| Self::is_family(o)) || signal.is_some_and(|(o, _, _)| Self::is_family(o)))
            {
                let spec = FamilyWait { objs, ids, all, owner, alertable, deadline };
                return self.wait_family(fam, spec, signal, spin);
            }
            match self.wait_local(ids, all, owner, alertable, &mut signal, deadline, spin) {
                Ended::Done(r) => return r,
                Ended::Retry => continue,
            }
        }
    }

    /// One attempt of a wait with no family proxy: `Retry` if one of its
    /// objects turned into a proxy meanwhile. Its outcome is the thread's
    /// spare (D323): made or reset before the engine lock, kept after.
    #[allow(clippy::too_many_arguments)]
    fn wait_local(
        &self,
        ids: &[u64],
        all: bool,
        owner: u32,
        alertable: bool,
        signal: &mut Option<(&SyncObject, u64, Signal)>,
        deadline: Deadline,
        spin: Duration,
    ) -> Ended {
        let outcome = Outcome::take_spare();
        let r = self.wait_local_with(ids, all, owner, alertable, signal, deadline, &outcome, spin);
        Outcome::keep_spare(outcome);
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn wait_local_with(
        &self,
        ids: &[u64],
        all: bool,
        owner: u32,
        alertable: bool,
        signal: &mut Option<(&SyncObject, u64, Signal)>,
        deadline: Deadline,
        outcome: &Arc<Outcome>,
        spin: Duration,
    ) -> Ended {
        let mut st = self.while_suspended(lock(&self.shared), owner);
        if self.shared.family.get().is_some()
            && ids
                .iter()
                .chain(signal.iter().map(|(_, id, _)| id))
                .any(|id| matches!(st.objs.get(id).map(|o| o.kind), Some(Kind::Shared(_))))
        {
            return Ended::Retry;
        }
        if st.cancelled(owner) {
            return Ended::Done(Err(SyncError::Cancelled));
        }
        // Fast objects are pinned for the step (D421); a queued waiter keeps
        // them pinned after it.
        let signal_id = signal.as_ref().map(|&(_, id, _)| id);
        for &id in ids.iter().chain(signal_id.iter()) {
            st.pin(id);
        }
        let step = Self::wait_local_step(&mut st, ids, all, owner, alertable, signal, deadline, outcome);
        for &id in ids.iter().chain(signal_id.iter()) {
            st.unpin(id);
        }
        match step {
            Ok(ended) => ended,
            Err(wid) => self.block(st, wid, outcome, owner, deadline, spin),
        }
    }

    /// The step of [`wait_local_with`](Self::wait_local_with) under the
    /// lock: how the wait ended, or the id of the waiter it queued.
    #[allow(clippy::too_many_arguments)]
    fn wait_local_step(
        st: &mut State,
        ids: &[u64],
        all: bool,
        owner: u32,
        alertable: bool,
        signal: &mut Option<(&SyncObject, u64, Signal)>,
        deadline: Deadline,
        outcome: &Arc<Outcome>,
    ) -> Result<Ended, u64> {
        if let Some((_, id, s)) = signal.take() {
            if let Err(e) = st.apply_signal(id, s, owner) {
                return Ok(Ended::Done(Err(e)));
            }
            st.wake(id);
        }
        // Queued user APCs win over a signalled object, which stays as it
        // is: Windows' order, observed natively (D247). The signal above
        // stays done.
        if alertable && st.user_apcs.contains(&owner) {
            st.alerts.remove(&owner);
            return Ok(Ended::Done(Err(SyncError::Alerted)));
        }
        if let Some(r) = st.try_acquire(ids, all, owner) {
            return Ok(Ended::Done(Ok(r)));
        }
        // An object that satisfies the wait now wins over a pending alert
        // that is not a user APC (D243).
        if alertable && st.alerts.remove(&owner) {
            return Ok(Ended::Done(Err(SyncError::Alerted)));
        }
        if deadline.remaining().is_none() {
            return Ok(Ended::Done(Err(SyncError::Timeout)));
        }
        let wid = st.next_waiter;
        st.next_waiter += 1;
        for id in ids {
            if let Some(o) = st.objs.get_mut(id) {
                if all { o.all.push(wid) } else { o.any.push(wid) }
            }
        }
        // A thread associated with a completion port stops counting as
        // active while it waits (D267 item 7).
        let counted = st.deactivate(owner);
        let waiter = Waiter {
            objs: ids.to_vec(),
            owner,
            outcome: outcome.clone(),
            alertable,
            sleeping: false,
            remove: None,
            counted,
            poke: None,
        };
        st.waiters.insert(wid, waiter);
        Err(wid)
    }

    /// A wait on the family path (D272): the waiter tests and takes its
    /// objects itself under the arena lock and then the engine lock, and
    /// otherwise sleeps on its poke word until a change of any of them.
    fn wait_family(
        &self,
        fam: &Arc<Family>,
        w: FamilyWait<'_>,
        mut signal: Option<(&SyncObject, u64, Signal)>,
        spin: Duration,
    ) -> Result<Woken, SyncError> {
        let FamilyWait { objs, ids, all, owner, alertable, deadline } = w;
        let outcome = Arc::new(Outcome::default());
        let mut slot: Option<u32> = None;
        let mut queued: Option<u64> = None;
        let mut watched: Vec<ObjId> = Vec::new();
        loop {
            let g = fam.lock();
            let mut st = lock(&self.shared);
            // Leave last round's queues: this round looks afresh.
            if let Some(wid) = queued.take() {
                st.dequeue(wid);
            }
            if let Some(w) = slot.take() {
                fam.unregister_waiter(&g, w, &watched);
                watched.clear();
            }
            let ended = outcome.ended();
            outcome.word.store(0, Ordering::Relaxed);
            // Suspended (D1106): look again once it is resumed.
            if !matches!(ended, Some(Ended::Done(_))) && st.suspended.contains_key(&owner) && !st.cancelled(owner) {
                drop(g);
                drop(self.while_suspended(st, owner));
                continue;
            }
            // The local objects, and a local signal's, pinned for the round
            // (D421).
            let pinned: Vec<u64> = objs
                .iter()
                .zip(ids)
                .filter(|(o, _)| o.0.family.get().is_none())
                .map(|(_, &id)| id)
                .chain(signal.as_ref().filter(|(o, _, _)| o.0.family.get().is_none()).map(|&(_, id, _)| id))
                .collect();
            for &id in &pinned {
                st.pin(id);
            }
            let r = (|| {
                if let Some(Ended::Done(r)) = ended {
                    return Some(r);
                }
                if st.cancelled(owner) {
                    return Some(Err(SyncError::Cancelled));
                }
                if let Some((o, id, s)) = signal.take() {
                    let applied = match o.0.family.get() {
                        Some(&fid) => fam.state(&g, fid).and_then(|state| {
                            let mut k = kind_of(state);
                            signal_kind(&mut k, s, owner)?;
                            fam.set_state(&g, fid, state_of(k).ok_or(SyncError::Invalid)?)
                        }),
                        None => st.apply_signal(id, s, owner).map(|()| st.wake(id)),
                    };
                    if let Err(e) = applied {
                        return Some(Err(e));
                    }
                }
                if alertable && st.user_apcs.contains(&owner) {
                    st.alerts.remove(&owner);
                    return Some(Err(SyncError::Alerted));
                }
                if let Some(r) = Self::try_mixed(fam, &g, &mut st, objs, ids, all, owner) {
                    return Some(Ok(r));
                }
                if alertable && st.alerts.remove(&owner) {
                    return Some(Err(SyncError::Alerted));
                }
                deadline.remaining().is_none().then_some(Err(SyncError::Timeout))
            })();
            if let Some(r) = r {
                for &id in &pinned {
                    st.unpin(id);
                }
                return r;
            }
            // Register: a waiter slot watching the family objects, and a
            // poked engine waiter on the local ones.
            let Some(w) = fam.register_waiter(&g, owner) else {
                for &id in &pinned {
                    st.unpin(id);
                }
                return Err(SyncError::Resources);
            };
            slot = Some(w);
            let mut local = Vec::new();
            for (o, &id) in objs.iter().zip(ids) {
                match o.0.family.get() {
                    Some(&fid) => {
                        fam.watch(&g, w, fid);
                        watched.push(fid);
                    }
                    None => local.push(id),
                }
            }
            let wid = st.next_waiter;
            st.next_waiter += 1;
            for id in &local {
                if let Some(o) = st.objs.get_mut(id) {
                    if all { o.all.push(wid) } else { o.any.push(wid) }
                }
            }
            let counted = st.deactivate(owner);
            st.waiters.insert(
                wid,
                Waiter {
                    objs: local,
                    owner,
                    outcome: outcome.clone(),
                    alertable,
                    sleeping: false,
                    remove: None,
                    counted,
                    poke: Some((fam.clone(), w)),
                },
            );
            queued = Some(wid);
            for &id in &pinned {
                st.unpin(id);
            }
            let seq = fam.waiter_word(w).load(Ordering::Acquire);
            drop(st);
            drop(g);
            let sleep = deadline.remaining().unwrap_or(Duration::ZERO).min(crate::family::MAX_SLEEP);
            // It polls before it sleeps, as a local wait does (D110, D600).
            if !fam.sleep_waiter(w, seq, sleep, spin) {
                fam.sweep_if_due();
            }
            // The next round leaves the queues and looks again.
        }
    }

    /// Test and take a family wait's objects under both locks: every object
    /// for a wait-all, the lowest signalled index for a wait-any.
    fn try_mixed(
        fam: &Family,
        g: &crate::family::Guard<'_>,
        st: &mut State,
        objs: &[&SyncObject],
        ids: &[u64],
        all: bool,
        owner: u32,
    ) -> Option<Woken> {
        let signaled = |st: &State, i: usize| match objs[i].0.family.get() {
            Some(&fid) => fam.signaled(g, fid, owner),
            None => st.signaled(ids[i], owner),
        };
        let take = |st: &mut State, i: usize| match objs[i].0.family.get() {
            Some(&fid) => fam.acquire(g, fid, owner),
            None => st.acquire(ids[i], owner),
        };
        if all {
            if !(0..ids.len()).all(|i| signaled(st, i)) {
                return None;
            }
            let mut abandoned = false;
            for i in 0..ids.len() {
                abandoned |= take(st, i);
            }
            return Some(Woken { index: 0, abandoned });
        }
        let i = (0..ids.len()).find(|&i| signaled(st, i))?;
        Some(Woken { index: i as u32, abandoned: take(st, i) })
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
        spin: Duration,
    ) -> Ended {
        if !spin.is_zero() {
            // Queued and visible to every signaller; poll before sleeping.
            // A satisfied waiter has been dequeued by its signaller.
            drop(st);
            if let Some(r) = outcome.spin(spin) {
                return r;
            }
            st = lock(&self.shared);
        }
        loop {
            if let Some(r) = outcome.ended() {
                return r;
            }
            if st.cancelled(owner) {
                st.dequeue(wid);
                return Ended::Done(Err(SyncError::Cancelled));
            }
            let Some(sleep) = deadline.remaining() else {
                st.dequeue(wid);
                return Ended::Done(Err(SyncError::Timeout));
            };
            if let Some(w) = st.waiters.get_mut(&wid) {
                w.sleeping = true;
            }
            st = outcome.cv.wait_timeout(st, sleep).map_or_else(|p| p.into_inner().0, |(g, _)| g);
            // Woken by a signaller: what that cost, for the polls (D601).
            let at = outcome.woken_at.swap(0, Ordering::Relaxed);
            if at != 0 {
                note_wake(clock_ns().saturating_sub(at));
            }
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
        self.post_numbered(port, packet, bounded).map(|_| ())
    }

    /// [`Self::post`], and the packet's number on the port, by which
    /// [`Self::queued`] knows it (D1301): none on a port the family shares.
    pub fn post_numbered(&self, port: &SyncObject, packet: Packet, bounded: bool) -> Result<Option<u64>, SyncError> {
        let id = self.id(port)?;
        if let Some((fam, fid)) = self.family_of(port) {
            // The family pool is the bound of every port (D277).
            let _ = bounded;
            let g = fam.lock();
            return fam.post(&g, fid, packet).map(|()| None);
        }
        let mut st = lock(&self.shared);
        let p = st.port_mut(id).ok_or(SyncError::Invalid)?;
        if p.closed {
            return Err(SyncError::Abandoned);
        }
        if bounded && p.packets.len() >= MAX_USER_PACKETS {
            return Err(SyncError::Overflow);
        }
        p.packets.push_back(packet);
        let number = p.gone + p.packets.len() as u64;
        st.release_removers(id);
        // What is left wakes the waits that observe the port.
        st.wake(id);
        Ok(Some(number))
    }

    /// Is the packet `number` of `port` still queued there? Not known, and
    /// then no, once the family shares the port.
    pub fn queued(&self, port: &SyncObject, number: u64) -> bool {
        let Ok(id) = self.id(port) else { return false };
        self.family_of(port).is_none() && lock(&self.shared).port_mut(id).is_some_and(|p| !p.closed && p.gone < number)
    }

    /// Remove packets as `r` says (D267 item 7): associate the caller with
    /// the port, take up to `r.max` packets FIFO if the port allows another
    /// active thread, else wait in its LIFO stack. `Timeout`, `Alerted`
    /// (alertable, user APCs queued or an alert), `Abandoned` (the port
    /// closed) or `Cancelled` (process exit) take none.
    pub fn remove(&self, r: RemoveSpec<'_>) -> Result<Vec<Packet>, SyncError> {
        let deadline = Deadline::new(r.timeout);
        loop {
            // `None`: the port was promoted (D277), or the caller suspended
            // (D1106), while this removal waited.
            if let Some(p) = self.remove_local(r, deadline)? {
                return Ok(p);
            }
        }
    }

    /// A removal from a family port (D277): the remover takes packets
    /// itself under the arena lock and then the engine lock, else sleeps on
    /// its poke word, the most recent remover first.
    fn remove_family(
        &self,
        fam: &Arc<Family>,
        r: RemoveSpec<'_>,
        fid: ObjId,
        deadline: Deadline,
    ) -> Result<Vec<Packet>, SyncError> {
        let RemoveSpec { port, owner, max, timeout: _, alertable } = r;
        let id = self.id(port)?;
        let outcome = Arc::new(Outcome::default());
        let mut slot: Option<u32> = None;
        let mut queued: Option<u64> = None;
        let mut first = true;
        loop {
            let g = fam.lock();
            let mut st = lock(&self.shared);
            if let Some(wid) = queued.take() {
                st.dequeue(wid);
            }
            if let Some(w) = slot.take() {
                fam.unregister_waiter(&g, w, &[]);
            }
            let ended = outcome.ended();
            outcome.word.store(0, Ordering::Relaxed);
            // Suspended (D1106): look again once it is resumed.
            if !matches!(ended, Some(Ended::Done(_))) && st.suspended.contains_key(&owner) && !st.cancelled(owner) {
                fam.remover_left(&g, fid);
                drop(g);
                drop(self.while_suspended(st, owner));
                continue;
            }
            // Leaving without a packet: the thread runs again and counts on
            // the port, and the next most recent remover may take a packet.
            let leave = |st: &mut State, first: bool, e: SyncError| {
                if !first
                    && st.assoc.get(&owner) == Some(&id)
                    && let Some(&entry) = st.port_entries.get(&id)
                {
                    fam.active_add(entry, 1);
                }
                fam.remover_left(&g, fid);
                Err(e)
            };
            if let Some(Ended::Done(Err(e))) = ended {
                return leave(&mut st, first, e);
            }
            if st.cancelled(owner) {
                return leave(&mut st, first, SyncError::Cancelled);
            }
            match fam.state(&g, fid) {
                Ok(ObjState::Port { closed: true, .. }) => {
                    if st.assoc.get(&owner) == Some(&id) {
                        st.assoc.remove(&owner);
                    }
                    return Err(SyncError::Abandoned);
                }
                Ok(ObjState::Port { .. }) => {}
                _ => return Err(SyncError::Invalid),
            }
            if first {
                first = false;
                let e = fam.assoc_entry(&g, fid)?;
                st.port_entries.insert(id, e);
                // Stop counting where the thread counted (D267 item 7).
                match st.assoc.get(&owner).copied() {
                    Some(q) if q != id => {
                        st.deactivate(owner);
                    }
                    Some(_) => fam.active_add(e, -1),
                    None => {}
                }
                st.assoc.insert(owner, id);
            }
            if alertable && st.user_apcs.contains(&owner) {
                st.alerts.remove(&owner);
                return leave(&mut st, first, SyncError::Alerted);
            }
            if let Some(packets) = fam.take_packets(&g, fid, max) {
                if let Some(&e) = st.port_entries.get(&id) {
                    fam.active_add(e, 1);
                }
                return Ok(packets);
            }
            if alertable && st.alerts.remove(&owner) {
                return leave(&mut st, first, SyncError::Alerted);
            }
            if deadline.remaining().is_none() {
                return leave(&mut st, first, SyncError::Timeout);
            }
            let Some(w) = fam.register_waiter(&g, owner) else {
                return leave(&mut st, first, SyncError::Resources);
            };
            fam.register_remover(&g, w, fid);
            slot = Some(w);
            let wid = st.next_waiter;
            st.next_waiter += 1;
            st.waiters.insert(
                wid,
                Waiter {
                    objs: Vec::new(),
                    owner,
                    outcome: outcome.clone(),
                    alertable,
                    sleeping: false,
                    remove: None,
                    counted: None,
                    poke: Some((fam.clone(), w)),
                },
            );
            queued = Some(wid);
            let seq = fam.waiter_word(w).load(Ordering::Acquire);
            drop(st);
            drop(g);
            let sleep = deadline.remaining().unwrap_or(Duration::ZERO).min(crate::family::MAX_SLEEP);
            if !fam.sleep_waiter(w, seq, sleep, Duration::ZERO) {
                fam.sweep_if_due();
            }
        }
    }

    /// A removal from an engine port: `Ok(None)` to start again (the port
    /// became a family port, or the caller was suspended).
    fn remove_local(&self, r: RemoveSpec<'_>, deadline: Deadline) -> Result<Option<Vec<Packet>>, SyncError> {
        if let Some((fam, fid)) = self.family_of(r.port) {
            return self.remove_family(fam, r, fid, deadline).map(Some);
        }
        let RemoveSpec { port, owner, max, timeout: _, alertable } = r;
        let id = self.id(port)?;
        let mut st = self.while_suspended(lock(&self.shared), owner);
        if matches!(st.objs.get(&id).map(|o| o.kind), Some(Kind::Shared(_))) {
            return Ok(None);
        }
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
            return Ok(Some(packets));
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
            poke: None,
        };
        st.waiters.insert(wid, waiter);
        if let Some(p) = st.port_mut(id) {
            p.waiters.push(wid);
        }
        let spin = if multiprocessor() { SPIN } else { Duration::ZERO };
        match self.block(st, wid, &outcome, owner, deadline, spin) {
            Ended::Done(r) => r?,
            // The port was promoted, or the caller suspended: start again.
            Ended::Retry => return Ok(None),
        };
        Ok(Some(std::mem::take(&mut *outcome.packets.lock().unwrap_or_else(|e| e.into_inner()))))
    }

    /// The port's last handle closed (D267 item 8): its removers end with
    /// `Abandoned`, its packets are discarded, no thread is associated
    /// with it any more, and later posts are refused.
    pub fn close_port(&self, port: &SyncObject) {
        let Ok(id) = self.id(port) else { return };
        if let Some((fam, fid)) = self.family_of(port) {
            // This member's last handle: the port closes with the family's
            // last (D277).
            fam.close_port_handle(fid);
            lock(&self.shared).assoc.retain(|_, q| *q != id);
            return;
        }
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
        if let Some((fam, fid)) = self.family_of(port) {
            let g = fam.lock();
            return fam.port_depth(&g, fid);
        }
        lock(&self.shared).port_mut(id).map(|p| p.packets.len()).ok_or(SyncError::Invalid)
    }

    /// `(active threads, waiting removers)` of `port` (for tests).
    pub fn port_counts(&self, port: &SyncObject) -> Result<(u32, usize), SyncError> {
        let id = self.id(port)?;
        if let Some((fam, fid)) = self.family_of(port) {
            // Family removers are not counted per port here.
            return fam.port_counts(fid).map(|(active, _)| (active, 0)).ok_or(SyncError::Invalid);
        }
        lock(&self.shared).port_mut(id).map(|p| (p.active, p.waiters.len())).ok_or(SyncError::Invalid)
    }

    /// `owner` is about to block outside the engine (a non-alertable delay):
    /// it stops counting as active on its port (D267 item 7), which may
    /// release a remover. [`end_blocking`](Self::end_blocking) counts it again.
    pub fn begin_blocking(&self, owner: u32) -> Blocked {
        let mut st = lock(&self.shared);
        let port = st.deactivate(owner);
        if port.is_some() {
            st.blocking.insert(owner);
        }
        Blocked { owner, port }
    }

    /// The thread of `b` runs again.
    pub fn end_blocking(&self, b: Blocked) {
        if let Some(p) = b.port {
            let mut st = lock(&self.shared);
            st.blocking.remove(&b.owner);
            st.reactivate(b.owner, p);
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

/// A wait on the family path, as [`Engine::wait_family`] takes it.
#[derive(Clone, Copy)]
struct FamilyWait<'a> {
    objs: &'a [&'a SyncObject],
    ids: &'a [u64],
    all: bool,
    owner: u32,
    alertable: bool,
    deadline: Deadline,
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
        if let Some(r) = self.family_event(o, false) {
            return r;
        }
        let mut st = lock(&self.shared);
        if let Kind::Shared(_) = *st.kind_mut(id)? {
            // Promoted since the check above.
            drop(st);
            return self.family_event(o, false).unwrap_or(Err(SyncError::Invalid));
        }
        st.pin(id);
        let r = match st.kind_mut(id) {
            Ok(Kind::Event { signaled, .. }) => Ok(std::mem::replace(signaled, false)),
            _ => Err(SyncError::Invalid),
        };
        st.unpin(id);
        r
    }

    fn pulse_event(&self, o: &SyncObject) -> Result<bool, SyncError> {
        let id = self.id(o)?;
        if let Some(r) = self.family_event(o, true) {
            return r;
        }
        let mut st = lock(&self.shared);
        if let Kind::Shared(_) = *st.kind_mut(id)? {
            // Promoted since the check above.
            drop(st);
            return self.family_event(o, true).unwrap_or(Err(SyncError::Invalid));
        }
        st.pin(id);
        let prev = match st.kind_mut(id) {
            Ok(Kind::Event { signaled, .. }) => std::mem::replace(signaled, true),
            _ => {
                st.unpin(id);
                return Err(SyncError::Invalid);
            }
        };
        st.wake(id);
        if let Ok(Kind::Event { signaled, .. }) = st.kind_mut(id) {
            *signaled = false;
        }
        st.unpin(id);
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
