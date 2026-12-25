//! The timers on a real reactor and ring (D253, D722): small due times and
//! generous limits, so a slow host fails nothing; every check is "fired
//! within 5 s" or "not fired after it was cancelled", never a latency. The
//! arming rules are checked on the reactor's counters; what they show depends
//! on the reactor's pass coming before the due time, so those tests go through
//! [`on_time`], which repeats a scenario with a longer due time only when the
//! host was too late for it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use guest_mem::{GuestMemory, VecMemory};
use nt_abi::{Limits, NtRequest, ObjectAttributes, SyncKind, SyncParams};
use nt_layer::{CallCtx, Handled, NtLayer, Roots, Streams, SystemInfo, Unblocked, Vfs};
use nt_types::sync::timer;

use super::*;
use crate::io::{Config, RING_ENTRIES, WIND_DOWN};

const MS: i64 = 10_000;
const LIMIT_MS: i64 = 5_000;
const MONO: usize = 0;
const REAL: usize = 1;

struct P {
    gw: Option<Arc<InProcessGateway>>,
    reactor: Option<Reactor>,
    ctx: CallCtx,
    dir: PathBuf,
}

impl Drop for P {
    fn drop(&mut self) {
        drop(self.reactor.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ring_available() -> bool {
    match sys::uring::Ring::new(8) {
        Ok(_) => true,
        // A host without io_uring is classified elsewhere (Task 02).
        Err(e) => {
            assert!(matches!(e.raw_os_error(), Some(38 | 1 | 13)), "{e}");
            false
        }
    }
}

impl P {
    fn new(name: &str) -> P {
        let dir = std::env::temp_dir().join(format!("minwine-timers-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let nt = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let ctx = nt.startup_info().main_thread;
        let mem: Arc<dyn GuestMemory> = Arc::new(VecMemory::new());
        let gw = Arc::new(InProcessGateway::new(nt, mem, Limits::default()));
        let config = Config { disabled: None, entries: RING_ENTRIES, faults: None, hold: None };
        let reactor = Reactor::new(Arc::new(Arc::downgrade(&gw)), config).unwrap();
        P { gw: Some(gw), reactor: Some(reactor), ctx, dir }
    }

    fn gw(&self) -> &Arc<InProcessGateway> {
        self.gw.as_ref().expect("the gateway")
    }

    fn reactor(&self) -> &Reactor {
        self.reactor.as_ref().expect("the reactor")
    }

    /// Ask for a pass, as a set does.
    fn wake(&self) {
        self.reactor().wake_timers().expect("the reactor fires timers");
    }

    fn stat(&self, f: impl Fn(&crate::io::Stats) -> u64) -> u64 {
        f(self.reactor().stats())
    }

    fn passes(&self) -> u64 {
        self.stat(|s| s.timer_passes.load(Ordering::SeqCst))
    }

    fn arms(&self, clock: usize) -> u64 {
        self.stat(|s| s.timer_arms[clock].load(Ordering::SeqCst))
    }

    fn timer_with(&self, notification: bool, object: Option<ObjectAttributes>) -> Handle {
        let req = NtRequest::CreateSync {
            kind: SyncKind::Timer,
            handle_out: GuestPtr::new(0x1000),
            access: timer::ALL_ACCESS,
            object,
            params: SyncParams::Timer { notification },
        };
        match self.gw().with_nt_layer(|nt| nt.handle(&self.ctx, req)) {
            NtReply::Handle { status, handle, .. } if status == NtStatus::SUCCESS => handle,
            r => panic!("{r:?}"),
        }
    }

    fn timer(&self, notification: bool) -> Handle {
        self.timer_with(notification, None)
    }

    fn set(&self, h: Handle, due: i64, period: u32) {
        self.set_with(h, SetTimer { due, routine: 0, context: 0, resume: false, period });
    }

    fn set_with(&self, h: Handle, req: SetTimer) {
        let r = self.gw().with_nt_layer(|nt| nt.set_timer(&self.ctx, h, req, monotonic_now()));
        assert_eq!(r.map(|(_, s)| s), Ok(NtStatus::SUCCESS));
    }

    fn cancel(&self, h: Handle) {
        assert!(self.gw().with_nt_layer(|nt| nt.cancel_timer(h)).is_ok());
    }

    /// A wait on `h` of at most `ms`, outside the NT-layer lock.
    fn wait(&self, h: Handle, ms: i64, alertable: bool) -> NtStatus {
        let req = NtRequest::Wait { handles: vec![h], all: false, alertable, timeout: Some(-ms * MS) };
        match self.gw().with_nt_layer(|nt| nt.dispatch(&self.ctx, req)) {
            Handled::Block(op) => match op.run() {
                Unblocked::Reply(NtReply::Status(s)) => s,
                r => panic!("{r:?}"),
            },
            Handled::Reply(NtReply::Status(s)) => s,
            r => panic!("{r:?}"),
        }
    }
}

/// Wait up to five seconds for `f`.
fn eventually(f: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    f()
}

/// Run `scenario` with a due time in milliseconds. It returns `None` when the
/// host was too slow for what it checks (the due time had passed before the
/// step that must come first), and is then repeated with a longer one. That is
/// never the answer to a timer that did not fire: a scenario asserts the
/// expiry before it says so.
fn on_time(scenario: impl Fn(i64) -> Option<()>) {
    if !ring_available() {
        return;
    }
    assert!([30, 300, 3_000].into_iter().any(|ms| scenario(ms).is_some()), "the host was 3 s late");
}

/// Wait until the monotonic timeout is armed for `h`, set to expire at `due`
/// or a little later. `None` when `due` passed first; `h` must have fired
/// then, by its timeout or by a late first pass.
fn armed_before(p: &P, h: Handle, due: Instant) -> Option<()> {
    assert!(eventually(|| p.arms(MONO) == 1 || Instant::now() >= due), "neither armed nor due");
    if Instant::now() < due {
        return Some(());
    }
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0), "late, but fired");
    None
}

/// The instant `ms` from now: taken before a set, it is never after the due
/// time the set makes.
fn due_in(ms: i64) -> Instant {
    Instant::now() + Duration::from_millis(ms as u64)
}

#[test]
fn a_relative_due_time_fires_and_an_idle_reactor_sleeps() {
    on_time(|ms| {
        let p = P::new("one-shot");
        let h = p.timer(true);
        p.set(h, -ms * MS, 0);
        p.wake();
        assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0), "fired within 5 s");
        assert_eq!(p.wait(h, 0, false), NtStatus(0), "a notification timer stays signalled");
        // Fired with no timeout armed: the set's own pass came after the due
        // time.
        if (p.arms(MONO), p.arms(REAL)) == (0, 0) {
            return None;
        }
        assert_eq!((p.arms(MONO), p.arms(REAL)), (1, 0), "one monotonic timeout");
        // Fired once, nothing left: no tick and no spin.
        assert_eq!(p.passes(), 2, "the set's pass and the expiry's");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(p.passes(), 2, "no pass while no timer is set");
        Some(())
    });
}

#[test]
fn a_periodic_timer_keeps_firing_until_cancelled() {
    if !ring_available() {
        return;
    }
    let p = P::new("periodic");
    let h = p.timer(false);
    p.set(h, -10 * MS, 10);
    p.wake();
    for n in 0..3 {
        assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0), "expiry {n}");
    }
    // A cancel asks for no pass: the armed timeout expires once more and
    // finds nothing to fire or arm.
    p.cancel(h);
    // An expiry may have signalled it just before the cancel, which keeps
    // the signal state: take it, then nothing more comes.
    let _ = p.wait(h, 0, false);
    assert_eq!(p.wait(h, 300, false), NtStatus::TIMEOUT);
    let (arms, passes) = (p.arms(MONO), p.passes());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!((p.arms(MONO), p.passes()), (arms, passes), "idle after the last expiry");
}

