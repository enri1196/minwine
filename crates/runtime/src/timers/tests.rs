//! The scheduler with real host timers (D253): small due times and generous
//! limits, so a slow host fails nothing; every check is "fired within 5 s"
//! or "not fired after it was cancelled", never a latency.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use guest_mem::{GuestMemory, VecMemory};
use nt_abi::{Limits, NtRequest, SyncKind, SyncParams};
use nt_layer::{CallCtx, Handled, NtLayer, Roots, Streams, SystemInfo, Unblocked, Vfs};
use nt_types::sync::timer;

use super::*;

const MS: i64 = 10_000;
const LIMIT_MS: i64 = 5_000;

struct P {
    gw: Option<Arc<InProcessGateway>>,
    ctx: CallCtx,
    dir: PathBuf,
}

impl Drop for P {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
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
        P { gw: Some(gw), ctx, dir }
    }

    fn gw(&self) -> &Arc<InProcessGateway> {
        self.gw.as_ref().expect("the gateway")
    }

    fn scheduler(&self) -> Scheduler {
        Scheduler::start(Arc::downgrade(self.gw())).expect("the scheduler thread")
    }

    fn timer(&self, notification: bool) -> Handle {
        let req = NtRequest::CreateSync {
            kind: SyncKind::Timer,
            handle_out: GuestPtr::new(0x1000),
            access: timer::ALL_ACCESS,
            object: None,
            params: SyncParams::Timer { notification },
        };
        match self.gw().with_nt_layer(|nt| nt.handle(&self.ctx, req)) {
            NtReply::Handle { status, handle, .. } if status == NtStatus::SUCCESS => handle,
            r => panic!("{r:?}"),
        }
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

#[test]
fn a_one_shot_timer_fires_and_an_idle_scheduler_sleeps() {
    let p = P::new("one-shot");
    let s = p.scheduler();
    // Idle: one pass, then blocked in poll with no timeout.
    assert!(eventually(|| s.passes() >= 1));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(s.passes(), 1, "no tick and no spin while no timer is set");
    let h = p.timer(true);
    p.set(h, -20 * MS, 0);
    s.wake().unwrap();
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0), "fired within 5 s");
    assert_eq!(p.wait(h, 0, false), NtStatus(0), "a notification timer stays signalled");
    // Fired once, nothing left: idle again.
    let after = s.passes();
    std::thread::sleep(Duration::from_millis(200));
    assert!(s.passes() <= after + 1, "{} passes after the expiry", s.passes() - after);
}

#[test]
fn a_periodic_timer_keeps_firing_until_cancelled() {
    let p = P::new("periodic");
    let s = p.scheduler();
    let h = p.timer(false);
    p.set(h, -10 * MS, 10);
    s.wake().unwrap();
    for n in 0..3 {
        assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0), "expiry {n}");
    }
    p.cancel(h);
    s.wake().unwrap();
    // An expiry may have signalled it just before the cancel, which keeps
    // the signal state: take it, then nothing more comes.
    let _ = p.wait(h, 0, false);
    assert_eq!(p.wait(h, 300, false), NtStatus::TIMEOUT);
}

#[test]
fn a_timer_cancelled_or_reset_before_its_due_time_does_not_fire_then() {
    let p = P::new("cancelled");
    let s = p.scheduler();
    let h = p.timer(true);
    p.set(h, -50 * MS, 0);
    s.wake().unwrap();
    p.cancel(h);
    s.wake().unwrap();
    assert_eq!(p.wait(h, 400, false), NtStatus::TIMEOUT, "the cancelled due time passed unfired");
    // A set moved later: the earlier due time does not fire.
    p.set(h, -20 * MS, 0);
    s.wake().unwrap();
    p.set(h, -(60_000 * MS), 0);
    s.wake().unwrap();
    assert_eq!(p.wait(h, 300, false), NtStatus::TIMEOUT);
    // And sooner again: it fires.
    p.set(h, -10 * MS, 0);
    s.wake().unwrap();
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
}

