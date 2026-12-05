//! Validation of the fast-sync path (D421) without `/dev/ntsync` (D239):
//!
//! 1. **The protocol, exhaustively** ([`super::model`]): every interleaving
//!    of small scenarios, the guest's own code against the engine's pin
//!    protocol, checked for linearizability and lost wake-ups.
//! 2. **The engine, differentially**: random operation sequences run on an
//!    engine with the arena (guest fast path first, gateway on `None`) and
//!    on one without (the engine as it was before D421), which must give
//!    the same result for every operation, the same states and the same
//!    queued waiters, with blocked waiters on their own threads.
//! 3. **The engine, concurrently**: real threads mixing guest CAS paths and
//!    engine calls, checked by invariants that a race would break (no
//!    lost wake-up within a generous timeout, every token taken once,
//!    wait-all atomic).
//!
//! `MINWINE_FASTSYNC_STRESS=<n>` multiplies the differential seeds and the
//! stress iterations, for long validation runs.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use nt_abi::SyncKind;
use nt_types::Handle;
use nt_types::fastsync::{self as fs, Memory, Waited};

use super::model::{K, Op, Scenario, explore};
use super::*;
use crate::handles::{Access, Entry, HandleTable, Object};
use crate::sync::{Engine, SyncBackend, SyncError, SyncObject, Timeout, Woken};
use crate::waits::SyncHandle;

fn scale() -> u64 {
    std::env::var("MINWINE_FASTSYNC_STRESS").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1)
}

// ------------------------------------------------------------ 1. the model

fn run(name: &str, s: Scenario) -> super::model::Report {
    let r = explore(&s);
    println!(
        "{name}: {} interleavings, {} steps, {} needed the relaxed wait-any index",
        r.executions, r.steps, r.relaxed_needed
    );
    assert!(r.failures.is_empty(), "{name}: {}", r.failures.join("\n\n"));
    assert!(r.executions > 1, "{name}: explored nothing");
    r
}

fn scenario(objects: Vec<(K, u32, u32)>, threads: Vec<Vec<Op>>) -> Scenario {
    Scenario { objects, threads, timeouts: false, relaxed_index: false, spin: 0 }
}

#[test]
fn model_a_guest_set_and_a_queued_waiter_never_miss_each_other() {
    for kind in [K::Auto, K::Manual] {
        run(
            "set vs blocking wait",
            scenario(vec![(kind, 0, 1)], vec![vec![Op::Set(0)], vec![Op::Wait(vec![0], false)]]),
        );
        // Two blocking waiters: an auto event releases one, a manual both.
        let r = run(
            "set vs two blocking waits",
            scenario(
                vec![(kind, 0, 1)],
                vec![vec![Op::Set(0)], vec![Op::Wait(vec![0], false)], vec![Op::Wait(vec![0], false)]],
            ),
        );
        assert!(r.executions > 10);
    }
}

/// D422: a blocking wait scans its words a few more times before it takes
/// the gateway, so a signaller meanwhile stays on its CAS.
#[test]
fn model_spinning_waits_race_signallers_and_engine_waiters() {
    for kind in [K::Auto, K::Manual] {
        let mut s = scenario(vec![(kind, 0, 1)], vec![vec![Op::Set(0)], vec![Op::Wait(vec![0], false)]]);
        s.spin = 2;
        run("spinning wait vs set", s);
    }
    let mut s = scenario(
        vec![(K::Auto, 0, 1)],
        vec![vec![Op::Set(0)], vec![Op::Wait(vec![0], false)], vec![Op::Wait(vec![0], false)]],
    );
    s.spin = 1;
    run("two spinning waits vs set", s);
    let mut s = scenario(
        vec![(K::Auto, 0, 1)],
        vec![vec![Op::Wait(vec![0], false)], vec![Op::Set(0), Op::Wait(vec![0], true)]],
    );
    (s.spin, s.timeouts) = (2, true);
    run("spinning wait with timeout vs set and poll", s);
    let mut s = scenario(
        vec![(K::Sem, 0, 2)],
        vec![
            vec![Op::Release(0, 1), Op::Release(0, 1)],
            vec![Op::Wait(vec![0], false)],
            vec![Op::WaitAll(vec![0], false)],
        ],
    );
    s.spin = 1;
    run("spinning wait vs wait-all vs releases", s);
    let mut s = scenario(
        vec![(K::Auto, 0, 1), (K::Auto, 0, 1)],
        vec![vec![Op::Wait(vec![0, 1], false)], vec![Op::Set(1), Op::Set(0)]],
    );
    (s.spin, s.relaxed_index) = (2, true);
    run("spinning wait-any vs sets", s);
}

#[test]
fn model_timeouts_give_the_word_back() {
    let mut s = scenario(
        vec![(K::Auto, 0, 1)],
        vec![vec![Op::Wait(vec![0], false)], vec![Op::Set(0), Op::Wait(vec![0], true)]],
    );
    s.timeouts = true;
    run("blocking wait with timeout vs set and poll", s);
}

#[test]
fn model_guest_and_engine_waits_share_an_auto_event() {
    run(
        "poll vs blocking wait vs set",
        scenario(
            vec![(K::Auto, 1, 1)],
            vec![vec![Op::Wait(vec![0], true)], vec![Op::Wait(vec![0], false)], vec![Op::Set(0)]],
        ),
    );
    run(
        "reset vs set vs poll",
        scenario(
            vec![(K::Manual, 0, 1)],
            vec![vec![Op::Set(0), Op::Reset(0)], vec![Op::Wait(vec![0], true)], vec![Op::Set(0)]],
        ),
    );
}

#[test]
fn model_semaphores_count_every_release_and_take_once() {
    run(
        "releases vs blocking wait vs poll",
        scenario(
            vec![(K::Sem, 0, 2)],
            vec![
                vec![Op::Release(0, 1), Op::Release(0, 1)],
                vec![Op::Wait(vec![0], false)],
                vec![Op::Wait(vec![0], true)],
            ],
        ),
    );
    run(
        "releases at the limit",
        scenario(
            vec![(K::Sem, 1, 2)],
            vec![vec![Op::Release(0, 1)], vec![Op::Release(0, 1)], vec![Op::Wait(vec![0], true)]],
        ),
    );
}

