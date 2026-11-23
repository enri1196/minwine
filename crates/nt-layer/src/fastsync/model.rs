//! An exhaustive interleaving checker for the fast-sync protocol (D421).
//!
//! It replaces, for this protocol, the ntsync differential oracle D239
//! removed: every interleaving of a small scenario's atomic steps is run,
//! and each outcome is checked for linearizability against a sequential
//! specification of Windows' events and semaphores, for lost wake-ups, and
//! for the word's own invariants.
//!
//! - **Guest steps run the real code.** A guest operation is
//!   [`nt_types::fastsync`]'s own function, run over a [`Memory`] that
//!   replays the accesses the operation already made and lets it make one
//!   more (its next atomic step), then stops it (an unwinding pause). So
//!   every read and CAS of the guest algorithm is a separate step, exactly
//!   as the guest DLL executes it, retries included. An operation that
//!   returns `None` continues on the gateway: an engine operation, in the
//!   same thread.
//! - **Engine steps follow `sync.rs`.** The engine side is a model of
//!   [`crate::sync`]'s pin protocol for events and semaphores, one step per
//!   access to a word: each `pin` (`fetch_or(WAITERS)`, then the state read
//!   into the object's kind), then the operation's work under the engine
//!   lock (try-acquire, queueing, `wake` in its order: wait-all waiters,
//!   then wait-any waiters FIFO), then each `release_pin` store, in the
//!   order the engine makes them. Engine operations hold the engine lock
//!   from their first step to their last, so they never interleave with
//!   each other, only with guest steps, as in the engine.
//! - **Blocking waits** queue a waiter and leave its objects pinned; the
//!   thread runs again when an engine operation satisfies the waiter, or,
//!   where a scenario allows it, takes a timeout step (`block`'s dequeue).
//! - **The check.** A history is linearizable if some order of its
//!   operations, consistent with their real-time order, gives every
//!   operation its observed result in the sequential specification and
//!   ends in the observed final state, with every still-queued waiter
//!   unsatisfiable there. Multi-object waits are checked with the strict
//!   rule (the lowest signalled index) or, where a scenario says so, the
//!   relaxed one D421 accepts (any signalled index the wait took).

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use nt_types::NtStatus;
use nt_types::fastsync::{self as fs, Memory, Waited};

/// The unwinding pause that ends a guest step.
struct Pause;

/// Silence the pauses: they are control flow, not failures.
fn quiet_pauses() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !info.payload().is::<Pause>() {
                previous(info);
            }
        }));
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum K {
    Manual,
    Auto,
    Sem,
}

/// An object as the engine model holds it.
#[derive(Clone, Debug)]
struct Obj {
    kind: K,
    /// The state while pinned (the engine's `Kind`); promoted objects keep
    /// their state here too (the family arena's).
    k: u32,
    max: u32,
    slot: u32,
    tag: u32,
    pinned: bool,
    holds: u32,
    any: Vec<usize>,
    all: Vec<usize>,
    promoted: bool,
    /// Its slot went to a new object (`Op::Recycle`).
    gone: bool,
}

#[derive(Clone, Debug)]
struct Waiter {
    objs: Vec<usize>,
    /// Its outcome, once an engine operation satisfied it.
    done: Option<R>,
}

/// An operation's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum R {
    /// A set, reset or release: the previous state or count.
    Prev(u32),
    Limit,
    /// `STATUS_WAIT_0 + i`.
    Object(u32),
    Timeout,
    /// The gateway refused a handle whose object is gone.
    Invalid,
}

/// Arena words, entries and the engine model.
#[derive(Clone, Debug)]
struct World {
    words: Vec<u64>,
    maxes: Vec<u32>,
    entries: Vec<u64>,
    objs: Vec<Obj>,
    waiters: Vec<Waiter>,
    /// The thread holding the engine lock.
    lock: Option<usize>,
}

/// One access of the guest algorithm and its result.
#[derive(Clone, Copy, Debug)]
enum Acc {
    Entry(u64),
    Word(u64),
    Max(u32),
    Cas(Result<(), u64>),
}

