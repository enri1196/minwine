//! Randomized operation histories and 1,000-repeat races for the engine
//! (M9 Task 06, D243). With the kernel device gone (D239), these and the
//! Windows conformance cases are the engine's evidence.
//!
//! - **Histories** run seeded random operations against the engine and
//!   against a small sequential model of the same semantics, step by step.
//!   A failure names its seed and step; `SYNC_HISTORY_SEED=<n>` replays one
//!   seed.
//! - **Concurrent histories** run seeded random operations from several
//!   threads and check the invariants no interleaving may break: mutual
//!   exclusion, mutex recursion counts, semaphore conservation, readiness
//!   sequences, and no waiter left behind.
//! - **Races** repeat one small race [`REPEATS`] times each.

use std::collections::HashSet;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::*;

/// How often each race runs.
const REPEATS: usize = 1000;
/// The seeds of the checked-in histories.
const SEEDS: std::ops::Range<u64> = 1..257;
const STEPS: usize = 2000;
/// A blocking wait that should end long before this fails rather than hangs.
const LIMIT: Timeout = Timeout::Relative(Duration::from_secs(10));
const OWNERS: [u32; 4] = [8, 12, 16, 20];

/// xorshift64*: small, seedable, no dependency (D10's spirit for tests).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn owner(&mut self) -> u32 {
        OWNERS[self.below(OWNERS.len() as u64) as usize]
    }
}

/// The model of one object: the documented semantics, written plainly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum M {
    Sem { count: u32, max: u32 },
    Mutex { owner: u32, count: u32, dead: bool },
    Event { manual: bool, signaled: bool },
    Ready { seq: u64, consumed: u64, closed: bool },
}

#[derive(Default)]
struct Model {
    objs: Vec<M>,
    alerts: HashSet<u32>,
    /// Owners marked as having user APCs queued (D247).
    apcs: HashSet<u32>,
    cancelled: HashSet<u32>,
}

impl Model {
    fn takeable(&self, i: usize, owner: u32) -> bool {
        match self.objs[i] {
            M::Sem { count, .. } => count > 0,
            M::Mutex { owner: o, count, .. } => (o == 0 || o == owner) && count < u32::MAX,
            M::Event { signaled, .. } => signaled,
            M::Ready { seq, consumed, closed } => seq != consumed || closed,
        }
    }

    fn take(&mut self, i: usize, owner: u32) -> bool {
        match &mut self.objs[i] {
            M::Sem { count, .. } => *count -= 1,
            M::Mutex { owner: o, count, dead } => {
                *o = owner;
                *count += 1;
                return std::mem::replace(dead, false);
            }
            M::Event { manual: false, signaled } => *signaled = false,
            M::Event { .. } | M::Ready { .. } => {}
        }
        false
    }

    /// A wait with a zero timeout, as Windows defines it.
    fn wait(&mut self, idx: &[usize], all: bool, owner: u32, alertable: bool) -> Result<Woken, SyncError> {
        if all && idx.iter().enumerate().any(|(i, x)| idx[..i].contains(x)) {
            return Err(SyncError::Invalid);
        }
        if self.cancelled.contains(&owner) {
            return Err(SyncError::Cancelled);
        }
        // Queued APCs before any object (D247).
        if alertable && self.apcs.contains(&owner) {
            self.alerts.remove(&owner);
            return Err(SyncError::Alerted);
        }
        if all {
            if idx.iter().all(|&i| self.takeable(i, owner)) {
                let mut abandoned = false;
                for &i in idx {
                    abandoned |= self.take(i, owner);
                }
                return Ok(Woken { index: 0, abandoned });
            }
        } else if let Some(p) = idx.iter().position(|&i| self.takeable(i, owner)) {
            let abandoned = self.take(idx[p], owner);
            return Ok(Woken { index: p as u32, abandoned });
        }
        if alertable && self.alerts.remove(&owner) {
            return Err(SyncError::Alerted);
        }
        Err(SyncError::Timeout)
    }
}

/// The engine's view of object `o`, in the model's terms.
fn read(e: &Engine, o: &SyncObject, r: Option<&ReadySource>) -> M {
    if let Some(r) = r {
        let s = r.observe();
        return M::Ready { seq: s.seq, consumed: s.consumed, closed: s.closed };
    }
    if let Ok((count, max)) = e.read_semaphore(o) {
        return M::Sem { count, max };
    }
    if let Ok(m) = e.read_mutex(o) {
        return M::Mutex { owner: m.owner, count: m.count, dead: m.abandoned };
    }
    let (manual, signaled) = e.read_event(o).unwrap();
    M::Event { manual, signaled }
}