#[test]
fn model_wait_all_is_satisfied_by_guest_signals() {
    run(
        "wait-all vs guest set and release",
        scenario(
            vec![(K::Auto, 0, 1), (K::Sem, 0, 1)],
            vec![vec![Op::WaitAll(vec![0, 1], false)], vec![Op::Set(0)], vec![Op::Release(1, 1)]],
        ),
    );
    run(
        "wait-all vs a guest poll of one of its objects",
        scenario(
            vec![(K::Auto, 0, 1), (K::Sem, 1, 1)],
            vec![vec![Op::WaitAll(vec![0, 1], false)], vec![Op::Set(0)], vec![Op::Wait(vec![1], true)]],
        ),
    );
}

#[test]
fn model_wait_any_takes_a_signalled_index() {
    // A set of 0 that ends before a set of 1 begins, both while the scan
    // runs: a scan that passed 0 before the first set and took 1 after the
    // second returns 1 while 0 is signalled. D421 accepts it (the index is
    // that of an object the wait took); the strict rule (the lowest index
    // at some linearization point) finds every such interleaving, and the
    // relaxed one must hold in all of them.
    for threads in [
        vec![vec![Op::Wait(vec![0, 1], true)], vec![Op::Set(0), Op::Set(1)]],
        vec![vec![Op::Wait(vec![0, 1], true)], vec![Op::Set(1)], vec![Op::Set(0)]],
    ] {
        let mut s = scenario(vec![(K::Auto, 0, 1), (K::Auto, 0, 1)], threads);
        s.relaxed_index = true;
        let r = run("wait-any vs ordered sets", s);
        assert!(r.relaxed_needed > 0, "the strict rule should find the relaxed case");
        assert!(r.relaxed_needed < r.executions, "most interleavings are strict");
    }
    // A single-object wait is always strict.
    run(
        "single wait vs set and reset",
        scenario(vec![(K::Manual, 0, 1)], vec![vec![Op::Wait(vec![0], true)], vec![Op::Set(0), Op::Reset(0)]]),
    );
}

#[test]
fn model_promotion_takes_the_object_back() {
    run(
        "promote vs guest set and poll",
        scenario(vec![(K::Auto, 0, 1)], vec![vec![Op::Set(0), Op::Wait(vec![0], true)], vec![Op::Promote(0)]]),
    );
    run(
        "promote vs release",
        scenario(
            vec![(K::Sem, 0, 3)],
            vec![vec![Op::Release(0, 2)], vec![Op::Promote(0)], vec![Op::Wait(vec![0], true)]],
        ),
    );
}

#[test]
fn model_a_stale_entry_never_changes_a_new_object() {
    run(
        "stale set vs recycle",
        scenario(vec![(K::Auto, 0, 1)], vec![vec![Op::Set(0), Op::Wait(vec![0], true)], vec![Op::Recycle(0, 0)]]),
    );
    run(
        "stale release vs recycle",
        scenario(vec![(K::Sem, 0, 5)], vec![vec![Op::Release(0, 1)], vec![Op::Recycle(0, 3)]]),
    );
}

/// The larger scenarios, for validation runs: `cargo test -p nt-layer
/// fastsync -- --ignored --nocapture`.
#[test]
#[ignore = "minutes; run for validation"]
fn model_larger_scenarios() {
    run(
        "two set/poll threads vs a blocking waiter, manual",
        scenario(
            vec![(K::Manual, 0, 1)],
            vec![
                vec![Op::Set(0), Op::Reset(0)],
                vec![Op::Wait(vec![0], true), Op::Set(0)],
                vec![Op::Wait(vec![0], false)],
            ],
        ),
    );
    let mut s = scenario(
        vec![(K::Auto, 0, 1), (K::Sem, 0, 2)],
        vec![
            vec![Op::Set(0), Op::Release(1, 1)],
            vec![Op::Wait(vec![0, 1], false)],
            vec![Op::WaitAll(vec![0, 1], false)],
        ],
    );
    s.timeouts = true;
    s.relaxed_index = true;
    run("wait-any and wait-all over two objects with timeouts", s);
    let mut s = scenario(
        vec![(K::Auto, 0, 1)],
        vec![vec![Op::Set(0)], vec![Op::Wait(vec![0], false)], vec![Op::Wait(vec![0], false)]],
    );
    s.spin = 2;
    run("two spinning waits (two extra scans) vs set", s);
    run(
        "semaphore: two releasers vs two blocking waiters",
        scenario(
            vec![(K::Sem, 0, 2)],
            vec![
                vec![Op::Release(0, 1)],
                vec![Op::Release(0, 2)],
                vec![Op::Wait(vec![0], false)],
                vec![Op::Wait(vec![0], false)],
            ],
        ),
    );
}

// ------------------------------------------------------------ helpers

/// A process's sync objects as the guest sees them: an engine, its handle
/// table and, with the fast path, the arena both share.
struct Proc {
    engine: Engine,
    arena: Option<Arc<Arena>>,
    table: HandleTable,
}

impl Proc {
    fn new(fast: bool) -> Proc {
        let engine = Engine::new();
        let mut table = HandleTable::new(HandleTable::DEFAULT_LIMIT);
        let arena = fast.then(|| Arena::new().unwrap());
        if let Some(a) = &arena {
            engine.set_fast_arena(a.clone()).unwrap();
            table.attach_fast(a.clone());
        }
        Proc { engine, arena, table }
    }

    fn insert(&mut self, kind: SyncKind, obj: SyncObject) -> Handle {
        let h = Arc::new(SyncHandle { kind, obj, name: None, timer: None });
        let access = nt_types::sync::event::ALL_ACCESS;
        self.table
            .insert_entry(Entry { object: Object::Sync(h), access: Access(access), inherit: false, protect: false })
            .unwrap()
    }

