//! Host tests of the family arena (D272) within one process. The tests with
//! several processes are in `crate::sync::tests::family` and
//! `tests/family.rs`.

use super::*;

fn event(signaled: bool) -> ObjState {
    ObjState::Event { manual: false, signaled }
}

#[test]
fn ids_continue_from_the_creator_and_are_never_reused() {
    let f = Family::create(8, 16).unwrap();
    assert_eq!(f.allocate_id(), Ok(16));
    assert_eq!(f.allocate_id(), Ok(20));
    f.w64(H_NEXT_ID).store(LAST_ID, Ordering::Relaxed);
    assert_eq!(f.allocate_id(), Ok(LAST_ID));
    assert_eq!(f.allocate_id(), Err(NtStatus::INSUFFICIENT_RESOURCES), "exhausted, not wrapped");
}

#[test]
fn objects_take_effect_and_go_with_their_last_reference() {
    let f = Family::create(8, 12).unwrap();
    let g = f.lock();
    let id = f.create_object(&g, event(false)).unwrap();
    assert!(!f.signaled(&g, id, 12));
    f.set_state(&g, id, event(true)).unwrap();
    assert!(f.signaled(&g, id, 12));
    assert!(!f.acquire(&g, id, 12));
    assert!(!f.signaled(&g, id, 12), "an auto-reset event resets when taken");
    assert!(f.add_ref(&g, id, 5));
    assert!(f.has_ref(&g, id, 5) && f.has_ref(&g, id, 0));
    drop(g);
    f.release(id);
    assert_eq!(f.objects_in_use(), 1, "member 5 still holds it");
    let g = f.lock();
    f.drop_ref(&g, id.slot, 5);
    drop(g);
    assert_eq!(f.objects_in_use(), 0);
    let g = f.lock();
    assert_eq!(f.state(&g, id), Err(SyncError::Invalid), "a stale generation is refused");
    let again = f.create_object(&g, event(true)).unwrap();
    assert_eq!(again.slot, id.slot);
    assert_ne!(again.generation, id.generation);
    assert!(!f.add_ref(&g, id, 3), "no reference to a freed generation");
}

#[test]
fn mutexes_record_their_owner_and_are_abandoned_by_thread_exit() {
    let f = Family::create(8, 12).unwrap();
    let g = f.lock();
    let m = f.create_object(&g, ObjState::Mutex { owner: 0, count: 0, dead: false }).unwrap();
    assert!(f.signaled(&g, m, 12));
    assert!(!f.acquire(&g, m, 12));
    assert!(!f.signaled(&g, m, 16), "owned by 12");
    assert!(f.signaled(&g, m, 12), "recursive for its owner");
    drop(g);
    f.abandon_owner(12);
    let g = f.lock();
    assert_eq!(f.mutex_state(&g, m), Ok(MutexState { owner: 0, count: 0, abandoned: true }));
    assert!(f.acquire(&g, m, 16), "the next owner gets it abandoned");
    assert_eq!(f.mutex_state(&g, m), Ok(MutexState { owner: 16, count: 1, abandoned: false }));
}

#[test]
fn a_change_pokes_only_the_waiters_registered_on_the_object() {
    let f = Family::create(8, 12).unwrap();
    let g = f.lock();
    let a = f.create_object(&g, event(false)).unwrap();
    let b = f.create_object(&g, event(false)).unwrap();
    let w1 = f.register_waiter(&g, 12).unwrap();
    let w2 = f.register_waiter(&g, 16).unwrap();
    f.watch(&g, w1, a);
    f.watch(&g, w2, b);
    let (s1, s2) = (f.waiter_word(w1).load(Ordering::Relaxed), f.waiter_word(w2).load(Ordering::Relaxed));
    f.set_state(&g, a, event(true)).unwrap();
    assert_ne!(f.waiter_word(w1).load(Ordering::Relaxed), s1);
    assert_eq!(f.waiter_word(w2).load(Ordering::Relaxed), s2);
    f.unregister_waiter(&g, w1, &[a]);
    let s1 = f.waiter_word(w1).load(Ordering::Relaxed);
    f.set_state(&g, a, event(true)).unwrap();
    assert_eq!(f.waiter_word(w1).load(Ordering::Relaxed), s1, "unregistered");
    drop(g);
    assert_eq!(f.waiters_in_use(), 1);
}

#[test]
fn waiter_slots_are_bounded() {
    let f = Family::create(8, 12).unwrap();
    let g = f.lock();
    for _ in 0..WAITER_CAP {
        assert!(f.register_waiter(&g, 12).is_some());
    }
    assert_eq!(f.register_waiter(&g, 12), None);
}

#[test]
fn a_reservation_the_child_never_takes_is_rolled_back() {
    let f = Family::create(8, 12).unwrap();
    let child = f.reserve_member(16).unwrap();
    assert_eq!(child, 1);
    assert_eq!(f.member_info(child), Some((16, false)));
    assert_eq!(f.member_of_pid(16), Some(child));
    let g = f.lock();
    let id = f.create_object(&g, event(true)).unwrap();
    assert!(f.add_ref(&g, id, child));
    drop(g);
    f.release(id);
    f.sweep();
    assert_eq!(f.objects_in_use(), 1, "held for the reserved child while the parent holds its byte");
    f.abort_member(child);
    assert_eq!(f.member_info(child), None);
    assert_eq!(f.objects_in_use(), 0, "the child's reserved reference went with it");
}