/// One seeded history; panics with the seed and step on a divergence.
fn history(seed: u64) {
    let mut rng = Rng::new(seed);
    let e = Engine::new();
    let mut model = Model::default();
    let mut objs: Vec<SyncObject> = Vec::new();
    let mut ready: Vec<Option<ReadySource>> = Vec::new();
    for step in 0..STEPS {
        let at = |what: &str| format!("seed {seed}, step {step}: {what}");
        let n = objs.len();
        let pick = |rng: &mut Rng| rng.below(n as u64) as usize;
        let op = if n == 0 { rng.below(4) } else { rng.below(15) };
        match op {
            0 => {
                let max = 1 + rng.below(4) as u32;
                let count = rng.below(max as u64 + 2) as u32;
                let r = e.create_semaphore(count, max);
                if count > max {
                    assert_eq!(r.unwrap_err(), SyncError::Invalid, "{}", at("semaphore over max"));
                } else {
                    objs.push(r.unwrap());
                    ready.push(None);
                    model.objs.push(M::Sem { count, max });
                }
            }
            1 => {
                let owner = if rng.chance(50) { 0 } else { rng.owner() };
                let count = rng.below(3) as u32;
                let r = e.create_mutex(owner, count);
                if (owner == 0) != (count == 0) {
                    assert_eq!(r.unwrap_err(), SyncError::Invalid, "{}", at("mutex owner/count"));
                } else {
                    objs.push(r.unwrap());
                    ready.push(None);
                    model.objs.push(M::Mutex { owner, count, dead: false });
                }
            }
            2 => {
                let (manual, signaled) = (rng.chance(50), rng.chance(50));
                objs.push(e.create_event(manual, signaled).unwrap());
                ready.push(None);
                model.objs.push(M::Event { manual, signaled });
            }
            3 => {
                let r = e.ready_source();
                objs.push(r.object().clone());
                ready.push(Some(r));
                model.objs.push(M::Ready { seq: 0, consumed: 0, closed: false });
            }
            4 => {
                let (i, k) = (pick(&mut rng), rng.below(4) as u32);
                let want = match &mut model.objs[i] {
                    M::Sem { count, max } => match count.checked_add(k) {
                        Some(c) if c <= *max => Ok(std::mem::replace(count, c)),
                        _ => Err(SyncError::Overflow),
                    },
                    _ => Err(SyncError::Invalid),
                };
                assert_eq!(e.release_semaphore(&objs[i], k), want, "{}", at("release"));
            }
            5 | 6 => {
                let (i, by) = (pick(&mut rng), if rng.chance(10) { 0 } else { rng.owner() });
                let unlock = op == 5;
                let want = match &mut model.objs[i] {
                    _ if by == 0 => Err(SyncError::Invalid),
                    M::Mutex { owner, .. } if *owner != by => Err(SyncError::NotOwner),
                    M::Mutex { owner, count, .. } if unlock => {
                        let prev = *count;
                        *count -= 1;
                        if *count == 0 {
                            *owner = 0;
                        }
                        Ok(prev)
                    }
                    M::Mutex { owner, count, dead } => {
                        (*owner, *count, *dead) = (0, 0, true);
                        Ok(0)
                    }
                    _ => Err(SyncError::Invalid),
                };
                let got = if unlock { e.unlock_mutex(&objs[i], by) } else { e.kill_mutex(&objs[i], by).map(|()| 0) };
                assert_eq!(got, want, "{}", at(if unlock { "unlock" } else { "kill" }));
            }
            7 => {
                let (i, which) = (pick(&mut rng), rng.below(3));
                let want = match &mut model.objs[i] {
                    // Set; reset; a pulse with no waiter leaves it reset.
                    M::Event { signaled, .. } => Ok(std::mem::replace(signaled, which == 0)),
                    _ => Err(SyncError::Invalid),
                };
                let got = match which {
                    0 => e.set_event(&objs[i]),
                    1 => e.reset_event(&objs[i]),
                    _ => e.pulse_event(&objs[i]),
                };
                assert_eq!(got, want, "{}", at("event op"));
            }
            8 => {
                let owner = rng.owner();
                for o in &mut model.objs {
                    if let M::Mutex { owner: x, count, dead } = o
                        && *x == owner
                    {
                        (*x, *count, *dead) = (0, 0, true);
                    }
                }
                e.abandon(owner);
            }
            9..=11 => {
                let len = 1 + rng.below(5) as usize;
                let idx: Vec<usize> = (0..len).map(|_| pick(&mut rng)).collect();
                let (all, owner, alertable) = (op == 11, rng.owner(), rng.chance(30));
                let refs: Vec<&SyncObject> = idx.iter().map(|&i| &objs[i]).collect();
                let want = model.wait(&idx, all, owner, alertable);
                let got = e.wait_with(WaitSpec { alertable, ..spec(&refs, all, owner, POLL) });
                assert_eq!(got, want, "{}", at(&format!("wait {idx:?} all={all} owner={owner}")));
            }
            12 => {
                let len = 1 + rng.below(5) as usize;
                let idx: Vec<usize> = (0..len).map(|_| pick(&mut rng)).collect();
                let owner = rng.owner();
                let refs: Vec<&SyncObject> = idx.iter().map(|&i| &objs[i]).collect();
                let want = idx.iter().position(|&i| model.takeable(i, owner)).map(|p| p as u32);
                assert_eq!(e.observe(&refs, owner), Ok(want), "{}", at("observe"));
            }
            13 => {
                let i = pick(&mut rng);
                let (Some(r), M::Ready { seq, consumed, closed }) = (&ready[i], &mut model.objs[i]) else { continue };
                match rng.below(4) {
                    0 | 1 => {
                        if !*closed {
                            *seq += 1;
                        }
                        assert_eq!(r.notify(), *seq, "{}", at("notify"));
                    }
                    2 => {
                        let upto = rng.below(*seq + 2);
                        *consumed = (*consumed).max(upto.min(*seq));
                        assert_eq!(r.consume(upto), *seq != *consumed || *closed, "{}", at("consume"));
                    }
                    _ if rng.chance(20) => {
                        *closed = true;
                        r.close();
                    }
                    _ => {}
                }
            }
            _ => {
                let owner = rng.owner();
                match rng.below(20) {
                    0 => {
                        model.cancelled.insert(owner);
                        e.cancel(owner);
                    }
                    1..8 => {
                        // No wait is queued in a single-threaded history.
                        model.alerts.insert(owner);
                        assert!(!e.alert(owner), "{}", at("alert"));
                    }
                    8..10 => {
                        let queued = rng.chance(50);
                        if queued {
                            model.apcs.insert(owner);
                            model.alerts.insert(owner);
                        } else {
                            model.apcs.remove(&owner);
                        }
                        assert!(!e.set_user_apcs(owner, queued), "{}", at("set_user_apcs"));
                    }
                    _ => assert_eq!(e.take_alert(owner), model.alerts.remove(&owner), "{}", at("take_alert")),
                }
            }
        }
        if n > 0 {
            let i = rng.below(objs.len() as u64) as usize;
            assert_eq!(read(&e, &objs[i], ready[i].as_ref()), model.objs[i], "{}", at(&format!("state of {i}")));
        }
    }
    for (i, o) in objs.iter().enumerate() {
        assert_eq!(read(&e, o, ready[i].as_ref()), model.objs[i], "seed {seed}: final state of {i}");
    }
    assert_eq!(e.waiters(), 0, "seed {seed}");
}

