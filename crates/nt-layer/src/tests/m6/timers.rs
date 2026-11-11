//! Waitable timers (M9 Task 08, D253): create/open through the decoder,
//! set and cancel as the runtime calls them, and expiry driven with
//! explicit clock readings, so nothing here depends on host time.

use nt_types::sync::timer;

use super::*;
use std::sync::{Arc, Mutex};

use crate::threads::UserApc;
use crate::timers::{Expiry, Fired, SetTimer, Sink};

/// The monotonic and realtime readings the tests start from (100 ns).
const MONO: u64 = 1_000_000;
const REAL: u64 = 0x01DA_0000_1234_5678;
/// One millisecond in 100 ns units.
const MS: u64 = 10_000;

fn relative(ms: u64) -> SetTimer {
    SetTimer { due: -((ms * MS) as i64), routine: 0, context: 0, resume: false, period: 0 }
}

fn fired(signalled: u32, apcs: u32, cancelled: u32) -> Fired {
    Fired { signalled, apcs, cancelled, sinks: 0 }
}

impl T {
    fn timer_with(&mut self, access: u32, oa: u64, notification: bool) -> (NtStatus, Handle) {
        let ty = if notification { timer::NOTIFICATION } else { timer::SYNCHRONIZATION };
        self.handle_out(RawCall::new(Sysno::NtCreateTimer, &[OUT, access as u64, oa, ty as u64]))
    }

    fn timer(&mut self, notification: bool) -> Handle {
        ok(self.timer_with(timer::ALL_ACCESS, 0, notification))
    }

    fn set_timer_as(&mut self, c: &CallCtx, h: Handle, req: SetTimer) -> Result<(bool, NtStatus), NtStatus> {
        self.b.set_timer(c, h, req, MONO)
    }

    fn set_timer(&mut self, h: Handle, req: SetTimer) -> Result<(bool, NtStatus), NtStatus> {
        self.set_timer_as(&CTX, h, req)
    }
}

#[test]
fn a_relative_due_time_fires_once_on_the_monotonic_clock() {
    let mut t = T::new("timer-relative");
    let h = t.timer(true);
    assert_eq!(t.b.timer_deadlines(), (None, None), "a new timer is not set");
    assert_eq!(t.poll(h), NtStatus::TIMEOUT, "and not signalled");
    assert_eq!(t.set_timer(h, relative(5)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 5 * MS), None));
    // Not yet due, whatever the realtime clock says.
    assert_eq!(t.b.fire_due(MONO + 5 * MS - 1, u64::MAX), fired(0, 0, 0));
    assert_eq!(t.poll(h), NtStatus::TIMEOUT);
    assert_eq!(t.b.fire_due(MONO + 5 * MS, REAL), fired(1, 0, 0));
    assert_eq!(t.poll(h), NtStatus(0));
    assert_eq!(t.poll(h), NtStatus(0), "a notification timer stays signalled");
    // One shot: nothing left to fire.
    assert_eq!(t.b.timer_deadlines(), (None, None));
    assert_eq!(t.b.fire_due(u64::MAX, u64::MAX), fired(0, 0, 0));
    // The most negative relative time is far away, without overflow.
    assert_eq!(t.set_timer(h, SetTimer { due: i64::MIN, ..relative(0) }), Ok((true, NtStatus::SUCCESS)));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + (1 << 63)), None));
    assert_eq!(t.b.fire_due(MONO + (1 << 63) - 1, u64::MAX), fired(0, 0, 0));
    assert_eq!(t.set_timer(h, SetTimer { due: -0, ..relative(0) }), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.timer_deadlines(), (None, Some(0)), "0 is an absolute time, long past");
    assert_eq!(t.b.fire_due(0, REAL), fired(1, 0, 0));
}

#[test]
fn an_absolute_due_time_fires_on_the_realtime_clock() {
    let mut t = T::new("timer-absolute");
    let h = t.timer(true);
    let at = REAL + 50 * MS;
    assert_eq!(t.set_timer(h, SetTimer { due: at as i64, ..relative(0) }), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.timer_deadlines(), (None, Some(at)));
    // The monotonic clock does not matter; a realtime step does.
    assert_eq!(t.b.fire_due(u64::MAX, at - 1), fired(0, 0, 0));
    assert_eq!(t.b.fire_due(0, at + 1000 * MS), fired(1, 0, 0), "a clock step past it fires it");
    assert_eq!(t.poll(h), NtStatus(0));
    // An absolute time in the past fires at the next pass.
    assert_eq!(t.set_timer(h, SetTimer { due: 1, ..relative(0) }), Ok((true, NtStatus::SUCCESS)));
    assert_eq!(t.poll(h), NtStatus::TIMEOUT, "the set reset it");
    assert_eq!(t.b.fire_due(0, REAL), fired(1, 0, 0));
}