#[test]
fn a_member_with_no_liveness_lock_is_reaped_by_the_sweep() {
    let f = Family::create(8, 12).unwrap();
    let child = f.reserve_member(16).unwrap();
    let g = f.lock();
    let m = f.create_object(&g, ObjState::Mutex { owner: 0, count: 0, dead: false }).unwrap();
    assert!(f.add_ref(&g, m, child));
    // The child "took" the mutex: its owner member is the child.
    f.put(f.obj_off(m.slot) + O_A, 40);
    f.put(f.obj_off(m.slot) + O_B, 1);
    f.put(f.obj_off(m.slot) + O_D, child);
    let w = f.register_waiter(&g, 12).unwrap();
    f.watch(&g, w, m);
    let seq = f.waiter_word(w).load(Ordering::Relaxed);
    drop(g);
    // The parent lets go of the reservation, as after an ack, but no child
    // holds its own byte: it is dead.
    f.release_reservation(child);
    let before = f.sweeps();
    f.sweep();
    assert!(f.sweeps() > before);
    assert_eq!(f.member_info(child), None, "reaped");
    let g = f.lock();
    assert_eq!(f.mutex_state(&g, m), Ok(MutexState { owner: 0, count: 0, abandoned: true }));
    assert_ne!(f.waiter_word(w).load(Ordering::Relaxed), seq, "its waiters were poked");
    assert!(!f.has_ref(&g, m, child));
}

#[test]
fn names_are_found_by_every_member_and_go_with_their_object() {
    let f = Family::create(8, 12).unwrap();
    let name: Vec<u16> = r"\BaseNamedObjects\Shared".encode_utf16().collect();
    let upper: Vec<u16> = r"\BaseNamedObjects\SHARED".encode_utf16().collect();
    let g = f.lock();
    let id = f.create_object(&g, event(false)).unwrap();
    f.insert_name(&g, &name, id).unwrap();
    assert_eq!(f.find_name(&g, &name, false), Some(id));
    assert_eq!(f.find_name(&g, &upper, false), None, "case-sensitive");
    assert_eq!(f.find_name(&g, &upper, true), Some(id), "OBJ_CASE_INSENSITIVE");
    let long = vec![b'x' as u16; NAME_UNITS + 1];
    assert_eq!(f.insert_name(&g, &long, id), Err(NtStatus::INSUFFICIENT_RESOURCES));
    drop(g);
    f.release(id);
    let g = f.lock();
    assert_eq!(f.find_name(&g, &name, false), None, "the name went with the object");
}

#[test]
fn attach_refuses_what_is_not_a_reserved_member_of_a_v1_arena() {
    let f = Family::create(8, 12).unwrap();
    let fd = || f.fd().try_clone_to_owned().unwrap();
    assert_eq!(Family::attach(fd(), 1).unwrap_err(), NtStatus::INVALID_PARAMETER, "not reserved");
    assert_eq!(Family::attach(fd(), MEMBER_CAP as u32).unwrap_err(), NtStatus::INVALID_PARAMETER);
    let (other, _map) = SharedMap::create("not-an-arena", SIZE).unwrap();
    assert_eq!(Family::attach(other, 0).unwrap_err(), NtStatus::INVALID_PARAMETER, "no magic");
    let child = f.reserve_member(16).unwrap();
    let attached = Family::attach(fd(), child).unwrap();
    assert_eq!(attached.member(), child);
    assert_eq!(f.member_info(child), Some((16, true)));
    f.release_reservation(child);
    f.sweep();
    assert_eq!(f.member_info(child), Some((16, true)), "its own liveness lock keeps it");
    drop(attached);
    f.sweep();
    assert_eq!(f.member_info(child), None, "its description closed with it");
}

#[test]
fn a_thousand_and_twenty_four_members_fit_and_the_sweep_reaps_the_dead_ones() {
    let f = Family::create(8, 16).unwrap();
    let mut members = Vec::new();
    for i in 1..MEMBER_CAP as u32 {
        members.push(f.reserve_member(16 + 4 * i).unwrap());
    }
    assert_eq!(members.len(), MEMBER_CAP - 1);
    assert_eq!(f.reserve_member(99_996), Err(NtStatus::INSUFFICIENT_RESOURCES), "1,024 members at most");
    // An object referenced by the last members: its bits are past the first
    // 64-bit word of the bitmap.
    let g = f.lock();
    let id = f.create_object(&g, event(true)).unwrap();
    for &m in &members[960..] {
        assert!(f.add_ref(&g, id, m));
    }
    assert!(f.has_ref(&g, id, 1023) && !f.has_ref(&g, id, 900));
    drop(g);
    f.release(id);
    // Release every reservation lock: no child holds its own, so all are dead.
    for &m in &members {
        f.release_reservation(m);
    }
    let start = std::time::Instant::now();
    f.sweep();
    let took = start.elapsed();
    assert!((1..MEMBER_CAP as u32).all(|m| f.member_info(m).is_none()), "every dead member reaped");
    assert_eq!(f.objects_in_use(), 0, "the last references went with them");
    assert!(took < std::time::Duration::from_secs(2), "a full sweep of 1,023 dead members took {took:?}");
    assert_eq!(f.member_info(0).map(|m| m.1), Some(true), "the sweeper itself is alive");
}

