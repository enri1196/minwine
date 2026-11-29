//! `timer`: the checks, the grid, the table, kills and IDs, as native runs
//! r1 to r3 settled them (D509).

use crate::code::{TIMERR_NOCANDO, TIMERR_NOERROR};
use crate::time::TICKS_PER_MS;
use crate::timer::*;

const MS: u64 = TICKS_PER_MS;
const F: u64 = 0x1000;
const ONESHOT: u32 = 0;

fn function(delay_ms: u32, flags: u32) -> Spec {
    spec(delay_ms, 1, F, 0x55, flags).unwrap()
}

#[test]
fn spec_takes_the_documented_flags() {
    let s = function(10, ONESHOT);
    assert_eq!(
        s,
        Spec { delay: 10 * MS, periodic: false, action: Action::Function { proc: F, user: 0x55 }, kill_sync: false }
    );
    let s = function(7, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS);
    assert!(s.periodic && s.kill_sync);
    assert_eq!(s.delay, 7 * MS);
    assert_eq!(spec(10, 0, 0x88, 1, TIME_CALLBACK_EVENT_SET).unwrap().action, Action::SetEvent(0x88));
    assert_eq!(spec(10, 0, 0x88, 1, TIME_CALLBACK_EVENT_PULSE).unwrap().action, Action::PulseEvent(0x88));
    // The handle is not checked at the set (D505 item 4).
    assert_eq!(spec(10, 0, 0, 1, TIME_CALLBACK_EVENT_SET).unwrap().action, Action::SetEvent(0));
    // uResolution changes nothing.
    assert_eq!(spec(10, 0, F, 0x55, 0), spec(10, 500, F, 0x55, 0));
    assert_eq!(spec(10, u32::MAX, F, 0x55, 0), spec(10, 1, F, 0x55, 0));
}

#[test]
fn spec_refuses_bad_arguments() {
    assert_eq!(spec(0, 1, F, 0, ONESHOT), None, "delay 0");
    assert_eq!(spec(0, 1, F, 0, TIME_PERIODIC), None);
    assert_eq!(spec(1_000_001, 1, F, 0, ONESHOT), None, "past wPeriodMax");
    assert_eq!(spec(u32::MAX, 1, F, 0, ONESHOT), None);
    assert!(spec(1, 1, F, 0, ONESHOT).is_some());
    assert!(spec(1_000_000, 1, F, 0, ONESHOT).is_some());
    for bad in [0x2, 0x4, 0x8, 0x40, 0x80, 0x200, 0x8000_0000] {
        assert_eq!(spec(10, 1, F, 0, bad), None, "flag {bad:#x}");
        assert_eq!(spec(10, 1, F, 0, TIME_PERIODIC | bad), None, "flag {bad:#x} with periodic");
    }
}

#[test]
fn spec_accepts_what_windows_accepts() {
    // A NULL function is accepted and calls nothing (r1
    // `event-bad-null-proc id`, D509 item 4).
    assert_eq!(spec(10, 1, 0, 0x55, ONESHOT).unwrap().action, Action::Nothing);
    let s = spec(10, 1, 0, 0, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS).unwrap();
    assert_eq!((s.action, s.periodic, s.kill_sync), (Action::Nothing, true, true));
    // SET with PULSE is accepted and sets (r1 `event-bad-set-and-pulse
    // id`; which one Windows does is to check).
    let both = TIME_CALLBACK_EVENT_SET | TIME_CALLBACK_EVENT_PULSE;
    assert_eq!(spec(10, 1, 0x88, 0, both).unwrap().action, Action::SetEvent(0x88));
    assert_eq!(spec(10, 1, 0x88, 0, both | TIME_PERIODIC).unwrap().action, Action::SetEvent(0x88));
    // The unknown bits the runs tried stay refused even then.
    assert_eq!(spec(10, 1, 0, 0, 0x4), None);
    assert_eq!(spec(10, 1, 0x88, 0, both | 0x8000), None);
}