/// The world as one guest step sees it: the accesses already made are
/// replayed from `log`; one more is made live; the one after pauses.
struct Step<'a> {
    world: &'a RefCell<World>,
    log: &'a RefCell<Vec<Acc>>,
    pos: Cell<usize>,
    live: Cell<bool>,
}

impl Step<'_> {
    fn next(&self, live: impl FnOnce(&mut World) -> Acc) -> Acc {
        let i = self.pos.get();
        self.pos.set(i + 1);
        if let Some(&a) = self.log.borrow().get(i) {
            return a;
        }
        if !self.live.replace(false) {
            std::panic::panic_any(Pause);
        }
        let a = live(&mut self.world.borrow_mut());
        self.log.borrow_mut().push(a);
        a
    }
}

impl Memory for Step<'_> {
    fn entry(&self, i: usize) -> u64 {
        match self.next(|w| Acc::Entry(w.entries.get(i).copied().unwrap_or(0))) {
            Acc::Entry(v) => v,
            a => unreachable!("replay diverged: {a:?}"),
        }
    }

    fn word(&self, s: u32) -> u64 {
        match self.next(|w| Acc::Word(w.words[s as usize])) {
            Acc::Word(v) => v,
            a => unreachable!("replay diverged: {a:?}"),
        }
    }

    fn max(&self, s: u32) -> u32 {
        match self.next(|w| Acc::Max(w.maxes[s as usize])) {
            Acc::Max(v) => v,
            a => unreachable!("replay diverged: {a:?}"),
        }
    }

    fn cas(&self, s: u32, old: u64, new: u64) -> Result<(), u64> {
        let r = self.next(|w| {
            let cur = w.words[s as usize];
            Acc::Cas(if cur == old {
                w.words[s as usize] = new;
                Ok(())
            } else {
                Err(cur)
            })
        });
        match r {
            Acc::Cas(r) => r,
            a => unreachable!("replay diverged: {a:?}"),
        }
    }
}

/// An operation of a scenario thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// The guest's `SetEvent` on object `o` (its handle), then the gateway.
    Set(usize),
    Reset(usize),
    /// `ReleaseSemaphore(o, n)`.
    Release(usize, u32),
    /// A non-alertable wait-any; `zero` is a zero timeout, otherwise it
    /// blocks in the engine if the fast path cannot finish it.
    Wait(Vec<usize>, bool),
    /// An engine-only wait-all (the gateway always serves those).
    WaitAll(Vec<usize>, bool),
    /// The engine takes the object back (a family promotion).
    Promote(usize),
    /// The object's last handle closes and its slot goes to a new object
    /// with this state; the old handle's entry stays (a thread that read it
    /// before the close still uses it). No operation names the new object.
    Recycle(usize, u32),
}

/// An engine operation in progress.
#[derive(Clone, Debug)]
struct Eng {
    /// Objects still to pin, in order.
    to_pin: Vec<usize>,
    pinned: Vec<usize>,
    /// Stores still to make, in order: (slot, word).
    stores: Vec<(u32, u64)>,
    computed: bool,
    result: Option<R>,
    /// The waiter it queued.
    queued: Option<usize>,
}

#[derive(Clone, Debug)]
enum Phase {
    /// Not started: the next op of the thread.
    Idle,
    Guest(Vec<Acc>),
    Engine(Eng),
    /// Blocked on waiter `w`.
    Blocked(usize),
    /// A timeout step's stores.
    Leaving(Eng),
}

#[derive(Clone, Debug)]
struct Thread {
    ops: Vec<Op>,
    next: usize,
    phase: Phase,
    /// Global step of the current op's first step.
    start: usize,
}

/// One completed (or forever-blocked) operation of a history.
#[derive(Clone, Debug)]
struct Done {
    op: Op,
    result: Option<R>,
    start: usize,
    end: usize,
}

#[derive(Clone, Debug)]
struct State {
    world: World,
    threads: Vec<Thread>,
    history: Vec<Done>,
    step: usize,
    /// Extra scans of a blocking wait before its gateway (D422's spin).
    spin: u32,
}

