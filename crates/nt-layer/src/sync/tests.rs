use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use sys::ntsync::{self, NtSync, NtSyncObj, WaitTimeout};

use super::*;

const POLL: Timeout = Timeout::Relative(Duration::ZERO);

fn woken(index: u32) -> Result<Woken, SyncError> {
    Ok(Woken { index, abandoned: false })
}

#[test]
fn semaphores_count_and_refuse_overflow() {
    let e = Engine::new();
    assert_eq!(e.create_semaphore(3, 2).unwrap_err(), SyncError::Invalid);
    let s = e.create_semaphore(1, 2).unwrap();
    assert_eq!(e.release_semaphore(&s, 1), Ok(1));
    assert_eq!(e.release_semaphore(&s, 1), Err(SyncError::Overflow));
    assert_eq!(e.release_semaphore(&s, u32::MAX), Err(SyncError::Overflow));
    assert_eq!(e.wait(&[&s], false, 8, POLL), woken(0));
    assert_eq!(e.read_semaphore(&s), Ok((1, 2)));
    assert_eq!(e.wait(&[&s], false, 8, POLL), woken(0));
    assert_eq!(e.wait(&[&s], false, 8, POLL), Err(SyncError::Timeout));
}

#[test]
fn mutexes_have_owners_recursion_and_abandonment() {
    let e = Engine::new();
    assert_eq!(e.create_mutex(8, 0).unwrap_err(), SyncError::Invalid);
    assert_eq!(e.create_mutex(0, 1).unwrap_err(), SyncError::Invalid);
    let m = e.create_mutex(0, 0).unwrap();
    assert_eq!(e.wait(&[&m], false, 8, POLL), woken(0));
    assert_eq!(e.wait(&[&m], false, 8, POLL), woken(0), "recursive");
    assert_eq!(e.wait(&[&m], false, 12, POLL), Err(SyncError::Timeout), "owned by another thread");
    assert_eq!(e.unlock_mutex(&m, 12), Err(SyncError::NotOwner));
    assert_eq!(e.unlock_mutex(&m, 0), Err(SyncError::Invalid));
    assert_eq!(e.unlock_mutex(&m, 8), Ok(2));
    assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 8, count: 1, abandoned: false }));
    e.abandon(8);
    assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 0, count: 0, abandoned: true }));
    assert_eq!(e.wait(&[&m], false, 12, POLL), Ok(Woken { index: 0, abandoned: true }));
    assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 12, count: 1, abandoned: false }));
    assert_eq!(e.kill_mutex(&m, 8), Err(SyncError::NotOwner));
    assert_eq!(e.kill_mutex(&m, 12), Ok(()));
}

#[test]
fn events_manual_auto_and_pulse() {
    let e = Engine::new();
    let auto = e.create_event(false, true).unwrap();
    assert_eq!(e.wait(&[&auto], false, 8, POLL), woken(0));
    assert_eq!(e.wait(&[&auto], false, 8, POLL), Err(SyncError::Timeout), "auto-reset");
    let manual = e.create_event(true, false).unwrap();
    assert_eq!(e.set_event(&manual), Ok(false));
    assert_eq!(e.set_event(&manual), Ok(true));
    assert_eq!(e.wait(&[&manual], false, 8, POLL), woken(0));
    assert_eq!(e.wait(&[&manual], false, 8, POLL), woken(0), "stays set");
    assert_eq!(e.reset_event(&manual), Ok(true));
    assert_eq!(e.pulse_event(&manual), Ok(false));
    assert_eq!(e.read_event(&manual), Ok((true, false)), "a pulse leaves it reset");
    assert_eq!(e.set_event(&e.create_semaphore(0, 1).unwrap()), Err(SyncError::Invalid), "wrong kind");
}

