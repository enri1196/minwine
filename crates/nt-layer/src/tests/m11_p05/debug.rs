//! Debug objects (D1326) with a debuggee that is a socket of this test.

use super::*;
use crate::debug::wire::{Connection, Message, op};
use nt_types::debug::{self as dbg, WaitStateChange, state};

const PID: u32 = 0x5000;
/// No process of the host has it: the debuggee counts as gone.
const NO_HOST_PID: u64 = i32::MAX as u64;
const READ_CONTROL: u64 = 0x2_0000;

impl T {
    fn debug_object(&mut self, access: u64, flags: u64) -> u64 {
        self.new_handle(Sysno::NtCreateDebugObject, &[OUT, access, 0, flags])
    }

    /// A debuggee of `h` that has come: its end, and whether it is to end with
    /// its debugger.
    fn debuggee(&mut self, h: u64) -> (Connection, bool) {
        let (object, place) = self.b.debugger(Handle(h)).unwrap();
        let c = Connection::to(&place).unwrap();
        c.send(&Message::new(op::HELLO, 8, &[u64::from(PID), NO_HOST_PID, place.nonce])).unwrap();
        let w = c.receive().unwrap();
        assert_eq!(w.op, op::WELCOME);
        assert!(object.wait_for(PID));
        (c, w.args[0] != 0)
    }

    /// `NtWaitForDebugEvent` for `ms` milliseconds.
    fn debug_event(&mut self, h: u64, ms: i64) -> (NtStatus, WaitStateChange) {
        self.poke(LEN, &(-ms * 10_000).to_le_bytes());
        let s = self.nt(Sysno::NtWaitForDebugEvent, &[h, 0, LEN, INFO]);
        (s, self.m.read_pod(GuestPtr::new(INFO)).unwrap())
    }

    fn debug_continue(&mut self, h: u64, pid: u32, tid: u32, status: NtStatus) -> NtStatus {
        self.poke(IN, &[u64::from(pid).to_le_bytes(), u64::from(tid).to_le_bytes()].concat());
        self.nt(Sysno::NtDebugContinue, &[h, IN, status.to_raw().into()])
    }
}

const LONG: i64 = 10_000;

#[test]
fn a_debuggee_s_events_come_one_after_another() {
    let mut t = T::new("p18-events");
    let h = t.debug_object(dbg::ALL_ACCESS.into(), 1);
    assert_eq!(t.debug_event(h, 0).0, NtStatus::TIMEOUT);
    let (c, kill) = t.debuggee(h);
    assert!(kill);
    c.send(&Message::event(state::UNLOAD_DLL, 8, &[0x1000])).unwrap();
    c.send(&Message::event(state::EXIT_THREAD, 12, &[7])).unwrap();
    let (s, e) = t.debug_event(h, LONG);
    assert_eq!((s, e.new_state, e.process_id, e.thread_id), (NtStatus::SUCCESS, state::UNLOAD_DLL, PID.into(), 8));
    assert_eq!(e.info[0], 0x1000);
    // The next one waits for that one to be continued.
    assert_eq!(t.debug_event(h, 20).0, NtStatus::TIMEOUT);
    for (pid, tid, status) in [
        (PID, 12, NtStatus::DBG_CONTINUE),
        (PID + 4, 8, NtStatus::DBG_CONTINUE),
        (PID, 8, NtStatus::SUCCESS),
        (PID, 8, NtStatus::ACCESS_DENIED),
    ] {
        assert_eq!(t.debug_continue(h, pid, tid, status), NtStatus::INVALID_PARAMETER, "{pid} {tid} {status:?}");
    }
    assert_eq!(t.debug_continue(h, PID, 8, NtStatus::DBG_EXCEPTION_NOT_HANDLED), NtStatus::SUCCESS);
    let m = c.receive().unwrap();
    assert_eq!((m.op, m.tid, m.args[0]), (op::CONTINUE, 8, NtStatus::DBG_EXCEPTION_NOT_HANDLED.to_raw().into()));
    assert_eq!(t.debug_continue(h, PID, 8, NtStatus::DBG_CONTINUE), NtStatus::INVALID_PARAMETER);
    let (s, e) = t.debug_event(h, LONG);
    assert_eq!((s, e.new_state, e.thread_id, e.info[0]), (NtStatus::SUCCESS, state::EXIT_THREAD, 12, 7));
    assert_eq!(t.debug_continue(h, PID, 12, NtStatus::DBG_CONTINUE), NtStatus::SUCCESS);
    assert_eq!(c.receive().unwrap().tid, 12);

    // Its thread goes on after the two that name an end, too (native run
    // 52106714478, D1417). An event is pending until it is continued.
    for (tid, status) in [(16, NtStatus::DBG_TERMINATE_THREAD), (20, NtStatus::DBG_TERMINATE_PROCESS)] {
        assert!(!t.b.event_pending(PID));
        c.send(&Message::event(state::UNLOAD_DLL, tid, &[0x1000])).unwrap();
        assert_eq!(t.debug_event(h, LONG).0, NtStatus::SUCCESS);
        assert!(t.b.event_pending(PID));
        assert_eq!(t.debug_continue(h, PID, tid, status), NtStatus::SUCCESS);
        let m = c.receive().unwrap();
        assert_eq!((m.op, m.tid, m.args[0]), (op::CONTINUE, tid, NtStatus::DBG_CONTINUE.to_raw().into()));
    }

    // The flag goes to those there are, and the object's end is theirs too.
    t.put_words(IN, &[0]);
    assert_eq!(t.nt(Sysno::NtSetInformationDebugObject, &[h, 1, IN, 4, 0]), NtStatus::SUCCESS);
    let m = c.receive().unwrap();
    assert_eq!((m.op, m.args[0]), (op::KILL_ON_CLOSE, 0));
    assert_eq!(t.nt(Sysno::NtClose, &[h]), NtStatus::SUCCESS);
    assert_eq!(c.receive(), None);
}

