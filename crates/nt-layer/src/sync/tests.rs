use std::sync::mpsc;
use std::thread;
use std::time::Duration;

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

/// A waiter that sleeps and is woken by its signaller measures what the
/// wake-up cost (D601): message waits size their polls by it, and a sample
/// above the bound counts as the bound.
#[test]
fn a_woken_sleeper_measures_its_wake_up() {
    let e = Engine::new();
    let ev = e.create_event(false, false).unwrap();
    let (e2, ev2) = (e.clone(), ev.clone());
    let t = thread::spawn(move || {
        let objs = [&ev2];
        let spec =
            WaitSpec { objs: &objs, all: false, owner: 8, timeout: Timeout::Infinite, alertable: false, signal: None };
        // No poll: it sleeps as soon as it is queued.
        e2.wait_spinning(spec, Duration::ZERO)
    });
    while e.waiters() == 0 {
        thread::yield_now();
    }
    thread::sleep(Duration::from_millis(20));
    assert_eq!(e.set_event(&ev), Ok(false));
    assert_eq!(t.join().unwrap(), woken(0));
    let cost = wake_cost().expect("a wake-up was measured");
    assert!(cost > Duration::ZERO && cost <= Duration::from_nanos(WAKE_SAMPLE_MAX_NS), "{cost:?}");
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

fn spec<'a>(objs: &'a [&'a SyncObject], all: bool, owner: u32, timeout: Timeout) -> WaitSpec<'a> {
    WaitSpec { objs, all, owner, timeout, alertable: false, signal: None }
}

#[test]
fn alerts_end_alertable_waits_and_otherwise_stay_pending() {
    let e = Engine::new();
    let ev = e.create_event(true, false).unwrap();
    assert!(!e.alert(8), "no wait to end: pending");
    assert_eq!(e.wait(&[&ev], false, 8, POLL), Err(SyncError::Timeout), "a non-alertable wait never sees it");
    let objs = [&ev];
    let alertable = WaitSpec { alertable: true, ..spec(&objs, false, 8, POLL) };
    assert_eq!(e.wait_with(alertable), Err(SyncError::Alerted), "even with a zero timeout");
    assert_eq!(e.wait_with(alertable), Err(SyncError::Timeout), "taken once");
    assert!(!e.alert(8));
    e.set_event(&ev).unwrap();
    assert_eq!(e.wait_with(alertable), woken(0), "an object wins over a pending alert");
    assert!(e.take_alert(8), "and the alert stays pending");
    assert!(!e.take_alert(8));
    assert!(!e.alert(12) && !e.take_alert(8), "alerts are per owner");
    assert!(e.take_alert(12));
}

/// Queued user APCs end an alertable wait before any object is tried, and
/// the wait takes nothing (D247, Windows' order); the plain alert still loses
/// to a signalled object (D243).
#[test]
fn queued_user_apcs_win_over_signalled_objects_and_take_nothing() {
    let e = Engine::new();
    let ev = e.create_event(false, true).unwrap();
    let sem = e.create_semaphore(1, 2).unwrap();
    let m = e.create_mutex(0, 0).unwrap();
    assert!(!e.set_user_apcs(8, true), "no wait to end: pending");
    assert!(e.has_user_apcs(8) && !e.has_user_apcs(12));
    for objs in [[&ev], [&sem], [&m]] {
        for all in [false, true] {
            let w = WaitSpec { alertable: true, ..spec(&objs, all, 8, Timeout::Infinite) };
            assert_eq!(e.wait_with(w), Err(SyncError::Alerted), "all={all}");
            // The alert went with the wait; the mark stays while APCs do.
            assert!(!e.take_alert(8) && e.has_user_apcs(8));
        }
    }
    let objs = [&ev, &sem, &m];
    let any = WaitSpec { alertable: true, ..spec(&objs, false, 8, POLL) };
    assert_eq!(e.wait_with(any), Err(SyncError::Alerted), "even with a zero timeout");
    assert_eq!(e.read_event(&ev), Ok((false, true)), "the auto-reset event is still set");
    assert_eq!(e.read_semaphore(&sem), Ok((1, 2)), "the semaphore keeps its count");
    assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 0, count: 0, abandoned: false }), "the mutex is free");
    // A non-alertable wait, and another owner, take objects as usual.
    assert_eq!(e.wait(&[&ev], false, 8, POLL), woken(0));
    assert_eq!(e.wait_with(WaitSpec { alertable: true, ..spec(&[&sem], false, 12, POLL) }), woken(0));
    // Signal-and-wait: the signal is applied and stays, then the APCs end
    // the wait before the object is tried.
    let target = e.create_event(false, true).unwrap();
    let saw = [&target];
    let w = WaitSpec { alertable: true, signal: Some((&ev, Signal::SetEvent)), ..spec(&saw, false, 8, POLL) };
    assert_eq!(e.wait_with(w), Err(SyncError::Alerted));
    assert_eq!(e.read_event(&ev), Ok((false, true)), "signalled");
    assert_eq!(e.read_event(&target), Ok((false, true)), "not taken");
    // No object at all (an alertable delay).
    assert_eq!(
        e.wait_with(WaitSpec { alertable: true, ..spec(&[], false, 8, Timeout::Infinite) }),
        Err(SyncError::Alerted)
    );
    // Cleared: the object is taken again, and a plain alert loses to it.
    assert!(!e.set_user_apcs(8, false));
    assert!(!e.has_user_apcs(8));
    let one = [&target];
    let w = WaitSpec { alertable: true, ..spec(&one, false, 8, POLL) };
    assert_eq!(e.wait_with(w), woken(0));
    e.release_semaphore(&sem, 1).unwrap();
    assert!(!e.alert(8));
    assert_eq!(e.wait_with(WaitSpec { alertable: true, ..spec(&[&sem], false, 8, POLL) }), woken(0), "D243");
    assert!(e.take_alert(8), "the alert stays pending");
    // A cancelled owner ends before the APCs are looked at.
    assert!(!e.set_user_apcs(8, true));
    e.cancel(8);
    assert_eq!(e.wait_with(WaitSpec { alertable: true, ..spec(&[&sem], false, 8, POLL) }), Err(SyncError::Cancelled));
}