#[test]
fn randomized_histories_match_the_model() {
    match std::env::var("SYNC_HISTORY_SEED").ok().and_then(|s| s.parse().ok()) {
        Some(seed) => history(seed),
        None => SEEDS.for_each(history),
    }
}

/// Shared objects of a concurrent history.
struct World {
    e: Engine,
    sems: Vec<(SyncObject, u32)>,
    mutexes: Vec<(SyncObject, AtomicU32)>,
    events: Vec<SyncObject>,
    ready: ReadySource,
    released: Vec<AtomicU32>,
    acquired: Vec<AtomicU32>,
    notified: AtomicU32,
}

/// One thread of a concurrent history: random operations as `owner`,
/// checking what no interleaving may break.
fn worker(w: &World, seed: u64, owner: u32, ops: usize) {
    let mut rng = Rng::new(seed ^ (owner as u64) << 32);
    let mut held = vec![0u32; w.mutexes.len()];
    let (ns, nm, ne) = (w.sems.len(), w.mutexes.len(), w.events.len());
    let objects = ns + nm + ne + 1;
    let obj = |i: usize| -> &SyncObject {
        match i {
            i if i < ns => &w.sems[i].0,
            i if i < ns + nm => &w.mutexes[i - ns].0,
            i if i < ns + nm + ne => &w.events[i - ns - nm],
            _ => w.ready.object(),
        }
    };
    let took = |i: usize, held: &mut Vec<u32>| {
        if i < ns {
            w.acquired[i].fetch_add(1, Ordering::Relaxed);
        } else if i < ns + nm {
            let m = i - ns;
            if held[m] == 0 {
                let prev = w.mutexes[m].1.swap(owner, Ordering::AcqRel);
                assert_eq!(prev, 0, "seed {seed}: mutex {m} given to {owner} while {prev} held it");
            }
            held[m] += 1;
        }
    };
    for _ in 0..ops {
        match rng.below(10) {
            0..5 => {
                let all = rng.chance(30);
                let len = 1 + rng.below(3) as usize;
                let mut idx: Vec<usize> = Vec::new();
                while idx.len() < len {
                    let i = rng.below(objects as u64) as usize;
                    if !all || !idx.contains(&i) {
                        idx.push(i);
                    }
                }
                let refs: Vec<&SyncObject> = idx.iter().map(|&i| obj(i)).collect();
                let timeout = Timeout::Relative(Duration::from_micros(rng.below(2000)));
                let alertable = rng.chance(20);
                match w.e.wait_with(WaitSpec { alertable, ..spec(&refs, all, owner, timeout) }) {
                    Ok(_) if all => idx.iter().for_each(|&i| took(i, &mut held)),
                    Ok(r) => took(idx[r.index as usize], &mut held),
                    Err(SyncError::Timeout | SyncError::Alerted) => {}
                    Err(err) => panic!("seed {seed}: owner {owner}: {err:?}"),
                }
            }
            5 => {
                let i = rng.below(ns as u64) as usize;
                if w.e.release_semaphore(&w.sems[i].0, 1).is_ok() {
                    w.released[i].fetch_add(1, Ordering::Relaxed);
                }
            }
            6 => {
                let m = rng.below(nm as u64) as usize;
                if held[m] == 0 {
                    assert_eq!(w.e.unlock_mutex(&w.mutexes[m].0, owner), Err(SyncError::NotOwner), "seed {seed}");
                } else {
                    if held[m] == 1 {
                        w.mutexes[m].1.store(0, Ordering::Release);
                    }
                    assert_eq!(w.e.unlock_mutex(&w.mutexes[m].0, owner), Ok(held[m]), "seed {seed}: recursion");
                    held[m] -= 1;
                }
            }
            7 => {
                let ev = &w.events[rng.below(ne as u64) as usize];
                let _ = match rng.below(3) {
                    0 => w.e.set_event(ev),
                    1 => w.e.reset_event(ev),
                    _ => w.e.pulse_event(ev),
                };
            }
            8 => {
                w.ready.notify();
                w.notified.fetch_add(1, Ordering::Relaxed);
            }
            _ => {
                let target = OWNERS[rng.below(OWNERS.len() as u64) as usize];
                match rng.below(4) {
                    0 => {
                        w.e.set_user_apcs(target, rng.chance(50));
                    }
                    _ => {
                        w.e.alert(target);
                    }
                }
            }
        }
    }
    for (m, n) in held.into_iter().enumerate() {
        if n > 0 {
            w.mutexes[m].1.store(0, Ordering::Release);
        }
        for _ in 0..n {
            w.e.unlock_mutex(&w.mutexes[m].0, owner).unwrap();
        }
    }
}

