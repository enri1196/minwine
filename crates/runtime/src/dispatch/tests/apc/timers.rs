//! Waitable timers end to end through the dispatcher (M9 Task 08, D253):
//! `NtCreateTimer` through the gateway, `NtSetTimer` and `NtCancelTimer` as
//! the runtime's Local calls, fired by the real reactor (D716); the timer's APC
//! runs on the setting thread at its alertable wait. Limits are generous
//! (5 s); nothing checks a latency.

use super::*;

const TIMER_ALL: u64 = 0x1F_0003;

impl A {
    fn timer(&self, ty: u64) -> u64 {
        self.create(Sysno::NtCreateTimer, &[TIMER_ALL, 0, ty])
    }

    /// `NtSetTimer` with a relative due time in ms; `previous` is where
    /// PreviousState goes (0 for none).
    fn set_timer(&self, h: u64, ms: i64, routine: u64, context: u64, period: u64, previous: u64) -> NtStatus {
        let due = self.page + 0x680;
        self.rt.mem.write_u64(due, (-ms * 10_000) as u64).unwrap();
        self.status(RawCall::new(Sysno::NtSetTimer, &[h, due, routine, context, 0, period, previous]))
    }
}

#[test]
fn a_set_timer_fires_and_runs_its_apc_on_the_setting_thread() {
    let a = A::new("timer-apc");
    let h = a.timer(0);
    let prev = a.page + 0x6F0;
    a.rt.mem.write(prev, &[0xCC]).unwrap();
    let before = crate::timers::realtime_now();
    assert_eq!(a.set_timer(h, 10, a.routine, 7, 0, prev), NtStatus::SUCCESS);
    assert_eq!(a.rt.mem.read_vec(prev, 1).unwrap(), [0], "PreviousState: not signalled");
    // An alertable wait with a 5 s limit: the APC runs (queued APCs come
    // first, D247) and the wait returns STATUS_USER_APC.
    let five = a.time(-50_000_000);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[h, 1, five])), NtStatus::USER_APC);
    let log = a.apcs.log.lock().unwrap().clone();
    assert_eq!(log.len(), 1, "{log:?}");
    let (routine, [context, low, high]) = log[0];
    assert_eq!((routine, context), (a.routine, 7));
    let when = low | (high << 32);
    assert!(when >= before && when <= crate::timers::realtime_now(), "the FILETIME of the signal");
    assert_eq!(a.poll(h), NtStatus(0), "and the notification timer is signalled");
    // Cancel: the state is reported, and kept.
    a.rt.mem.write(prev, &[0xCC]).unwrap();
    assert_eq!(a.status(RawCall::new(Sysno::NtCancelTimer, &[h, prev])), NtStatus::SUCCESS);
    assert_eq!(a.rt.mem.read_vec(prev, 1).unwrap(), [1]);
    assert_eq!(a.poll(h), NtStatus(0));
    // A set resets it and reports the old state; a cancel before the due
    // time keeps it from firing.
    assert_eq!(a.set_timer(h, 50, 0, 0, 0, prev), NtStatus::SUCCESS);
    assert_eq!(a.rt.mem.read_vec(prev, 1).unwrap(), [1]);
    assert_eq!(a.status(RawCall::new(Sysno::NtCancelTimer, &[h, 0])), NtStatus::SUCCESS);
    let wait = a.time(-3_000_000);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[h, 0, wait])), NtStatus::TIMEOUT);
}

