//! Completion ports in the engine (D267): FIFO packets, LIFO removers, the
//! active-thread contract, association, thread exit, alerts and close.
//! Scheduling checks assert the documented guarantees with removers that
//! are queued (the engine counts them) before each post, never an order
//! between threads racing to queue.

use super::*;

fn packet(n: u64) -> Packet {
    Packet {
        key: 0xFEDC_BA98_7654_3210 ^ n,
        context: 0x8000_7FFF_0000_0000 | n,
        status: 0xC000_0011,
        information: (1 << 40) | n,
    }
}

fn remove(e: &Engine, port: &SyncObject, owner: u32, max: usize, timeout: Timeout) -> Result<Vec<Packet>, SyncError> {
    e.remove(RemoveSpec { port, owner, max, timeout, alertable: false })
}

/// A remover on its own thread; it sends `(owner, result)` when it returns.
fn remover(
    e: &Engine,
    port: &SyncObject,
    owner: u32,
    send: &mpsc::Sender<(u32, Result<Vec<Packet>, SyncError>)>,
) -> thread::JoinHandle<()> {
    let (e, port, send) = (e.clone(), port.clone(), send.clone());
    thread::spawn(move || {
        let r = remove(&e, &port, owner, 1, Timeout::Infinite);
        send.send((owner, r)).unwrap();
    })
}

#[test]
fn packets_leave_fifo_with_full_width_fields_and_a_wait_takes_none() {
    let e = Engine::new();
    let port = e.create_port(4);
    for n in 0..5 {
        e.post(&port, packet(n), false).unwrap();
    }
    assert_eq!(e.port_depth(&port), Ok(5));
    // A plain wait observes the port and takes nothing (D267 item 2).
    assert_eq!(e.wait(&[&port], false, 8, POLL), woken(0));
    assert_eq!(e.port_depth(&port), Ok(5));
    assert_eq!(remove(&e, &port, 8, 1, POLL), Ok(vec![packet(0)]));
    assert_eq!(remove(&e, &port, 8, 2, POLL), Ok(vec![packet(1), packet(2)]));
    assert_eq!(remove(&e, &port, 8, 99, POLL), Ok(vec![packet(3), packet(4)]));
    assert_eq!(remove(&e, &port, 8, 1, POLL), Err(SyncError::Timeout));
    assert_eq!(e.wait(&[&port], false, 8, POLL), Err(SyncError::Timeout), "empty: not signalled");
    // The remover is associated and counted active after each return.
    assert_eq!(e.port_counts(&port), Ok((1, 0)));
    // An observer wakes on a post and leaves the packet for a removal.
    let (e2, p2) = (e.clone(), port.clone());
    let t = thread::spawn(move || e2.wait(&[&p2], false, 9, Timeout::Infinite));
    queued(&e, 1);
    e.post(&port, packet(7), false).unwrap();
    assert_eq!(t.join().unwrap(), woken(0));
    assert_eq!(remove(&e, &port, 8, 1, POLL), Ok(vec![packet(7)]));
    assert_eq!(e.read_event(&port), Err(SyncError::Invalid), "not an event");
    assert_eq!(e.post(&e.create_event(true, false).unwrap(), packet(0), false), Err(SyncError::Invalid));
}

#[test]
fn waiting_removers_are_released_most_recent_first() {
    let e = Engine::new();
    let port = e.create_port(8);
    let (send, recv) = mpsc::channel();
    let mut threads = Vec::new();
    for (i, owner) in [20, 21, 22].into_iter().enumerate() {
        threads.push(remover(&e, &port, owner, &send));
        queued(&e, i + 1);
    }
    for (n, expected) in [(0, 22), (1, 21), (2, 20)] {
        e.post(&port, packet(n), false).unwrap();
        let (owner, r) = recv.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((owner, r), (expected, Ok(vec![packet(n)])), "LIFO release, FIFO packets");
    }
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(e.port_counts(&port), Ok((3, 0)));
}