#[test]
fn an_absolute_due_time_fires_on_the_realtime_timerfd() {
    let p = P::new("absolute");
    let s = p.scheduler();
    let h = p.timer(true);
    p.set(h, (realtime_now() + 30 * MS as u64) as i64, 0);
    s.wake().unwrap();
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
    // A time in the past fires at once.
    p.set(h, 1, 0);
    s.wake().unwrap();
    assert_eq!(p.wait(h, LIMIT_MS, false), NtStatus(0));
}

#[test]
fn many_timers_share_the_two_timerfds() {
    let p = P::new("many");
    let s = p.scheduler();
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
    s.wake().unwrap();
    for (i, h) in timers.iter().enumerate() {
        assert_eq!(p.wait(*h, LIMIT_MS, false), NtStatus(0), "timer {i}");
    }
}

#[test]
fn a_timer_apc_reaches_the_setting_thread() {
    let p = P::new("apc");
    let s = p.scheduler();
    let h = p.timer(true);
    let before = realtime_now();
    p.set_with(h, SetTimer { due: -10 * MS, routine: 0x1400_1000, context: 5, resume: false, period: 0 });
    s.wake().unwrap();
    // An alertable wait ends for the queued APC (D247), within 5 s.
    assert_eq!(p.wait(h, LIMIT_MS, true), NtStatus::ALERTED);
    let a = p.gw().with_nt_layer(|nt| nt.next_user_apc(&p.ctx)).expect("the timer's APC");
    assert_eq!((a.routine, a.context), (0x1400_1000, 5));
    let when = a.argument1 | (a.argument2 << 32);
    assert!(when >= before && when <= realtime_now(), "the FILETIME of the signal");
    assert_eq!(p.wait(h, 0, false), NtStatus(0), "and the timer is signalled");
}

#[test]
fn the_thread_ends_with_the_gateway_and_closes_its_descriptors() {
    let mut p = P::new("orphan");
    let s = p.scheduler();
    let descriptors = s.descriptors();
    let h = p.timer(true);
    p.set(h, -(60_000 * MS), 0);
    s.wake().unwrap();
    // The gateway goes (the process ends): the thread holds it weakly and
    // ends at its next pass, even with a timer armed.
    let weak = Arc::downgrade(p.gw());
    p.gw = None;
    assert!(eventually(|| weak.upgrade().is_none()), "no keep-alive from the scheduler");
    s.wake().unwrap();
    assert!(eventually(|| s.finished()), "the thread ended");
    drop(s);
    assert!(descriptors.upgrade().is_none(), "timerfds and eventfd closed");
    // Dropping the handle stops an idle thread that still has its gateway.
    let p = P::new("drop");
    let s = p.scheduler();
    let descriptors = s.descriptors();
    assert!(eventually(|| s.passes() >= 1));
    let t = Instant::now();
    drop(s);
    assert!(t.elapsed() < Duration::from_secs(5), "woken and joined");
    assert!(descriptors.upgrade().is_none());
}

/// D345 (Task 08 follow-up timer probe run r1): NtQueryTimer's state and
/// remaining time, its access and type checks, the IRTimer of
/// NtCreateTimer2 and the resolution request.
#[test]
fn query_timer2_and_resolution_follow_run_r1() {
    let p = P::new("query");
    let s = p.scheduler();
    let h = p.timer(true);
    let (mono, real) = (monotonic_now(), realtime_now());
    // Never set: minus the monotonic reading, not signalled.
    let q = p.gw().with_nt_layer(|nt| nt.query_timer(h, mono, real)).unwrap();
    assert_eq!((q.remaining, q.signalled), (-(mono as i64), false));
    p.set(h, -5_000 * MS, 0);
    let q = p.gw().with_nt_layer(|nt| nt.query_timer(h, monotonic_now(), realtime_now())).unwrap();
    assert!(q.remaining > 4_000 * MS && q.remaining <= 5_000 * MS, "{}", q.remaining);
    p.set(h, -MS, 0);
    s.wake().unwrap();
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
    s.wake().unwrap();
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