    fn event(&mut self, manual: bool, signaled: bool) -> Handle {
        let o = self.engine.create_event_fast(manual, signaled);
        self.insert(SyncKind::Event, o)
    }

    fn semaphore(&mut self, count: u32, max: u32) -> Handle {
        let o = self.engine.create_semaphore_fast(count, max).unwrap();
        self.insert(SyncKind::Semaphore, o)
    }

    fn obj(&self, h: Handle) -> SyncObject {
        match &self.table.get(h).unwrap().object {
            Object::Sync(s) => s.obj.clone(),
            _ => unreachable!(),
        }
    }

    fn close(&mut self, h: Handle) {
        self.table.remove(h).unwrap();
    }
}

/// What a guest call does: the fast path, else the gateway (the engine).
#[derive(Clone)]
struct Guest {
    engine: Engine,
    arena: Option<Arc<Arena>>,
}

impl Guest {
    fn of(p: &Proc) -> Guest {
        Guest { engine: p.engine.clone(), arena: p.arena.clone() }
    }

    fn mem(&self) -> Option<&Arena> {
        self.arena.as_deref()
    }

    fn set(&self, h: Handle, o: &SyncObject) -> u32 {
        if let Some(prev) = self.mem().and_then(|m| fs::set_event(m, h.0)) {
            return prev;
        }
        self.engine.set_event(o).unwrap() as u32
    }

    fn reset(&self, h: Handle, o: &SyncObject) -> u32 {
        if let Some(prev) = self.mem().and_then(|m| fs::reset_event(m, h.0)) {
            return prev;
        }
        self.engine.reset_event(o).unwrap() as u32
    }

    /// The previous count, or `None` past the limit.
    fn release(&self, h: Handle, o: &SyncObject, n: u32) -> Option<u32> {
        if let Some(r) = self.mem().and_then(|m| fs::release_semaphore(m, h.0, n as i32)) {
            return r.ok();
        }
        match self.engine.release_semaphore(o, n) {
            Ok(p) => Some(p),
            Err(SyncError::Overflow) => None,
            Err(e) => panic!("release: {e:?}"),
        }
    }

    /// A non-alertable wait-any: the index, or `None` on a timeout.
    fn wait(&self, hs: &[Handle], os: &[&SyncObject], owner: u32, timeout: Timeout) -> Option<u32> {
        let zero = timeout == Timeout::Relative(Duration::ZERO);
        let raw: Vec<u64> = hs.iter().map(|h| h.0).collect();
        // A wait that would block spins on its words first, as kernelbase
        // does (D422); the rounds stand in for its 2 µs.
        let fast = |m: &Arena| {
            fs::wait_any(m, &raw, zero).or_else(|| {
                (!zero)
                    .then(|| {
                        fs::wait_any_spinning(m, &raw, 256, || {
                            std::hint::spin_loop();
                            true
                        })
                    })
                    .flatten()
            })
        };
        match self.mem().and_then(fast) {
            Some(Waited::Object(i)) => return Some(i),
            Some(Waited::Timeout) => return None,
            None => {}
        }
        match self.engine.wait(os, false, owner, timeout) {
            Ok(w) => Some(w.index),
            Err(SyncError::Timeout) => None,
            Err(e) => panic!("wait: {e:?}"),
        }
    }
}

/// Every fast object's word as the engine left it: pinned exactly while a
/// waiter is queued (here: never, at quiescence), its state the engine's.
fn assert_words_quiet(p: &Proc, objs: &[(Handle, SyncObject)]) {
    let Some(a) = &p.arena else { return };
    for (h, o) in objs {
        let Some(slot) = Engine::fast_slot(o) else { continue };
        let w = a.word(slot.index).load(SeqCst);
        assert_eq!(w & (fs::SLOW | fs::WAITERS), 0, "{h:?}: word {w:#x} still pinned or slow");
        assert_eq!(fs::tag_of(w), slot.tag, "{h:?}: tag");
        let state = match p.engine.read_event(o) {
            Ok((_, s)) => s as u32,
            Err(_) => p.engine.read_semaphore(o).unwrap().0,
        };
        assert_eq!(fs::state_of(a.word(slot.index).load(SeqCst)), state, "{h:?}: the word is the state");
        let e = fs::Entry::decode(a.entry(fs::handle_index(h.0).unwrap())).expect("a published entry");
        assert_eq!((e.slot, e.tag), (slot.index, slot.tag), "{h:?}: entry");
    }
}

// ------------------------------------------------------------ 2. differential

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// One side of the differential run.
struct Side {
    p: Proc,
    g: Guest,
    objs: Vec<(Handle, SyncObject, bool)>,
    waiters: Vec<thread::JoinHandle<Result<Woken, SyncError>>>,
}

impl Side {
    fn new(fast: bool) -> Side {
        let p = Proc::new(fast);
        let g = Guest::of(&p);
        Side { p, g, objs: Vec::new(), waiters: Vec::new() }
    }

    fn make(&mut self, kind: u64, init: u32, max: u32) {
        let (h, sem) = match kind {
            0 => (self.p.event(false, init != 0), false),
            1 => (self.p.event(true, init != 0), false),
            _ => (self.p.semaphore(init.min(max), max), true),
        };
        let o = self.p.obj(h);
        self.objs.push((h, o, sem));
    }

    fn states(&self) -> Vec<(bool, u32)> {
        self.objs
            .iter()
            .map(|(_, o, sem)| {
                if *sem {
                    (true, self.p.engine.read_semaphore(o).unwrap().0)
                } else {
                    let (manual, s) = self.p.engine.read_event(o).unwrap();
                    (manual, s as u32)
                }
            })
            .collect()
    }