#[test]
fn an_absolute_due_time_fires_on_the_realtime_timeout() {
    on_time(|ms| {
        let p = P::new("absolute");
        let h = p.timer(true);
        p.set(h, (realtime_now() + (ms * MS) as u64) as i64, 0);
        p.wake();
        assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
        if (p.arms(MONO), p.arms(REAL)) == (0, 0) {
            return None;
        }
        assert_eq!((p.arms(MONO), p.arms(REAL)), (0, 1), "the realtime timeout, alone");
        // A time in the past fires at once.
        p.set(h, 1, 0);
        p.wake();
        assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
        Some(())
    });
}

#[test]
fn many_timers_share_the_two_timeouts() {
    if !ring_available() {
        return;
    }
    let p = P::new("many");
    let timers: Vec<Handle> = (0..200)
        .map(|i| (i, p.timer(true)))
        .map(|(i, h)| {
            // Half relative, half absolute, 1 to 100 ms out.
            let ms = 1 + (i * 37) % 100;
            if i % 2 == 0 {
                p.set(h, -ms * MS, 0);
            } else {
                p.set(h, (realtime_now() + (ms * MS) as u64) as i64, 0);
            }
            h
        })
        .collect();
    p.wake();
    for (i, h) in timers.iter().enumerate() {
        assert_eq!(p.wait(*h, LIMIT_MS, false), NtStatus(0), "timer {i}");
    }
    // One armed timeout per clock; a re-arm holds the old one in the ring
    // only until its cancel completes.
    let most = p.stat(|s| s.most_timeouts.load(Ordering::SeqCst) as u64);
    assert!(most <= 2, "{most} timeouts of one clock in the ring");
    let arms = p.arms(MONO) + p.arms(REAL);
    assert!(arms <= p.passes() * 2, "{arms} timeouts for {} passes", p.passes());
}