#[test]
fn a_periodic_event_stays_on_its_grid_whatever_the_wake_latency() {
    let mut t = Table::new();
    let start = 1_000 * MS;
    let id = t.set(function(5, TIME_PERIODIC), start).unwrap();
    // The timer thread wakes 0.7 ms late every time: with "now plus the
    // period" the 100th run would be 70 ms late; on the grid it is 0.7.
    let mut now = start;
    for i in 1..=100u64 {
        let d = t.next_deadline().unwrap();
        assert_eq!(d, start + i * 5 * MS, "run {i}");
        now = d + 7 * MS / 10;
        assert_eq!(t.take_due(now), Some(Fire { id, action: Action::Function { proc: F, user: 0x55 } }));
        t.finish(id);
    }
    assert_eq!(t.next_deadline(), Some(start + 101 * 5 * MS));
    assert!(now < start + 101 * 5 * MS);
}

#[test]
fn an_overdue_periodic_event_catches_up_every_missed_deadline() {
    // r1 `event-overdue-intervals 45.1 0.0 0.0 0.0 5.0 10.0 ...`: a 10 ms
    // event whose first callback takes 45 ms runs four times at once when
    // it returns (the deadlines 20 to 50), then at 60 (D509 item 6).
    let mut t = Table::new();
    let id = t.set(function(10, TIME_PERIODIC), 0).unwrap();
    assert_eq!(t.take_due(10 * MS).map(|f| f.id), Some(id));
    assert_eq!(t.next_deadline(), Some(20 * MS));
    t.finish(id);
    let now = 55 * MS;
    let mut runs = 0;
    while let Some(f) = t.take_due(now) {
        assert_eq!(f.id, id);
        t.finish(id);
        runs += 1;
        assert!(runs <= 4, "one run per missed deadline, no more");
    }
    assert_eq!(runs, 4, "the deadlines at 20, 30, 40 and 50 ms");
    assert_eq!(t.next_deadline(), Some(60 * MS), "then the grid, not 65");
    assert_eq!(t.take_due(59 * MS), None);
    assert_eq!(t.take_due(60 * MS).map(|f| f.id), Some(id));
    // Over 300 ms every deadline has its run: 30 in all.
    t.finish(id);
    let mut total = 6;
    let mut now = 60 * MS;
    while now <= 300 * MS {
        while let Some(f) = t.take_due(now) {
            t.finish(f.id);
            total += 1;
        }
        now += MS;
    }
    assert_eq!(total, 30);
}

#[test]
fn catch_up_runs_interleave_with_other_events_in_deadline_order() {
    let mut t = Table::new();
    let a = t.set(function(10, TIME_PERIODIC), 0).unwrap();
    let b = t.set(function(25, ONESHOT), 0).unwrap();
    assert_eq!(t.take_due(10 * MS).map(|f| f.id), Some(a));
    t.finish(a);
    // At 40 ms: a's 20, b's 25, a's 30 and a's 40, in that order.
    let order: [u32; 4] = core::array::from_fn(|_| {
        let f = t.take_due(40 * MS).unwrap();
        t.finish(f.id);
        f.id
    });
    assert_eq!(order, [a, b, a, a]);
    assert_eq!(t.take_due(40 * MS), None);
    assert_eq!(t.next_deadline(), Some(50 * MS));
}

#[test]
fn a_one_shot_event_runs_once_and_goes_after_its_run() {
    let mut t = Table::new();
    let id = t.set(function(50, ONESHOT), 0).unwrap();
    assert_eq!(t.take_due(49 * MS), None, "not before its deadline");
    assert_eq!(t.next_deadline(), Some(50 * MS));
    assert_eq!(t.take_due(50 * MS).map(|f| f.id), Some(id));
    assert_eq!(t.running(), Some(id));
    assert!(t.contains(id), "it exists while its callback runs");
    assert_eq!(t.next_deadline(), None);
    assert_eq!(t.take_due(1_000 * MS), None, "taken once");
    t.finish(id);
    assert_eq!(t.running(), None);
    assert!(!t.contains(id));
    assert_eq!(t.kill(id, false), Kill::Invalid, "gone after it fired");
    assert_eq!(Kill::Invalid.code(), TIMERR_NOCANDO, "r1 `event-oneshot-kill-after-fire 97`");
    assert!(t.is_empty());
}

#[test]
fn due_events_are_taken_earliest_first_and_in_set_order_at_ties() {
    let mut t = Table::new();
    let a = t.set(function(30, ONESHOT), 0).unwrap();
    let b = t.set(function(10, ONESHOT), 0).unwrap();
    let c = t.set(function(10, ONESHOT), 0).unwrap();
    assert_eq!(t.next_deadline(), Some(10 * MS));
    let order: [u32; 3] = core::array::from_fn(|_| {
        let f = t.take_due(100 * MS).unwrap();
        t.finish(f.id);
        f.id
    });
    assert_eq!(order, [b, c, a]);
    assert!(t.is_empty());
}