/// Indices read from a damaged region end a walk or are ignored: no hang,
/// no out-of-range offset (D537).
#[test]
fn a_damaged_packet_chain_or_index_ends_the_walk() {
    let f = Family::create(8, 16).unwrap();
    let g = f.lock();
    let port = f.create_object(&g, ObjState::Port { concurrency: 4, closed: false }).unwrap();
    let packet = crate::sync::Packet { key: 1, context: 2, status: 0, information: 3 };
    f.post(&g, port, packet).unwrap();
    f.post(&g, port, packet).unwrap();
    drop(g);
    // A cycle in the free list: counting stops at the pool's size.
    let head = f.get(H_FREE_PACKET);
    f.put(Family::packet_off(head) + P_NEXT, head);
    assert!(f.free_packets() <= PACKET_CAP);
    // A free-list head out of range: a post is refused, not a panic.
    f.put(H_FREE_PACKET, u32::MAX);
    let g = f.lock();
    assert_eq!(f.post(&g, port, packet), Err(SyncError::Overflow));
    // A queue that loops on itself: a removal takes what it can and stops.
    let o = f.obj_off(port.slot);
    let first = f.get(o + O_X0);
    f.put(Family::packet_off(first) + P_NEXT, u32::MAX);
    let taken = f.take_packets(&g, port, 8).unwrap();
    assert_eq!(taken.len(), 1, "the damaged link ends the walk");
    // Freeing the port walks its queue with a bound, too.
    f.put(o + O_X0, first);
    f.put(Family::packet_off(first) + P_NEXT, first);
    f.release_with(&g, port);
    drop(g);
    assert_eq!(f.objects_in_use(), 0);
}

/// The window table (D538): distinct slots, a new generation on reuse, a
/// retired slot at the cap, and a dead member's windows freed by the sweep.
#[test]
fn window_slots_come_from_the_table_and_go_with_their_member() {
    let f = Family::create(8, 16).unwrap();
    let (a, ga) = f.alloc_window(12).unwrap();
    let (b, _) = f.alloc_window(12).unwrap();
    assert_ne!(a, b);
    assert_eq!(f.window_owner(a, ga), Some((8, 12)));
    f.free_window(a, ga);
    assert_eq!(f.window_owner(a, ga), None, "gone");
    let (a2, ga2) = f.alloc_window(12).unwrap();
    assert_eq!((a2, ga2), (a, ga + 1), "the slot again, with the next generation");
    // A slot at the highest generation is retired.
    let o = WINDOWS + a2 as usize * WINDOW_SIZE;
    f.free_window(a2, ga2);
    f.put(o + WN_GEN, WINDOW_GEN_MAX);
    let (c, _) = f.alloc_window(12).unwrap();
    assert_ne!(c, a2, "a retired slot is not reused");
    // A member that dies: its windows are freed by the sweep.
    let i = f.reserve_member(40).unwrap();
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    let (d, gd) = other.alloc_window(44).unwrap();
    assert_eq!(f.window_owner(d, gd), Some((40, 44)));
    let before = f.windows_in_use();
    drop(other);
    f.sweep();
    assert_eq!(f.window_owner(d, gd), None);
    assert_eq!(f.windows_in_use(), before - 1);
}

/// What a member publishes about its windows, as another member reads it
/// (D538): parent, visibility, a top-level window's class and title (cut
/// at TEXT_UNITS), nothing about a child's text, nothing for its own.
#[test]
fn published_windows_are_read_by_other_members() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let (top, gt) = other.alloc_window(44).unwrap();
    let long: Vec<u16> = (0..300).map(|n| b'a' as u16 + (n % 26) as u16).collect();
    other.publish_window(top, gt, 0, true, &units("GameClass"), &long);
    let (child, gc) = other.alloc_window(44).unwrap();
    let hwnd_top = (u64::from(gt) << 16) | (top as u64 + 1);
    other.publish_window(child, gc, hwnd_top, true, &units("Button"), &units("OK"));

    let t = f.foreign_window(top, gt).expect("another member's window");
    assert_eq!((t.pid, t.tid, t.parent, t.visible, t.top_level), (40, 44, 0, true, true));
    assert_eq!(t.class, units("GameClass"));
    assert_eq!(t.title.len(), TEXT_UNITS, "cut for other processes");
    assert_eq!(t.title[..], long[..TEXT_UNITS]);
    assert_eq!(t.hwnd, hwnd_top);
    let c = f.foreign_window(child, gc).unwrap();
    assert_eq!((c.parent, c.top_level), (hwnd_top, false));
    assert!(c.class.is_empty() && c.title.is_empty(), "a child's text is not published");
    let tops = f.foreign_top_level();
    assert_eq!(tops.len(), 1);
    assert_eq!(tops[0].hwnd, hwnd_top);
    // Its own windows are not foreign to a member.
    assert_eq!(other.foreign_window(top, gt), None);
    assert!(other.foreign_top_level().is_empty());
    // Hidden, then retitled: the reader sees the latest.
    other.publish_window(top, gt, 0, false, &units("GameClass"), &units("Game"));
    let t = f.foreign_window(top, gt).unwrap();
    assert_eq!((t.visible, t.title.clone()), (false, units("Game")));
    // A stale generation, or a freed window, is no window.
    assert_eq!(f.foreign_window(top, gt + 1), None);
    other.free_window(top, gt);
    assert_eq!(f.foreign_window(top, gt), None);
    assert!(f.foreign_top_level().is_empty());
}