/// A scenario: objects, threads of operations, and the rules it is checked
/// with.
#[derive(Clone, Debug)]
pub struct Scenario {
    /// (kind, initial state, maximum)
    pub objects: Vec<(K, u32, u32)>,
    pub threads: Vec<Vec<Op>>,
    /// Blocked waits may also time out.
    pub timeouts: bool,
    /// Wait-any results may be any signalled index, not the lowest (D421).
    pub relaxed_index: bool,
    /// A blocking wait scans this many more times before the gateway, as
    /// kernelbase's spin does (D422); 0 is D421's single scan.
    pub spin: u32,
}

/// What exploring a scenario found.
#[derive(Debug, Default)]
pub struct Report {
    pub executions: u64,
    pub steps: u64,
    /// Executions whose wait-any took an index that was not the lowest
    /// signalled one at any linearization (only counted when relaxed).
    pub relaxed_needed: u64,
    pub failures: Vec<String>,
}

const TAG: u32 = 5;

fn entry_of(i: usize, o: &Obj) -> u64 {
    let kind = match o.kind {
        K::Manual => fs::Kind::ManualEvent,
        K::Auto => fs::Kind::AutoEvent,
        K::Sem => fs::Kind::Semaphore,
    };
    let _ = i;
    fs::Entry { kind, modify: true, synchronize: true, slot: o.slot, tag: o.tag }.encode()
}

/// Handle value of object `o`.
fn handle(o: usize) -> u64 {
    4 * (o as u64 + 1)
}

impl State {
    fn new(s: &Scenario) -> State {
        let mut world = World {
            words: Vec::new(),
            maxes: Vec::new(),
            entries: Vec::new(),
            objs: Vec::new(),
            waiters: Vec::new(),
            lock: None,
        };
        for (i, &(kind, init, max)) in s.objects.iter().enumerate() {
            let o = Obj {
                kind,
                k: init,
                max,
                slot: i as u32,
                tag: TAG,
                pinned: false,
                holds: 0,
                any: Vec::new(),
                all: Vec::new(),
                promoted: false,
                gone: false,
            };
            world.words.push(fs::word(TAG, init));
            world.maxes.push(max);
            world.entries.push(entry_of(i, &o));
            world.objs.push(o);
        }
        let threads =
            s.threads.iter().map(|ops| Thread { ops: ops.clone(), next: 0, phase: Phase::Idle, start: 0 }).collect();
        State { world, threads, history: Vec::new(), step: 0, spin: s.spin }
    }

    /// Can thread `t` take a step?
    fn runnable(&self, t: usize, timeouts: bool) -> bool {
        let th = &self.threads[t];
        let lock_free = self.world.lock.is_none() || self.world.lock == Some(t);
        match &th.phase {
            // An engine-only operation starts by taking the engine lock.
            Phase::Idle => {
                th.next < th.ops.len()
                    && (lock_free || !matches!(th.ops[th.next], Op::WaitAll(..) | Op::Promote(_) | Op::Recycle(..)))
            }
            Phase::Guest(_) => true,
            Phase::Engine(_) | Phase::Leaving(_) => lock_free,
            Phase::Blocked(w) => self.world.waiters[*w].done.is_some() || (timeouts && lock_free),
        }
    }

    fn finish_op(&mut self, t: usize, result: Option<R>) {
        let th = &mut self.threads[t];
        let op = th.ops[th.next].clone();
        self.history.push(Done { op, result, start: th.start, end: self.step });
        th.next += 1;
        th.phase = Phase::Idle;
    }