#[test]
fn a_cancelled_or_reset_timer_never_fires_its_old_due_time() {
    let mut t = T::new("timer-cancel");
    let h = t.timer(true);
    assert_eq!(t.set_timer(h, relative(5)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.cancel_timer(h), Ok(false), "the state: not signalled");
    // The stale heap entry is skipped, and dropped.
    assert_eq!(t.b.timer_deadlines(), (None, None));
    assert_eq!(t.b.fire_due(u64::MAX, u64::MAX), fired(0, 0, 0));
    assert_eq!(t.poll(h), NtStatus::TIMEOUT);
    // A new set replaces the old due time: only the new one fires.
    assert_eq!(t.set_timer(h, relative(1)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.set_timer(h, relative(10)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 10 * MS), None), "the 1 ms entry is stale");
    assert_eq!(t.b.fire_due(MONO + 9 * MS, REAL), fired(0, 0, 0));
    assert_eq!(t.b.fire_due(MONO + 10 * MS, REAL), fired(1, 0, 0));
    // Cancel keeps the signal state (documented); a set resets it.
    assert_eq!(t.b.cancel_timer(h), Ok(true));
    assert_eq!(t.poll(h), NtStatus(0), "still signalled after the cancel");
    assert_eq!(t.set_timer(h, relative(1)), Ok((true, NtStatus::SUCCESS)), "PreviousState: it was signalled");
    assert_eq!(t.poll(h), NtStatus::TIMEOUT, "reset by the set");
    // A set from a relative to an absolute time moves it between clocks.
    assert_eq!(t.set_timer(h, SetTimer { due: (REAL + MS) as i64, ..relative(0) }), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.timer_deadlines(), (None, Some(REAL + MS)));
    assert_eq!(t.b.fire_due(u64::MAX, REAL), fired(0, 0, 0), "the monotonic entry is stale");
    // Cancelling an unset timer, twice, is fine.
    let u = t.timer(false);
    assert_eq!(t.b.cancel_timer(u), Ok(false));
    assert_eq!(t.b.cancel_timer(u), Ok(false));
}

#[test]
fn a_closed_timer_never_fires() {
    let mut t = T::new("timer-close");
    let h = t.timer(true);
    let e = ok(t.event(0, true, false));
    assert_eq!(t.set_timer(h, relative(1)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.b.timer_deadlines(), (None, None), "the heap held it weakly");
    assert_eq!(t.b.fire_due(u64::MAX, u64::MAX), fired(0, 0, 0));
    // A duplicate keeps it alive, and armed.
    let h = t.timer(true);
    assert_eq!(t.set_timer(h, relative(1)), Ok((false, NtStatus::SUCCESS)));
    let dup = ok(t.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0, 0, 2])));
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(1, 0, 0));
    assert_eq!(t.poll(dup), NtStatus(0));
    assert_eq!(t.poll(e), NtStatus::TIMEOUT, "nothing else was signalled");
}