#[test]
fn an_earlier_deadline_rearms_with_the_next_generation() {
    on_time(|ms| {
        let p = P::new("earlier");
        let far = p.timer(true);
        p.set(far, -(60_000 * MS), 0);
        p.wake();
        assert!(eventually(|| p.arms(MONO) == 1), "armed 60 s ahead");
        let stale = p.stat(|s| s.timer_stale.load(Ordering::SeqCst));
        let near = p.timer(true);
        p.set(near, -ms * MS, 0);
        p.wake();
        assert_eq!(p.wait(near, LIMIT_MS, false), NtStatus(0), "the earlier deadline fired");
        assert_eq!(p.wait(far, 0, false), NtStatus::TIMEOUT, "the far one did not");
        // Fired without a timeout of its own: by its set's late pass.
        if p.arms(MONO) == 1 {
            return None;
        }
        // Generation 2 replaced generation 1, whose cancelled completion is
        // stale; after the expiry the far deadline is armed again
        // (generation 3).
        assert!(eventually(|| p.arms(MONO) == 3), "{} monotonic timeouts", p.arms(MONO));
        assert!(eventually(|| p.stat(|s| s.timer_stale.load(Ordering::SeqCst)) > stale), "the cancelled one ignored");
        Some(())
    });
}

#[test]
fn a_later_deadline_keeps_the_armed_timeout_and_its_early_expiry_rearms() {
    on_time(|ms| {
        let p = P::new("later");
        let h = p.timer(true);
        let due = due_in(ms);
        p.set(h, -ms * MS, 0);
        p.wake();
        armed_before(&p, h, due)?;
        let before = p.passes();
        // Moved later: the set's pass keeps the first timeout.
        p.set(h, -(60_000 * MS), 0);
        p.wake();
        assert!(eventually(|| p.passes() > before));
        let arms = p.arms(MONO);
        if Instant::now() >= due {
            return None;
        }
        assert_eq!(arms, 1, "no re-arm for a later deadline");
        // Its expiry fires nothing and arms the 60 s deadline.
        assert!(eventually(|| p.arms(MONO) == 2), "re-armed after the early expiry");
        assert_eq!(p.wait(h, 0, false), NtStatus::TIMEOUT, "nothing fired at the first due time");
        Some(())
    });
}