    /// One step of thread `t`.
    fn step(&mut self, t: usize) {
        self.step += 1;
        let phase = std::mem::replace(&mut self.threads[t].phase, Phase::Idle);
        match phase {
            Phase::Idle => {
                self.threads[t].start = self.step;
                let op = self.threads[t].ops[self.threads[t].next].clone();
                match op {
                    Op::WaitAll(..) | Op::Promote(_) | Op::Recycle(..) => self.engine_step(t, None),
                    _ => self.guest_step(t, Vec::new()),
                }
            }
            Phase::Guest(log) => self.guest_step(t, log),
            Phase::Engine(e) => self.engine_step(t, Some(e)),
            Phase::Blocked(w) => {
                if let Some(r) = self.world.waiters[w].done {
                    self.finish_op(t, Some(r));
                } else {
                    // A timeout: `block`'s dequeue under the lock, then its
                    // stores, one per step.
                    self.world.lock = Some(t);
                    let mut stores = Vec::new();
                    self.dequeue(w, &mut stores);
                    self.world.waiters[w].done = Some(R::Timeout);
                    if stores.is_empty() {
                        self.world.lock = None;
                        self.finish_op(t, Some(R::Timeout));
                    } else {
                        let e = Eng {
                            to_pin: Vec::new(),
                            pinned: Vec::new(),
                            stores,
                            computed: true,
                            result: Some(R::Timeout),
                            queued: None,
                        };
                        self.threads[t].phase = Phase::Leaving(e);
                    }
                }
            }
            Phase::Leaving(e) => {
                self.threads[t].phase = Phase::Leaving(e);
                self.leave_step(t);
            }
        }
    }

    /// The stores of a timeout, one per step, then the timeout result.
    fn leave_step(&mut self, t: usize) {
        let Phase::Leaving(mut e) = std::mem::replace(&mut self.threads[t].phase, Phase::Idle) else { unreachable!() };
        if !e.stores.is_empty() {
            let (slot, w) = e.stores.remove(0);
            self.world.words[slot as usize] = w;
        }
        if e.stores.is_empty() {
            self.world.lock = None;
            self.finish_op(t, Some(R::Timeout));
        } else {
            self.threads[t].phase = Phase::Leaving(e);
        }
    }

    fn guest_step(&mut self, t: usize, log: Vec<Acc>) {
        let op = self.threads[t].ops[self.threads[t].next].clone();
        let world = RefCell::new(std::mem::replace(&mut self.world, World::empty()));
        let log = RefCell::new(log);
        let m = Step { world: &world, log: &log, pos: Cell::new(0), live: Cell::new(true) };
        let r = catch_unwind(AssertUnwindSafe(|| match &op {
            Op::Set(o) => fs::set_event(&m, handle(*o)).map(R::Prev),
            Op::Reset(o) => fs::reset_event(&m, handle(*o)).map(R::Prev),
            Op::Release(o, n) => fs::release_semaphore(&m, handle(*o), *n as i32).map(|r| match r {
                Ok(p) => R::Prev(p),
                Err(s) => {
                    assert_eq!(s, NtStatus::SEMAPHORE_LIMIT_EXCEEDED);
                    R::Limit
                }
            }),
            Op::Wait(objs, zero) => {
                let hs: Vec<u64> = objs.iter().map(|&o| handle(o)).collect();
                let r = if *zero || self.spin == 0 {
                    fs::wait_any(&m, &hs, *zero)
                } else {
                    // kernelbase's `wait_any_or_spin`: the first scan, then
                    // the spin's scans, with nothing between them that
                    // touches the arena.
                    fs::wait_any(&m, &hs, false).or_else(|| fs::wait_any_spinning(&m, &hs, self.spin, || true))
                };
                r.map(|w| match w {
                    Waited::Object(i) => R::Object(i),
                    Waited::Timeout => R::Timeout,
                })
            }
            Op::WaitAll(..) | Op::Promote(_) | Op::Recycle(..) => unreachable!("engine only"),
        }));
        let made_live = !m.live.get();
        self.world = world.into_inner();
        match r {
            Ok(Some(r)) => self.finish_op(t, Some(r)),
            // The gateway: the engine operation, from the next step, once
            // the thread has the engine lock. (A step that decided this
            // without a new access changed nothing.)
            Ok(None) => {
                let _ = made_live;
                self.threads[t].phase = Phase::Idle;
                self.start_engine(t);
            }
            Err(p) if p.is::<Pause>() => self.threads[t].phase = Phase::Guest(log.into_inner()),
            Err(p) => resume_unwind(p),
        }
    }