#[test]
fn timer_calls_check_their_arguments_and_the_routine() {
    let a = A::new("timer-args");
    let h = a.timer(1);
    // TimerType, through the decoder.
    let out = a.page + 0x500;
    assert_eq!(a.status(RawCall::new(Sysno::NtCreateTimer, &[out, TIMER_ALL, 0, 2])), NtStatus::INVALID_PARAMETER);
    // The routine follows NtQueueApcThread's rule (D250): in a loaded image,
    // which is pinned.
    assert!(!lock(&a.rt.modules).get("fixdll.dll").unwrap().pinned);
    assert_eq!(a.set_timer(h, 10, 0xdead_0000, 1, 0, 0), NtStatus::NOT_SUPPORTED);
    assert_eq!(a.set_timer(h, 60_000, a.routine, 1, 0, 0), NtStatus::SUCCESS);
    assert!(lock(&a.rt.modules).get("fixdll.dll").unwrap().pinned, "pinned while set (D232)");
    // Handles and access.
    assert_eq!(a.set_timer(0x7770, 10, 0, 0, 0, 0), NtStatus::INVALID_HANDLE);
    let e = a.event();
    assert_eq!(a.set_timer(e, 10, 0, 0, 0, 0), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(a.status(RawCall::new(Sysno::NtCancelTimer, &[e, 0])), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(a.status(RawCall::new(Sysno::NtSetEvent, &[h, 0])), NtStatus::OBJECT_TYPE_MISMATCH);
    // DueTime and Period, through the decoder.
    let set = |due: u64, period: u64| a.status(RawCall::new(Sysno::NtSetTimer, &[h, due, 0, 0, 0, period, 0]));
    assert_eq!(set(0, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(set(a.page + 0x682, 0), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(set(a.page + 0x680, 0xFFFF_FFFF), NtStatus::INVALID_PARAMETER_6);
    // A read-only PreviousState: probed for writing before the timer changes.
    let ro =
        a.rt.with_vm(|vm| {
            let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
            vm.commit(p, 0x1_0000, Protect::ReadOnly).map(|()| p)
        })
        .unwrap();
    assert_eq!(a.set_timer(h, 10, 0, 0, 0, ro), NtStatus::ACCESS_VIOLATION);
    assert_eq!(a.status(RawCall::new(Sysno::NtCancelTimer, &[h, ro])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(a.status(RawCall::new(Sysno::NtCancelTimer, &[h, 0xdead_0000])), NtStatus::ACCESS_VIOLATION);
    let wait = a.time(-1_000_000);
    assert_eq!(
        a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[h, 0, wait])),
        NtStatus::TIMEOUT,
        "the refused set left the 60 s timer as it was"
    );
    // ResumeTimer: set, with the informational status (D253).
    let due = a.page + 0x680;
    a.rt.mem.write_u64(due, (-10_000i64) as u64).unwrap();
    let resume = RawCall::new(Sysno::NtSetTimer, &[h, due, 0, 0, 1, 0, 0]);
    assert_eq!(a.status(resume), NtStatus::TIMER_RESUME_IGNORED);
    let five = a.time(-50_000_000);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[h, 0, five])), NtStatus(0));
}

/// Host timers (D254) through the runtime, on the real reactor and its
/// io_uring timeouts (D716): a one-shot sink runs once, a due time in the past at once, a
/// periodic one until it is cancelled, and a cancelled one never.
#[test]
fn host_timer_sinks_run_on_the_reactor_until_cancelled() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use nt_layer::NtLayer;
    use nt_layer::timers::Expiry;

    let a = A::new("timer-sinks");
    let counter = |n: &Arc<AtomicU32>| {
        let n = n.clone();
        Box::new(move |_: &mut NtLayer, _: Expiry| {
            n.fetch_add(1, Ordering::SeqCst);
        })
    };
    let eventually = |f: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(5);
        while !f() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        f()
    };
    let one = Arc::new(AtomicU32::new(0));
    let k = a.rt.set_sink_timer(-10 * 10_000, 0, counter(&one)).unwrap();
    assert!(eventually(&|| one.load(Ordering::SeqCst) == 1), "ran within 5 s");
    assert!(!a.rt.cancel_sink_timer(k), "a single expiry, then not armed");
    let past = Arc::new(AtomicU32::new(0));
    a.rt.set_sink_timer(1, 0, counter(&past)).unwrap();
    assert!(eventually(&|| past.load(Ordering::SeqCst) == 1), "a due time in the past: at once");
    let periodic = Arc::new(AtomicU32::new(0));
    let k = a.rt.set_sink_timer(-5 * 10_000, 5, counter(&periodic)).unwrap();
    assert!(eventually(&|| periodic.load(Ordering::SeqCst) >= 3), "three expiries within 5 s");
    assert!(a.rt.cancel_sink_timer(k));
    let after = periodic.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(periodic.load(Ordering::SeqCst), after, "nothing after the cancel");
    let never = Arc::new(AtomicU32::new(0));
    let k = a.rt.set_sink_timer(-30 * 10_000, 0, counter(&never)).unwrap();
    assert!(a.rt.cancel_sink_timer(k));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(never.load(Ordering::SeqCst), 0, "a cancelled due time passed unfired");
    assert_eq!((one.load(Ordering::SeqCst), past.load(Ordering::SeqCst)), (1, 1), "single expiries ran once");
}