#[test]
fn concurrent_histories_keep_their_invariants() {
    for seed in 1..=32u64 {
        let e = Engine::new();
        let sems: Vec<(SyncObject, u32)> = (0..3).map(|i| (e.create_semaphore(i, 4).unwrap(), i)).collect();
        let w = World {
            sems,
            mutexes: (0..3).map(|_| (e.create_mutex(0, 0).unwrap(), AtomicU32::new(0))).collect(),
            events: vec![e.create_event(false, true).unwrap(), e.create_event(true, false).unwrap()],
            ready: e.ready_source(),
            released: (0..3).map(|_| AtomicU32::new(0)).collect(),
            acquired: (0..3).map(|_| AtomicU32::new(0)).collect(),
            notified: AtomicU32::new(0),
            e,
        };
        thread::scope(|s| {
            for owner in OWNERS {
                let w = &w;
                s.spawn(move || worker(w, seed, owner, 400));
            }
        });
        for (i, (o, initial)) in w.sems.iter().enumerate() {
            let (count, _) = w.e.read_semaphore(o).unwrap();
            let (rel, acq) = (w.released[i].load(Ordering::Relaxed), w.acquired[i].load(Ordering::Relaxed));
            assert_eq!(count, initial + rel - acq, "seed {seed}: semaphore {i} conserves its count");
        }
        for (m, _) in &w.mutexes {
            assert_eq!(w.e.read_mutex(m).unwrap().owner, 0, "seed {seed}");
        }
        assert_eq!(w.ready.observe().seq, w.notified.load(Ordering::Relaxed) as u64, "seed {seed}");
        assert_eq!(w.e.waiters(), 0, "seed {seed}");
    }
}