#[test]
fn a_periodic_timer_signals_once_per_expiry_and_rearms_after_now() {
    let mut t = T::new("timer-periodic");
    let h = t.timer(false);
    let req = SetTimer { period: 5, ..relative(10) };
    assert_eq!(t.set_timer(h, req), Ok((false, NtStatus::SUCCESS)));
    let first = MONO + 10 * MS;
    assert_eq!(t.b.fire_due(first, REAL), fired(1, 0, 0));
    assert_eq!(t.b.timer_deadlines(), (Some(first + 5 * MS), None), "the next period");
    assert_eq!(t.poll(h), NtStatus(0), "a synchronization timer: one wait takes it");
    assert_eq!(t.poll(h), NtStatus::TIMEOUT);
    // Overdue by three periods and 2 ms: one signal, re-armed to the period
    // boundary after now, in phase.
    let now = first + 5 * MS + 3 * 5 * MS + 2 * MS;
    assert_eq!(t.b.fire_due(now, REAL), fired(1, 0, 0));
    assert_eq!(t.b.timer_deadlines(), (Some(now + 3 * MS), None));
    assert_eq!(t.poll(h), NtStatus(0));
    assert_eq!(t.poll(h), NtStatus::TIMEOUT, "not one signal per missed period");
    // An absolute first due time: the later periods are monotonic.
    let at = REAL + 20 * MS;
    assert_eq!(t.set_timer(h, SetTimer { due: at as i64, period: 7, ..relative(0) }), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.fire_due(MONO, at + MS), fired(1, 0, 0));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 6 * MS), None));
    assert_eq!(t.b.fire_due(MONO + 6 * MS, 0), fired(1, 0, 0), "a realtime step back does not hold it");
    // Cancel stops a periodic timer.
    assert_eq!(t.b.cancel_timer(h), Ok(true));
    assert_eq!(t.b.timer_deadlines(), (None, None));
}