#[test]
fn concurrency_one_holds_packets_until_the_active_thread_waits() {
    let e = Engine::new();
    let port = e.create_port(1);
    e.post(&port, packet(1), false).unwrap();
    // A takes the first packet and is the one active thread.
    assert_eq!(remove(&e, &port, 30, 1, POLL), Ok(vec![packet(1)]));
    let (send, recv) = mpsc::channel();
    let b = remover(&e, &port, 31, &send);
    queued(&e, 1);
    e.post(&port, packet(2), false).unwrap();
    assert!(recv.recv_timeout(Duration::from_millis(50)).is_err(), "A is active: B stays blocked");
    assert_eq!((e.port_depth(&port), e.port_counts(&port)), (Ok(1), Ok((1, 1))));
    // A waits for something else: B may run (documented).
    let ev = e.create_event(true, false).unwrap();
    let (e2, ev2) = (e.clone(), ev.clone());
    let a = thread::spawn(move || e2.wait(&[&ev2], false, 30, Timeout::Infinite));
    assert_eq!(recv.recv_timeout(Duration::from_secs(5)).unwrap(), (31, Ok(vec![packet(2)])));
    b.join().unwrap();
    // A runs again: for a while two threads are active.
    e.set_event(&ev).unwrap();
    assert_eq!(a.join().unwrap(), woken(0));
    assert_eq!(e.port_counts(&port), Ok((2, 0)));
    e.post(&port, packet(3), false).unwrap();
    // A asks again: it stops counting, but B still runs, so A waits.
    let a = remover(&e, &port, 30, &send);
    queued(&e, 1);
    assert!(recv.recv_timeout(Duration::from_millis(50)).is_err(), "over the limit: A waits");
    // B asks again: it takes the queued packet itself, as the running thread.
    assert_eq!(remove(&e, &port, 31, 1, POLL), Ok(vec![packet(3)]));
    assert_eq!(e.port_counts(&port), Ok((1, 1)));
    // B exits: A is released for the next packet.
    e.post(&port, packet(4), false).unwrap();
    assert!(recv.recv_timeout(Duration::from_millis(50)).is_err());
    e.abandon(31);
    assert_eq!(recv.recv_timeout(Duration::from_secs(5)).unwrap(), (30, Ok(vec![packet(4)])));
    a.join().unwrap();
    assert_eq!(e.port_counts(&port), Ok((1, 0)));
}

#[test]
fn a_thread_leaves_its_port_when_it_removes_from_another() {
    let e = Engine::new();
    let (p1, p2) = (e.create_port(1), e.create_port(1));
    e.post(&p1, packet(1), false).unwrap();
    assert_eq!(remove(&e, &p1, 40, 1, POLL), Ok(vec![packet(1)]));
    let (send, recv) = mpsc::channel();
    let b = remover(&e, &p1, 41, &send);
    queued(&e, 1);
    e.post(&p1, packet(2), false).unwrap();
    assert!(recv.recv_timeout(Duration::from_millis(50)).is_err());
    // A turns to another port: it is no longer associated with p1.
    assert_eq!(remove(&e, &p2, 40, 1, POLL), Err(SyncError::Timeout));
    assert_eq!(recv.recv_timeout(Duration::from_secs(5)).unwrap(), (41, Ok(vec![packet(2)])));
    b.join().unwrap();
    assert_eq!((e.port_counts(&p1), e.port_counts(&p2)), (Ok((1, 0)), Ok((1, 0))));
    // Blocking outside the engine counts as a wait too.
    let blocked = e.begin_blocking(41);
    assert_eq!(e.port_counts(&p1), Ok((0, 0)));
    e.end_blocking(blocked);
    assert_eq!(e.port_counts(&p1), Ok((1, 0)));
    assert_eq!(e.begin_blocking(99), Blocked { owner: 99, port: None }, "not associated");
}