#[test]
fn a_burst_of_sets_asks_for_one_wake() {
    if !ring_available() {
        return;
    }
    let p = P::new("burst");
    let timers: Vec<Handle> = (0..100).map(|_| p.timer(true)).collect();
    p.wake();
    assert!(eventually(|| p.passes() >= 1));
    let (wakes, passes) = (p.stat(|s| s.timer_wakes.load(Ordering::SeqCst)), p.passes());
    // A hundred sets while the reactor cannot take the lock: the first asks
    // for a pass, and at most one more lands after the reactor cleared it.
    p.gw().with_nt_layer(|nt| {
        for h in &timers {
            let req = SetTimer { due: -(60_000 * MS), routine: 0, context: 0, resume: false, period: 0 };
            assert!(nt.set_timer(&p.ctx, *h, req, monotonic_now()).is_ok());
            p.reactor().wake_timers().unwrap();
        }
    });
    assert!(eventually(|| p.passes() > passes));
    std::thread::sleep(Duration::from_millis(50));
    let woke = p.stat(|s| s.timer_wakes.load(Ordering::SeqCst)) - wakes;
    assert!((1..=2).contains(&woke), "{woke} wakes for 100 sets");
    assert!(p.passes() - passes <= 2, "{} passes for 100 sets", p.passes() - passes);
}

#[test]
fn a_timer_apc_reaches_the_setting_thread() {
    if !ring_available() {
        return;
    }
    let p = P::new("apc");
    let h = p.timer(true);
    let before = realtime_now();
    p.set_with(h, SetTimer { due: -10 * MS, routine: 0x1400_1000, context: 5, resume: false, period: 0 });
    p.wake();
    // An alertable wait ends for the queued APC (D247), within 5 s.
    assert_eq!(p.wait(h, LIMIT_MS, true), NtStatus::ALERTED);
    let a = p.gw().with_nt_layer(|nt| nt.next_user_apc(&p.ctx)).expect("the timer's APC");
    assert_eq!((a.routine, a.context), (0x1400_1000, 5));
    let when = a.argument1 | (a.argument2 << 32);
    assert!(when >= before && when <= realtime_now(), "the FILETIME of the signal");
    assert_eq!(p.wait(h, 0, false), NtStatus(0), "and the timer is signalled");
}

#[test]
fn wind_down_cancels_a_timeout_armed_an_hour_ahead() {
    if !ring_available() {
        return;
    }
    let mut p = P::new("wind-down");
    let mono = p.timer(true);
    let real = p.timer(true);
    p.set(mono, -(3_600_000 * MS), 0);
    p.set(real, (realtime_now() + 3_600_000 * MS as u64) as i64, 0);
    p.wake();
    assert!(eventually(|| p.arms(MONO) == 1 && p.arms(REAL) == 1));
    let leaked = sys::uring::leaked();
    let t = Instant::now();
    drop(p.reactor.take());
    assert!(t.elapsed() < WIND_DOWN, "stopped in {:?}: the timeouts were cancelled", t.elapsed());
    assert_eq!(sys::uring::leaked(), leaked, "nothing left in the ring");
}

#[test]
fn the_reactor_outlives_the_gateway_without_keeping_it() {
    on_time(|ms| {
        let mut p = P::new("orphan");
        let h = p.timer(true);
        let due = due_in(ms);
        p.set(h, -ms * MS, 0);
        p.wake();
        armed_before(&p, h, due)?;
        // The gateway goes (the process ends): the reactor holds it weakly;
        // the expiry's pass finds it gone and arms nothing.
        let weak = Arc::downgrade(p.gw());
        p.gw = None;
        assert!(eventually(|| weak.upgrade().is_none()), "no keep-alive from the reactor");
        assert!(eventually(|| p.passes() >= 2), "the expiry ran its pass");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(p.arms(MONO), 1, "nothing re-armed without the NT layer");
        let t = Instant::now();
        drop(p.reactor.take());
        assert!(t.elapsed() < Duration::from_secs(5), "stopped and joined");
        Some(())
    });
}