    /// Wait until `n` waiters are queued (a spawned waiter has queued).
    fn settle(&self, n: usize) {
        let start = Instant::now();
        while self.p.engine.waiters() != n {
            assert!(start.elapsed() < Duration::from_secs(10), "waiters never settled at {n}");
            thread::yield_now();
        }
    }
}

/// One random operation, the same on both sides: its result as a string.
fn step(side: &mut Side, op: u64, a: &[u64; 4]) -> String {
    let n = side.objs.len();
    let pick = |i: u64| (i as usize) % n;
    let owner = 100;
    match op {
        0 | 1 => {
            let (h, o, sem) = &side.objs[pick(a[0])];
            if *sem {
                format!("release {:?}", side.g.release(*h, o, 1 + (a[1] % 3) as u32))
            } else {
                format!("set {}", side.g.set(*h, o))
            }
        }
        2 => {
            let (h, o, sem) = &side.objs[pick(a[0])];
            if *sem { "-".into() } else { format!("reset {}", side.g.reset(*h, o)) }
        }
        3 => {
            let (_, o, sem) = &side.objs[pick(a[0])];
            if *sem { "-".into() } else { format!("pulse {:?}", side.p.engine.pulse_event(o)) }
        }
        4..=6 => {
            // A zero-timeout wait-any over 1 to 4 objects, the guest's.
            let k = 1 + (a[1] % 4) as usize;
            let idx: Vec<usize> = (0..k).map(|j| pick(a[0].wrapping_add((j as u64).wrapping_mul(a[2])))).collect();
            let hs: Vec<Handle> = idx.iter().map(|&i| side.objs[i].0).collect();
            let os: Vec<&SyncObject> = idx.iter().map(|&i| &side.objs[i].1).collect();
            format!("wait {:?}", side.g.wait(&hs, &os, owner, Timeout::Relative(Duration::ZERO)))
        }
        7 => {
            // A zero-timeout wait-all (the gateway's), distinct objects.
            let mut idx: Vec<usize> = (0..1 + (a[1] % 3) as usize).map(|j| pick(a[0].wrapping_add(j as u64))).collect();
            idx.sort_unstable();
            idx.dedup();
            let os: Vec<&SyncObject> = idx.iter().map(|&i| &side.objs[i].1).collect();
            format!("wait-all {:?}", side.p.engine.wait(&os, true, owner, Timeout::Relative(Duration::ZERO)))
        }
        8 if side.waiters.len() < 6 => {
            // A blocked waiter on its own thread: wait-any or wait-all.
            let all = a[1].is_multiple_of(3);
            let mut idx: Vec<usize> = (0..1 + (a[2] % 3) as usize).map(|j| pick(a[0].wrapping_add(j as u64))).collect();
            if all {
                idx.sort_unstable();
                idx.dedup();
            }
            let os: Vec<SyncObject> = idx.iter().map(|&i| side.objs[i].1.clone()).collect();
            let e = side.p.engine.clone();
            let before = e.waiters();
            let tid = 200 + side.waiters.len() as u32;
            side.waiters.push(thread::spawn(move || {
                let refs: Vec<&SyncObject> = os.iter().collect();
                e.wait(&refs, all, tid, Timeout::Relative(Duration::from_secs(60)))
            }));
            // It either queued or was satisfied at once.
            let start = Instant::now();
            while side.p.engine.waiters() == before && !side.waiters.last().unwrap().is_finished() {
                assert!(start.elapsed() < Duration::from_secs(10));
                thread::yield_now();
            }
            format!("spawned (all {all})")
        }
        9 => {
            // An engine set or release (a caller with a previous-state
            // pointer, or a timer, goes to the gateway).
            let (_, o, sem) = &side.objs[pick(a[0])];
            if *sem {
                format!("engine release {:?}", side.p.engine.release_semaphore(o, 1))
            } else {
                format!("engine set {:?}", side.p.engine.set_event(o))
            }
        }
        10 => {
            // Close a handle and make a new object in its place.
            let i = pick(a[0]);
            let (h, _, _) = side.objs.remove(i);
            side.p.close(h);
            side.make(a[1] % 3, (a[2] % 2) as u32, 1 + (a[3] % 4) as u32);
            let last = side.objs.pop().unwrap();
            side.objs.insert(i, last);
            "recycled".into()
        }
        _ => "-".into(),
    }
}

fn differential(seed: u64, ops: usize) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let (mut on, mut off) = (Side::new(true), Side::new(false));
    for _ in 0..2 + rng.below(4) {
        let (k, init, max) = (rng.below(3), rng.below(3) as u32, 1 + rng.below(4) as u32);
        on.make(k, init, max);
        off.make(k, init, max);
    }
    for i in 0..ops {
        let op = rng.below(11);
        let a = [rng.next(), rng.next(), rng.next(), rng.next()];
        let r_on = step(&mut on, op, &a);
        let r_off = step(&mut off, op, &a);
        assert_eq!(r_on, r_off, "seed {seed} op {i} ({op})");
        // The same waiters queued, the same states.
        let (q_on, q_off) = (on.p.engine.waiters(), off.p.engine.waiters());
        assert_eq!(q_on, q_off, "seed {seed} op {i}: queued waiters");
        on.settle(q_on);
        assert_eq!(on.states(), off.states(), "seed {seed} op {i}: states");
    }
    // Everything still queued ends; every waiter's outcome must match.
    on.p.engine.cancel_all(None);
    off.p.engine.cancel_all(None);
    let r_on: Vec<_> = on.waiters.drain(..).map(|j| j.join().unwrap()).collect();
    let r_off: Vec<_> = off.waiters.drain(..).map(|j| j.join().unwrap()).collect();
    assert_eq!(r_on, r_off, "seed {seed}: waiter outcomes");
    let objs: Vec<(Handle, SyncObject)> = on.objs.iter().map(|(h, o, _)| (*h, o.clone())).collect();
    assert_words_quiet(&on.p, &objs);
}

#[test]
fn differential_against_the_engine_without_the_fast_path() {
    let seeds = 200 * scale();
    for seed in 0..seeds {
        differential(seed, 120);
    }
    println!("differential: {seeds} seeds of 120 operations matched");
}

