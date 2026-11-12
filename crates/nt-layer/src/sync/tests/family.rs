//! The engine's family path (D272) with two members in one process: an
//! engine on the arena's creator and one on a member that attached to it,
//! as a child process would. `tests/family.rs` repeats the essentials with
//! real processes.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::super::*;
use crate::family::Family;

/// Two engines of one family: the creator's (member 0) and a child's.
fn pair() -> (Engine, Engine) {
    let parent = Engine::new();
    let fam = Arc::new(Family::create(8, 16).unwrap());
    let child_member = fam.reserve_member(100).unwrap();
    let child_fam = Family::attach(fam.fd().try_clone_to_owned().unwrap(), child_member).unwrap();
    fam.release_reservation(child_member);
    parent.set_family(fam).unwrap();
    let child = Engine::new();
    child.set_family(Arc::new(child_fam)).unwrap();
    (parent, child)
}

/// Export `o` from `from` to `to`, as the bootstrap does: promote, give the
/// child's member a reference, import there.
fn share(from: &Engine, o: &SyncObject, to: &Engine) -> SyncObject {
    let fid = from.promote(o).unwrap();
    let fam = from.family().unwrap();
    let g = fam.lock();
    assert!(fam.add_ref(&g, fid, to.family().unwrap().member()));
    drop(g);
    to.import(fid).unwrap()
}

fn wait1(e: &Engine, o: &SyncObject, owner: u32, ms: u64) -> Result<Woken, SyncError> {
    e.wait(&[o], false, owner, Timeout::Relative(Duration::from_millis(ms)))
}

#[test]
fn an_event_set_by_one_member_wakes_a_waiter_of_the_other() {
    let (p, c) = pair();
    let e = p.create_event(false, false).unwrap();
    let ce = share(&p, &e, &c);
    assert!(Engine::is_family(&e) && Engine::is_family(&ce));
    assert_eq!(wait1(&c, &ce, 100, 10), Err(SyncError::Timeout));
    let c2 = c.clone();
    let waiter = thread::spawn(move || wait1(&c2, &ce, 100, 5000));
    thread::sleep(Duration::from_millis(20));
    assert_eq!(p.set_event(&e), Ok(false));
    assert_eq!(waiter.join().unwrap(), Ok(Woken { index: 0, abandoned: false }));
    assert_eq!(p.read_event(&e), Ok((false, false)), "the auto-reset event was taken");
    assert_eq!(p.family().unwrap().waiters_in_use(), 0);
}

#[test]
fn a_mixed_wait_all_takes_local_and_family_objects_in_one_step() {
    let (p, c) = pair();
    let local = p.create_event(false, false).unwrap();
    let sem = p.create_semaphore(0, 5).unwrap();
    let csem = share(&p, &sem, &c);
    let p2 = p.clone();
    let (l2, s2) = (local.clone(), sem.clone());
    let waiter = thread::spawn(move || p2.wait(&[&l2, &s2], true, 16, Timeout::Relative(Duration::from_secs(5))));
    thread::sleep(Duration::from_millis(20));
    // The other member releases its half: nothing is taken yet.
    assert_eq!(c.release_semaphore(&csem, 1), Ok(0));
    thread::sleep(Duration::from_millis(30));
    assert!(!waiter.is_finished());
    assert_eq!(c.read_semaphore(&csem), Ok((1, 5)), "a wait-all takes nothing until it can take all");
    assert_eq!(p.set_event(&local), Ok(false));
    assert_eq!(waiter.join().unwrap(), Ok(Woken { index: 0, abandoned: false }));
    assert_eq!(c.read_semaphore(&csem), Ok((0, 5)));
    assert_eq!(p.read_event(&local), Ok((false, false)));
}

#[test]
fn a_mixed_wait_any_prefers_the_lowest_index() {
    let (p, c) = pair();
    let local = p.create_event(true, true).unwrap();
    let sem = p.create_semaphore(1, 1).unwrap();
    let _csem = share(&p, &sem, &c);
    assert_eq!(
        p.wait(&[&sem, &local], false, 16, Timeout::Relative(Duration::ZERO)),
        Ok(Woken { index: 0, abandoned: false })
    );
    assert_eq!(
        p.wait(&[&sem, &local], false, 16, Timeout::Relative(Duration::ZERO)),
        Ok(Woken { index: 1, abandoned: false })
    );
}