#[test]
fn family_timers_start_the_reactor() {
    if !ring_available() {
        return;
    }
    let p = P::new("family");
    // No family timer: nothing starts.
    assert_eq!(start_family(p.gw(), p.reactor.as_ref()), Ok(()));
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(p.passes(), 0);
    let inherit = ObjectAttributes { root: Handle::NULL, name: None, attributes: 0x2 };
    let h = p.timer_with(true, Some(inherit));
    let export = p.gw().with_nt_layer(|nt| nt.export_inheritable(None, 40, &[])).expect("the export");
    export.commit();
    assert!(p.gw().with_nt_layer(|nt| nt.has_family_timers()), "promoted to a family timer (D277)");
    p.set(h, -20 * MS, 0);
    // A child that inherited it never sets it: the reactor starts anyway.
    assert_eq!(start_family(p.gw(), p.reactor.as_ref()), Ok(()));
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
    assert!(p.passes() >= 1);
    assert_eq!(start_family(p.gw(), None), Err(NtStatus::NOT_SUPPORTED), "no reactor: refused (D278)");
}

#[test]
fn no_minwine_timers_thread_exists() {
    if !ring_available() {
        return;
    }
    let p = P::new("threads");
    let h = p.timer(true);
    p.set(h, -10 * MS, 0);
    p.wake();
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
    let names: Vec<String> = std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(|t| std::fs::read_to_string(t.ok()?.path().join("comm")).ok())
        .map(|n| n.trim().to_string())
        .collect();
    assert!(names.iter().any(|n| n == "minwine-io"), "{names:?}");
    assert!(!names.iter().any(|n| n == "minwine-timers"), "{names:?}");
}