// ------------------------------------------------------------ 3. concurrent

/// Two threads bounce a token through two auto-reset events, each side
/// setting through the guest path and waiting through the guest path, then
/// the engine with a generous timeout: a lost wake-up is a timeout.
#[test]
fn stress_ping_pong_loses_no_wake() {
    let iterations = 20_000 * scale();
    let mut p = Proc::new(true);
    let (ha, hb) = (p.event(false, false), p.event(false, false));
    let (a, b) = (p.obj(ha), p.obj(hb));
    let g = Guest::of(&p);
    let (g2, a2, b2) = (g.clone(), a.clone(), b.clone());
    let other = thread::spawn(move || {
        for i in 0..iterations {
            let got = g2.wait(&[ha], &[&a2], 2, Timeout::Relative(Duration::from_secs(10)));
            assert_eq!(got, Some(0), "pong {i}: lost wake-up");
            g2.set(hb, &b2);
        }
    });
    for i in 0..iterations {
        g.set(ha, &a);
        let got = g.wait(&[hb], &[&b], 1, Timeout::Relative(Duration::from_secs(10)));
        assert_eq!(got, Some(0), "ping {i}: lost wake-up");
    }
    other.join().unwrap();
    assert_words_quiet(&p, &[(ha, a), (hb, b)]);
}

/// Producers release a semaphore (guest path and engine path), consumers
/// take it (guest polls and blocking engine waits): every unit is taken
/// exactly once and nobody waits forever.
#[test]
fn stress_semaphore_units_are_taken_exactly_once() {
    let per_producer = 20_000 * scale();
    let (producers, consumers) = (3u64, 3u64);
    let mut p = Proc::new(true);
    let hs = p.semaphore(0, 1 << 30);
    let s = p.obj(hs);
    let g = Guest::of(&p);
    let total = per_producer * producers;
    let taken = Arc::new(AtomicU64::new(0));
    let mut threads = Vec::new();
    for c in 0..consumers {
        let (g, s, taken) = (g.clone(), s.clone(), taken.clone());
        threads.push(thread::spawn(move || {
            let mut mine = 0u64;
            let mut polls = 0u64;
            loop {
                if taken.load(SeqCst) >= total {
                    return mine;
                }
                let t = if polls.is_multiple_of(4) {
                    Timeout::Relative(Duration::from_millis(50))
                } else {
                    Timeout::Relative(Duration::ZERO)
                };
                polls += 1;
                if g.wait(&[hs], &[&s], 10 + c as u32, t) == Some(0) {
                    mine += 1;
                    taken.fetch_add(1, SeqCst);
                }
            }
        }));
    }
    let mut producers_t = Vec::new();
    for k in 0..producers {
        let (g, s, e) = (g.clone(), s.clone(), p.engine.clone());
        producers_t.push(thread::spawn(move || {
            for i in 0..per_producer {
                if (i + k).is_multiple_of(3) {
                    e.release_semaphore(&s, 1).unwrap();
                } else {
                    assert!(g.release(hs, &s, 1).is_some());
                }
            }
        }));
    }
    for t in producers_t {
        t.join().unwrap();
    }
    let start = Instant::now();
    while taken.load(SeqCst) < total {
        assert!(start.elapsed() < Duration::from_secs(30), "units left untaken: a lost wake-up");
        thread::sleep(Duration::from_millis(1));
    }
    let sum: u64 = threads.into_iter().map(|t| t.join().unwrap()).sum();
    assert_eq!(sum, total, "a unit taken twice or lost");
    assert_eq!(p.engine.read_semaphore(&s).unwrap().0, 0);
    assert_words_quiet(&p, &[(hs, s)]);
}

/// One producer passes `n` tokens through an auto-reset event to several
/// consumers, one token at a time: each set must wake exactly one consumer.
#[test]
fn stress_auto_event_tokens_wake_exactly_one() {
    let n = 20_000 * scale();
    let mut p = Proc::new(true);
    let he = p.event(false, false);
    let e = p.obj(he);
    let g = Guest::of(&p);
    let consumed = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let mut threads = Vec::new();
    for c in 0..3u32 {
        let (g, e, consumed, stop) = (g.clone(), e.clone(), consumed.clone(), stop.clone());
        threads.push(thread::spawn(move || {
            while !stop.load(SeqCst) {
                let t = if c == 0 {
                    Timeout::Relative(Duration::ZERO)
                } else {
                    Timeout::Relative(Duration::from_millis(20))
                };
                if g.wait(&[he], &[&e], 20 + c, t) == Some(0) {
                    consumed.fetch_add(1, SeqCst);
                }
            }
        }));
    }
    for i in 0..n {
        assert_eq!(g.set(he, &e), 0, "token {i}: the previous token was never taken");
        let start = Instant::now();
        while consumed.load(SeqCst) == i {
            assert!(start.elapsed() < Duration::from_secs(10), "token {i}: lost wake-up");
            std::hint::spin_loop();
        }
        assert_eq!(consumed.load(SeqCst), i + 1, "token {i} taken twice");
    }
    stop.store(true, SeqCst);
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(consumed.load(SeqCst), n);
    assert_words_quiet(&p, &[(he, e)]);
}

