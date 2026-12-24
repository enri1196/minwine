//! Suspended owners (D1106): a wait of theirs takes nothing and keeps its
//! deadline, a wait that has ended stays ended, and they do not count on
//! their completion port.

use std::time::Instant;

use super::*;

fn waiter(e: &Engine, o: &SyncObject, owner: u32, t: Timeout) -> thread::JoinHandle<Result<Woken, SyncError>> {
    let (e, o) = (e.clone(), o.clone());
    thread::spawn(move || e.wait(&[&o], false, owner, t))
}

#[test]
fn a_suspended_wait_takes_no_signal_until_it_is_resumed() {
    let e = Engine::new();
    let auto = e.create_event(false, false).unwrap();
    let t = waiter(&e, &auto, 80, Timeout::Infinite);
    queued(&e, 1);
    e.suspend(80);
    assert_eq!(e.waiters(), 0, "it has left the queue");
    e.set_event(&auto).unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(!t.is_finished());
    // Another thread takes the signal.
    assert_eq!(e.wait(&[&auto], false, 81, POLL), woken(0));
    e.resume(80);
    queued(&e, 1);
    e.set_event(&auto).unwrap();
    assert_eq!(t.join().unwrap(), woken(0));
    // Suspended before the wait begins; resumed, it takes what is there.
    e.set_event(&auto).unwrap();
    e.suspend(80);
    let t = waiter(&e, &auto, 80, Timeout::Infinite);
    thread::sleep(Duration::from_millis(20));
    assert_eq!((t.is_finished(), e.read_event(&auto)), (false, Ok((false, true))));
    e.resume(80);
    assert_eq!(t.join().unwrap(), woken(0));
}

#[test]
fn a_suspended_wait_keeps_its_deadline_and_can_be_cancelled() {
    let e = Engine::new();
    let never = e.create_event(true, false).unwrap();
    let start = Instant::now();
    let t = waiter(&e, &never, 80, Timeout::Relative(Duration::from_millis(30)));
    queued(&e, 1);
    e.suspend(80);
    thread::sleep(Duration::from_millis(60));
    assert!(!t.is_finished(), "it does not run to time out");
    e.resume(80);
    assert_eq!(t.join().unwrap(), Err(SyncError::Timeout));
    assert!(start.elapsed() < Duration::from_secs(5));
    let t = waiter(&e, &never, 80, Timeout::Infinite);
    queued(&e, 1);
    e.suspend(80);
    e.cancel(80);
    assert_eq!(t.join().unwrap(), Err(SyncError::Cancelled));
    e.resume(80);
    e.uncancel(80);
    assert_eq!(e.wait(&[&never], false, 80, POLL), Err(SyncError::Timeout), "the id waits again");
}

#[test]
fn a_suspended_owner_gives_up_its_port_slot() {
    let e = Engine::new();
    let port = e.create_port(1);
    let packet = |n| Packet { key: n, context: 0, status: 0, information: 0 };
    let remove = |owner, timeout| e.remove(RemoveSpec { port: &port, owner, max: 1, timeout, alertable: false });
    e.post(&port, packet(1), false).unwrap();
    assert_eq!(remove(90, POLL), Ok(vec![packet(1)]));
    assert_eq!(e.port_counts(&port), Ok((1, 0)));
    // Running: the slot goes and comes back.
    e.suspend(90);
    e.suspend(90);
    assert_eq!(e.port_counts(&port), Ok((0, 0)));
    e.resume(90);
    assert_eq!(e.port_counts(&port), Ok((1, 0)));
    // In a delay it had given it up already.
    let b = e.begin_blocking(90);
    e.suspend(90);
    assert_eq!(e.port_counts(&port), Ok((0, 0)));
    e.resume(90);
    assert_eq!(e.port_counts(&port), Ok((0, 0)));
    // The delay ends while it is suspended.
    e.suspend(90);
    e.end_blocking(b);
    assert_eq!(e.port_counts(&port), Ok((0, 0)));
    e.resume(90);
    assert_eq!(e.port_counts(&port), Ok((1, 0)));
    // Waiting for a packet: it is no remover while it is suspended.
    let (e2, p2) = (e.clone(), port.clone());
    let t = thread::spawn(move || {
        e2.remove(RemoveSpec { port: &p2, owner: 90, max: 1, timeout: Timeout::Infinite, alertable: false })
    });
    queued(&e, 1);
    e.suspend(90);
    e.post(&port, packet(2), false).unwrap();
    assert_eq!((e.port_depth(&port), e.port_counts(&port)), (Ok(1), Ok((0, 0))));
    e.resume(90);
    assert_eq!(t.join().unwrap(), Ok(vec![packet(2)]));
    assert_eq!(e.port_counts(&port), Ok((1, 0)));
}

#[test]
fn a_suspended_wait_on_a_shared_object_takes_nothing() {
    let (p, c) = family::pair();
    let auto = p.create_event(false, false).unwrap();
    let cauto = family::share(&p, &auto, &c);
    let t = waiter(&p, &auto, 80, Timeout::Infinite);
    thread::sleep(Duration::from_millis(20));
    p.suspend(80);
    thread::sleep(Duration::from_millis(20));
    c.set_event(&cauto).unwrap();
    thread::sleep(Duration::from_millis(20));
    assert_eq!((t.is_finished(), c.read_event(&cauto)), (false, Ok((false, true))));
    p.resume(80);
    assert_eq!(t.join().unwrap(), woken(0));
}