#[test]
fn wait_any_takes_the_first_signaled_and_wait_all_is_atomic() {
    let e = Engine::new();
    let a = e.create_event(false, false).unwrap();
    let b = e.create_semaphore(1, 1).unwrap();
    let c = e.create_event(false, true).unwrap();
    assert_eq!(e.wait(&[&a, &b, &c], false, 8, POLL), woken(1));
    // b is now 0: a wait-all must take nothing.
    assert_eq!(e.wait(&[&b, &c], true, 8, POLL), Err(SyncError::Timeout));
    assert_eq!(e.read_event(&c), Ok((false, true)), "nothing taken by a failed wait-all");
    e.release_semaphore(&b, 1).unwrap();
    assert_eq!(e.wait(&[&b, &c], true, 8, POLL), woken(0));
    assert_eq!((e.read_semaphore(&b), e.read_event(&c)), (Ok((0, 1)), Ok((false, false))));
    assert_eq!(e.wait(&[&a, &a], true, 8, POLL), Err(SyncError::Invalid), "duplicates in a wait-all");
    assert_eq!(e.wait(&[&a, &a], false, 8, POLL), Err(SyncError::Timeout), "allowed in a wait-any");
    let many: Vec<_> = (0..65).map(|_| e.create_event(true, true).unwrap()).collect();
    let refs: Vec<_> = many.iter().collect();
    assert_eq!(e.wait(&refs, false, 8, POLL), Err(SyncError::Invalid));
    assert_eq!(e.wait(&refs[..64], true, 8, POLL), woken(0));
    let other = Engine::new().create_event(true, true).unwrap();
    assert_eq!(e.wait(&[&other], false, 8, POLL), Err(SyncError::Invalid), "another engine's object");
}

/// Wait until `n` threads are queued in `e`.
fn queued(e: &Engine, n: usize) {
    for _ in 0..2000 {
        if e.waiters() == n {
            return;
        }
        thread::sleep(Duration::from_millis(1));
    }
    panic!("{n} waiters never queued");
}

#[test]
fn blocked_waiters_wake_in_queue_order() {
    let e = Engine::new();
    let ev = e.create_event(false, false).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut ts = Vec::new();
    for owner in [8, 12, 16] {
        let (e2, ev, tx) = (e.clone(), ev.clone(), tx.clone());
        ts.push(thread::spawn(move || tx.send((owner, e2.wait(&[&ev], false, owner, Timeout::Infinite))).unwrap()));
        queued(&e, ts.len());
    }
    for expect in [8, 12, 16] {
        e.set_event(&ev).unwrap();
        assert_eq!(rx.recv().unwrap(), (expect, woken(0)));
    }
    ts.into_iter().for_each(|t| t.join().unwrap());
}

#[test]
fn a_satisfied_waiter_leaves_the_queues_with_its_signaller() {
    let e = Engine::new();
    let ev = e.create_event(false, false).unwrap();
    let (e2, ev2) = (e.clone(), ev.clone());
    let t = thread::spawn(move || e2.wait(&[&ev2], false, 8, Timeout::Infinite));
    // Signal as soon as it is queued: most likely while it still polls (D110).
    while e.waiters() == 0 {
        thread::yield_now();
    }
    assert_eq!(e.set_event(&ev), Ok(false));
    assert_eq!(e.waiters(), 0, "dequeued by set_event, not by the waiter");
    assert_eq!(e.read_event(&ev), Ok((false, false)), "auto-reset at once");
    assert_eq!(t.join().unwrap(), woken(0));
}

/// Two threads hand control back and forth through two auto-reset events,
/// sometimes slower than the poll so that the waiter sleeps (D110). A lost
/// wake would show as a timeout.
#[test]
fn ping_pong_loses_no_wake() {
    const TRIPS: u32 = 20_000;
    let e = Engine::new();
    let (ping, pong) = (e.create_event(false, false).unwrap(), e.create_event(false, false).unwrap());
    let limit = Timeout::Relative(Duration::from_secs(5));
    let (e2, ping2, pong2) = (e.clone(), ping.clone(), pong.clone());
    let t = thread::spawn(move || {
        for i in 0..TRIPS {
            assert_eq!(e2.wait(&[&ping2], false, 12, limit), woken(0), "trip {i}");
            if i % 64 == 0 {
                thread::sleep(Duration::from_micros(50));
            }
            assert_eq!(e2.set_event(&pong2), Ok(false));
        }
    });
    for i in 0..TRIPS {
        assert_eq!(e.set_event(&ping), Ok(false));
        assert_eq!(e.wait(&[&pong], false, 8, limit), woken(0), "trip {i}");
    }
    t.join().unwrap();
    assert_eq!(e.waiters(), 0);
}