/// Marking APCs ends a blocked alertable wait, as an alert does, and only
/// that owner's.
#[test]
fn marking_user_apcs_ends_a_blocked_alertable_wait() {
    let e = Engine::new();
    let ev = e.create_event(false, false).unwrap();
    let (e2, ev2) = (e.clone(), ev.clone());
    let t =
        thread::spawn(move || e2.wait_with(WaitSpec { alertable: true, ..spec(&[&ev2], false, 8, Timeout::Infinite) }));
    queued(&e, 1);
    assert!(!e.set_user_apcs(12, true), "another owner's");
    assert!(e.set_user_apcs(8, true));
    assert_eq!(t.join().unwrap(), Err(SyncError::Alerted));
    assert!(!e.take_alert(8), "the alert was used by the wait it ended");
    assert!(e.has_user_apcs(8));
}

#[test]
fn an_alert_ends_a_blocked_wait_all_without_taking_anything() {
    let e = Engine::new();
    let (a, s) = (e.create_event(false, true).unwrap(), e.create_semaphore(0, 1).unwrap());
    let (e2, a2, s2) = (e.clone(), a.clone(), s.clone());
    let t = thread::spawn(move || {
        e2.wait_with(WaitSpec { alertable: true, ..spec(&[&a2, &s2], true, 8, Timeout::Infinite) })
    });
    queued(&e, 1);
    assert!(!e.alert(12), "another owner's alert does not end it");
    assert!(e.alert(8));
    assert_eq!(t.join().unwrap(), Err(SyncError::Alerted));
    assert_eq!(e.waiters(), 0);
    assert_eq!(e.read_event(&a), Ok((false, true)), "the auto-reset event is still set");
    assert!(!e.take_alert(8), "the alert was used by the wait it ended");
}

#[test]
fn cancellation_dequeues_so_a_later_release_goes_to_the_next_waiter() {
    let e = Engine::new();
    let m = e.create_mutex(12, 1).unwrap();
    let spawn = |owner| {
        let (e, m) = (e.clone(), m.clone());
        thread::spawn(move || e.wait(&[&m], false, owner, Timeout::Infinite))
    };
    let t8 = spawn(8);
    queued(&e, 1);
    let t16 = spawn(16);
    queued(&e, 2);
    e.cancel(8);
    assert_eq!(e.waiters(), 1, "dequeued by the cancellation, not later by the waiter");
    assert_eq!(e.unlock_mutex(&m, 12), Ok(1));
    assert_eq!(t16.join().unwrap(), woken(0), "the next waiter in line");
    assert_eq!(t8.join().unwrap(), Err(SyncError::Cancelled));
    assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 16, count: 1, abandoned: false }));
}

