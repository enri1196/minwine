//! M11 (D978): keyed events through the decoder over mock guest memory, as
//! native run 50316184658 of `m11_keyedevent_probe` shows them on Windows
//! 26100: the order of the argument checks, the NULL handle, access,
//! pairing in both orders, timeouts that leave nothing behind, alerts and
//! named keyed events.

use std::thread::sleep;
use std::time::Duration;

use nt_types::abi::UnicodeString;
use nt_types::sync::{OBJ_OPENIF, event, keyed_event as ke};

use super::*;

const TIME: u64 = BUF + 0xA000; // a LARGE_INTEGER timeout
const QBUF: u64 = BUF + 0xB000; // NtQueryObject's buffer
/// The probe's bad timeout pointer, -10000: unmapped.
const BAD_PTR: u64 = -10000i64 as u64;
const LIMITS: Limits = Limits { max_io_len: 0x1_0000, max_info_len: 64 };

fn ctx(tid: u32) -> CallCtx {
    CallCtx { pid: CTX.pid, tid }
}

impl T {
    fn ke_create(&mut self, access: u32, oa: u64, flags: u32) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(RawCall::new(Sysno::NtCreateKeyedEvent, &[OUT, access as u64, oa, flags as u64]));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn ke(&mut self) -> Handle {
        let (s, h) = self.ke_create(ke::ALL_ACCESS, 0, 0);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }

    fn ke_open(&mut self, access: u32, oa: u64) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(RawCall::new(Sysno::NtOpenKeyedEvent, &[OUT, access as u64, oa]));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// The timeout pointer for `t`: NULL for forever.
    fn ke_time(&self, t: Option<i64>) -> u64 {
        match t {
            Some(v) => {
                self.m.write_u64(TIME, v as u64).unwrap();
                TIME
            }
            None => 0,
        }
    }

    fn ke_raw(&self, release: bool, h: Handle, key: u64, alertable: bool, t: u64) -> RawCall {
        let nr = if release { Sysno::NtReleaseKeyedEvent } else { Sysno::NtWaitForKeyedEvent };
        RawCall::new(nr, &[h.0, key, alertable as u64, t])
    }

    fn wait_key(&mut self, h: Handle, key: u64, t: Option<i64>) -> NtStatus {
        let t = self.ke_time(t);
        self.call(self.ke_raw(false, h, key, false, t))
    }

    fn release_key(&mut self, h: Handle, key: u64, t: Option<i64>) -> NtStatus {
        let t = self.ke_time(t);
        self.call(self.ke_raw(true, h, key, false, t))
    }

    /// A wait or release from thread `c` that must block: run on its own
    /// thread, still blocked after a while.
    fn ke_blocked(&mut self, c: &CallCtx, call: RawCall) -> std::thread::JoinHandle<Unblocked> {
        let req = nt_abi::decode(&call, &self.m, &LIMITS).unwrap();
        let Handled::Block(b) = self.b.dispatch(c, req) else { panic!("the call must block") };
        let j = std::thread::spawn(move || b.run());
        sleep(Duration::from_millis(20));
        assert!(!j.is_finished(), "still blocked");
        j
    }