#[test]
fn a_waiter_queued_before_promotion_starts_again_on_the_family_path() {
    let (p, c) = pair();
    let e = p.create_event(true, false).unwrap();
    let (p2, e2) = (p.clone(), e.clone());
    let waiter = thread::spawn(move || wait1(&p2, &e2, 16, 5000));
    thread::sleep(Duration::from_millis(20));
    assert_eq!(p.waiters(), 1, "queued on the local object");
    let ce = share(&p, &e, &c);
    thread::sleep(Duration::from_millis(20));
    assert_eq!(c.set_event(&ce), Ok(false));
    assert_eq!(waiter.join().unwrap(), Ok(Woken { index: 0, abandoned: false }));
}

#[test]
fn a_family_mutex_is_abandoned_when_its_owner_thread_exits() {
    let (p, c) = pair();
    let m = p.create_mutex(0, 0).unwrap();
    let cm = share(&p, &m, &c);
    assert_eq!(wait1(&c, &cm, 100, 0), Ok(Woken { index: 0, abandoned: false }));
    assert_eq!(p.read_mutex(&m), Ok(MutexState { owner: 100, count: 1, abandoned: false }));
    assert_eq!(p.unlock_mutex(&m, 16), Err(SyncError::NotOwner));
    let (p2, m2) = (p.clone(), m.clone());
    let waiter = thread::spawn(move || wait1(&p2, &m2, 16, 5000));
    thread::sleep(Duration::from_millis(20));
    c.abandon(100);
    assert_eq!(waiter.join().unwrap(), Ok(Woken { index: 0, abandoned: true }));
    assert_eq!(p.read_mutex(&m), Ok(MutexState { owner: 16, count: 1, abandoned: false }));
}

#[test]
fn a_family_mutex_of_a_dead_member_is_abandoned_by_the_sweep() {
    let parent = Engine::new();
    let fam = Arc::new(Family::create(8, 16).unwrap());
    let member = fam.reserve_member(100).unwrap();
    let child_fam = Family::attach(fam.fd().try_clone_to_owned().unwrap(), member).unwrap();
    fam.release_reservation(member);
    parent.set_family(fam.clone()).unwrap();
    let child = Engine::new();
    child.set_family(Arc::new(child_fam)).unwrap();
    let m = parent.create_mutex(0, 0).unwrap();
    let cm = share(&parent, &m, &child);
    assert!(wait1(&child, &cm, 100, 0).is_ok());
    // The child member dies without abandoning anything: its proxy, engine
    // and arena mapping go, and with them its liveness lock.
    drop(cm);
    drop(child);
    let start = Instant::now();
    assert_eq!(wait1(&parent, &m, 16, 5000), Ok(Woken { index: 0, abandoned: true }));
    assert!(start.elapsed() < Duration::from_secs(2), "found within a few sleeps");
    assert_eq!(fam.member_info(member), None);
}

#[test]
fn signal_and_wait_on_family_objects_signals_once() {
    let (p, c) = pair();
    let a = p.create_semaphore(0, 2).unwrap();
    let b = p.create_event(false, true).unwrap();
    let ca = share(&p, &a, &c);
    let _cb = share(&p, &b, &c);
    let spec = WaitSpec {
        objs: &[&b],
        all: false,
        owner: 16,
        timeout: Timeout::Relative(Duration::ZERO),
        alertable: false,
        signal: Some((&a, Signal::ReleaseSemaphore)),
    };
    assert_eq!(p.wait_with(spec), Ok(Woken { index: 0, abandoned: false }));
    assert_eq!(c.read_semaphore(&ca), Ok((1, 2)));
    let spec = WaitSpec {
        signal: Some((&a, Signal::ReleaseSemaphore)),
        timeout: Timeout::Relative(Duration::from_millis(20)),
        ..spec
    };
    assert_eq!(p.wait_with(spec), Err(SyncError::Timeout), "the event was taken");
    assert_eq!(c.read_semaphore(&ca), Ok((2, 2)), "the signal applied once, not per round");
    let spec = WaitSpec { signal: Some((&a, Signal::ReleaseSemaphore)), ..spec };
    assert_eq!(p.wait_with(spec), Err(SyncError::Overflow));
}

#[test]
fn alerts_and_cancels_end_a_family_wait() {
    let (p, c) = pair();
    let e = p.create_event(false, false).unwrap();
    let _ce = share(&p, &e, &c);
    let (p2, e2) = (p.clone(), e.clone());
    let waiter = thread::spawn(move || {
        p2.wait_with(WaitSpec {
            objs: &[&e2],
            all: false,
            owner: 16,
            timeout: Timeout::Infinite,
            alertable: true,
            signal: None,
        })
    });
    thread::sleep(Duration::from_millis(20));
    assert!(p.alert(16));
    assert_eq!(waiter.join().unwrap(), Err(SyncError::Alerted));
    let (p2, e2) = (p.clone(), e.clone());
    let waiter = thread::spawn(move || wait1(&p2, &e2, 20, 5000));
    thread::sleep(Duration::from_millis(20));
    p.cancel(20);
    assert_eq!(waiter.join().unwrap(), Err(SyncError::Cancelled));
    assert_eq!(p.family().unwrap().waiters_in_use(), 0);
    assert_eq!(p.waiters(), 0);
}