/// Run `f` [`REPEATS`] times.
fn repeat(mut f: impl FnMut(usize)) {
    for i in 0..REPEATS {
        f(i);
    }
}

#[test]
fn race_event_set_against_queueing_waiters() {
    repeat(|i| {
        let e = Engine::new();
        let auto = e.create_event(false, false).unwrap();
        let manual = e.create_event(true, false).unwrap();
        let start = Barrier::new(4);
        thread::scope(|s| {
            let a = s.spawn(|| {
                start.wait();
                e.wait(&[&auto], false, 8, LIMIT)
            });
            let ms: Vec<_> = [12, 16]
                .map(|owner| {
                    let (e, manual, start) = (&e, &manual, &start);
                    s.spawn(move || {
                        start.wait();
                        e.wait(&[manual], false, owner, LIMIT)
                    })
                })
                .into_iter()
                .collect();
            start.wait();
            e.set_event(&auto).unwrap();
            e.set_event(&manual).unwrap();
            assert_eq!(a.join().unwrap(), woken(0), "repeat {i}");
            ms.into_iter().for_each(|t| assert_eq!(t.join().unwrap(), woken(0), "repeat {i}"));
        });
        assert_eq!(e.read_event(&auto), Ok((false, false)), "repeat {i}: taken once");
        assert_eq!(e.waiters(), 0);
    });
}

#[test]
fn race_mutex_exclusion_and_recursion() {
    repeat(|i| {
        let e = Engine::new();
        let m = e.create_mutex(0, 0).unwrap();
        let inside = AtomicBool::new(false);
        thread::scope(|s| {
            for owner in OWNERS {
                let (e, m, inside) = (&e, &m, &inside);
                s.spawn(move || {
                    for _ in 0..10 {
                        assert_eq!(e.wait(&[m], false, owner, LIMIT), woken(0));
                        assert!(!inside.swap(true, Ordering::AcqRel), "repeat {i}: two owners at once");
                        assert_eq!(e.wait(&[m], false, owner, POLL), woken(0), "recursive");
                        assert_eq!(e.unlock_mutex(m, owner), Ok(2));
                        inside.store(false, Ordering::Release);
                        assert_eq!(e.unlock_mutex(m, owner), Ok(1));
                    }
                });
            }
        });
        assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 0, count: 0, abandoned: false }));
    });
}

#[test]
fn race_wait_all_against_wait_any() {
    repeat(|i| {
        let e = Engine::new();
        let (m1, m2, s) =
            (e.create_mutex(0, 0).unwrap(), e.create_mutex(0, 0).unwrap(), e.create_semaphore(1, 1).unwrap());
        thread::scope(|sc| {
            let e = &e;
            let (m1, m2, s) = (&m1, &m2, &s);
            sc.spawn(move || {
                assert_eq!(e.wait(&[m1, m2, s], true, 8, LIMIT), woken(0), "repeat {i}");
                e.unlock_mutex(m1, 8).unwrap();
                e.unlock_mutex(m2, 8).unwrap();
                e.release_semaphore(s, 1).unwrap();
            });
            sc.spawn(move || {
                assert_eq!(e.wait(&[m2, m1], true, 12, LIMIT), woken(0), "repeat {i}");
                e.unlock_mutex(m2, 12).unwrap();
                e.unlock_mutex(m1, 12).unwrap();
            });
            sc.spawn(move || {
                let r = e.wait(&[m2, s], false, 16, LIMIT).unwrap();
                let done =
                    if r.index == 0 { e.unlock_mutex(m2, 16).map(drop) } else { e.release_semaphore(s, 1).map(drop) };
                done.unwrap();
            });
        });
        assert_eq!(e.read_mutex(&m1).unwrap().owner, 0);
        assert_eq!(e.read_mutex(&m2).unwrap().owner, 0);
        assert_eq!(e.read_semaphore(&s), Ok((1, 1)), "repeat {i}: nothing half-taken");
    });
}