/// D345 (Task 08 follow-up timer probe run r1): NtQueryTimer's state and
/// remaining time, its access and type checks, the IRTimer of
/// NtCreateTimer2 and the resolution request.
#[test]
fn query_timer2_and_resolution_follow_run_r1() {
    if !ring_available() {
        return;
    }
    let p = P::new("query");
    let h = p.timer(true);
    let (mono, real) = (monotonic_now(), realtime_now());
    // Never set: minus the monotonic reading, not signalled.
    let q = p.gw().with_nt_layer(|nt| nt.query_timer(h, mono, real)).unwrap();
    assert_eq!((q.remaining, q.signalled), (-(mono as i64), false));
    p.set(h, -5_000 * MS, 0);
    let q = p.gw().with_nt_layer(|nt| nt.query_timer(h, monotonic_now(), realtime_now())).unwrap();
    assert!(q.remaining > 4_000 * MS && q.remaining <= 5_000 * MS, "{}", q.remaining);
    p.set(h, -MS, 0);
    p.wake();
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
    let q = p.gw().with_nt_layer(|nt| nt.query_timer(h, monotonic_now(), realtime_now())).unwrap();
    assert!(q.signalled && q.remaining < 0, "an expired one-shot is unarmed");
    // Bad, pseudo and wrong-type handles.
    let bad = p.gw().with_nt_layer(|nt| nt.query_timer(Handle(0x1234), mono, real));
    assert_eq!(bad, Err(NtStatus::INVALID_HANDLE));
    let pseudo = p.gw().with_nt_layer(|nt| nt.query_timer(Handle::CURRENT_PROCESS, mono, real));
    assert_eq!(pseudo, Err(NtStatus::OBJECT_TYPE_MISMATCH));
    // An IRTimer: NtSetTimer2's, not NtQueryTimer's.
    let req = NtRequest::CreateSync {
        kind: SyncKind::Timer,
        handle_out: GuestPtr::new(0x1000),
        access: timer::ALL_ACCESS,
        object: None,
        params: SyncParams::Timer2 { notification: false },
    };
    let t2 = match p.gw().with_nt_layer(|nt| nt.handle(&p.ctx, req)) {
        NtReply::Handle { handle, .. } => handle,
        r => panic!("{r:?}"),
    };
    assert_eq!(p.gw().with_nt_layer(|nt| nt.query_timer(t2, mono, real)), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(p.gw().with_nt_layer(|nt| nt.check_timer2(t2)), Ok(()));
    assert_eq!(p.gw().with_nt_layer(|nt| nt.check_timer2(h)), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    // NtSetTimer takes an IRTimer too (run r1 t2-ntsettimer-on-timer2); it
    // stays one after the set.
    p.set(t2, -MS, 0);
    p.wake();
    assert_eq!(p.wait(t2, LIMIT_MS, false), NtStatus(0));
    assert_eq!(p.gw().with_nt_layer(|nt| nt.check_timer2(t2)), Ok(()));
    // The resolution: one request, released once; clamped to 0.5 ms..15.625 ms.
    let r = |d, set| p.gw().with_nt_layer(|nt| nt.set_timer_resolution(d, set));
    assert_eq!(r(10_000, false), (NtStatus::TIMER_RESOLUTION_NOT_SET, 156_250));
    assert_eq!(r(10_000, true), (NtStatus::SUCCESS, 10_000));
    assert_eq!(r(1, true), (NtStatus::SUCCESS, 5_000));
    assert_eq!(r(100_000_000, true), (NtStatus::SUCCESS, 156_250));
    assert_eq!(r(5_000, false), (NtStatus::SUCCESS, 156_250));
    assert_eq!(r(5_000, false), (NtStatus::TIMER_RESOLUTION_NOT_SET, 156_250));
}

/// D391: a resolution of 1 ms or finer asks for the smallest timer slack;
/// a coarser one, or none (the coarsest is reported), the host's default.
#[test]
fn the_timer_resolution_picks_the_timer_slack() {
    assert_eq!(slack_for(5_000), 1);
    assert_eq!(slack_for(PRECISE_RESOLUTION), 1);
    assert_eq!(slack_for(PRECISE_RESOLUTION + 1), 0);
    assert_eq!(slack_for(nt_layer::timers::RESOLUTION_COARSEST), 0);
}

impl P {
    /// A set through `after_set`, as `NtSetTimer` does (D723): the new
    /// deadlines are read under the same lock. Whether it asked for a pass.
    fn set_and_ask(&self, h: Handle, due: i64) -> bool {
        let req = SetTimer { due, routine: 0, context: 0, resume: false, period: 0 };
        let (family, deadlines) = self.gw().with_nt_layer(|nt| {
            assert!(nt.set_timer(&self.ctx, h, req, monotonic_now()).is_ok());
            (nt.has_family_timers(), deadlines_ns(nt.timer_deadlines()))
        });
        after_set(self.reactor(), family, deadlines).expect("the reactor fires timers")
    }

    fn wakes(&self) -> u64 {
        self.stat(|s| s.timer_wakes.load(Ordering::SeqCst))
    }
}

/// D723 item 3: a set whose deadline is at or after the armed one asks for
/// no pass, and still fires on time; an earlier one, or one with nothing
/// armed, asks.
#[test]
fn a_set_with_a_later_deadline_makes_no_wake_and_still_fires() {
    on_time(|ms| {
        let p = P::new("later-no-wake");
        let first = p.timer(true);
        let due = due_in(ms);
        assert!(p.set_and_ask(first, -ms * MS), "nothing armed: it asks");
        armed_before(&p, first, due)?;
        let wakes = p.wakes();
        let later = p.timer(true);
        let set = Instant::now();
        let asked = p.set_and_ask(later, -(ms + 50) * MS);
        let late = Instant::now() >= due;
        assert_eq!(p.wait(first, LIMIT_MS, false), NtStatus(0));
        assert_eq!(p.wait(later, LIMIT_MS, false), NtStatus(0), "fired by the pass of the armed timeout's expiry");
        assert!(set.elapsed() >= Duration::from_millis(ms as u64 + 50), "not before its time");
        if late {
            return None;
        }
        assert!(!asked, "after the armed deadline: no wake");
        assert_eq!(p.wakes(), wakes);
        assert_eq!(p.stat(|s| s.timer_wakes_skipped.load(Ordering::SeqCst)), 1);
        // An earlier deadline than the armed one asks.
        let arms = p.arms(MONO);
        let far = p.timer(true);
        assert!(p.set_and_ask(far, -(60_000 * MS)), "nothing armed after the expiries: it asks");
        assert!(eventually(|| p.arms(MONO) == arms + 1));
        let near = p.timer(true);
        assert!(p.set_and_ask(near, -10 * MS), "earlier than the armed 60 s: it asks");
        assert_eq!(p.wait(near, LIMIT_MS, false), NtStatus(0));
        // The realtime clock is compared on its own.
        let abs = p.timer(true);
        let at = (realtime_now() + 60_000 * MS as u64) as i64;
        assert!(p.set_and_ask(abs, at), "nothing armed on the realtime clock");
        Some(())
    });
}

/// D723 item 3, the race of its argument: an expiry the reactor has taken
/// publishes "none" before its pass takes the NT-layer lock, so a set that
/// takes the lock first and has a later deadline still asks.
#[test]
fn a_set_racing_an_expiry_still_asks_for_a_pass() {
    on_time(|ms| {
        let p = P::new("race");
        let first = p.timer(true);
        let due = due_in(ms);
        assert!(p.set_and_ask(first, -ms * MS));
        armed_before(&p, first, due)?;
        let later = p.timer(true);
        let req = SetTimer { due: -100 * MS, routine: 0, context: 0, resume: false, period: 0 };
        let raced = p.gw().with_nt_layer(|nt| {
            let passes = p.passes();
            if Instant::now() >= due {
                return false;
            }
            // The timeout expires meanwhile: the reactor takes it, publishes
            // "none" and waits for this lock to run its pass.
            assert!(eventually(|| p.passes() == passes + 1), "the expiry asks for its pass");
            assert!(nt.set_timer(&p.ctx, later, req, monotonic_now()).is_ok());
            // Asked under the lock, where that pass cannot have armed the
            // later deadline yet: then no wake would be needed.
            let deadlines = deadlines_ns(nt.timer_deadlines());
            assert!(after_set(p.reactor(), false, deadlines).unwrap(), "\"none\" published: it asks");
            true
        });
        assert_eq!(p.wait(first, LIMIT_MS, false), NtStatus(0));
        if !raced {
            return None;
        }
        assert_eq!(p.wait(later, LIMIT_MS, false), NtStatus(0));
        Some(())
    });
}

/// D723 item 3 without a schedule: sets that land around an expiry, some of
/// which ask and some do not. Whatever the order, no timer is forgotten.
#[test]
fn no_set_around_an_expiry_is_forgotten() {
    if !ring_available() {
        return;
    }
    let p = P::new("around");
    let (first, later) = (p.timer(true), p.timer(true));
    for round in 0..300_u64 {
        let set = Instant::now();
        p.set_and_ask(first, -MS);
        // From 0.8 to 1.2 ms after the first set.
        let at = Duration::from_micros(800 + (round * 37) % 400);
        while set.elapsed() < at {
            std::hint::spin_loop();
        }
        p.set_and_ask(later, -MS / 2);
        assert_eq!(p.wait(first, LIMIT_MS, false), NtStatus(0), "round {round}");
        assert_eq!(p.wait(later, LIMIT_MS, false), NtStatus(0), "round {round}");
    }
}

/// D723 item 3: a process with family timers (D277) always asks.
#[test]
fn family_timers_always_ask_for_a_pass() {
    if !ring_available() {
        return;
    }
    let p = P::new("family-asks");
    let first = p.timer(true);
    assert!(p.set_and_ask(first, -(60_000 * MS)));
    assert!(eventually(|| p.arms(MONO) == 1));
    let later = [Some(u64::MAX - 1), None];
    assert!(!after_set(p.reactor(), false, later).unwrap(), "later, not family: no wake");
    assert!(after_set(p.reactor(), true, later).unwrap(), "family: it asks");
}