    fn start_engine(&mut self, t: usize) {
        let op = &self.threads[t].ops[self.threads[t].next];
        let to_pin = match op {
            Op::Set(o) | Op::Reset(o) | Op::Release(o, _) | Op::Promote(o) | Op::Recycle(o, _) => vec![*o],
            Op::Wait(objs, _) | Op::WaitAll(objs, _) => objs.clone(),
        };
        // The gateway refuses a handle whose object is gone, before any
        // engine work.
        if !matches!(op, Op::Recycle(..)) && to_pin.iter().any(|&o| self.world.objs[o].gone) {
            self.finish_op(t, Some(R::Invalid));
            return;
        }
        let e = Eng { to_pin, pinned: Vec::new(), stores: Vec::new(), computed: false, result: None, queued: None };
        self.threads[t].phase = Phase::Engine(e);
    }

    fn engine_step(&mut self, t: usize, e: Option<Eng>) {
        let mut e = match e {
            Some(e) => e,
            None => {
                self.start_engine(t);
                let Phase::Engine(e) = std::mem::replace(&mut self.threads[t].phase, Phase::Idle) else {
                    unreachable!()
                };
                e
            }
        };
        self.world.lock = Some(t);
        // Each pin is a step (its fetch_or); the work under the lock is
        // done with the last pin, then each store is a step.
        if !e.to_pin.is_empty() {
            let o = e.to_pin.remove(0);
            self.pin(o);
            e.pinned.push(o);
            if !e.to_pin.is_empty() {
                self.threads[t].phase = Phase::Engine(e);
                return;
            }
        }
        if !e.computed {
            e.computed = true;
            self.compute(t, &mut e);
            if !e.stores.is_empty() || e.result.is_none() && e.queued.is_none() {
                self.threads[t].phase = Phase::Engine(e);
                return;
            }
            // Nothing to store: the operation ends with this step.
        } else if !e.stores.is_empty() {
            let (slot, w) = e.stores.remove(0);
            self.world.words[slot as usize] = w;
            if !e.stores.is_empty() {
                self.threads[t].phase = Phase::Engine(e);
                return;
            }
        }
        self.world.lock = None;
        match e.queued {
            Some(w) => self.threads[t].phase = Phase::Blocked(w),
            None => self.finish_op(t, e.result),
        }
    }

    /// `State::pin`.
    fn pin(&mut self, o: usize) {
        let ob = &mut self.world.objs[o];
        if ob.promoted {
            return;
        }
        ob.holds += 1;
        if ob.pinned {
            return;
        }
        let prev = self.world.words[ob.slot as usize];
        self.world.words[ob.slot as usize] = prev | fs::WAITERS;
        ob.pinned = true;
        let s = fs::state_of(prev);
        ob.k = match ob.kind {
            K::Manual | K::Auto => (s != 0) as u32,
            K::Sem => s.min(ob.max),
        };
    }

    /// `State::release_pin`: the store it would make.
    fn release_pin(&mut self, o: usize, stores: &mut Vec<(u32, u64)>) {
        let ob = &mut self.world.objs[o];
        if ob.promoted || !ob.pinned || ob.holds > 0 || !ob.any.is_empty() || !ob.all.is_empty() {
            return;
        }
        ob.pinned = false;
        stores.push((ob.slot, fs::word(ob.tag, ob.k)));
    }

    fn unpin(&mut self, o: usize, stores: &mut Vec<(u32, u64)>) {
        let ob = &mut self.world.objs[o];
        if !ob.promoted {
            ob.holds = ob.holds.saturating_sub(1);
        }
        self.release_pin(o, stores);
    }

    fn signaled(&self, o: usize) -> bool {
        let ob = &self.world.objs[o];
        assert!(ob.promoted || ob.pinned, "the model read an unpinned object");
        ob.k > 0
    }

    fn acquire(&mut self, o: usize) {
        let ob = &mut self.world.objs[o];
        match ob.kind {
            K::Manual => {}
            K::Auto => ob.k = 0,
            K::Sem => ob.k -= 1,
        }
    }

    fn try_acquire(&mut self, objs: &[usize], all: bool) -> Option<u32> {
        if all {
            if !objs.iter().all(|&o| self.signaled(o)) {
                return None;
            }
            for &o in objs {
                self.acquire(o);
            }
            return Some(0);
        }
        let i = objs.iter().position(|&o| self.signaled(o))?;
        self.acquire(objs[i]);
        Some(i as u32)
    }