#[test]
fn race_abandonment_against_waiters() {
    repeat(|i| {
        let e = Engine::new();
        let m = e.create_mutex(0, 0).unwrap();
        let set = e.create_event(true, true).unwrap();
        assert_eq!(e.wait(&[&m], false, 8, POLL), woken(0));
        let all = i % 2 == 1;
        thread::scope(|s| {
            let w =
                s.spawn(|| if all { e.wait(&[&set, &m], true, 12, LIMIT) } else { e.wait(&[&m], false, 12, LIMIT) });
            // Thread 8 exits holding the mutex, racing with the waiter.
            e.abandon(8);
            assert_eq!(w.join().unwrap(), Ok(Woken { index: 0, abandoned: true }), "repeat {i}");
        });
        assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 12, count: 1, abandoned: false }));
        assert_eq!(e.unlock_mutex(&m, 12), Ok(1));
        assert_eq!(e.wait(&[&m], false, 16, POLL), woken(0), "abandonment is reported once");
    });
}

/// An alert and a signal race for one alertable wait: exactly one of them
/// ends it, and the other is still there afterwards.
#[test]
fn race_alert_against_signal_loses_neither() {
    repeat(|i| {
        let e = Engine::new();
        let ev = e.create_event(false, false).unwrap();
        let start = Barrier::new(3);
        let r = thread::scope(|s| {
            let w = s.spawn(|| {
                start.wait();
                e.wait_with(WaitSpec { alertable: true, ..spec(&[&ev], false, 8, LIMIT) })
            });
            s.spawn(|| {
                start.wait();
                e.alert(8);
            });
            start.wait();
            e.set_event(&ev).unwrap();
            w.join().unwrap()
        });
        let (set, pending) = (e.read_event(&ev).unwrap().1, e.take_alert(8));
        match r {
            Ok(_) => assert!(!set && pending, "repeat {i}: event taken, alert still pending"),
            Err(SyncError::Alerted) => assert!(set && !pending, "repeat {i}: alert taken, event still set"),
            other => panic!("repeat {i}: {other:?}"),
        }
    });
}

/// Queued APCs and a signal race for one alertable wait (D247): exactly one
/// of them ends it. If the APCs end it, the event is still set; if the
/// event does, it was taken and the alert is still pending. A wait that
/// starts after the mark never takes the event.
#[test]
fn race_user_apcs_against_signal_loses_neither() {
    repeat(|i| {
        let e = Engine::new();
        let ev = e.create_event(false, false).unwrap();
        let start = Barrier::new(3);
        let r = thread::scope(|s| {
            let w = s.spawn(|| {
                start.wait();
                e.wait_with(WaitSpec { alertable: true, ..spec(&[&ev], false, 8, LIMIT) })
            });
            s.spawn(|| {
                start.wait();
                e.set_user_apcs(8, true);
            });
            start.wait();
            e.set_event(&ev).unwrap();
            w.join().unwrap()
        });
        let (set, pending) = (e.read_event(&ev).unwrap().1, e.take_alert(8));
        match r {
            Ok(_) => assert!(!set && pending, "repeat {i}: event taken, APC alert still pending"),
            Err(SyncError::Alerted) => assert!(set && !pending, "repeat {i}: APCs first, event still set"),
            other => panic!("repeat {i}: {other:?}"),
        }
        assert!(e.has_user_apcs(8));
        // Both now there: the next alertable wait leaves the event alone.
        e.set_event(&ev).unwrap();
        let again = e.wait_with(WaitSpec { alertable: true, ..spec(&[&ev], false, 8, POLL) });
        assert_eq!(again, Err(SyncError::Alerted), "repeat {i}");
        assert_eq!(e.read_event(&ev), Ok((false, true)), "repeat {i}");
    });
}

