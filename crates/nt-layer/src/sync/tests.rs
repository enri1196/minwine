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