#[test]
fn deadlines_are_64_bit_across_the_dword_wrap() {
    // 5 ms before timeGetTime wraps, a 10 ms event is due 5 ms after the
    // wrap: not at once, not 49.7 days later.
    let wrap = (1u64 << 32) * MS;
    let mut t = Table::new();
    let now = wrap - 5 * MS;
    let id = t.set(function(10, TIME_PERIODIC), now).unwrap();
    assert_eq!(t.next_deadline(), Some(wrap + 5 * MS));
    assert_eq!(t.take_due(wrap), None);
    assert_eq!(t.take_due(wrap + 5 * MS).map(|f| f.id), Some(id));
    assert_eq!(t.next_deadline(), Some(wrap + 15 * MS));
    assert_eq!(crate::time::milliseconds(wrap + 15 * MS), 15);
    // The largest delay, set late in a long process: no overflow.
    let mut t = Table::new();
    t.set(function(1_000_000, ONESHOT), u64::MAX - MS).unwrap();
    assert_eq!(t.next_deadline(), Some(u64::MAX - 1), "saturated just below the no-deadline mark");
}

#[test]
fn kill_removes_an_event_and_answers_for_unknown_ids() {
    let mut t = Table::new();
    let id = t.set(function(10, TIME_PERIODIC), 0).unwrap();
    // ID 0 answers success and touches nothing (r1 `event-kill-zero 0`).
    assert_eq!(t.kill(0, false), Kill::Done);
    assert_eq!(Kill::Done.code(), TIMERR_NOERROR);
    assert!(t.contains(id));
    // Not an event: TIMERR_NOCANDO, not the documented INVALPARAM (r1
    // `event-kill-bogus 97`, `event-kill-twice 97`, D509 item 5).
    assert_eq!(t.kill(0x1234_5678, false), Kill::Invalid);
    assert_eq!(Kill::Invalid.code(), TIMERR_NOCANDO);
    assert_eq!(t.kill(id, false), Kill::Done);
    assert_eq!(t.kill(id, false), Kill::Invalid, "twice");
    assert_eq!(Kill::Wait.code(), TIMERR_NOERROR);
    assert_eq!(t.take_due(1_000 * MS), None, "no run after the kill");
    assert_eq!(t.next_deadline(), None);
}

#[test]
fn a_synchronous_kill_waits_only_for_a_run_on_another_thread() {
    let mut t = Table::new();
    let sync = t.set(function(10, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS), 0).unwrap();
    let plain = t.set(function(10, TIME_PERIODIC), 0).unwrap();
    // Not running: no wait.
    let other = t.set(function(10, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS), 0).unwrap();
    assert_eq!(t.kill(other, false), Kill::Done);
    // Running, killed from another thread: wait.
    assert_eq!(t.take_due(10 * MS).map(|f| f.id), Some(sync));
    assert_eq!(t.kill(sync, false), Kill::Wait);
    assert_eq!(t.running(), Some(sync), "its run is still in progress");
    t.finish(sync);
    assert_eq!(t.running(), None);
    assert!(!t.contains(sync), "finish does not bring it back");
    // Running without the flag: no wait.
    assert_eq!(t.take_due(10 * MS).map(|f| f.id), Some(plain));
    assert_eq!(t.kill(plain, false), Kill::Done);
    t.finish(plain);
    assert!(t.is_empty());
}

#[test]
fn a_callback_kills_its_own_event_without_waiting() {
    let mut t = Table::new();
    let p = t.set(function(10, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS), 0).unwrap();
    assert_eq!(t.take_due(10 * MS).map(|f| f.id), Some(p));
    assert_eq!(t.kill(p, true), Kill::Done, "on the timer thread: no wait");
    t.finish(p);
    assert_eq!(t.take_due(1_000 * MS), None, "no later run");
    // A one-shot event kills itself from its callback: it existed.
    let o = t.set(function(10, ONESHOT | TIME_KILL_SYNCHRONOUS), 0).unwrap();
    assert_eq!(t.take_due(10 * MS).map(|f| f.id), Some(o));
    assert_eq!(t.kill(o, true), Kill::Done);
    t.finish(o);
    assert_eq!(t.kill(o, true), Kill::Invalid, "again");
    assert!(t.is_empty());
}