#[test]
fn wait_all_blocks_until_every_object_is_signaled() {
    let e = Engine::new();
    let a = e.create_event(true, false).unwrap();
    let m = e.create_mutex(12, 1).unwrap();
    let (e2, a2, m2) = (e.clone(), a.clone(), m.clone());
    let t = thread::spawn(move || e2.wait(&[&a2, &m2], true, 8, Timeout::Infinite));
    queued(&e, 1);
    e.set_event(&a).unwrap();
    thread::sleep(Duration::from_millis(20));
    assert_eq!(e.waiters(), 1, "the mutex is still owned");
    e.abandon(12);
    assert_eq!(t.join().unwrap(), Ok(Woken { index: 0, abandoned: true }));
    assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 8, count: 1, abandoned: false }));
}

#[test]
fn timeouts_relative_and_absolute() {
    let e = Engine::new();
    let ev = e.create_event(false, false).unwrap();
    let start = Instant::now();
    assert_eq!(e.wait(&[&ev], false, 8, Timeout::Relative(Duration::from_millis(30))), Err(SyncError::Timeout));
    assert!(start.elapsed() >= Duration::from_millis(30));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64;
    assert_eq!(e.wait(&[&ev], false, 8, Timeout::Absolute(now - 1)), Err(SyncError::Timeout), "in the past");
    let start = Instant::now();
    assert_eq!(e.wait(&[&ev], false, 8, Timeout::Absolute(now + 30_000_000)), Err(SyncError::Timeout));
    assert!(start.elapsed() >= Duration::from_millis(25));
    assert_eq!(e.waiters(), 0, "timed-out waiters leave the queues");
}

#[test]
fn cancellation_ends_waits_of_the_cancelled_owners_only() {
    let e = Engine::new();
    let ev = e.create_event(true, false).unwrap();
    let spawn = |owner| {
        let (e, ev) = (e.clone(), ev.clone());
        thread::spawn(move || e.wait(&[&ev], false, owner, Timeout::Infinite))
    };
    let (t8, t12) = (spawn(8), spawn(12));
    queued(&e, 2);
    e.cancel_all(Some(12));
    assert_eq!(t8.join().unwrap(), Err(SyncError::Cancelled));
    assert_eq!(e.waiters(), 1);
    assert_eq!(e.wait(&[&ev], false, 8, POLL), Err(SyncError::Cancelled), "and later waits");
    e.set_event(&ev).unwrap();
    assert_eq!(t12.join().unwrap(), woken(0), "the exiting thread still waits");
    e.cancel_all(None);
    assert!(e.is_cancelled(12));
    e.cancel_all(Some(12));
    assert!(e.is_cancelled(12), "once everyone is cancelled, nobody is spared");
    let e = Engine::new();
    e.cancel(8);
    assert!(e.is_cancelled(8) && !e.is_cancelled(12));
}

#[test]
fn objects_go_away_with_their_last_clone() {
    let e = Engine::new();
    let a = e.create_event(true, false).unwrap();
    let b = a.clone();
    assert_eq!(a, b);
    drop(a);
    assert_eq!(lock(&e.shared).objs.len(), 1);
    drop(b);
    assert!(lock(&e.shared).objs.is_empty());
}

// ------------------------------------------------------------ differential

/// `/dev/ntsync` behind the same trait.
struct Kernel(NtSync);

fn kernel_err(e: std::io::Error) -> SyncError {
    match e.raw_os_error() {
        Some(ntsync::EOVERFLOW) => SyncError::Overflow,
        Some(ntsync::EPERM) => SyncError::NotOwner,
        Some(ntsync::ETIMEDOUT) => SyncError::Timeout,
        _ => SyncError::Invalid,
    }
}