#[test]
fn notification_and_synchronization_timers_release_waiters_as_events() {
    let mut t = T::new("timer-kinds");
    let n = t.timer(true);
    let s = t.timer(false);
    for h in [n, s] {
        assert_eq!(t.set_timer(h, relative(1)), Ok((false, NtStatus::SUCCESS)));
    }
    // A wait blocked on the timer ends when it fires.
    let other = ctx(t.running_thread().1);
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[s.0, 0, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&other, c));
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(2, 0, 0));
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus(0)))));
    assert_eq!(t.poll(s), NtStatus::TIMEOUT, "the woken waiter took the synchronization timer");
    assert_eq!(t.poll(n), NtStatus(0));
    assert_eq!(t.wait_many(&[n, s], true, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.wait_many(&[s, n], false, Some(0)), NtStatus(1), "wait-any: the notification timer");
    // A timer is no event to the event calls, nor a signal to
    // NtSignalAndWaitForSingleObject.
    assert_eq!(t.event_op(Sysno::NtSetEvent, n).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.event_op(Sysno::NtResetEvent, n).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.event_op(Sysno::NtPulseEvent, s).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, n, event::BASIC_INFORMATION, 8), NtStatus::OBJECT_TYPE_MISMATCH);
    let e = ok(t.event(0, true, true));
    let saw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[n.0, e.0, 0, 0]);
    assert_eq!(t.call(saw), NtStatus::OBJECT_TYPE_MISMATCH);
    let saw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[e.0, n.0, 0, 0]);
    assert_eq!(t.call(saw), NtStatus(0), "a timer can be the object waited for");
    // Nor is an event a timer.
    assert_eq!(t.set_timer(e, relative(1)), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(t.b.cancel_timer(e), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    // NtQueryObject names the type.
    assert_eq!(t.call(RawCall::new(Sysno::NtQueryObject, &[n.0, 2, QBUF, 0x200, 0])), NtStatus::SUCCESS);
    let units: Vec<u16> =
        t.m.read_vec(QBUF + 0x68, 10).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(String::from_utf16(&units).unwrap(), "Timer");
}

#[test]
fn named_timers_share_the_object_namespace() {
    let mut t = T::new("timer-names");
    let name = r"\BaseNamedObjects\timer";
    let oa = t.named(name, OBJ_CASE_INSENSITIVE);
    let h = ok(t.timer_with(timer::ALL_ACCESS, oa, true));
    // Without OBJ_OPENIF any existing name collides.
    let oa = t.named(name, OBJ_CASE_INSENSITIVE);
    assert_eq!(t.timer_with(timer::ALL_ACCESS, oa, true).0, NtStatus::OBJECT_NAME_COLLISION);
    let oa = t.named(name, 0);
    assert_eq!(t.event(oa, true, false).0, NtStatus::OBJECT_NAME_COLLISION);
    // With it, the same timer, whatever type is asked; an event of the name
    // is the wrong type.
    let oa = t.named(r"\BaseNamedObjects\TIMER", OBJ_OPENIF | OBJ_CASE_INSENSITIVE);
    let (s, same) = t.timer_with(timer::ALL_ACCESS, oa, false);
    assert_eq!(s, NtStatus::OBJECT_NAME_EXISTS);
    let oa = t.named(name, OBJ_OPENIF);
    assert_eq!(t.event(oa, true, false).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // NtOpenTimer finds it; NtOpenEvent does not take it.
    let oa = t.named(name, 0);
    let opened = ok(t.open_sync(Sysno::NtOpenTimer, timer::ALL_ACCESS, oa));
    let oa = t.named(name, 0);
    assert_eq!(t.open_sync(Sysno::NtOpenEvent, event::ALL_ACCESS, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let oa = t.named(r"\BaseNamedObjects\none", 0);
    assert_eq!(t.open_sync(Sysno::NtOpenTimer, timer::ALL_ACCESS, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let oa = t.unnamed();
    assert_eq!(t.open_sync(Sysno::NtOpenTimer, timer::ALL_ACCESS, oa).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    // All three handles are one timer: set through one, fired, waited on
    // through another, cancelled through the third.
    assert_eq!(t.set_timer(same, relative(1)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(1, 0, 0));
    assert_eq!(t.poll(opened), NtStatus(0));
    assert_eq!(t.b.cancel_timer(h), Ok(true));
    // The name goes with the last handle.
    for x in [h, same, opened] {
        assert_eq!(t.close(x), NtStatus::SUCCESS);
    }
    let oa = t.named(name, 0);
    assert_eq!(t.open_sync(Sysno::NtOpenTimer, timer::ALL_ACCESS, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn timer_access_and_handle_checks() {
    let mut t = T::new("timer-access");
    let name = r"\BaseNamedObjects\t";
    let oa = t.named(name, 0);
    let all = ok(t.timer_with(timer::ALL_ACCESS, oa, true));
    let open = |t: &mut T, access: u32| {
        let oa = t.named(name, 0);
        ok(t.open_sync(Sysno::NtOpenTimer, access, oa))
    };
    // TIMER_MODIFY_STATE is needed to set and to cancel; TIMER_QUERY_STATE
    // is not.
    let query = open(&mut t, timer::QUERY_STATE | nt_types::file::access::SYNCHRONIZE);
    assert_eq!(t.set_timer(query, relative(1)), Err(NtStatus::ACCESS_DENIED));
    assert_eq!(t.b.cancel_timer(query), Err(NtStatus::ACCESS_DENIED));
    let modify = open(&mut t, timer::MODIFY_STATE);
    assert_eq!(t.set_timer(modify, relative(1)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.cancel_timer(modify), Ok(false));
    // A wait needs SYNCHRONIZE.
    assert_eq!(t.poll(modify), NtStatus::ACCESS_DENIED);
    assert_eq!(t.poll(query), NtStatus::TIMEOUT);
    // Generic rights map as the event's.
    let write = open(&mut t, nt_types::file::access::GENERIC_WRITE);
    assert_eq!(t.set_timer(write, relative(1)), Ok((false, NtStatus::SUCCESS)));
    let read = open(&mut t, nt_types::file::access::GENERIC_READ);
    assert_eq!(t.set_timer(read, relative(1)), Err(NtStatus::ACCESS_DENIED));
    let dup = |t: &mut T, h: Handle, access: u32| {
        ok(t.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, access as u64, 0, 0])))
    };
    let d = dup(&mut t, all, nt_types::file::access::GENERIC_READ);
    assert_eq!(t.b.cancel_timer(d), Err(NtStatus::ACCESS_DENIED), "duplicate maps generic rights as a timer's");
    let d = dup(&mut t, all, nt_types::file::access::GENERIC_WRITE);
    assert_eq!(t.b.cancel_timer(d), Ok(false));
    // Bad, stale, NULL and pseudo handles; other objects.
    assert_eq!(t.set_timer(Handle(0x7770), relative(1)), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(t.set_timer(Handle::NULL, relative(1)), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(t.b.cancel_timer(Handle::NULL), Err(NtStatus::INVALID_HANDLE));
    for p in [Handle::CURRENT_PROCESS, Handle::CURRENT_THREAD] {
        assert_eq!(t.set_timer(p, relative(1)), Err(NtStatus::OBJECT_TYPE_MISMATCH));
        assert_eq!(t.b.cancel_timer(p), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    }
    let f = t.file();
    assert_eq!(t.set_timer(f, relative(1)), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    let sem = ok(t.semaphore(0, 0, 1));
    assert_eq!(t.b.cancel_timer(sem), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(t.close(d), NtStatus::SUCCESS);
    assert_eq!(t.b.cancel_timer(d), Err(NtStatus::INVALID_HANDLE), "a closed handle is stale");
    // A bad timer type (the decoder's check) creates nothing.
    let c = RawCall::new(Sysno::NtCreateTimer, &[OUT, timer::ALL_ACCESS as u64, 0, 2]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
    // ResumeTimer: the timer is set, the resume ignored (D253).
    let req = SetTimer { resume: true, ..relative(1) };
    assert_eq!(t.set_timer(all, req), Ok((false, NtStatus::TIMER_RESUME_IGNORED)));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + MS), None));
}

#[test]
fn a_timer_apc_goes_to_the_setting_thread_with_the_time_of_the_signal() {
    let mut t = T::new("timer-apc");
    let (_, tid) = t.running_thread();
    let other = ctx(tid);
    let h = t.timer(true);
    let req = SetTimer { routine: 0x1400_1000, context: 77, ..relative(1) };
    assert_eq!(t.set_timer_as(&other, h, req), Ok((false, NtStatus::SUCCESS)));
    let when = 0x0000_0001_2345_6789;
    assert_eq!(t.b.fire_due(MONO + MS, when), fired(1, 1, 0));
    assert_eq!(t.b.next_user_apc(&CTX), None, "not the main thread's");
    assert!(t.b.engine().has_user_apcs(tid));
    assert_eq!(t.alertable_wait_as(&other, h, None), NtStatus::ALERTED, "queued APCs come first (D247)");
    let a = t.b.next_user_apc(&other).expect("the timer's APC");
    assert_eq!((a.routine, a.context, a.argument1, a.argument2), (0x1400_1000, 77, 0x2345_6789, 1));
    assert_eq!(t.b.next_user_apc(&other), None);
    assert_eq!(t.poll(h), NtStatus(0), "and the timer is signalled");
    // No routine, no APC.
    assert_eq!(t.set_timer_as(&other, h, relative(1)), Ok((true, NtStatus::SUCCESS)));
    assert_eq!(t.b.fire_due(MONO + MS, when), fired(1, 0, 0));
    assert!(!t.b.engine().has_user_apcs(tid));
}

#[test]
fn cancel_and_rearm_take_back_a_timer_apc_that_has_not_run() {
    let mut t = T::new("timer-apc-generation");
    let (_, tid) = t.running_thread();
    let other = ctx(tid);
    let h = t.timer(false);
    let with_apc = |n| SetTimer { routine: 0x1400_1000, context: n, ..relative(1) };
    // Fired, then cancelled before the thread waited: the APC goes, the
    // signal stays.
    assert_eq!(t.set_timer_as(&other, h, with_apc(1)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(1, 1, 0));
    assert_eq!(t.b.cancel_timer(h), Ok(true));
    assert!(!t.b.engine().has_user_apcs(tid), "the mark goes with the queue (D247)");
    assert_eq!(t.alertable_wait_as(&other, h, Some(0)), NtStatus(0), "no stale alert; the signal stayed");
    assert_eq!(t.b.next_user_apc(&other), None);
    // Fired, then set again: the old APC goes, the new one comes at the
    // new expiry. Another source's APC is left alone, in order.
    assert_eq!(t.set_timer_as(&other, h, with_apc(2)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(1, 1, 0));
    assert_eq!(t.b.queue_user_apc_to(tid, apc(9)), Ok(()));
    assert_eq!(t.set_timer_as(&other, h, with_apc(3)), Ok((true, NtStatus::SUCCESS)));
    assert!(t.b.engine().has_user_apcs(tid), "APC 9 stays");
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(1, 1, 0));
    assert_eq!(t.next_apc(&other), Some(9));
    assert_eq!(t.b.next_user_apc(&other).map(|a| a.context), Some(3));
    assert_eq!(t.b.next_user_apc(&other), None);
    // A periodic timer whose APC has not run queues no second one.
    let req = SetTimer { period: 1, ..with_apc(4) };
    assert_eq!(t.set_timer_as(&other, h, req), Ok((true, NtStatus::SUCCESS)));
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(1, 1, 0));
    assert_eq!(t.b.fire_due(MONO + 2 * MS, REAL), fired(1, 0, 0), "signalled, its APC still queued");
    assert_eq!(t.b.next_user_apc(&other).map(|a| a.context), Some(4));
    assert_eq!(t.b.next_user_apc(&other), None);
    assert_eq!(t.b.fire_due(MONO + 3 * MS, REAL), fired(1, 1, 0), "delivered: the next expiry queues again");
    assert_eq!(t.b.cancel_timer(h), Ok(true));
    assert_eq!(t.b.next_user_apc(&other), None);
}

#[test]
fn a_timer_whose_apc_thread_ended_is_cancelled_at_expiry() {
    let mut t = T::new("timer-apc-exit");
    let (_, tid) = t.running_thread();
    let h = t.timer(true);
    let req = SetTimer { routine: 0x1400_1000, context: 1, period: 1, ..relative(1) };
    assert_eq!(t.set_timer_as(&ctx(tid), h, req), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.exit_thread(tid, 0), NtReply::ExitThread { exit_status: 0 });
    // Documented for SetWaitableTimer: cancelled, the state unchanged.
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(0, 0, 1));
    assert_eq!(t.poll(h), NtStatus::TIMEOUT);
    assert_eq!(t.b.timer_deadlines(), (None, None), "the periodic timer is not re-armed");
    // A timer without a routine does not depend on its setter.
    let (_, tid) = t.running_thread();
    assert_eq!(t.set_timer_as(&ctx(tid), h, relative(1)), Ok((false, NtStatus::SUCCESS)));
    assert_eq!(t.exit_thread(tid, 0), NtReply::ExitThread { exit_status: 0 });
    assert_eq!(t.b.fire_due(MONO + MS, REAL), fired(1, 0, 0));
}

// ---- host timer sinks (D254) ----

/// A sink that records its expiries.
fn recorder() -> (Arc<Mutex<Vec<Expiry>>>, Sink) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    (log, Box::new(move |_: &mut NtLayer, e: Expiry| l.lock().unwrap().push(e)))
}

fn sinks(n: u32) -> Fired {
    Fired { sinks: n, ..Fired::default() }
}

#[test]
fn a_host_timer_runs_its_sink_once_per_expiry_on_either_clock() {
    let mut t = T::new("sink-once");
    let (log, sink) = recorder();
    let k = t.b.set_sink_timer(-((5 * MS) as i64), 0, MONO, sink);
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 5 * MS), None), "the NT timers' heaps");
    assert_eq!(t.b.fire_due(MONO + 5 * MS - 1, u64::MAX), sinks(0));
    assert_eq!(t.b.fire_due(MONO + 5 * MS, REAL), sinks(1));
    assert_eq!(*log.lock().unwrap(), [Expiry { key: k, now_real: REAL }]);
    assert_eq!(t.b.timer_deadlines(), (None, None), "one expiry, then gone");
    assert_eq!(t.b.fire_due(u64::MAX, u64::MAX), sinks(0));
    assert!(!t.b.cancel_sink_timer(k), "no longer armed");
    // Absolute: the realtime clock, and a clock step fires it.
    let (log, sink) = recorder();
    let at = REAL + 50 * MS;
    let k = t.b.set_sink_timer(at as i64, 0, MONO, sink);
    assert_eq!(t.b.timer_deadlines(), (None, Some(at)));
    assert_eq!(t.b.fire_due(u64::MAX, at - 1), sinks(0));
    assert_eq!(t.b.fire_due(0, at + 1000 * MS), sinks(1));
    assert_eq!(*log.lock().unwrap(), [Expiry { key: k, now_real: at + 1000 * MS }]);
    // A due time in the past runs at the next pass.
    let (log, sink) = recorder();
    t.b.set_sink_timer(1, 0, MONO, sink);
    assert_eq!(t.b.timer_deadlines(), (None, Some(1)));
    assert_eq!(t.b.fire_due(MONO, REAL), sinks(1));
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[test]
fn an_overdue_periodic_host_timer_runs_once_and_rearms_on_its_period() {
    let mut t = T::new("sink-periodic");
    let (log, sink) = recorder();
    let k = t.b.set_sink_timer(-((10 * MS) as i64), 5, MONO, sink);
    // On time: once, and the next expiry one period later.
    assert_eq!(t.b.fire_due(MONO + 10 * MS, REAL), sinks(1));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 15 * MS), None));
    // Overdue by four periods and 3 ms: once, not five times; the next
    // expiry is the period boundary after now (D253's rule).
    assert_eq!(t.b.fire_due(MONO + 38 * MS, REAL), sinks(1));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 40 * MS), None));
    assert_eq!(t.b.fire_due(MONO + 39 * MS, REAL), sinks(0));
    assert_eq!(log.lock().unwrap().len(), 2);
    // An absolute first due time: later expiries are monotonic (D253).
    assert!(t.b.cancel_sink_timer(k));
    assert_eq!(t.b.fire_due(u64::MAX, u64::MAX), sinks(0), "cancelled: never again");
    let (log, sink) = recorder();
    t.b.set_sink_timer((REAL + MS) as i64, 5, MONO, sink);
    assert_eq!(t.b.fire_due(MONO, REAL + MS), sinks(1));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 5 * MS), None));
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[test]
fn a_cancelled_host_timer_never_runs_and_keys_are_never_reused() {
    let mut t = T::new("sink-cancel");
    let (log, sink) = recorder();
    let k = t.b.set_sink_timer(-((5 * MS) as i64), 0, MONO, sink);
    assert!(t.b.cancel_sink_timer(k));
    assert!(!t.b.cancel_sink_timer(k));
    assert_eq!(t.b.timer_deadlines(), (None, None), "the stale entry is dropped");
    assert_eq!(t.b.fire_due(u64::MAX, u64::MAX), sinks(0));
    assert!(log.lock().unwrap().is_empty());
    // A new timer at the same due time has a new key; the old key cancels
    // nothing of it.
    let (log, sink) = recorder();
    let k2 = t.b.set_sink_timer(-((5 * MS) as i64), 0, MONO, sink);
    assert_ne!(k, k2);
    assert!(!t.b.cancel_sink_timer(k));
    assert_eq!(t.b.fire_due(MONO + 5 * MS, REAL), sinks(1));
    assert_eq!(log.lock().unwrap()[0].key, k2);
    // A periodic sink that cancels itself runs once.
    let runs = Arc::new(Mutex::new(0));
    let r = runs.clone();
    let k3 = t.b.set_sink_timer(
        -(MS as i64),
        1,
        MONO,
        Box::new(move |nt: &mut NtLayer, e: Expiry| {
            *r.lock().unwrap() += 1;
            assert!(nt.cancel_sink_timer(e.key), "armed while it runs");
        }),
    );
    assert_eq!(t.b.fire_due(MONO + MS, REAL), sinks(1));
    assert_eq!(t.b.fire_due(u64::MAX, u64::MAX), sinks(0));
    assert_eq!(*runs.lock().unwrap(), 1);
    assert!(!t.b.cancel_sink_timer(k3));
}