#[test]
fn a_kill_during_another_events_run_does_not_wait() {
    let mut t = Table::new();
    let a = t.set(function(10, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS), 0).unwrap();
    let b = t.set(function(20, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS), 0).unwrap();
    assert_eq!(t.take_due(10 * MS).map(|f| f.id), Some(a));
    assert_eq!(t.kill(b, false), Kill::Done, "b is not running");
    t.finish(a);
    assert_eq!(t.len(), 1);
}

#[test]
fn ids_have_windows_shape_and_are_never_reused_while_held() {
    // r1 `event-id-delta-two 17`: two events set in turn.
    let mut t = Table::new();
    let a = t.set(function(10, ONESHOT), 0).unwrap();
    let b = t.set(function(10, ONESHOT), 0).unwrap();
    assert_eq!((a, b), (16, 33), "serial x 16 + slot");
    assert_eq!(b - a, 17);
    // r1 `event-id-delta-after-kill 16`: set, kill, set again.
    let mut t = Table::new();
    let i1 = t.set(function(10, ONESHOT), 0).unwrap();
    assert_eq!(t.kill(i1, false), Kill::Done);
    let i2 = t.set(function(10, ONESHOT), 0).unwrap();
    assert_eq!(i2 - i1, 16, "the same slot, the next serial");
    // A slot past 15 keeps its low four bits.
    let mut t = Table::new();
    let ids: [u32; 18] = core::array::from_fn(|_| t.set(function(10, ONESHOT), 0).unwrap());
    assert_eq!(ids[17], 18 * 16 + 1, "slot 17 mod 16");
    // At the serial's wrap, 0 is skipped (slot 0, serial 0).
    let mut t = Table::with_next_serial(ID_SERIAL_MASK);
    let ids: [u32; 2] = core::array::from_fn(|_| t.set(function(10, ONESHOT), 0).unwrap());
    assert_eq!(ids, [ID_SERIAL_MASK << 4, 1], "the serial wraps to 0: slot 1's ID is 1");
    let mut t = Table::with_next_serial(0);
    assert_eq!(t.set(function(10, ONESHOT), 0), Some(16), "0 is skipped");
    // Wrapping onto an ID still held skips it: slots 0 to 16 hold serials
    // 1 to 17, so slot 1 holds 33; slot 17 with serial 2 would be 33 too.
    let mut t = Table::new();
    let held: [u32; 17] = core::array::from_fn(|_| t.set(function(10, ONESHOT), 0).unwrap());
    assert_eq!(held[1], 33);
    t.restart_serial_at(2);
    assert_eq!(t.set(function(10, ONESHOT), 0), Some(3 * 16 + 1), "33 is held: the next serial");
}

#[test]
fn the_table_is_bounded_and_a_freed_slot_is_reused() {
    let mut t = Table::new();
    let mut ids = [0u32; MAX_EVENTS];
    for id in ids.iter_mut() {
        *id = t.set(function(10, TIME_PERIODIC), 0).unwrap();
    }
    assert_eq!(t.len(), MAX_EVENTS);
    assert_eq!(t.set(function(10, ONESHOT), 0), None, "a 257th event");
    assert_eq!(t.kill(ids[100], false), Kill::Done);
    let n = t.set(function(10, ONESHOT), 0).unwrap();
    assert!(!ids.contains(&n));
    assert_eq!(t.set(function(10, ONESHOT), 0), None);
}

#[test]
fn event_actions_come_back_as_set() {
    let mut t = Table::new();
    let s = t.set(spec(10, 0, 0x77, 0x99, TIME_CALLBACK_EVENT_SET).unwrap(), 0).unwrap();
    let p = t.set(spec(10, 0, 0x78, 0x99, TIME_CALLBACK_EVENT_PULSE | TIME_PERIODIC).unwrap(), 0).unwrap();
    assert_eq!(t.take_due(10 * MS), Some(Fire { id: s, action: Action::SetEvent(0x77) }));
    t.finish(s);
    assert_eq!(t.take_due(10 * MS), Some(Fire { id: p, action: Action::PulseEvent(0x78) }));
}