/// Slot 15 with generation 1 is the desktop window's HWND, 0x0001_0010: the
/// table never hands it out (D538).
#[test]
fn the_desktop_windows_slot_is_never_allocated() {
    let f = Family::create(8, 16).unwrap();
    let slots: Vec<u32> = (0..20).map(|_| f.alloc_window(12).unwrap().0).collect();
    assert!(!slots.contains(&(DESKTOP_SLOT as u32)), "{slots:?}");
}

/// Messages posted to another member's window (D539): its inbox gets them
/// in posting order, its doorbell rings for each (D600), and a dead
/// member's records go with it.
#[test]
fn posts_reach_the_owners_inbox_in_order() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    let (slot, generation) = other.alloc_window(44).unwrap();
    assert_eq!(f.post_to_window(slot, generation, 0x8001, 1, 2), Err(1400), "no inbox yet");
    other.ensure_inbox();
    other.ensure_inbox();
    let seen = other.inbox_bell();
    assert!(!other.wait_inbox(seen, Duration::from_millis(1), Duration::ZERO), "nothing rang it");
    for n in 0..3 {
        f.post_to_window(slot, generation, 0x8001 + n, u64::from(n), 0xFFFF_FFFF_0000_0000 | u64::from(n)).unwrap();
    }
    assert_eq!(other.inbox_bell(), seen.wrapping_add(3), "rung for each post");
    assert!(other.wait_inbox(seen, Duration::from_secs(5), Duration::ZERO), "a wait from before them ends at once");
    let seen = other.inbox_bell();
    let got = other.take_posts();
    assert_eq!(got.len(), 3);
    for (n, p) in got.iter().enumerate() {
        assert_eq!((p.message, p.wparam, p.tid), (0x8001 + n as u32, n as u64, 44));
        assert_eq!(p.lparam >> 32, 0xFFFF_FFFF, "full 64-bit parameters");
        assert_eq!(p.hwnd, (u64::from(generation) << 16) | (slot as u64 + 1));
    }
    assert_eq!(other.inbox_bell(), seen, "taking them does not ring it");
    assert!(other.take_posts().is_empty());
    assert!(f.take_posts().is_empty(), "nothing for the poster");
    assert_eq!(f.post_to_window(slot, generation + 1, 1, 0, 0), Err(1400), "a stale window");
    // A dead member's waiting records are dropped with it.
    f.post_to_window(slot, generation, 0x8100, 0, 0).unwrap();
    drop(other);
    f.sweep();
    assert_eq!(f.post_to_window(slot, generation, 0x8101, 0, 0), Err(1400), "its windows went too");
}

/// Doorbells (D600): a ring ends a wait that read the doorbell before it,
/// whether the waiter polls or sleeps on it, so an inbox taker that reads
/// the doorbell, takes and then waits misses nothing.
#[test]
fn doorbell_rings_are_never_lost() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let other = std::sync::Arc::new(Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap());
    f.release_reservation(i);
    other.ensure_inbox();
    let (slot, generation) = other.alloc_window(44).unwrap();
    const POSTS: u64 = 2000;
    for spin in [Duration::ZERO, Duration::from_micros(50)] {
        let taker = other.clone();
        let t = std::thread::spawn(move || {
            let mut got = 0;
            loop {
                let seen = taker.inbox_bell();
                for p in taker.take_posts() {
                    assert_eq!(p.wparam, got, "in posting order");
                    got += 1;
                }
                if got == POSTS {
                    return;
                }
                assert!(taker.wait_inbox(seen, Duration::from_secs(10), spin), "a ring was lost");
            }
        });
        for n in 0..POSTS {
            f.post_to_window(slot, generation, 0x8001, n, 0).unwrap();
            if n % 7 == 0 {
                std::thread::yield_now();
            }
        }
        t.join().unwrap();
    }
}