    /// The type name `NtQueryObject(ObjectTypeInformation)` gives.
    fn ke_type_name(&mut self, h: Handle) -> String {
        let s = self.call(RawCall::new(Sysno::NtQueryObject, &[h.0, 2, QBUF, 0x1000, 0]));
        assert_eq!(s, NtStatus::SUCCESS);
        let u = self.m.read_pod(GuestPtr::<UnicodeString>::new(QBUF)).unwrap();
        let bytes = self.m.read_vec(u.buffer.addr(), usize::from(u.length)).unwrap();
        String::from_utf16_lossy(&bytes.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    }

    /// OBJECT_ATTRIBUTES at OA naming `name` case-insensitively, plus
    /// `extra` attributes.
    fn ke_named(&self, name: &str, extra: u32) -> u64 {
        self.set_name(0, name);
        let oa = GuestPtr::<ObjectAttributes>::new(OA);
        let attributes = nt_types::file::OBJ_CASE_INSENSITIVE | extra;
        self.m.write_pod(field!(oa, ObjectAttributes.attributes), &attributes).unwrap();
        OA
    }
}

fn reply(j: std::thread::JoinHandle<Unblocked>) -> NtStatus {
    match j.join().unwrap() {
        Unblocked::Reply(NtReply::Status(s)) => s,
        other => panic!("a status, got {other:?}"),
    }
}

#[test]
fn the_key_is_checked_first_then_the_timeout_then_the_handle() {
    let mut t = T::new("keyed-order");
    let zero = t.ke_time(Some(0));
    let cur = Handle::CURRENT_PROCESS;
    // The packer's three calls (`ke.wait.cur.*`).
    assert_eq!(t.call(t.ke_raw(false, cur, 0, false, zero)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(t.ke_raw(false, cur, 1, false, 0)), NtStatus::INVALID_PARAMETER_1);
    assert_eq!(t.call(t.ke_raw(false, cur, 0, false, BAD_PTR)), NtStatus::ACCESS_VIOLATION);
    // Each argument bad on its own and in pairs.
    assert_eq!(t.call(t.ke_raw(false, cur, 1, false, BAD_PTR)), NtStatus::INVALID_PARAMETER_1);
    assert_eq!(t.call(t.ke_raw(false, cur, 2, false, zero)), NtStatus::OBJECT_TYPE_MISMATCH, "bit 1 is fine");
    assert_eq!(t.call(t.ke_raw(false, cur, 1, false, zero)), NtStatus::INVALID_PARAMETER_1);
    let bad = Handle(0x1234);
    assert_eq!(t.call(t.ke_raw(false, bad, 0, false, zero)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(t.ke_raw(false, bad, 1, false, zero)), NtStatus::INVALID_PARAMETER_1);
    assert_eq!(t.call(t.ke_raw(false, bad, 0, false, BAD_PTR)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(t.ke_raw(true, cur, 0, false, zero)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(t.ke_raw(true, cur, 1, false, zero)), NtStatus::INVALID_PARAMETER_1);
    assert_eq!(t.call(t.ke_raw(true, cur, 0, false, BAD_PTR)), NtStatus::ACCESS_VIOLATION);
    // Another type: an event, the current thread.
    t.m.write_u64(OUT, 0).unwrap();
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, 0, 0]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    let ev = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.wait_key(ev, 0, Some(0)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.release_key(ev, 0, Some(0)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.wait_key(Handle::CURRENT_THREAD, 0, Some(0)), NtStatus::OBJECT_TYPE_MISMATCH);
    // A stale handle.
    let k = t.ke();
    assert_eq!(t.close(k), NtStatus::SUCCESS);
    assert_eq!(t.wait_key(k, 0, Some(0)), NtStatus::INVALID_HANDLE);
    // A misaligned timeout pointer; a wrong argument count.
    assert_eq!(t.call(t.ke_raw(false, Handle::NULL, 0, false, TIME + 2)), NtStatus::DATATYPE_MISALIGNMENT);
    let mut c = t.ke_raw(false, Handle::NULL, 0, false, zero);
    c.argc = 3;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
}

#[test]
fn a_null_handle_is_the_system_keyed_event() {
    let mut t = T::new("keyed-null");
    assert_eq!(t.wait_key(Handle::NULL, 0, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.wait_key(Handle::NULL, 1, Some(0)), NtStatus::INVALID_PARAMETER_1);
    assert_eq!(t.release_key(Handle::NULL, 0, Some(0)), NtStatus::TIMEOUT);
    // Its name opens it with wait and wake only.
    let oa = t.ke_named(ke::SYSTEM_NAME, 0);
    assert_eq!(t.ke_open(0x1F_0003, oa).0, NtStatus::ACCESS_DENIED);
    let (s, sys) = t.ke_open(ke::WAIT | ke::WAKE, oa);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.ke_type_name(sys), "KeyedEvent");
    // The named handle and NULL are the same object.
    let other = ctx(16);
    let j = t.ke_blocked(&other, t.ke_raw(false, Handle::NULL, 0x40, false, 0));
    assert_eq!(t.release_key(sys, 0x40, None), NtStatus::SUCCESS);
    assert_eq!(reply(j), NtStatus::SUCCESS);
    assert_eq!(t.b.keyed_system.queued(), 0);
    // NULL attributes, a NULL handle pointer, another name.
    assert_eq!(t.ke_open(ke::ALL_ACCESS, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(RawCall::new(Sysno::NtOpenKeyedEvent, &[0, 3, oa])), NtStatus::ACCESS_VIOLATION);
    let oa = t.ke_named(r"\BaseNamedObjects\nothing", 0);
    assert_eq!(t.ke_open(ke::ALL_ACCESS, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn create_checks_flags_and_the_handle_pointer() {
    let mut t = T::new("keyed-create");
    let (s, h) = t.ke_create(ke::ALL_ACCESS, 0, 1);
    assert_eq!((s, h), (NtStatus::INVALID_PARAMETER_4, Handle::NULL));
    let c = RawCall::new(Sysno::NtCreateKeyedEvent, &[0, ke::ALL_ACCESS as u64, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtCreateKeyedEvent, &[OUT + 4, ke::ALL_ACCESS as u64, 0, 0]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    // Unmapped attributes.
    let c = RawCall::new(Sysno::NtCreateKeyedEvent, &[OUT, ke::ALL_ACCESS as u64, RO, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let k = t.ke();
    assert_eq!(t.ke_type_name(k), "KeyedEvent");
    // A keyed event is not waitable.
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[k.0, 0, 0]);
    assert_ne!(t.call(c), NtStatus::SUCCESS);
}

#[test]
fn an_unpaired_wait_or_release_times_out_and_leaves_nothing() {
    let mut t = T::new("keyed-timeout");
    let k = t.ke();
    assert_eq!(t.wait_key(k, 0, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.wait_key(k, 0, Some(-500_000)), NtStatus::TIMEOUT);
    assert_eq!(t.release_key(k, 0, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.release_key(k, 0, Some(-500_000)), NtStatus::TIMEOUT);
    assert_eq!(t.wait_key(k, 1, Some(0)), NtStatus::INVALID_PARAMETER_1);
    assert_eq!(t.release_key(k, 1, Some(0)), NtStatus::INVALID_PARAMETER_1);
    let Object::KeyedEvent(obj) = t.b.handles.get(k).unwrap().object.clone() else { panic!() };
    assert_eq!(obj.queued(), 0, "timed-out parties leave the queue");
    // A release that timed out is gone: a later wait times out too.
    assert_eq!(t.release_key(k, 0x80, Some(-300_000)), NtStatus::TIMEOUT);
    assert_eq!(t.wait_key(k, 0x80, Some(-500_000)), NtStatus::TIMEOUT);
    assert_eq!(obj.queued(), 0);
}

#[test]
fn a_release_wakes_a_waiter_on_the_same_key_in_either_order() {
    let mut t = T::new("keyed-pair");
    let k = t.ke();
    let other = ctx(16);
    // A waiter first, then the release: both succeed.
    let j = t.ke_blocked(&other, t.ke_raw(false, k, 0x40, false, 0));
    assert_eq!(t.release_key(k, 0x48, Some(0)), NtStatus::TIMEOUT, "another key");
    assert_eq!(t.release_key(k, 0x40, None), NtStatus::SUCCESS);
    assert_eq!(reply(j), NtStatus::SUCCESS);
    // A release first, then the wait.
    let j = t.ke_blocked(&other, t.ke_raw(true, k, 0x80, false, 0));
    assert_eq!(t.wait_key(k, 0x80, Some(0)), NtStatus::SUCCESS);
    assert_eq!(reply(j), NtStatus::SUCCESS);
    // Two waiters, first in first out.
    let a = t.ke_blocked(&ctx(16), t.ke_raw(false, k, 0x100, false, 0));
    let b = t.ke_blocked(&ctx(20), t.ke_raw(false, k, 0x100, false, 0));
    assert_eq!(t.release_key(k, 0x100, None), NtStatus::SUCCESS);
    sleep(Duration::from_millis(20));
    assert!(a.is_finished() && !b.is_finished());
    assert_eq!(t.release_key(k, 0x100, None), NtStatus::SUCCESS);
    assert_eq!((reply(a), reply(b)), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    // Two waits pair with nothing.
    let j = t.ke_blocked(&other, t.ke_raw(false, k, 0x200, false, 0));
    assert_eq!(t.wait_key(k, 0x200, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.release_key(k, 0x200, Some(0)), NtStatus::SUCCESS);
    assert_eq!(reply(j), NtStatus::SUCCESS);
}

#[test]
fn wait_needs_wait_access_and_release_wake_access() {
    let mut t = T::new("keyed-access");
    let k = t.ke();
    let dup = |t: &mut T, access: u32| {
        t.m.write_u64(OUT, 0).unwrap();
        let c = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, k.0, u64::MAX, OUT, access as u64, 0, 0]);
        assert_eq!(t.call(c), NtStatus::SUCCESS);
        Handle(t.m.read_u64(OUT).unwrap())
    };
    let (w, r) = (dup(&mut t, ke::WAIT), dup(&mut t, ke::WAKE));
    assert_eq!(t.release_key(w, 0, Some(0)), NtStatus::ACCESS_DENIED);
    assert_eq!(t.wait_key(w, 0, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.wait_key(r, 0, Some(0)), NtStatus::ACCESS_DENIED);
    assert_eq!(t.release_key(r, 0, Some(0)), NtStatus::TIMEOUT);
    // Generic rights map onto wait and wake.
    let (s, g) = t.ke_create(acc::GENERIC_READ, 0, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.wait_key(g, 0, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.release_key(g, 0, Some(0)), NtStatus::ACCESS_DENIED);
}

#[test]
fn an_alert_ends_an_alertable_keyed_wait_and_it_leaves_the_queue() {
    let mut t = T::new("keyed-alert");
    let k = t.ke();
    let (h, tid) = match t.b.register_thread(nt_types::sync::thread::ALL_ACCESS, 0, 0, 0x1234) {
        Ok(r) => (r.handle, r.tid),
        Err(s) => panic!("{s:?}"),
    };
    assert_eq!(t.b.handle(&ctx(tid), NtRequest::ThreadStart { teb: 0x7000 }), NtReply::Status(NtStatus::SUCCESS));
    let j = t.ke_blocked(&ctx(tid), t.ke_raw(false, k, 0x40, true, 0));
    assert_eq!(t.call(RawCall::new(Sysno::NtAlertThread, &[h.0])), NtStatus::SUCCESS);
    assert_eq!(reply(j), NtStatus::ALERTED);
    assert!(t.b.take_thread_alert(&ctx(tid)));
    let Object::KeyedEvent(obj) = t.b.handles.get(k).unwrap().object.clone() else { panic!() };
    assert_eq!(obj.queued(), 0);
    assert_eq!(t.release_key(k, 0x40, Some(0)), NtStatus::TIMEOUT, "nothing left to wake");
    // A non-alertable one goes on.
    let j = t.ke_blocked(&ctx(tid), t.ke_raw(false, k, 0x40, false, 0));
    assert_eq!(t.call(RawCall::new(Sysno::NtAlertThread, &[h.0])), NtStatus::SUCCESS);
    sleep(Duration::from_millis(20));
    assert!(!j.is_finished());
    assert_eq!(t.release_key(k, 0x40, None), NtStatus::SUCCESS);
    assert_eq!(reply(j), NtStatus::SUCCESS);
}

#[test]
fn named_keyed_events_share_the_namespace() {
    let mut t = T::new("keyed-named");
    let oa = t.ke_named(r"\BaseNamedObjects\ke", 0);
    let (s, a) = t.ke_create(ke::ALL_ACCESS, oa, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.ke_create(ke::ALL_ACCESS, oa, 0).0, NtStatus::OBJECT_NAME_COLLISION);
    let oa = t.ke_named(r"\BaseNamedObjects\ke", OBJ_OPENIF);
    assert_eq!(t.ke_create(ke::ALL_ACCESS, oa, 0).0, NtStatus::OBJECT_NAME_EXISTS);
    let (s, b) = t.ke_open(ke::ALL_ACCESS, oa);
    assert_eq!(s, NtStatus::SUCCESS);
    let j = t.ke_blocked(&ctx(16), t.ke_raw(false, a, 0x40, false, 0));
    assert_eq!(t.release_key(b, 0x40, None), NtStatus::SUCCESS);
    assert_eq!(reply(j), NtStatus::SUCCESS);
    // An event's name is another type.
    let oa = t.ke_named(r"\BaseNamedObjects\ev", 0);
    t.m.write_u64(OUT, 0).unwrap();
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, oa, 0, 0]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.ke_open(ke::ALL_ACCESS, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let oa = t.ke_named(r"\BaseNamedObjects\ev", OBJ_OPENIF);
    assert_eq!(t.ke_create(ke::ALL_ACCESS, oa, 0).0, NtStatus::OBJECT_TYPE_MISMATCH);
}