/// One that is killed cannot say so: its end is an event all the same, if its
/// creation was one.
#[test]
fn a_debuggee_that_is_gone_has_ended() {
    let mut t = T::new("p18-gone");
    let h = t.debug_object(dbg::ALL_ACCESS.into(), 0);
    let (c, kill) = t.debuggee(h);
    assert!(!kill);
    c.send(&Message::event(state::CREATE_PROCESS, 8, &[0x40_0000, 0x40_1000, 0, 0x7000, 0])).unwrap();
    drop(c);
    let (s, e) = t.debug_event(h, LONG);
    assert_eq!(
        (s, e.new_state, e.info[4], e.info[7]),
        (NtStatus::SUCCESS, state::CREATE_PROCESS, 0x40_0000, 0x40_1000)
    );
    assert_eq!(t.debug_continue(h, PID, 8, NtStatus::DBG_CONTINUE), NtStatus::SUCCESS);
    let (s, e) = t.debug_event(h, LONG);
    assert_eq!((s, e.new_state, e.thread_id), (NtStatus::SUCCESS, state::EXIT_PROCESS, 8));
    assert_eq!(t.debug_continue(h, PID, 8, NtStatus::DBG_CONTINUE), NtStatus::SUCCESS);
    // And one that never was is no event.
    let (c, _) = t.debuggee(h);
    drop(c);
    assert_eq!(t.debug_event(h, 50).0, NtStatus::TIMEOUT);
}

/// A process that does not know the number of the place is turned away.
#[test]
fn a_stranger_is_no_debuggee() {
    let mut t = T::new("p18-stranger");
    let h = t.debug_object(dbg::ALL_ACCESS.into(), 0);
    let (_, place) = t.b.debugger(Handle(h)).unwrap();
    let c = Connection::to(&place).unwrap();
    c.send(&Message::new(op::HELLO, 8, &[u64::from(PID), NO_HOST_PID, place.nonce ^ 1])).unwrap();
    assert_eq!(c.receive(), None);
}

#[test]
fn debug_calls_check_their_handles() {
    let mut t = T::new("p18-handles");
    let e = t.an_event();
    let blind = t.debug_object(READ_CONTROL, 0);
    let bad = [
        (0, NtStatus::INVALID_HANDLE),
        (STALE, NtStatus::INVALID_HANDLE),
        (ME, NtStatus::OBJECT_TYPE_MISMATCH),
        (e, NtStatus::OBJECT_TYPE_MISMATCH),
        (blind, NtStatus::ACCESS_DENIED),
    ];
    t.put_words(IN + 0x100, &[1]);
    for (h, want) in bad {
        assert_eq!(t.debug_event(h, 0).0, want, "{h:x}");
        assert_eq!(t.debug_continue(h, PID, 8, NtStatus::DBG_CONTINUE), want, "{h:x}");
        assert_eq!(t.nt(Sysno::NtSetInformationDebugObject, &[h, 1, IN + 0x100, 4, 0]), want, "{h:x}");
        assert_eq!(t.b.debugger(Handle(h)).err(), Some(want), "{h:x}");
    }
    let h = t.debug_object(dbg::ALL_ACCESS.into(), 0);
    for nr in [Sysno::NtDebugActiveProcess, Sysno::NtRemoveProcessDebug] {
        assert_eq!(t.nt(nr, &[STALE, h]), NtStatus::INVALID_HANDLE);
        assert_eq!(t.nt(nr, &[e, h]), NtStatus::OBJECT_TYPE_MISMATCH);
    }
    assert_eq!(t.nt(Sysno::NtDebugActiveProcess, &[ME, h]), NtStatus::ACCESS_DENIED);
    assert_eq!(t.nt(Sysno::NtRemoveProcessDebug, &[ME, h]), NtStatus::PORT_NOT_SET);
    let oa = t.oa_under(0, "named", 0);
    assert_eq!(t.nt(Sysno::NtCreateDebugObject, &[OUT, 0, oa, 0]), NtStatus::NOT_SUPPORTED);
}