/// D716: `NtCancelTimer` asks the reactor for no pass; the armed timeout
/// covers what remains.
#[test]
fn a_cancel_does_not_wake_the_reactor() {
    use std::sync::atomic::Ordering;

    let a = A::new("timer-cancel-quiet");
    let h = a.timer(1);
    assert_eq!(a.set_timer(h, 60_000, 0, 0, 0, 0), NtStatus::SUCCESS);
    let stats = a.rt.io.as_ref().expect("the reactor").stats();
    let settled = |f: &dyn Fn() -> u64| {
        let mut last = f();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let now = f();
            if now == last {
                return now;
            }
            last = now;
        }
    };
    let passes = settled(&|| stats.timer_passes.load(Ordering::SeqCst));
    let wakes = stats.timer_wakes.load(Ordering::SeqCst);
    assert_eq!(wakes, 1, "the set asked for one pass");
    assert_eq!(a.status(RawCall::new(Sysno::NtCancelTimer, &[h, 0])), NtStatus::SUCCESS);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(stats.timer_wakes.load(Ordering::SeqCst), wakes, "no wake");
    assert_eq!(stats.timer_passes.load(Ordering::SeqCst), passes, "no pass");
}

/// D716: without a ring, `NtSetTimer`, `NtSetTimer2`'s path and the host
/// timers fail with `STATUS_NOT_SUPPORTED` before changing anything; the
/// reason is logged once.
#[test]
fn a_disabled_ring_refuses_timer_sets_and_changes_nothing() {
    let a = A::new("timer-disabled");
    let reactor = a.rt.io.as_ref().expect("the reactor");
    reactor.refuse_start(
        "io_uring is disabled (MINWINE_IO_URING=off): asynchronous file I/O and waitable timers fail with STATUS_NOT_SUPPORTED",
    );
    let h = a.timer(0);
    let prev = a.page + 0x6F0;
    a.rt.mem.write(prev, &[0xCC]).unwrap();
    assert_eq!(a.set_timer(h, 10, 0, 0, 0, prev), NtStatus::NOT_SUPPORTED);
    assert_eq!(a.rt.mem.read_vec(prev, 1).unwrap(), [0xCC], "no PreviousState written");
    assert!(reactor.take_unreported_failure().is_none(), "the reason was taken for the log");
    // Not armed: its due time passes unsignalled, and a query says so.
    let wait = a.time(-500_000);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[h, 0, wait])), NtStatus::TIMEOUT);
    let (mono, real) = (crate::timers::monotonic_now(), crate::timers::realtime_now());
    let q = a.gw.with_nt_layer(|nt| nt.query_timer(Handle(h), mono, real)).unwrap();
    assert!(q.remaining < 0 && !q.signalled, "never set: {q:?}");
    // Again: the same status, and no second log line.
    assert_eq!(a.set_timer(h, 10, 0, 0, 0, 0), NtStatus::NOT_SUPPORTED);
    assert!(reactor.take_unreported_failure().is_none());
    // A cancel still works: it needs no reactor.
    assert_eq!(a.status(RawCall::new(Sysno::NtCancelTimer, &[h, 0])), NtStatus::SUCCESS);
    // The host timers too.
    let sink = Box::new(|_: &mut nt_layer::NtLayer, _: nt_layer::timers::Expiry| {});
    assert_eq!(a.rt.set_sink_timer(-10_000, 0, sink).map(|_| ()), Err(NtStatus::NOT_SUPPORTED));
    assert!(!a.gw.with_nt_layer(|nt| nt.has_family_timers()));
    assert_eq!(a.rt.start_family_timers(), Ok(()), "no family timer: nothing to start");
}

/// D717 item 3 through `NtSetTimer`: a second timer due after the armed one
/// asks for no pass, and fires.
#[test]
fn nt_set_timer_with_a_later_deadline_makes_no_wake() {
    use std::sync::atomic::Ordering;

    let a = A::new("timer-later-quiet");
    let first = a.timer(1);
    let later = a.timer(1);
    assert_eq!(a.set_timer(first, 50, 0, 0, 0, 0), NtStatus::SUCCESS);
    let stats = a.rt.io.as_ref().expect("the reactor").stats();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while stats.timer_arms[0].load(Ordering::SeqCst) == 0 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let wakes = stats.timer_wakes.load(Ordering::SeqCst);
    assert_eq!(a.set_timer(later, 100, 0, 0, 0, 0), NtStatus::SUCCESS);
    assert_eq!(stats.timer_wakes.load(Ordering::SeqCst), wakes, "no wake");
    assert_eq!(stats.timer_wakes_skipped.load(Ordering::SeqCst), 1);
    let five = a.time(-50_000_000);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[later, 0, five])), NtStatus(0));
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[first, 0, five])), NtStatus(0));
}