/// Sends between members (D540): the receiver takes the send with its data,
/// answers it, and the sender's inbox gets the reply; a send whose receiver
/// dies first is answered as dead; a notify send wants no answer.
#[test]
fn a_send_its_sender_gave_up_on_is_withdrawn() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    f.ensure_inbox();
    other.ensure_inbox();
    let (slot, generation) = other.alloc_window(44).unwrap();
    // Not taken yet: the record and its data go, the receiver sees nothing.
    // It leaves the receiver's list from between two posts (D548).
    f.post_to_window(slot, generation, 0x8000, 0, 0).unwrap();
    let (r5, s5) = f.send_to_window(slot, generation, 0x4A, 0, 0, 5, 12, false, Some(b"gone")).unwrap();
    f.post_to_window(slot, generation, 0x8002, 0, 0).unwrap();
    f.withdraw(r5, s5, 4);
    f.withdraw(r5, s5 + 1, 5);
    assert_eq!(other.take_inbox().len(), 3, "another key or sequence number is not it");
    let (r5, s5) = f.send_to_window(slot, generation, 0x4A, 0, 0, 5, 12, false, Some(b"gone")).unwrap();
    f.post_to_window(slot, generation, 0x8002, 0, 0).unwrap();
    f.withdraw(r5, s5, 5);
    assert_eq!(other.take_posts().iter().map(|p| p.message).collect::<Vec<_>>(), [0x8002]);
    // Taken: the receiver is told once, and its answer still frees the
    // record (the sender drops the reply).
    let (r6, s6) = f.send_to_window(slot, generation, 0x8001, 0, 0, 6, 12, false, None).unwrap();
    let got = other.take_inbox();
    let Incoming::Send { reply: Some((r, seq)), .. } = got[0] else { panic!("{got:?}") };
    assert_eq!((r, seq), (r6, s6));
    f.withdraw(r6, s6, 6);
    assert_eq!(other.take_inbox(), vec![Incoming::Withdrawn(r, seq)]);
    assert_eq!(other.take_inbox(), vec![]);
    other.reply(r, seq, 0);
    assert_eq!(f.take_inbox(), vec![Incoming::Reply { key: 6, result: 0, dead: false }]);
    // Answered while its withdrawal mark still waits: the mark goes from
    // the receiver's list with it.
    let (r7, s7) = f.send_to_window(slot, generation, 0x8001, 0, 0, 7, 12, false, None).unwrap();
    assert_eq!(other.take_inbox().len(), 1);
    f.withdraw(r7, s7, 7);
    other.reply(r7, s7, 1);
    assert_eq!(other.take_inbox(), vec![]);
    assert_eq!(f.take_inbox(), vec![Incoming::Reply { key: 7, result: 1, dead: false }]);
    // The pool and the ring are whole again.
    for k in 0..DATA_SLOTS as u64 {
        f.send_to_window(slot, generation, 0x4A, 0, 0, 100 + k, 12, false, Some(b"x")).unwrap();
    }
    assert_eq!(other.take_inbox().len(), DATA_SLOTS);
}

/// The ring's records are lists (D548): an inbox gets its records in the
/// order they came, a reply included, and every record comes back to the
/// free list, so the whole ring is used again and again.
#[test]
fn inbox_lists_keep_arrival_order_and_records_are_reused() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    f.ensure_inbox();
    other.ensure_inbox();
    let (slot, generation) = other.alloc_window(44).unwrap();
    let (mine, my_gen) = f.alloc_window(48).unwrap();
    // The receiver posts, then answers: the post comes first.
    f.send_to_window(slot, generation, 0x8001, 0, 0, 9, 12, false, None).unwrap();
    let got = other.take_inbox();
    let Incoming::Send { reply: Some((r, seq)), .. } = got[0] else { panic!("{got:?}") };
    other.post_to_window(mine, my_gen, 0x8005, 0, 0).unwrap();
    other.reply(r, seq, 3);
    let got = f.take_inbox();
    assert!(matches!(got[0], Incoming::Post(p) if p.message == 0x8005), "{got:?}");
    assert_eq!(got[1], Incoming::Reply { key: 9, result: 3, dead: false });
    // A full ring is ERROR_NOT_ENOUGH_QUOTA; taking it empties it.
    for round in 0..3u32 {
        for n in 0..POST_CAP as u32 {
            f.post_to_window(slot, generation, n, u64::from(round), 0).unwrap();
        }
        assert_eq!(f.post_to_window(slot, generation, 0, 0, 0), Err(1816));
        let got = other.take_posts();
        assert_eq!(got.len(), POST_CAP);
        assert!(got.iter().enumerate().all(|(n, p)| p.message == n as u32), "in posting order");
    }
}

#[test]
fn sends_are_answered_through_the_senders_inbox() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    f.ensure_inbox();
    other.ensure_inbox();
    let (slot, generation) = other.alloc_window(44).unwrap();
    let data: Vec<u8> = (0..5000u32).map(|n| (n % 251) as u8).collect();
    f.send_to_window(slot, generation, 0x4A, 7, 0x1234, 99, 12, false, Some(&data)).unwrap();
    f.send_to_window(slot, generation, 0x8001, 1, 2, 0, 12, true, None).unwrap();
    let got = other.take_inbox();
    assert_eq!(got.len(), 2);
    let Incoming::Send { message, data: d, reply: Some((r, seq)) } = &got[0] else { panic!("{got:?}") };
    assert_eq!((message.message, message.wparam, message.lparam, message.tid), (0x4A, 7, 0x1234, 44));
    assert_eq!(d.as_deref(), Some(&data[..]), "the data, through the pool");
    assert!(matches!(&got[1], Incoming::Send { reply: None, .. }), "a notify send wants no answer");
    other.reply(*r, *seq, 0x4C50);
    other.reply(*r, *seq, 1);
    assert_eq!(f.take_inbox(), vec![Incoming::Reply { key: 99, result: 0x4C50, dead: false }], "answered once");
    // A receiver that dies with a send taken and not answered.
    f.send_to_window(slot, generation, 0x4A, 0, 0, 100, 12, false, Some(b"x")).unwrap();
    assert_eq!(other.take_inbox().len(), 1);
    drop(other);
    f.sweep();
    assert_eq!(f.take_inbox(), vec![Incoming::Reply { key: 100, result: 0, dead: true }]);
    // Data larger than a slot is refused.
    assert_eq!(
        f.send_to_window(slot, generation, 0x4A, 0, 0, 1, 12, false, Some(&vec![0; DATA_SLOT_SIZE + 1])),
        Err(87)
    );
}