    fn dequeue(&mut self, w: usize, stores: &mut Vec<(u32, u64)>) {
        for o in self.world.waiters[w].objs.clone() {
            let ob = &mut self.world.objs[o];
            ob.any.retain(|&x| x != w);
            ob.all.retain(|&x| x != w);
            self.release_pin(o, stores);
        }
    }

    /// `State::wake`.
    fn wake(&mut self, o: usize, stores: &mut Vec<(u32, u64)>) {
        for w in self.world.objs[o].all.clone() {
            if self.world.waiters[w].done.is_some() {
                continue;
            }
            let objs = self.world.waiters[w].objs.clone();
            if let Some(i) = self.try_acquire(&objs, true) {
                self.world.waiters[w].done = Some(R::Object(i));
                self.dequeue(w, stores);
            }
        }
        for w in self.world.objs[o].any.clone() {
            if self.world.waiters[w].done.is_some() {
                continue;
            }
            if !self.signaled(o) {
                break;
            }
            let index = self.world.waiters[w].objs.iter().position(|&x| x == o).unwrap() as u32;
            self.acquire(o);
            self.world.waiters[w].done = Some(R::Object(index));
            self.dequeue(w, stores);
        }
    }

    /// The operation's work under the lock, after its pins.
    fn compute(&mut self, _t: usize, e: &mut Eng) {
        let op = self.threads[_t].ops[self.threads[_t].next].clone();
        let mut stores = Vec::new();
        match op {
            Op::Set(o) | Op::Reset(o) => {
                let to = matches!(op, Op::Set(_)) as u32;
                let prev = self.world.objs[o].k;
                self.world.objs[o].k = to;
                if to == 1 {
                    self.wake(o, &mut stores);
                }
                e.result = Some(R::Prev(prev));
            }
            Op::Release(o, n) => {
                let ob = &self.world.objs[o];
                let prev = ob.k;
                if prev as u64 + n as u64 > ob.max as u64 {
                    e.result = Some(R::Limit);
                } else {
                    self.world.objs[o].k += n;
                    self.wake(o, &mut stores);
                    e.result = Some(R::Prev(prev));
                }
            }
            Op::Wait(ref objs, zero) | Op::WaitAll(ref objs, zero) => {
                let all = matches!(op, Op::WaitAll(..));
                let objs = objs.clone();
                if let Some(i) = self.try_acquire(&objs, all) {
                    e.result = Some(R::Object(i));
                } else if zero {
                    e.result = Some(R::Timeout);
                } else {
                    let w = self.world.waiters.len();
                    self.world.waiters.push(Waiter { objs: objs.clone(), done: None });
                    for &o in &objs {
                        if all {
                            self.world.objs[o].all.push(w);
                        } else {
                            self.world.objs[o].any.push(w);
                        }
                    }
                    e.queued = Some(w);
                }
            }
            Op::Recycle(o, state) => {
                let ob = &mut self.world.objs[o];
                assert!(ob.any.is_empty() && ob.all.is_empty(), "a waiter holds its objects");
                // `ObjRef::drop` frees the slot (SLOW, the old tag), then
                // `Arena::alloc` gives it to the new object: the maximum,
                // then the word with the next tag.
                let slot = ob.slot;
                stores.push((slot, fs::SLOW | fs::word(ob.tag, 0)));
                ob.tag = fs::next_tag(ob.tag);
                ob.k = state;
                ob.gone = true;
                ob.pinned = false;
                ob.holds = 0;
                stores.push((slot, fs::word(ob.tag, state)));
                e.result = Some(R::Prev(0));
                e.pinned.clear();
            }
            Op::Promote(o) => {
                let ob = &mut self.world.objs[o];
                assert!(ob.any.is_empty() && ob.all.is_empty(), "scenarios promote objects nobody waits on");
                ob.promoted = true;
                ob.pinned = false;
                ob.holds = 0;
                stores.push((ob.slot, fs::SLOW | fs::word(ob.tag, 0)));
                e.result = Some(R::Prev(0));
                e.pinned.clear();
            }
        }
        for o in std::mem::take(&mut e.pinned) {
            self.unpin(o, &mut stores);
        }
        e.stores = stores;
    }