#[test]
fn host_timers_and_nt_timers_share_the_heaps_and_a_sink_can_post() {
    let mut t = T::new("sink-shared");
    let (_, tid) = t.running_thread();
    let h = t.timer(true);
    assert_eq!(t.set_timer(h, relative(3)), Ok((false, NtStatus::SUCCESS)));
    // A sink posts to a thread, as a window timer or a winmm event will:
    // here a user APC, delivered by that thread, not by the scheduler.
    t.b.set_sink_timer(
        -((2 * MS) as i64),
        0,
        MONO,
        Box::new(move |nt: &mut NtLayer, e: Expiry| {
            let apc = UserApc { routine: 0x1400_1000, context: 42, argument1: e.now_real, argument2: 0 };
            assert_eq!(nt.queue_user_apc_to(tid, apc), Ok(()));
        }),
    );
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 2 * MS), None), "the earliest of both kinds");
    assert_eq!(t.b.fire_due(MONO + 2 * MS, REAL), sinks(1));
    assert!(t.b.engine().has_user_apcs(tid));
    assert_eq!(t.b.next_user_apc(&ctx(tid)).map(|a| (a.context, a.argument1)), Some((42, REAL)));
    assert_eq!(t.b.timer_deadlines(), (Some(MONO + 3 * MS), None));
    assert_eq!(t.b.fire_due(MONO + 3 * MS, REAL), fired(1, 0, 0));
    assert_eq!(t.poll(h), NtStatus(0));
}