/// A message-only window is published with its class and title, but as no
/// top-level window (D543): another member finds it among the message-only
/// windows only.
#[test]
fn message_only_windows_are_published_apart_from_top_level_ones() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let (slot, g) = other.alloc_window(44).unwrap();
    other.publish_window_as(slot, g, 0, WS_PUB_MESSAGE | WS_PUB_UNICODE, &units("NppIpcSenderWnd"), &units(""));
    let w = f.foreign_window(slot, g).expect("another member's window");
    assert_eq!((w.parent, w.top_level, w.message_only, w.unicode), (0, false, true, true));
    assert_eq!(w.class, units("NppIpcSenderWnd"));
    assert!(f.foreign_top_level().is_empty());
    let m = f.foreign_message_only();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].hwnd, w.hwnd);
    assert!(other.foreign_message_only().is_empty(), "its own are not foreign");
    // Gone with its process, before any sweep (D1316).
    let sweeps = f.sweeps();
    drop(other);
    assert!(f.foreign_message_only().is_empty());
    assert_eq!(f.foreign_window(slot, g), None);
    assert_eq!((f.windows_in_use(), f.sweeps()), (0, sweeps));
}

/// Each member records its image path for the others (D543); a path over
/// IMAGE_UNITS is marked too long, and a reused slot starts without one.
#[test]
fn members_image_paths_are_read_by_process_id() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    assert_eq!(f.image_path_of_pid(40), Ok(None), "none recorded yet");
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    other.set_image_path(&units(r"C:\Program Files\Notepad++\notepad++.exe"));
    assert_eq!(f.image_path_of_pid(40), Ok(Some(units(r"C:\Program Files\Notepad++\notepad++.exe"))));
    // An odd length keeps its last unit.
    other.set_image_path(&units(r"C:\a.exe"));
    assert_eq!(f.image_path_of_pid(40), Ok(Some(units(r"C:\a.exe"))));
    other.set_image_path(&vec![b'a' as u16; IMAGE_UNITS + 1]);
    assert_eq!(f.image_path_of_pid(40), Err(NtStatus::NAME_TOO_LONG));
    other.set_image_path(&vec![b'a' as u16; IMAGE_UNITS]);
    assert_eq!(f.image_path_of_pid(40).unwrap().map(|p| p.len()), Some(IMAGE_UNITS));
    assert_eq!(f.image_path_of_pid(41), Err(NtStatus::INVALID_PARAMETER), "no such member");
}

/// The creator records a child's image path in the slot it reserves for it,
/// so it is known before the child has run (D1220).
#[test]
fn a_reserved_members_image_path_is_known_before_it_runs() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    let path: Vec<u16> = r"C:\work\child.exe".encode_utf16().collect();
    f.set_member_image_path(i, &path);
    assert_eq!(f.image_path_of_pid(40), Ok(Some(path.clone())));
    assert_eq!(f.image_path_of_pid(8), Ok(None), "the creator's own is its own to record");
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    assert_eq!(f.image_path_of_pid(40), Ok(Some(path)), "kept as the child attaches");
    other.set_image_path(&[]);
    f.set_member_image_path(MEMBER_CAP as u32, &[65]);
}

/// A 32-bit member's PEB32 tells the others what it is (D1152).
#[test]
fn members_that_are_32_bit_say_so() {
    let f = Family::create(8, 16).unwrap();
    let i = f.reserve_member(40).unwrap();
    assert_eq!(f.wow64_peb_of_pid(40), 0);
    f.mark_wow64(i);
    assert_eq!(f.wow64_peb_of_pid(40), WOW64_STARTING, "known before it runs");
    let other = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
    f.release_reservation(i);
    other.set_wow64_peb(0x7FFD_E000);
    assert_eq!((f.wow64_peb_of_pid(40), f.wow64_peb_of_pid(8), f.wow64_peb_of_pid(41)), (0x7FFD_E000, 0, 0));
}