/// A wait-all over an auto-reset event and a semaphore, in the engine,
/// against guest signallers and guest pollers of each object: every token
/// is accounted for, so the wait-all took both of its objects or neither.
#[test]
fn stress_wait_all_stays_atomic_against_guest_cas() {
    let n = 10_000 * scale();
    let mut p = Proc::new(true);
    let (ha, hs) = (p.event(false, false), p.semaphore(0, 1 << 30));
    let (a, s) = (p.obj(ha), p.obj(hs));
    let g = Guest::of(&p);
    let stop = Arc::new(AtomicBool::new(false));
    let barrier = Arc::new(Barrier::new(4));
    // Tokens created: sets that found the event unset; units released.
    let made_a = Arc::new(AtomicU64::new(0));
    let (wins, polled_a, polled_s) =
        (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let mut threads = Vec::new();
    {
        let (e, a, s, stop, wins, barrier) =
            (p.engine.clone(), a.clone(), s.clone(), stop.clone(), wins.clone(), barrier.clone());
        threads.push(thread::spawn(move || {
            barrier.wait();
            while !stop.load(SeqCst) {
                match e.wait(&[&a, &s], true, 30, Timeout::Relative(Duration::from_millis(5))) {
                    Ok(_) => {
                        wins.fetch_add(1, SeqCst);
                    }
                    Err(SyncError::Timeout) => {}
                    Err(x) => panic!("{x:?}"),
                }
            }
        }));
    }
    {
        let (g, a, s, stop, pa, ps, barrier) =
            (g.clone(), a.clone(), s.clone(), stop.clone(), polled_a.clone(), polled_s.clone(), barrier.clone());
        threads.push(thread::spawn(move || {
            barrier.wait();
            let mut i = 0u64;
            while !stop.load(SeqCst) {
                i += 1;
                if i.is_multiple_of(40) && g.wait(&[ha], &[&a], 31, Timeout::Relative(Duration::ZERO)) == Some(0) {
                    pa.fetch_add(1, SeqCst);
                }
                if i.is_multiple_of(30) && g.wait(&[hs], &[&s], 31, Timeout::Relative(Duration::ZERO)) == Some(0) {
                    ps.fetch_add(1, SeqCst);
                }
                std::hint::spin_loop();
            }
        }));
    }
    let (ga, gs) = (g.clone(), g.clone());
    let (a2, made, b2) = (a.clone(), made_a.clone(), barrier.clone());
    let (w2, pa2) = (wins.clone(), polled_a.clone());
    let setter = thread::spawn(move || {
        b2.wait();
        for _ in 0..n {
            if ga.set(ha, &a2) == 0 {
                made.fetch_add(1, SeqCst);
            }
            // Paced: the next set once this token is taken (or soon after).
            let start = Instant::now();
            while w2.load(SeqCst) + pa2.load(SeqCst) < made.load(SeqCst) && start.elapsed() < Duration::from_millis(20)
            {
                std::hint::spin_loop();
            }
        }
    });
    let s3 = s.clone();
    let b3 = barrier.clone();
    let releaser = thread::spawn(move || {
        b3.wait();
        for i in 0..2 * n {
            gs.release(hs, &s3, 1).unwrap();
            if i.is_multiple_of(4) {
                thread::yield_now();
            }
        }
    });
    setter.join().unwrap();
    releaser.join().unwrap();
    thread::sleep(Duration::from_millis(50));
    stop.store(true, SeqCst);
    for t in threads {
        t.join().unwrap();
    }
    let final_a = p.engine.read_event(&a).unwrap().1 as u64;
    let final_s = p.engine.read_semaphore(&s).unwrap().0 as u64;
    let (w, pa, ps) = (wins.load(SeqCst), polled_a.load(SeqCst), polled_s.load(SeqCst));
    println!("wait-all: {w} wins, {pa} event polls, {ps} semaphore polls, {} event tokens", made_a.load(SeqCst));
    assert_eq!(made_a.load(SeqCst), w + pa + final_a, "event tokens");
    assert_eq!(2 * n, w + ps + final_s, "semaphore units");
    assert!(w > 0, "the wait-all never won: the test proves nothing");
    assert_words_quiet(&p, &[(ha, a), (hs, s)]);
}

/// Guest wait-any polls over four events while other threads set them:
/// every index returned was a token of that event.
#[test]
fn stress_wait_any_indexes_are_taken_tokens() {
    let n = 10_000 * scale();
    let mut p = Proc::new(true);
    let hs: Vec<Handle> = (0..4).map(|_| p.event(false, false)).collect();
    let os: Vec<SyncObject> = hs.iter().map(|&h| p.obj(h)).collect();
    let g = Guest::of(&p);
    let made: Arc<Vec<AtomicU64>> = Arc::new((0..4).map(|_| AtomicU64::new(0)).collect());
    let took: Arc<Vec<AtomicU64>> = Arc::new((0..4).map(|_| AtomicU64::new(0)).collect());
    let stop = Arc::new(AtomicBool::new(false));
    let mut pollers = Vec::new();
    for c in 0..2u32 {
        let (g, hs, os, took, stop) = (g.clone(), hs.clone(), os.clone(), took.clone(), stop.clone());
        pollers.push(thread::spawn(move || {
            let refs: Vec<&SyncObject> = os.iter().collect();
            while !stop.load(SeqCst) {
                // The engine's blocking wait now and then, so the words get
                // pinned under the pollers.
                let t = if c == 1 {
                    Timeout::Relative(Duration::from_millis(1))
                } else {
                    Timeout::Relative(Duration::ZERO)
                };
                if let Some(i) = g.wait(&hs, &refs, 40 + c, t) {
                    took[i as usize].fetch_add(1, SeqCst);
                }
            }
        }));
    }
    let mut setters = Vec::new();
    for k in 0..2u64 {
        let (g, hs, os, made) = (g.clone(), hs.clone(), os.clone(), made.clone());
        setters.push(thread::spawn(move || {
            let mut rng = Rng(k + 7);
            for _ in 0..n {
                let i = rng.below(4) as usize;
                if g.set(hs[i], &os[i]) == 0 {
                    made[i].fetch_add(1, SeqCst);
                }
            }
        }));
    }
    for t in setters {
        t.join().unwrap();
    }
    thread::sleep(Duration::from_millis(20));
    stop.store(true, SeqCst);
    for t in pollers {
        t.join().unwrap();
    }
    for i in 0..4 {
        let left = p.engine.read_event(&os[i]).unwrap().1 as u64;
        assert_eq!(made[i].load(SeqCst), took[i].load(SeqCst) + left, "event {i}");
    }
    let objs: Vec<(Handle, SyncObject)> = hs.iter().copied().zip(os.iter().cloned()).collect();
    assert_words_quiet(&p, &objs);
}

// ------------------------------------------------------------ unit cases

#[test]
fn objects_get_slots_and_entries_and_give_them_back() {
    let mut p = Proc::new(true);
    let a = p.arena.clone().unwrap();
    let h = p.event(false, true);
    assert_eq!(a.slots_in_use(), 1);
    let e = fs::Entry::decode(a.entry(fs::handle_index(h.0).unwrap())).unwrap();
    assert_eq!(e.kind, fs::Kind::AutoEvent);
    assert!(e.modify && e.synchronize);
    let tag = e.tag;
    assert_eq!(fs::wait_any(&*a, &[h.0], true), Some(Waited::Object(0)));
    p.close(h);
    assert_eq!(a.entry(fs::handle_index(h.0).unwrap()), 0, "a closed handle's entry is cleared");
    assert_eq!(a.slots_in_use(), 0, "the object went with its last handle");
    assert_ne!(a.word(e.slot).load(SeqCst) & fs::SLOW, 0, "a free slot is SLOW");
    // The slot's next object gets the next tag.
    let h2 = p.semaphore(1, 3);
    let e2 = fs::Entry::decode(a.entry(fs::handle_index(h2.0).unwrap())).unwrap();
    assert_eq!(e2.slot, e.slot);
    assert_eq!(e2.tag, fs::next_tag(tag));
    assert_eq!(fs::set_event(&*a, h.0), None, "a stale handle reaches only the gateway");
    assert_eq!(fs::release_semaphore(&*a, h2.0, 2), Some(Ok(1)));
    assert_eq!(fs::release_semaphore(&*a, h2.0, 1), Some(Err(nt_types::NtStatus::SEMAPHORE_LIMIT_EXCEEDED)));
    assert_eq!(p.engine.read_semaphore(&p.obj(h2)), Ok((3, 3)));
}

#[test]
fn rights_mutexes_timers_and_full_arenas_go_to_the_gateway() {
    let mut p = Proc::new(true);
    let a = p.arena.clone().unwrap();
    // A handle without MODIFY_STATE or SYNCHRONIZE.
    let o = p.engine.create_event_fast(false, true);
    let h = Arc::new(SyncHandle { kind: SyncKind::Event, obj: o, name: None, timer: None });
    let weak = p
        .table
        .insert_entry(Entry { object: Object::Sync(h), access: Access(0x1), inherit: false, protect: false })
        .unwrap();
    assert_eq!(fs::set_event(&*a, weak.0), None);
    assert_eq!(fs::wait_any(&*a, &[weak.0], true), None);
    // Mutexes and timers have no entry.
    let m = p.engine.create_mutex(0, 0).unwrap();
    let hm = p.insert(SyncKind::Mutant, m);
    assert_eq!(a.entry(fs::handle_index(hm.0).unwrap()), 0);
    let t = p.engine.create_event_fast(true, false);
    let ht = p.insert(SyncKind::Timer, t);
    assert_eq!(a.entry(fs::handle_index(ht.0).unwrap()), 0);
    // Past the last slot, objects are ordinary engine objects.
    let objs: Vec<SyncObject> = (0..fs::MAX_SLOTS + 2).map(|_| p.engine.create_event_fast(false, false)).collect();
    assert!(objs.iter().filter(|o| Engine::fast_slot(o).is_none()).count() >= 2);
    let plain = objs.last().unwrap().clone();
    assert_eq!(p.engine.set_event(&plain), Ok(false));
    assert_eq!(
        p.engine.wait(&[&plain], false, 1, Timeout::Relative(Duration::ZERO)),
        Ok(Woken { index: 0, abandoned: false })
    );
}

#[test]
fn a_queued_waiter_pins_the_word_until_it_leaves() {
    let mut p = Proc::new(true);
    let a = p.arena.clone().unwrap();
    let h = p.event(false, false);
    let o = p.obj(h);
    let slot = Engine::fast_slot(&o).unwrap();
    let (tx, rx) = mpsc::channel();
    let (e, o2) = (p.engine.clone(), o.clone());
    let t =
        thread::spawn(move || tx.send(e.wait(&[&o2], false, 7, Timeout::Relative(Duration::from_secs(10)))).unwrap());
    while p.engine.waiters() == 0 {
        thread::yield_now();
    }
    assert_ne!(a.word(slot.index).load(SeqCst) & fs::WAITERS, 0, "pinned while queued");
    assert_eq!(fs::set_event(&*a, h.0), None, "so the guest's set takes the gateway");
    assert_eq!(p.engine.set_event(&o), Ok(false));
    assert_eq!(rx.recv().unwrap(), Ok(Woken { index: 0, abandoned: false }));
    t.join().unwrap();
    assert_eq!(a.word(slot.index).load(SeqCst), fs::word(slot.tag, 0), "given back, the event taken");
    // A timeout gives it back too.
    assert_eq!(p.engine.wait(&[&o], false, 7, Timeout::Relative(Duration::from_millis(5))), Err(SyncError::Timeout));
    assert_eq!(a.word(slot.index).load(SeqCst), fs::word(slot.tag, 0));
}

#[test]
fn garbage_in_a_word_never_hurts_the_host() {
    let mut p = Proc::new(true);
    let a = p.arena.clone().unwrap();
    let (he, hs) = (p.event(true, false), p.semaphore(0, 3));
    let (e, s) = (p.obj(he), p.obj(hs));
    let (se, ss) = (Engine::fast_slot(&e).unwrap(), Engine::fast_slot(&s).unwrap());
    // The guest writes whatever it likes, flags and tag included.
    a.word(se.index).store(u64::MAX, SeqCst);
    a.word(ss.index).store(0x7FFF_FFFF_FFFF_FFFF, SeqCst);
    assert_eq!(p.engine.read_event(&e), Ok((true, true)));
    assert_eq!(p.engine.read_semaphore(&s), Ok((3, 3)), "clamped to the maximum");
    assert_eq!(p.engine.release_semaphore(&s, 1), Err(SyncError::Overflow));
    assert_eq!(
        p.engine.wait(&[&s], false, 1, Timeout::Relative(Duration::ZERO)),
        Ok(Woken { index: 0, abandoned: false })
    );
    // The engine wrote the words back whole: the guest path works again.
    assert_eq!(a.word(ss.index).load(SeqCst), fs::word(ss.tag, 2));
    assert_eq!(fs::reset_event(&*a, he.0), Some(1));
}

#[test]
fn promotion_makes_the_word_slow_for_good() {
    let mut p = Proc::new(true);
    let a = p.arena.clone().unwrap();
    p.engine.set_family(Arc::new(crate::family::Family::create(8, 16).unwrap())).unwrap();
    let h = p.semaphore(2, 5);
    let o = p.obj(h);
    let slot = Engine::fast_slot(&o).unwrap();
    assert_eq!(fs::release_semaphore(&*a, h.0, 1), Some(Ok(2)));
    p.engine.promote(&o).unwrap();
    assert_eq!(Engine::fast_slot(&o), None);
    assert_ne!(a.word(slot.index).load(SeqCst) & fs::SLOW, 0);
    assert_eq!(fs::release_semaphore(&*a, h.0, 1), None, "the gateway from now on");
    assert_eq!(fs::wait_any(&*a, &[h.0], true), None);
    assert_eq!(p.engine.read_semaphore(&o), Ok((3, 5)), "the guest's release moved into the family object");
    assert_eq!(
        p.engine.wait(&[&o], false, 1, Timeout::Relative(Duration::ZERO)),
        Ok(Woken { index: 0, abandoned: false })
    );
    assert_eq!(p.engine.read_semaphore(&o), Ok((2, 5)));
    // A new handle to a promoted object gets no entry.
    let again = p.insert(SyncKind::Semaphore, o.clone());
    assert_eq!(a.entry(fs::handle_index(again.0).unwrap()), 0);
}

/// The futex half of an alert word is its high half (D423; D688 rule 13,
/// written before the halves were typed): the 32 bits where `ALERTED` and
/// `SLEEPING` are, 4 bytes into the little-endian word, and not the owner's
/// thread id.
#[test]
fn an_alert_futex_is_the_word_s_high_half() {
    let a = Arena::new().unwrap();
    let tid = 8u32;
    let i = a.claim_alert(tid).unwrap();
    assert_eq!(a.alert_futex(i).load(SeqCst), 0, "the owner's id is in the low half");
    a.alert_word(i).fetch_or(fs::ALERTED | fs::SLEEPING, SeqCst);
    assert_eq!(a.alert_futex(i).load(SeqCst), 0b11);
    a.alert_futex(i).store(0, SeqCst);
    assert_eq!(a.alert_word(i).load(SeqCst), u64::from(tid), "the futex half covers the flags, not the id");
    a.release_alert(i, tid);
    assert_eq!(a.alert_word(i).load(SeqCst), 0);
}

/// Every word the host and the guest share sits at its `docs/abi.md`
/// offset in the arena (D421, D423; D688 rule 13, written before the arena
/// was typed): entry `i` at `8 * i`, slot `s`'s word at `0x2_0000 + 64 * s`
/// and its maximum 8 after it, alert word `i` at `0x6_0000 + 64 * i` and
/// its futex half 4 after it, `0xA_0000` bytes in all. Literals, so a
/// moved field fails here whatever the struct and its asserts say.
#[test]
fn the_arena_s_words_sit_at_their_abi_offsets() {
    let a = Arena::new().unwrap();
    let u64_at = |off: u64| a.region.u64_at(off).unwrap();
    let u32_at = |off: u64| a.region.u32_at(off).unwrap();
    // Entries: the handle table, 8 bytes each from 0.
    for (i, off) in [(0, 0), (5, 0x28), (fs::MAX_HANDLES - 1, 0x1_FFF8)] {
        a.publish(i, 0x1234_0000 + i as u64);
        assert_eq!(u64_at(off).load(SeqCst), 0x1234_0000 + i as u64, "entry {i} at {off:#x}");
        assert_eq!(Memory::entry(&*a, i), 0x1234_0000 + i as u64);
    }
    // Slots: a word and, 8 bytes in, the maximum, one cache line each.
    for (s, off) in [(0u32, 0x2_0000), (1, 0x2_0040), (fs::MAX_SLOTS as u32 - 1, 0x5_FFC0)] {
        assert!(std::ptr::eq(a.word(s), u64_at(off)), "slot {s}'s word at {off:#x}");
        u32_at(off + 8).store(70 + s, SeqCst);
        assert_eq!(Memory::max(&*a, s), 70 + s, "slot {s}'s maximum at {:#x}", off + 8);
    }
    let slot = a.alloc(fs::Kind::Semaphore, 2, 77).unwrap();
    let off = 0x2_0000 + 64 * slot.index as u64;
    assert_eq!(u32_at(off + 8).load(SeqCst), 77, "alloc stores the maximum at +8");
    assert_eq!(u64_at(off).load(SeqCst), fs::word(slot.tag, 2), "and the word at +0");
    // Alert words, one cache line each, the futex half 4 bytes in.
    for (i, off) in [(0, 0x6_0000), (1, 0x6_0040), (fs::MAX_ALERTS - 1, 0x9_FFC0)] {
        assert!(std::ptr::eq(a.alert_word(i), u64_at(off)), "alert word {i} at {off:#x}");
        assert!(std::ptr::eq(a.alert_futex(i), u32_at(off + 4)), "its futex half at {:#x}", off + 4);
    }
    // The arena's size.
    assert!(a.region.u64_at(0x9_FFF8).is_ok());
    assert!(a.region.u64_at(0xA_0000).is_err(), "0xA_0000 bytes");
}