    /// The state of object `o` now: the engine's while pinned or promoted,
    /// else the word's.
    fn state_of(&self, o: usize) -> u32 {
        let ob = &self.world.objs[o];
        if ob.promoted || ob.pinned { ob.k } else { fs::state_of(self.world.words[ob.slot as usize]) }
    }
}

impl World {
    fn empty() -> World {
        World {
            words: Vec::new(),
            maxes: Vec::new(),
            entries: Vec::new(),
            objs: Vec::new(),
            waiters: Vec::new(),
            lock: None,
        }
    }
}

/// The sequential specification: apply `op` to `st`; its result, if it
/// can have `want` there.
fn spec(kinds: &[(K, u32, u32)], st: &mut [u32], op: &Op, want: Option<R>, relaxed: bool) -> bool {
    // The last `kinds.len()` entries are the objects' "gone" flags.
    let n = kinds.len();
    let objs_of = |op: &Op| match op {
        Op::Set(o) | Op::Reset(o) | Op::Release(o, _) | Op::Promote(o) | Op::Recycle(o, _) => vec![*o],
        Op::Wait(objs, _) | Op::WaitAll(objs, _) => objs.clone(),
    };
    if let Op::Recycle(o, state) = op {
        st[*o] = *state;
        st[n + o] = 1;
        return want == Some(R::Prev(0));
    }
    if objs_of(op).iter().any(|&o| st[n + o] != 0) {
        return want == Some(R::Invalid);
    }
    let signaled = |st: &[u32], o: usize| st[o] > 0;
    let take = |st: &mut [u32], o: usize| match kinds[o].0 {
        K::Manual => {}
        K::Auto => st[o] = 0,
        K::Sem => st[o] -= 1,
    };
    match op {
        Op::Set(o) | Op::Reset(o) => {
            let to = matches!(op, Op::Set(_)) as u32;
            let prev = st[*o];
            st[*o] = to;
            want == Some(R::Prev(prev))
        }
        Op::Release(o, n) => {
            if st[*o] as u64 + *n as u64 > kinds[*o].2 as u64 {
                want == Some(R::Limit)
            } else {
                let prev = st[*o];
                st[*o] += n;
                want == Some(R::Prev(prev))
            }
        }
        Op::Promote(_) => want == Some(R::Prev(0)),
        Op::Recycle(..) => unreachable!("handled above"),
        Op::Wait(objs, _) => match want {
            Some(R::Object(i)) => {
                let i = i as usize;
                let lowest = objs.iter().position(|&o| signaled(st, o));
                let ok = if relaxed { signaled(st, objs[i]) } else { lowest == Some(i) };
                if ok {
                    take(st, objs[i]);
                }
                ok
            }
            Some(R::Timeout) => !objs.iter().any(|&o| signaled(st, o)),
            _ => false,
        },
        Op::WaitAll(objs, _) => match want {
            Some(R::Object(0)) => {
                let ok = objs.iter().all(|&o| signaled(st, o));
                if ok {
                    for &o in objs {
                        take(st, o);
                    }
                }
                ok
            }
            Some(R::Timeout) => !objs.iter().all(|&o| signaled(st, o)),
            _ => false,
        },
    }
}