/// The tables' marks (D1067): raised with the highest entry taken, lowered by
/// the sweep that reaps a member, and never past the table.
#[test]
fn a_table_is_walked_only_up_to_its_highest_entry() {
    let f = Family::create(8, 12).unwrap();
    assert_eq!((f.used(T_MEMBERS), f.used(T_OBJECTS), f.used(T_WINDOWS)), (1, 0, 0));
    let child = f.reserve_member(16).unwrap();
    let g = f.lock();
    let mine = f.create_object(&g, event(false)).unwrap();
    let theirs: Vec<ObjId> = (0..3)
        .map(|_| {
            let id = f.create_object(&g, event(false)).unwrap();
            assert!(f.add_ref(&g, id, child));
            id
        })
        .collect();
    let name: Vec<u16> = r"\BaseNamedObjects\Theirs".encode_utf16().collect();
    f.insert_name(&g, &name, theirs[2]).unwrap();
    let port = f.create_object(&g, ObjState::Port { concurrency: 1, closed: false }).unwrap();
    assert_eq!(f.assoc_entry(&g, port), Ok(0));
    assert_eq!(f.assoc_entry(&g, port), Ok(0), "found again below the mark");
    let w = f.register_waiter(&g, 12).unwrap();
    drop(g);
    let (slot, _) = f.alloc_window(12).unwrap();
    assert_eq!(f.used(T_WINDOWS), slot as usize + 1);
    assert_eq!((f.used(T_MEMBERS), f.used(T_OBJECTS), f.used(T_NAMES)), (2, 5, 1));
    assert_eq!((f.used(T_ASSOCS), f.used(T_WAITERS)), (1, 1));
    // The child dies, and its objects are its alone.
    for &id in &theirs {
        f.release(id);
    }
    f.release(port);
    assert_eq!(f.objects_in_use(), 4, "the child still holds three");
    assert_eq!(f.used(T_OBJECTS), 5, "a release lowers nothing");
    f.release_reservation(child);
    f.sweep();
    assert_eq!(f.objects_in_use(), 1);
    assert_eq!((f.used(T_MEMBERS), f.used(T_OBJECTS), f.used(T_NAMES)), (1, 1, 0));
    assert_eq!((f.used(T_ASSOCS), f.used(T_WAITERS), f.used(T_WINDOWS)), (0, 1, slot as usize + 1));
    let g = f.lock();
    assert!(f.valid(mine).is_some());
    f.unregister_waiter(&g, w, &[]);
    // A damaged mark never takes a walk past the table (D537).
    f.put(T_OBJECTS.mark, u32::MAX);
    assert_eq!(f.used(T_OBJECTS), OBJECT_CAP);
    let next = f.create_object(&g, event(false)).unwrap();
    assert_eq!(next.slot, mine.slot + 1);
}

/// A child of `creator` with Windows process id `pid`, as another process
/// would be it.
fn child_of(creator: &Family, pid: u32) -> (Family, u32) {
    let i = creator.reserve_member(pid).unwrap();
    let f = Family::attach(creator.fd().try_clone_to_owned().unwrap(), i).unwrap();
    creator.release_reservation(i);
    (f, i)
}

/// Every member here is this test's process, so all of them started in the
/// same clock tick: only the ids say who created whom.
#[test]
fn ending_a_tree_marks_every_descendant_however_soon_it_was_created() {
    let f = Family::create(8, 12).unwrap();
    let (root, _) = child_of(&f, 16);
    let (child, c) = child_of(&root, 20);
    let (grandchild, gc) = child_of(&child, 24);
    let (spared, s) = child_of(&root, 28);
    let (_under_spared, us) = child_of(&spared, 32);
    let (_other, o) = child_of(&f, 36);
    let slots = |v: Vec<MemberRef>| v.iter().map(|m| (m.index, m.parent_pid)).collect::<Vec<_>>();
    assert_eq!(slots(f.children_of(16)), [(c, 16), (s, 16)]);
    let keep = f.live_member_of_pid(28).unwrap();

    let ended = f.end_tree(&[16], &[keep], 0xDEAD);
    assert_eq!(slots(ended.clone()), [(c, 16), (gc, 20)], "not the root, the spared one, its child or another's");
    assert!(ended.iter().all(|m| f.member_exit_code(m) == Some(0xDEAD)));
    let code = |pid| f.member_exit_code(&f.live_member_of_pid(pid).unwrap());
    assert_eq!((code(16), code(28), code(32), code(36)), (Some(0xDEAD), None, None, None));
    assert_eq!((f.member_info(us), f.member_info(o)), (Some((32, true)), Some((36, true))));

    // What was marked creates nothing more, by itself or as a named parent.
    assert_eq!(grandchild.reserve_member(40).err(), Some(NtStatus::PROCESS_IS_TERMINATING));
    let i = f.reserve_member(44).unwrap();
    assert_eq!(f.set_parent(i, &ended[0]), Err(NtStatus::PROCESS_IS_TERMINATING));
    assert!(f.end_tree(&[99], &[], 1).is_empty(), "no such process");
}

/// A creation that was under way when its creator was ended: the slot is
/// reserved, the process not up yet.
#[test]
fn a_child_on_its_way_does_not_outlive_an_ended_creator() {
    let f = Family::create(8, 12).unwrap();
    let (root, _) = child_of(&f, 16);
    let i = root.reserve_member(20).unwrap();
    assert!(f.end_tree(&[16], &[], 3).is_empty(), "no process to kill yet");
    let late = Family::attach(f.fd().try_clone_to_owned().unwrap(), i);
    assert_eq!(late.err(), Some(NtStatus::PROCESS_IS_TERMINATING));
}