#[test]
fn signal_and_wait_signals_and_queues_in_one_step() {
    let e = Engine::new();
    let (m, sem, ev) =
        (e.create_mutex(0, 0).unwrap(), e.create_semaphore(1, 1).unwrap(), e.create_event(false, false).unwrap());
    let signal = |o, s| WaitSpec { signal: Some((o, s)), ..spec(&[], false, 8, POLL) };
    let wait_ev = [&ev];
    let with = |o, s| WaitSpec { objs: &wait_ev, ..signal(o, s) };
    assert_eq!(e.wait_with(with(&m, Signal::UnlockMutex)), Err(SyncError::NotOwner), "not owned");
    assert_eq!(e.wait_with(with(&sem, Signal::ReleaseSemaphore)), Err(SyncError::Overflow));
    assert_eq!(e.wait_with(with(&sem, Signal::SetEvent)), Err(SyncError::Invalid), "wrong kind");
    assert_eq!(e.wait_with(with(&ev, Signal::SetEvent)), woken(0), "signal, then take the same event");
    assert_eq!(e.read_event(&ev), Ok((false, false)));
    assert_eq!(e.wait(&[&m], false, 8, POLL), woken(0));
    let wait_m = [&m];
    let again = WaitSpec { objs: &wait_m, ..signal(&m, Signal::UnlockMutex) };
    assert_eq!(e.wait_with(again), woken(0), "release and take again");
    assert_eq!(e.read_mutex(&m), Ok(MutexState { owner: 8, count: 1, abandoned: false }));
    let by_zero = WaitSpec { owner: 0, ..again };
    assert_eq!(e.wait_with(by_zero), Err(SyncError::Invalid));
    e.cancel(8);
    assert_eq!(e.wait_with(with(&ev, Signal::SetEvent)), Err(SyncError::Cancelled));
    assert_eq!(e.read_event(&ev), Ok((false, false)), "a cancelled owner signals nothing");
}

#[test]
fn ready_sources_are_observed_and_never_consumed_by_a_wait() {
    let e = Engine::new();
    let (auto, sem) = (e.create_event(false, false).unwrap(), e.create_semaphore(0, 2).unwrap());
    let (r, r2) = (e.ready_source(), e.ready_source());
    assert!(r2.generation() > r.generation(), "generations are never reused");
    let objs = [&auto, &sem, r.object()];
    assert_eq!(e.wait(&objs, false, 8, POLL), Err(SyncError::Timeout));
    assert_eq!(r.notify(), 1);
    assert_eq!(e.wait(&objs, false, 8, POLL), woken(2));
    assert_eq!(e.wait(&objs, false, 8, POLL), woken(2), "a wait does not consume it");
    // Observation: the lowest takeable index, nothing taken.
    e.set_event(&auto).unwrap();
    e.release_semaphore(&sem, 1).unwrap();
    assert_eq!(e.observe(&objs, 8), Ok(Some(0)));
    assert_eq!((e.read_event(&auto), e.read_semaphore(&sem)), (Ok((false, true)), Ok((1, 2))));
    // A notification that races with the drain keeps it ready.
    let seen = r.observe();
    assert_eq!(seen, Readiness { generation: r.generation(), seq: 1, consumed: 0, closed: false });
    assert_eq!(r.notify(), 2);
    assert!(r.consume(seen.seq), "the later notification is unconsumed");
    assert!(!r.consume(r.observe().seq));
    assert!(!r.consume(99), "past the sequence is clamped");
    assert_eq!(r.observe().consumed, 2);
    assert_eq!(e.wait(&[r.object()], false, 8, POLL), Err(SyncError::Timeout));
    // A blocked waiter wakes on a notification; a closed source stays ready.
    let (e2, o2) = (e.clone(), r.object().clone());
    let t = thread::spawn(move || e2.wait(&[&o2], false, 8, Timeout::Infinite));
    queued(&e, 1);
    r.close();
    assert_eq!(t.join().unwrap(), woken(0));
    assert_eq!(r.notify(), 2, "a closed source ignores notifications");
    assert!(r.consume(2) && r.observe().ready());
    assert_eq!(e.set_event(r.object()), Err(SyncError::Invalid), "not an event");
    assert_eq!(e.read_event(r.object()), Err(SyncError::Invalid));
    assert_eq!(e.observe(&[Engine::new().ready_source().object()], 8), Err(SyncError::Invalid));
}

mod family;
mod ports;
mod stress;
mod suspend;