/// A cancellation and a release race for one waiter: it either owns the
/// mutex or is cancelled, and a cancelled waiter never owns it.
#[test]
fn race_cancel_against_release() {
    repeat(|i| {
        let e = Engine::new();
        let m = e.create_mutex(12, 1).unwrap();
        let start = Barrier::new(3);
        let r = thread::scope(|s| {
            let w = s.spawn(|| {
                start.wait();
                e.wait(&[&m], false, 8, LIMIT)
            });
            s.spawn(|| {
                start.wait();
                e.cancel_all(Some(12));
            });
            start.wait();
            e.unlock_mutex(&m, 12).unwrap();
            w.join().unwrap()
        });
        let owner = e.read_mutex(&m).unwrap().owner;
        match r {
            Ok(_) => assert_eq!(owner, 8, "repeat {i}"),
            Err(SyncError::Cancelled) => assert_eq!(owner, 0, "repeat {i}: a cancelled waiter owns nothing"),
            other => panic!("repeat {i}: {other:?}"),
        }
        assert_eq!(e.waiters(), 0);
    });
}

/// Signal-and-wait queues in the same step as its signal: the partner's
/// pulse, issued as soon as it wakes, is never lost.
#[test]
fn race_signal_and_wait_against_a_pulse() {
    let e = Engine::new();
    let (ping, pong) = (e.create_event(false, false).unwrap(), e.create_event(true, false).unwrap());
    thread::scope(|s| {
        s.spawn(|| {
            for i in 0..REPEATS {
                assert_eq!(e.wait(&[&ping], false, 12, LIMIT), woken(0), "repeat {i}");
                e.pulse_event(&pong).unwrap();
            }
        });
        for i in 0..REPEATS {
            let objs = [&pong];
            let w = WaitSpec { signal: Some((&ping, Signal::SetEvent)), ..spec(&objs, false, 8, LIMIT) };
            assert_eq!(e.wait_with(w), woken(0), "repeat {i}: the pulse was lost");
        }
    });
}

/// A producer notifies while a consumer drains: every notification is
/// seen, and the consumer never sleeps on a source with one pending.
#[test]
fn race_ready_notify_against_consume() {
    const N: u64 = 50;
    repeat(|i| {
        let e = Engine::new();
        let r = e.ready_source();
        thread::scope(|s| {
            s.spawn(|| {
                for _ in 0..N {
                    r.notify();
                }
            });
            let mut seen = 0;
            while seen < N {
                assert_eq!(e.wait(&[r.object()], false, 8, LIMIT), woken(0), "repeat {i}: a lost notification");
                let now = r.observe().seq;
                assert!(now > seen, "repeat {i}: a wake without a new notification");
                seen = now;
                r.consume(seen);
            }
        });
        assert!(!r.observe().ready());
    });
}

/// Process exit cancels every waiter but the exiting thread's while that
/// thread keeps signalling: each waiter ends satisfied or cancelled, and
/// no waiter is left queued.
#[test]
fn race_shutdown_against_signals() {
    repeat(|i| {
        let e = Engine::new();
        let (m, s, ev) =
            (e.create_mutex(8, 1).unwrap(), e.create_semaphore(0, 4).unwrap(), e.create_event(false, false).unwrap());
        let start = Barrier::new(4);
        thread::scope(|sc| {
            let ws: Vec<_> = [(12, &m), (16, &s), (20, &ev)]
                .map(|(owner, o)| {
                    let (e, start) = (&e, &start);
                    sc.spawn(move || {
                        start.wait();
                        e.wait(&[o], false, owner, Timeout::Infinite)
                    })
                })
                .into_iter()
                .collect();
            start.wait();
            e.cancel_all(Some(8));
            e.unlock_mutex(&m, 8).unwrap();
            e.release_semaphore(&s, 1).unwrap();
            e.set_event(&ev).unwrap();
            let rs: Vec<_> = ws.into_iter().map(|t| t.join().unwrap()).collect();
            for r in &rs {
                assert!(matches!(r, Ok(_) | Err(SyncError::Cancelled)), "repeat {i}: {r:?}");
            }
            if rs[0].is_err() {
                assert_eq!(e.read_mutex(&m).unwrap().owner, 0, "repeat {i}: no mutex for a cancelled waiter");
            }
        });
        assert_eq!(e.waiters(), 0, "repeat {i}");
    });
}