#[test]
fn a_local_signal_pokes_a_mixed_waiter_and_still_serves_local_waiters() {
    let (p, c) = pair();
    let local = p.create_event(false, false).unwrap();
    let fam_ev = p.create_event(false, false).unwrap();
    let _cf = share(&p, &fam_ev, &c);
    let (p2, l2, f2) = (p.clone(), local.clone(), fam_ev.clone());
    let mixed = thread::spawn(move || p2.wait(&[&f2, &l2], false, 16, Timeout::Relative(Duration::from_secs(5))));
    thread::sleep(Duration::from_millis(20));
    assert_eq!(p.set_event(&local), Ok(false));
    assert_eq!(mixed.join().unwrap(), Ok(Woken { index: 1, abandoned: false }));
    // A pure local waiter behind a mixed one is not starved by it.
    let (p2, l2, f2) = (p.clone(), local.clone(), fam_ev.clone());
    let mixed = thread::spawn(move || p2.wait(&[&f2, &l2], true, 16, Timeout::Relative(Duration::from_millis(300))));
    thread::sleep(Duration::from_millis(20));
    let (p3, l3) = (p.clone(), local.clone());
    let plain = thread::spawn(move || wait1(&p3, &l3, 20, 5000));
    thread::sleep(Duration::from_millis(20));
    assert_eq!(p.set_event(&local), Ok(false));
    let a = plain.join().unwrap();
    let b = mixed.join().unwrap();
    assert!(a.is_ok() != b.is_ok(), "one of them took the auto-reset event: {a:?} {b:?}");
}

#[test]
fn proxies_are_one_per_object_and_the_object_goes_with_the_last() {
    let (p, c) = pair();
    let e = p.create_event(true, false).unwrap();
    let ce = share(&p, &e, &c);
    let fid = Engine::family_id(&ce).unwrap();
    let again = c.import(fid).unwrap();
    assert!(again == ce, "one proxy per family object");
    let fam = p.family().unwrap().clone();
    assert_eq!(fam.objects_in_use(), 1);
    drop((ce, again));
    assert_eq!(fam.objects_in_use(), 1, "the parent still holds it");
    assert_eq!(c.import(fid).unwrap_err(), SyncError::Invalid, "the child's reference is gone");
    drop(e);
    assert_eq!(fam.objects_in_use(), 0);
}

#[test]
fn readiness_sources_and_ports_are_not_promoted() {
    let (p, _c) = pair();
    let r = p.ready_source();
    assert_eq!(p.promote(r.object()), Err(nt_types::NtStatus::NOT_SUPPORTED));
    let port = p.create_port(1);
    assert_eq!(p.promote(&port), Err(nt_types::NtStatus::NOT_SUPPORTED));
}

#[test]
fn a_family_mutex_excludes_mixed_waiters_of_both_members() {
    use std::sync::atomic::{AtomicBool, AtomicU32};
    let (p, c) = pair();
    let m = p.create_mutex(0, 0).unwrap();
    let cm = share(&p, &m, &c);
    let inside = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicU32::new(0));
    let mut threads = Vec::new();
    for t in 0..8u32 {
        let (e, mutex) = if t % 2 == 0 { (p.clone(), m.clone()) } else { (c.clone(), cm.clone()) };
        // Each thread also waits for a local manual-reset event of its own
        // engine: every acquisition is a mixed wait-all.
        let gate = e.create_event(true, true).unwrap();
        let (inside, count) = (inside.clone(), count.clone());
        threads.push(thread::spawn(move || {
            let owner = 1000 + 4 * t;
            for _ in 0..300 {
                let r = e.wait(&[&gate, &mutex], true, owner, Timeout::Relative(Duration::from_secs(10)));
                assert_eq!(r, Ok(Woken { index: 0, abandoned: false }));
                assert!(!inside.swap(true, Ordering::SeqCst), "two owners at once");
                count.fetch_add(1, Ordering::Relaxed);
                inside.store(false, Ordering::SeqCst);
                assert_eq!(e.unlock_mutex(&mutex, owner), Ok(1));
            }
        }));
    }
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(count.load(Ordering::Relaxed), 8 * 300);
    assert_eq!(p.read_mutex(&m), Ok(MutexState { owner: 0, count: 0, abandoned: false }));
    assert_eq!(p.family().unwrap().waiters_in_use(), 0);
}