/// Is `history` linearizable to `fin`? Forever-blocked waits must be
/// unsatisfiable at the end.
fn linearizable(s: &Scenario, history: &[Done], fin: &[u32], relaxed: bool) -> bool {
    let done: Vec<&Done> = history.iter().filter(|d| d.result.is_some()).collect();
    let blocked: Vec<&Done> = history.iter().filter(|d| d.result.is_none()).collect();
    let mut init: Vec<u32> = s.objects.iter().map(|o| o.1).collect();
    init.extend(s.objects.iter().map(|_| 0));
    fn search(
        s: &Scenario,
        done: &[&Done],
        used: &mut [bool],
        st: &mut [u32],
        fin: &[u32],
        blocked: &[&Done],
        relaxed: bool,
    ) -> bool {
        if used.iter().all(|&u| u) {
            if st[..fin.len()] != *fin {
                return false;
            }
            // A waiter still queued must not be satisfiable now.
            return blocked.iter().all(|b| match &b.op {
                Op::Wait(objs, _) => !objs.iter().any(|&o| st[o] > 0),
                Op::WaitAll(objs, _) => !objs.iter().all(|&o| st[o] > 0),
                _ => true,
            });
        }
        for i in 0..done.len() {
            if used[i] {
                continue;
            }
            // Real time: nothing unused may have ended before this began.
            if (0..done.len()).any(|j| !used[j] && j != i && done[j].end < done[i].start) {
                continue;
            }
            let mut next = st.to_vec();
            if !spec(&s.objects, &mut next, &done[i].op, done[i].result, relaxed) {
                continue;
            }
            used[i] = true;
            let ok = search(s, done, used, &mut next, fin, blocked, relaxed);
            used[i] = false;
            if ok {
                return true;
            }
        }
        false
    }
    let mut used = vec![false; done.len()];
    search(s, &done, &mut used, &mut init.clone(), fin, &blocked, relaxed)
}

/// The word invariants at quiescence: pinned exactly while a waiter is
/// queued, SLOW exactly when promoted, the tag intact, and the state the
/// engine's while pinned.
fn word_invariants(st: &State) -> Result<(), String> {
    for (i, o) in st.world.objs.iter().enumerate() {
        let w = st.world.words[o.slot as usize];
        if o.promoted {
            if w & fs::SLOW == 0 {
                return Err(format!("object {i}: promoted but not SLOW: {w:#x}"));
            }
            continue;
        }
        if w & fs::SLOW != 0 || fs::tag_of(w) != o.tag {
            return Err(format!("object {i}: bad word {w:#x}"));
        }
        let queued = !o.any.is_empty() || !o.all.is_empty();
        if o.holds != 0 || o.pinned != queued || (w & fs::WAITERS != 0) != queued {
            return Err(format!("object {i}: pinned {} holds {} queued {queued} word {w:#x}", o.pinned, o.holds));
        }
    }
    Ok(())
}

/// Explore every interleaving of `s`.
pub fn explore(s: &Scenario) -> Report {
    quiet_pauses();
    let mut report = Report::default();
    let mut stack = vec![State::new(s)];
    while let Some(st) = stack.pop() {
        let runnable: Vec<usize> = (0..st.threads.len()).filter(|&t| st.runnable(t, s.timeouts)).collect();
        if runnable.is_empty() {
            report.executions += 1;
            report.steps += st.step as u64;
            check(s, &st, &mut report);
            continue;
        }
        for &t in runnable.iter().rev() {
            let mut next = st.clone();
            next.step(t);
            stack.push(next);
        }
    }
    report
}

fn check(s: &Scenario, st: &State, report: &mut Report) {
    if report.failures.len() >= 5 {
        return;
    }
    let mut history = st.history.clone();
    // Threads still blocked: their waits never ended.
    for th in &st.threads {
        if let Phase::Blocked(_) = th.phase {
            history.push(Done { op: th.ops[th.next].clone(), result: None, start: th.start, end: usize::MAX });
        }
        if !matches!(th.phase, Phase::Blocked(_) | Phase::Idle)
            || (th.next < th.ops.len() && matches!(th.phase, Phase::Idle))
        {
            report.failures.push(format!("a thread is stuck: {:?}", th.phase));
            return;
        }
    }
    if st.world.lock.is_some() {
        report.failures.push("the engine lock is held at the end".into());
        return;
    }
    if let Err(e) = word_invariants(st) {
        report.failures.push(format!("{e}\nhistory: {history:#?}"));
        return;
    }
    let fin: Vec<u32> = (0..st.world.objs.len()).map(|o| st.state_of(o)).collect();
    if linearizable(s, &history, &fin, false) {
        return;
    }
    if s.relaxed_index && linearizable(s, &history, &fin, true) {
        report.relaxed_needed += 1;
        return;
    }
    report.failures.push(format!("not linearizable: final {fin:?}\nhistory: {history:#?}"));
}