/// A slot is used again, a process id is not.
#[test]
fn a_new_process_in_a_creators_slot_has_none_of_its_children() {
    let f = Family::create(8, 12).unwrap();
    let (first, slot) = child_of(&f, 16);
    let (orphan, _) = child_of(&first, 20);
    drop(first);
    f.sweep();
    let (_second, again) = child_of(&f, 24);
    assert_eq!(again, slot);
    assert!(f.children_of(24).is_empty());
    assert!(f.end_tree(&[24], &[], 1).is_empty());
    let left = f.live_member_of_pid(20).unwrap();
    assert_eq!((left.parent_pid, orphan.parent_pid()), (16, Some(16)), "its creator is the one that ended");
    assert!(f.live_members().iter().any(|(pid, parent, _)| (*pid, *parent) == (20, 16)));
}

fn place(pid: u32) -> DebuggerPlace {
    DebuggerPlace { pid, host_pid: 1000 + pid, nonce: 0x1234_5678_9ABC_DEF0 + u64::from(pid) }
}

/// D1326: a debugger's request to a running member.
#[test]
fn one_debugger_asks_and_the_member_takes_the_request_once() {
    let f = Family::create(8, 12).unwrap();
    let (target, _) = child_of(&f, 16);
    let (rival, _) = child_of(&f, 20);
    let r = f.live_member_of_pid(16).unwrap();
    assert_eq!((target.take_debug_request(), f.debugged(16)), (None, None));

    let bell = target.owner_bell();
    f.ask_to_debug(&r, &place(8)).unwrap();
    assert_ne!(target.owner_bell(), bell, "its owner thread is woken");
    assert_eq!(f.debugged(16), None, "asked is not debugged");
    assert_eq!(rival.ask_to_debug(&r, &place(20)), Err(NtStatus::PORT_ALREADY_SET));
    assert!(!rival.withdraw_debug(&r, &place(20)), "another debugger's request");
    assert_eq!(rival.take_debug_request(), None, "another member's request");

    assert_eq!(target.take_debug_request(), Some(place(8)));
    assert_eq!(target.take_debug_request(), None);
    assert_eq!(f.debugged(16), Some(true));
    assert_eq!(target.debugger_of_children(), None, "an attached debugger gets no children");
    assert!(!f.withdraw_debug(&r, &place(8)), "too late");
    assert_eq!(rival.ask_to_debug(&r, &place(20)), Err(NtStatus::PORT_ALREADY_SET));

    target.debugger_gone();
    assert_eq!(f.debugged(16), None);
    rival.ask_to_debug(&r, &place(20)).unwrap();
    assert!(rival.withdraw_debug(&r, &place(20)));
    assert_eq!(target.take_debug_request(), None, "withdrawn in time");
    f.ask_to_debug(&r, &place(8)).unwrap();
}

/// D1326: `DEBUG_PROCESS` and `DEBUG_ONLY_THIS_PROCESS` children.
#[test]
fn a_member_debugged_from_its_start_passes_its_debugger_on_unless_told_not_to() {
    let f = Family::create(8, 12).unwrap();
    for (pid, only) in [(16, false), (20, true)] {
        let i = f.reserve_member(pid).unwrap();
        f.mark_debugged(i, &place(8), only);
        let child = Family::attach(f.fd().try_clone_to_owned().unwrap(), i).unwrap();
        f.release_reservation(i);
        assert_eq!(child.take_debug_request(), None);
        assert_eq!(f.debugged(pid), Some(only));
        assert_eq!(child.debugger_of_children(), (!only).then(|| place(8)));
        let r = f.live_member_of_pid(pid).unwrap();
        assert_eq!(f.ask_to_debug(&r, &place(8)), Err(NtStatus::PORT_ALREADY_SET));
        child.debugger_gone();
        assert_eq!((child.debugger_of_children(), f.debugged(pid)), (None, None));
    }
    assert_eq!((f.debugged(8), f.debugged(99), f.debugger_of_children()), (None, None, None));
}

/// A slot is used again: neither its last member's debugger nor a request to
/// that member reaches the next one.
#[test]
fn a_new_process_in_a_debuggees_slot_has_no_debugger() {
    let f = Family::create(8, 12).unwrap();
    let (first, slot) = child_of(&f, 16);
    let r = f.live_member_of_pid(16).unwrap();
    f.ask_to_debug(&r, &place(8)).unwrap();
    first.take_debug_request().unwrap();
    drop(first);
    f.sweep();
    assert_eq!(f.debugged(16), None);
    let (second, again) = child_of(&f, 20);
    assert_eq!(again, slot);
    assert_eq!((second.take_debug_request(), f.debugged(20)), (None, None));
    assert_eq!(f.ask_to_debug(&r, &place(8)), Err(NtStatus::PROCESS_IS_TERMINATING));
    assert!(!f.withdraw_debug(&r, &place(8)));
}