impl SyncBackend for Kernel {
    type Obj = NtSyncObj;
    fn create_semaphore(&self, count: u32, max: u32) -> Result<NtSyncObj, SyncError> {
        self.0.create_sem(count, max).map_err(kernel_err)
    }
    fn create_mutex(&self, owner: u32, count: u32) -> Result<NtSyncObj, SyncError> {
        self.0.create_mutex(owner, count).map_err(kernel_err)
    }
    fn create_event(&self, manual: bool, signaled: bool) -> Result<NtSyncObj, SyncError> {
        self.0.create_event(manual, signaled).map_err(kernel_err)
    }
    fn release_semaphore(&self, o: &NtSyncObj, n: u32) -> Result<u32, SyncError> {
        o.sem_release(n).map_err(kernel_err)
    }
    fn unlock_mutex(&self, o: &NtSyncObj, owner: u32) -> Result<u32, SyncError> {
        o.mutex_unlock(owner).map_err(kernel_err)
    }
    fn kill_mutex(&self, o: &NtSyncObj, owner: u32) -> Result<(), SyncError> {
        o.mutex_kill(owner).map_err(kernel_err)
    }
    fn set_event(&self, o: &NtSyncObj) -> Result<bool, SyncError> {
        o.event_set().map_err(kernel_err)
    }
    fn reset_event(&self, o: &NtSyncObj) -> Result<bool, SyncError> {
        o.event_reset().map_err(kernel_err)
    }
    fn pulse_event(&self, o: &NtSyncObj) -> Result<bool, SyncError> {
        o.event_pulse().map_err(kernel_err)
    }
    fn read_semaphore(&self, o: &NtSyncObj) -> Result<(u32, u32), SyncError> {
        o.sem_read().map_err(kernel_err)
    }
    fn read_mutex(&self, o: &NtSyncObj) -> Result<MutexState, SyncError> {
        o.mutex_read().map(|(owner, count, abandoned)| MutexState { owner, count, abandoned }).map_err(kernel_err)
    }
    fn read_event(&self, o: &NtSyncObj) -> Result<(bool, bool), SyncError> {
        o.event_read().map_err(kernel_err)
    }
    fn wait(&self, objs: &[&NtSyncObj], all: bool, owner: u32, timeout: Timeout) -> Result<Woken, SyncError> {
        let t = match timeout {
            Timeout::Infinite => WaitTimeout::Infinite,
            Timeout::Relative(d) => WaitTimeout::Relative(d),
            Timeout::Absolute(ns) => WaitTimeout::AbsoluteRealtime(ns),
        };
        match self.0.wait(objs, all, owner, t) {
            (Ok(()), index) => Ok(Woken { index, abandoned: false }),
            (Err(e), index) if e.raw_os_error() == Some(ntsync::EOWNERDEAD) => Ok(Woken { index, abandoned: true }),
            (Err(e), _) => Err(kernel_err(e)),
        }
    }
}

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