#[test]
fn closing_a_port_abandons_its_removers_and_refuses_posts() {
    let e = Engine::new();
    let port = e.create_port(2);
    let (send, recv) = mpsc::channel();
    let threads: Vec<_> = (0..2).map(|i| remover(&e, &port, 50 + i, &send)).collect();
    queued(&e, 2);
    // An observer of the port keeps waiting; nothing is queued any more.
    let (e2, p2) = (e.clone(), port.clone());
    let observer = thread::spawn(move || e2.wait(&[&p2], false, 60, Timeout::Relative(Duration::from_millis(100))));
    e.close_port(&port);
    for _ in 0..2 {
        assert_eq!(recv.recv_timeout(Duration::from_secs(5)).unwrap().1, Err(SyncError::Abandoned));
    }
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(observer.join().unwrap(), Err(SyncError::Timeout));
    assert_eq!(e.post(&port, packet(0), false), Err(SyncError::Abandoned));
    assert_eq!(remove(&e, &port, 50, 1, POLL), Err(SyncError::Abandoned));
    assert_eq!(e.port_counts(&port), Ok((0, 0)), "nobody is associated");
}

#[test]
fn alerts_and_queued_apcs_end_a_removal_without_taking_a_packet() {
    let e = Engine::new();
    let port = e.create_port(1);
    let spec = |owner| RemoveSpec { port: &port, owner, max: 4, timeout: Timeout::Infinite, alertable: true };
    // Queued user APCs come first (D247's order): the packet stays.
    e.post(&port, packet(1), false).unwrap();
    e.set_user_apcs(70, true);
    assert_eq!(e.remove(spec(70)), Err(SyncError::Alerted));
    assert_eq!(e.port_depth(&port), Ok(1));
    e.set_user_apcs(70, false);
    assert_eq!(e.remove(spec(70)), Ok(vec![packet(1)]));
    // A blocked alertable removal ends on an alert; a non-alertable one does not.
    let (e2, p2) = (e.clone(), port.clone());
    let t = thread::spawn(move || {
        e2.remove(RemoveSpec { port: &p2, owner: 71, max: 1, timeout: Timeout::Infinite, alertable: true })
    });
    queued(&e, 1);
    assert!(e.alert(71));
    assert_eq!(t.join().unwrap(), Err(SyncError::Alerted));
    let (e2, p2) = (e.clone(), port.clone());
    let t = thread::spawn(move || remove(&e2, &p2, 72, 1, Timeout::Relative(Duration::from_millis(50))));
    queued(&e, 1);
    assert!(!e.alert(72));
    assert_eq!(t.join().unwrap(), Err(SyncError::Timeout));
    // Every return counts the thread active again.
    assert_eq!(e.port_counts(&port), Ok((3, 0)));
    // Process exit cancels a removal.
    let (e2, p2) = (e.clone(), port.clone());
    let t = thread::spawn(move || remove(&e2, &p2, 73, 1, Timeout::Infinite));
    queued(&e, 1);
    e.cancel_all(None);
    assert_eq!(t.join().unwrap(), Err(SyncError::Cancelled));
}

#[test]
fn user_packets_are_bounded_and_io_packets_are_not() {
    let e = Engine::new();
    let port = e.create_port(1);
    for n in 0..MAX_USER_PACKETS as u64 {
        e.post(&port, packet(n), true).unwrap();
    }
    assert_eq!(e.post(&port, packet(0), true), Err(SyncError::Overflow));
    assert_eq!(e.post(&port, packet(0), false), Ok(()), "an I/O packet is never refused");
    assert_eq!(e.port_depth(&port), Ok(MAX_USER_PACKETS + 1));
    let taken = remove(&e, &port, 8, usize::MAX, POLL).unwrap();
    assert_eq!(taken.len(), MAX_REMOVE, "at most MAX_REMOVE per call");
    assert_eq!(taken[0], packet(0));
}