#[derive(Clone, Copy, Debug)]
enum Op {
    Sem(u32, u32),
    Mutex(u32, u32),
    Event(bool, bool),
    Release(usize, u32),
    Unlock(usize, u32),
    Kill(usize, u32),
    Set(usize),
    Reset(usize),
    Pulse(usize),
    Read(usize),
    Wait { objs: [usize; 4], n: usize, all: bool, owner: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum K {
    S,
    M,
    E,
}

/// A random operation on the objects whose kinds are `kinds`.
fn random_op(r: &mut Rng, kinds: &[K]) -> Op {
    let pick = |r: &mut Rng, k: K| -> Option<usize> {
        let of: Vec<usize> = (0..kinds.len()).filter(|&i| kinds[i] == k).collect();
        (!of.is_empty()).then(|| of[r.below(of.len() as u64) as usize])
    };
    let owner = |r: &mut Rng| r.below(4) as u32;
    loop {
        let op = match r.below(16) {
            0 => Op::Sem(r.below(4) as u32, r.below(4) as u32),
            1 => Op::Mutex(owner(r), r.below(3) as u32),
            2 => Op::Event(r.below(2) == 1, r.below(2) == 1),
            3 => match pick(r, K::S) {
                Some(i) => Op::Release(i, r.below(3) as u32),
                None => continue,
            },
            4 => match pick(r, K::M) {
                Some(i) => Op::Unlock(i, owner(r)),
                None => continue,
            },
            5 => match pick(r, K::M) {
                Some(i) => Op::Kill(i, owner(r)),
                None => continue,
            },
            6 => match pick(r, K::E) {
                Some(i) => Op::Set(i),
                None => continue,
            },
            7 => match pick(r, K::E) {
                Some(i) => Op::Reset(i),
                None => continue,
            },
            8 => match pick(r, K::E) {
                Some(i) => Op::Pulse(i),
                None => continue,
            },
            9 if !kinds.is_empty() => Op::Read(r.below(kinds.len() as u64) as usize),
            _ if !kinds.is_empty() => {
                let n = 1 + r.below(4) as usize;
                let mut objs = [0; 4];
                for o in objs.iter_mut() {
                    *o = r.below(kinds.len() as u64) as usize;
                }
                Op::Wait { objs, n, all: r.below(2) == 1, owner: 1 + owner(r) }
            }
            _ => continue,
        };
        return op;
    }
}

/// Apply `op`: the result as text, and the kind of a created object.
fn apply<B: SyncBackend>(b: &B, objs: &mut Vec<B::Obj>, op: Op) -> (String, Option<K>) {
    let created = |r: Result<B::Obj, SyncError>, objs: &mut Vec<B::Obj>, k| match r {
        Ok(o) => {
            objs.push(o);
            ("created".to_string(), Some(k))
        }
        Err(e) => (format!("{e:?}"), None),
    };
    let s = |v: &dyn std::fmt::Debug| (format!("{v:?}"), None);
    match op {
        Op::Sem(c, m) => created(b.create_semaphore(c, m), objs, K::S),
        Op::Mutex(o, c) => created(b.create_mutex(o, c), objs, K::M),
        Op::Event(m, sig) => created(b.create_event(m, sig), objs, K::E),
        Op::Release(i, n) => s(&b.release_semaphore(&objs[i], n)),
        Op::Unlock(i, o) => s(&b.unlock_mutex(&objs[i], o)),
        Op::Kill(i, o) => s(&b.kill_mutex(&objs[i], o)),
        Op::Set(i) => s(&b.set_event(&objs[i])),
        Op::Reset(i) => s(&b.reset_event(&objs[i])),
        Op::Pulse(i) => s(&b.pulse_event(&objs[i])),
        Op::Read(i) => {
            let o = &objs[i];
            let text = match (b.read_semaphore(o), b.read_mutex(o), b.read_event(o)) {
                (Ok(v), ..) => format!("sem {v:?}"),
                (_, Ok(v), _) => format!("mutex {v:?}"),
                (_, _, Ok(v)) => format!("event {v:?}"),
                _ => "unreadable".into(),
            };
            (text, None)
        }
        Op::Wait { objs: w, n, all, owner } => {
            let refs: Vec<&B::Obj> = w[..n].iter().map(|&i| &objs[i]).collect();
            s(&b.wait(&refs, all, owner, POLL))
        }
    }
}

fn read_one<B: SyncBackend>(b: &B, o: &B::Obj) -> String {
    match (b.read_semaphore(o), b.read_mutex(o), b.read_event(o)) {
        (Ok(v), ..) => format!("sem {v:?}"),
        (_, Ok(v), _) => format!("mutex {v:?}"),
        (_, _, Ok(v)) => format!("event {v:?}"),
        _ => "unreadable".into(),
    }
}

/// Random single-threaded sequences: every result and every final state
/// must match the kernel's.
#[test]
fn differential_single_thread_sequences_match_ntsync() {
    let Some(dev) = NtSync::open() else {
        eprintln!("skipped: /dev/ntsync is not available");
        return;
    };
    let kernel = Kernel(dev);
    for seed in 1..=200u64 {
        let engine = Engine::new();
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut eo, mut ko, mut kinds) = (Vec::new(), Vec::new(), Vec::new());
        for step in 0..200 {
            let op = random_op(&mut r, &kinds);
            let (a, ka) = apply(&engine, &mut eo, op);
            let (b, kb) = apply(&kernel, &mut ko, op);
            assert_eq!(a, b, "seed {seed} step {step}: {op:?}");
            assert_eq!(ka, kb);
            kinds.extend(ka);
        }
        let es: Vec<String> = eo.iter().map(|o| read_one(&engine, o)).collect();
        let ks: Vec<String> = ko.iter().map(|o| read_one(&kernel, o)).collect();
        assert_eq!(es, ks, "seed {seed}: final states");
    }
}

/// Is host thread `tid` of this process asleep?
fn sleeping(tid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/self/task/{tid}/stat"))
        .ok()
        .and_then(|s| s.rsplit_once(')').map(|(_, rest)| rest.trim_start().starts_with('S')))
        .unwrap_or(false)
}

/// Does host thread `tid` of this process still exist?
fn alive(tid: u32) -> bool {
    std::path::Path::new(&format!("/proc/self/task/{tid}")).exists()
}

/// One multi-threaded scenario on `b`: waiters block one after another
/// (each confirmed asleep before the next starts, so the queue order is
/// known), then the main thread runs `ops`. Returns each waiter's result
/// and the final states.
fn scenario<B>(b: &Arc<B>, seed: u64) -> (Vec<String>, Vec<String>)
where
    B: SyncBackend + Send + Sync + 'static,
    B::Obj: Send + Sync + 'static,
{
    let mut r = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
    // Unsignaled objects, so the waiters block.
    let mut kinds = Vec::new();
    let mut objs = Vec::new();
    for _ in 0..4 {
        match r.below(3) {
            0 => {
                objs.push(b.create_semaphore(0, 3).unwrap());
                kinds.push(K::S);
            }
            1 => {
                objs.push(b.create_mutex(9, 1).unwrap());
                kinds.push(K::M);
            }
            _ => {
                objs.push(b.create_event(r.below(2) == 1, false).unwrap());
                kinds.push(K::E);
            }
        }
    }
    let objs = Arc::new(objs);
    let (tx, rx) = mpsc::channel();
    let waiters = 2 + r.below(4) as usize;
    let mut handles = Vec::new();
    for w in 0..waiters {
        let n = 1 + r.below(3) as usize;
        let set: Vec<usize> = (0..n).map(|_| r.below(4) as usize).collect();
        let all = r.below(2) == 1;
        let owner = 1 + r.below(4) as u32;
        let (b, objs, tx) = (b.clone(), objs.clone(), tx.clone());
        let (tid_tx, tid_rx) = mpsc::channel();
        handles.push(thread::spawn(move || {
            tid_tx.send(sys::thread::gettid()).unwrap();
            let refs: Vec<&B::Obj> = set.iter().map(|&i| &objs[i]).collect();
            let res = b.wait(&refs, all, owner, Timeout::Relative(Duration::from_millis(250)));
            tx.send((w, format!("{set:?} all={all} owner={owner}: {res:?}"))).unwrap();
        }));
        let tid = tid_rx.recv().unwrap();
        let start = Instant::now();
        // A wait that ended at once (bad arguments) leaves no thread behind.
        while !sleeping(tid) && alive(tid) && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_micros(200));
        }
        thread::sleep(Duration::from_millis(2));
    }
    let mut log = Vec::new();
    for _ in 0..6 {
        let op = match random_op(&mut r, &kinds) {
            // No creations or polls from the main thread here.
            Op::Sem(..) | Op::Mutex(..) | Op::Event(..) | Op::Wait { .. } | Op::Read(_) => continue,
            Op::Unlock(i, _) => Op::Unlock(i, 9),
            Op::Kill(i, _) => Op::Kill(i, 9),
            op => op,
        };
        let mut none = Vec::new();
        let res = match op {
            Op::Release(i, n) => format!("{:?}", b.release_semaphore(&objs[i], n)),
            Op::Unlock(i, o) => format!("{:?}", b.unlock_mutex(&objs[i], o)),
            Op::Kill(i, o) => format!("{:?}", b.kill_mutex(&objs[i], o)),
            Op::Set(i) => format!("{:?}", b.set_event(&objs[i])),
            Op::Reset(i) => format!("{:?}", b.reset_event(&objs[i])),
            Op::Pulse(i) => format!("{:?}", b.pulse_event(&objs[i])),
            other => apply(&**b, &mut none, other).0,
        };
        log.push(format!("{op:?} -> {res}"));
    }
    drop(tx);
    let mut results: Vec<(usize, String)> = rx.iter().collect();
    handles.into_iter().for_each(|h| h.join().unwrap());
    results.sort();
    log.extend(results.into_iter().map(|(w, s)| format!("waiter {w}: {s}")));
    let st = objs.iter().map(|o| read_one(&**b, o)).collect();
    (log, st)
}

/// Blocked waiters on several threads, woken by the main thread: who
/// wakes, with what, and the final states must match the kernel's.
#[test]
fn differential_blocked_waiters_match_ntsync() {
    let Some(dev) = NtSync::open() else {
        eprintln!("skipped: /dev/ntsync is not available");
        return;
    };
    let kernel = Arc::new(Kernel(dev));
    let engine = Arc::new(Engine::new());
    for seed in 1..=16u64 {
        let a = scenario(&engine, seed);
        let b = scenario(&kernel, seed);
        assert_eq!(a, b, "seed {seed}");
    }
}
