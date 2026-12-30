//! M6 handler tests: events, mutexes, semaphores, the named-object
//! namespace, waits, threads and process exit with threads running. As in
//! the M3 and M4 tests, calls go through the real decoder and copy-out over
//! mock memory, and every handler has malicious-argument cases. Calls that
//! block are dispatched and run on a helper thread, as the gateways do.

use std::thread::sleep;
use std::time::Duration;

use nt_types::abi::{
    ClientId, EventBasicInformation, KernelUserTimes, MutantBasicInformation, MutantOwnerInformation, Plain,
    SemaphoreBasicInformation, ThreadBasicInformation, UnicodeString,
};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::sync::thread as th;
use nt_types::sync::{OBJ_OPENIF, event, mutant, semaphore};

use super::*;

// Scratch in the 64 KiB data buffer.
const TIME: u64 = BUF + 0x100; // a LARGE_INTEGER timeout
const PREV: u64 = BUF + 0x200; // previous counts and states
const LIST: u64 = BUF + 0x300; // handle arrays, up to 64
const QBUF: u64 = BUF + 0x800; // query and set buffers
const CID: u64 = BUF + 0x900; // a CLIENT_ID

const LIMITS: Limits = Limits { max_io_len: 0x1_0000, max_info_len: 64 };

/// A thread of the test process other than the main one.
fn ctx(tid: u32) -> CallCtx {
    CallCtx { pid: CTX.pid, tid }
}

fn ok(r: (NtStatus, Handle)) -> Handle {
    assert_eq!(r.0, NtStatus::SUCCESS);
    r.1
}

impl T {
    /// OBJECT_ATTRIBUTES at OA naming `name`, with `attributes`.
    fn named(&self, name: &str, attributes: u32) -> u64 {
        self.set_name(0, name);
        self.m
            .write_pod(field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.attributes), &attributes)
            .unwrap();
        OA
    }

    /// OBJECT_ATTRIBUTES at OA without a name.
    fn unnamed(&self) -> u64 {
        self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(0, 0)).unwrap();
        OA
    }

    fn handle_out(&mut self, c: RawCall) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(c);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn event_with(&mut self, access: u32, oa: u64, notification: bool, signaled: bool) -> (NtStatus, Handle) {
        let ty = if notification { event::NOTIFICATION } else { event::SYNCHRONIZATION };
        self.handle_out(RawCall::new(Sysno::NtCreateEvent, &[OUT, access as u64, oa, ty as u64, signaled as u64]))
    }

    fn event(&mut self, oa: u64, notification: bool, signaled: bool) -> (NtStatus, Handle) {
        self.event_with(event::ALL_ACCESS, oa, notification, signaled)
    }

    fn mutant(&mut self, oa: u64, owned: bool) -> (NtStatus, Handle) {
        self.handle_out(RawCall::new(Sysno::NtCreateMutant, &[OUT, mutant::ALL_ACCESS as u64, oa, owned as u64]))
    }

    fn semaphore(&mut self, oa: u64, initial: i32, maximum: i32) -> (NtStatus, Handle) {
        let a = [OUT, semaphore::ALL_ACCESS as u64, oa, initial as u32 as u64, maximum as u32 as u64];
        self.handle_out(RawCall::new(Sysno::NtCreateSemaphore, &a))
    }

    fn open_sync(&mut self, nr: Sysno, access: u32, oa: u64) -> (NtStatus, Handle) {
        self.handle_out(RawCall::new(nr, &[OUT, access as u64, oa]))
    }

    /// `NtSetEvent`-style call with a previous-state output.
    fn event_op(&mut self, nr: Sysno, h: Handle) -> (NtStatus, i32) {
        self.m.write_u32(PREV, 0xDEAD).unwrap();
        let s = self.call(RawCall::new(nr, &[h.0, PREV]));
        (s, self.m.read_u32(PREV).unwrap() as i32)
    }

    fn release_mutant_as(&mut self, c: &CallCtx, h: Handle) -> (NtStatus, i32) {
        self.m.write_u32(PREV, 0xDEAD).unwrap();
        let s = self.call_as(c, RawCall::new(Sysno::NtReleaseMutant, &[h.0, PREV]));
        (s, self.m.read_u32(PREV).unwrap() as i32)
    }

    fn release_semaphore(&mut self, h: Handle, count: i32) -> (NtStatus, i32) {
        self.m.write_u32(PREV, 0xDEAD).unwrap();
        let s = self.call(RawCall::new(Sysno::NtReleaseSemaphore, &[h.0, count as u32 as u64, PREV]));
        (s, self.m.read_u32(PREV).unwrap() as i32)
    }

    /// `NtQuery{Event,Mutant,Semaphore}` into QBUF.
    fn query_sync(&mut self, nr: Sysno, h: Handle, class: u32, len: u64) -> NtStatus {
        self.m.write(QBUF, &[0xCC; 16]).unwrap();
        self.call(RawCall::new(nr, &[h.0, class as u64, QBUF, len, 0]))
    }

    /// The `P` a query left at `QBUF`.
    fn qbuf<P: Plain>(&self) -> P {
        self.m.read_pod(GuestPtr::<P>::new(QBUF)).unwrap()
    }

    /// `MutantBasicInformation` at `QBUF`: the count, and the two flags with
    /// the two zero bytes after them as one word.
    fn mutant_basic(&self) -> (i32, u32) {
        let m = self.qbuf::<MutantBasicInformation>();
        (m.current_count, u32::from_le_bytes([m.owned_by_caller, m.abandoned_state, m._pad[0], m._pad[1]]))
    }

    fn event_basic(&self) -> (u32, i32) {
        let e = self.qbuf::<EventBasicInformation>();
        (e.event_type, e.event_state)
    }

    fn tbi(&self) -> ThreadBasicInformation {
        self.qbuf()
    }

    /// The timeout pointer for `t`: NULL for forever.
    fn timeout(&self, t: Option<i64>) -> u64 {
        match t {
            Some(v) => {
                self.m.write_u64(TIME, v as u64).unwrap();
                TIME
            }
            None => 0,
        }
    }

    fn wait_as(&mut self, c: &CallCtx, h: Handle, t: Option<i64>) -> NtStatus {
        let t = self.timeout(t);
        self.call_as(c, RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, t]))
    }

    /// A wait that must not block.
    fn poll(&mut self, h: Handle) -> NtStatus {
        self.wait_as(&CTX, h, Some(0))
    }

    fn wait_many_raw(&mut self, hs: &[Handle], all: bool, t: Option<i64>) -> RawCall {
        for (i, h) in hs.iter().enumerate() {
            self.m.write_pod(GuestPtr::<u64>::new(LIST).add(i), &h.0).unwrap();
        }
        let t = self.timeout(t);
        RawCall::new(Sysno::NtWaitForMultipleObjects, &[hs.len() as u64, LIST, !all as u64, 0, t])
    }

    fn wait_many(&mut self, hs: &[Handle], all: bool, t: Option<i64>) -> NtStatus {
        let c = self.wait_many_raw(hs, all, t);
        self.call(c)
    }

    fn dispatch_as(&mut self, c: &CallCtx, call: RawCall) -> Handled {
        let req = nt_abi::decode(&call, &self.m, &LIMITS).unwrap();
        self.b.dispatch(c, req)
    }

    /// Typed host registration: status, handle and thread id.
    fn create_thread(&mut self, flags: u32) -> (NtStatus, Handle, u32) {
        match self.b.register_thread(th::ALL_ACCESS, 0, flags, 0x1234) {
            Ok(r) => (NtStatus::SUCCESS, r.handle, r.tid),
            Err(s) => (s, Handle::NULL, 0),
        }
    }

    /// A thread that runs: created, and past its start gate.
    fn running_thread(&mut self) -> (Handle, u32) {
        let (s, h, tid) = self.create_thread(0);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!(
            self.b.handle(&ctx(tid), NtRequest::ThreadStart { teb: 0x7000 }),
            NtReply::Status(NtStatus::SUCCESS)
        );
        (h, tid)
    }

    fn exit_thread(&mut self, tid: u32, code: u32) -> NtReply {
        self.b.handle(&ctx(tid), NtRequest::TerminateThread { thread: Handle::CURRENT_THREAD, exit_status: code })
    }

    fn query_thread(&mut self, h: Handle, class: u32, len: u64) -> NtStatus {
        self.m.write(QBUF, &[0xCC; 64]).unwrap();
        self.call(RawCall::new(Sysno::NtQueryInformationThread, &[h.0, class as u64, QBUF, len, PREV]))
    }

    fn set_thread(&mut self, h: Handle, class: u32, data: &[u8]) -> NtStatus {
        self.m.write(QBUF, data).unwrap();
        self.call(RawCall::new(Sysno::NtSetInformationThread, &[h.0, class as u64, QBUF, data.len() as u64]))
    }

    fn open_thread(&mut self, access: u32, pid: u64, tid: u64) -> (NtStatus, Handle) {
        self.m.write_pod(GuestPtr::new(CID), &ClientId { unique_process: pid, unique_thread: tid }).unwrap();
        let oa = self.unnamed();
        self.handle_out(RawCall::new(Sysno::NtOpenThread, &[OUT, access as u64, oa, CID]))
    }

    fn file(&mut self) -> Handle {
        std::fs::write(self._dirs.path("work/f"), b"").unwrap();
        self.open(r"\??\C:\work\f", acc::GENERIC_READ)
    }
}

/// A blocking call run on its own thread: still blocked after a while.
fn spawn_blocked(b: Handled) -> std::thread::JoinHandle<Unblocked> {
    let Handled::Block(b) = b else { panic!("the call must block, got {b:?}") };
    let j = std::thread::spawn(move || b.run());
    sleep(Duration::from_millis(20));
    assert!(!j.is_finished(), "still blocked");
    j
}

// ------------------------------------------------------------ events

#[test]
fn events_set_reset_pulse_and_query() {
    let mut t = T::new("events");
    let n = ok(t.event(0, true, false));
    let s = ok(t.event(0, false, true));
    assert_eq!(t.event_op(Sysno::NtSetEvent, n), (NtStatus::SUCCESS, 0));
    assert_eq!(t.event_op(Sysno::NtSetEvent, n), (NtStatus::SUCCESS, 1));
    assert_eq!(t.poll(n), NtStatus(0), "a notification event stays set");
    assert_eq!(t.poll(n), NtStatus(0));
    assert_eq!(t.event_op(Sysno::NtResetEvent, n), (NtStatus::SUCCESS, 1));
    assert_eq!(t.poll(n), NtStatus::TIMEOUT);
    assert_eq!(t.event_op(Sysno::NtPulseEvent, n), (NtStatus::SUCCESS, 0));
    assert_eq!(t.poll(n), NtStatus::TIMEOUT, "a pulse with no waiter leaves it reset");
    assert_eq!(t.poll(s), NtStatus(0), "a synchronization event is taken by a wait");
    assert_eq!(t.poll(s), NtStatus::TIMEOUT);
    assert_eq!(t.call(RawCall::new(Sysno::NtSetEventBoostPriority, &[s.0])), NtStatus::SUCCESS);
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, s, event::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.event_basic(), (event::SYNCHRONIZATION, 1));
    assert_eq!(t.call(RawCall::new(Sysno::NtClearEvent, &[s.0])), NtStatus::SUCCESS);
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, s, event::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.event_basic().1, 0);
    assert_eq!(t.call(RawCall::new(Sysno::NtSetEvent, &[n.0, 0])), NtStatus::SUCCESS, "no previous state wanted");
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, n, event::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.event_basic(), (event::NOTIFICATION, 1));
}

#[test]
fn event_malicious_arguments() {
    let mut t = T::new("eventbad");
    assert_eq!(t.event(0, true, false).0, NtStatus::SUCCESS);
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, 2, 0]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER, "no such event type");
    let c = RawCall::new(Sysno::NtCreateEvent, &[0, event::ALL_ACCESS as u64, 0, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION, "no handle output");
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT + 4, event::ALL_ACCESS as u64, 0, 0, 0]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, RO, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION, "unmapped attributes");
    let n = ok(t.event(0, true, false));
    assert_eq!(t.call(RawCall::new(Sysno::NtSetEvent, &[n.0, PREV + 2])), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(RawCall::new(Sysno::NtSetEvent, &[n.0, RO])), NtStatus::ACCESS_VIOLATION);
    // Wrong handles and objects.
    let m = ok(t.mutant(0, false));
    let f = t.file();
    for (h, s) in [
        (m, NtStatus::OBJECT_TYPE_MISMATCH),
        (f, NtStatus::OBJECT_TYPE_MISMATCH),
        (Handle::CURRENT_PROCESS, NtStatus::OBJECT_TYPE_MISMATCH),
        (Handle::CURRENT_THREAD, NtStatus::OBJECT_TYPE_MISMATCH),
        (Handle(0x9998), NtStatus::INVALID_HANDLE),
        (Handle::NULL, NtStatus::INVALID_HANDLE),
    ] {
        assert_eq!(t.event_op(Sysno::NtSetEvent, h).0, s, "{h:?}");
        assert_eq!(t.query_sync(Sysno::NtQueryEvent, h, 0, 8), s, "{h:?}");
    }
    // Access: SYNCHRONIZE alone waits but cannot modify or query.
    let w = ok(t.event_with(acc::SYNCHRONIZE, 0, true, true));
    assert_eq!(t.event_op(Sysno::NtSetEvent, w).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, w, 0, 8), NtStatus::ACCESS_DENIED);
    assert_eq!(t.poll(w), NtStatus(0));
    let none = ok(t.event_with(event::MODIFY_STATE, 0, true, true));
    assert_eq!(t.poll(none), NtStatus::ACCESS_DENIED, "waiting needs SYNCHRONIZE");
    let g = ok(t.event_with(acc::GENERIC_WRITE, 0, true, false));
    assert_eq!(t.event_op(Sysno::NtSetEvent, g).0, NtStatus::SUCCESS, "GENERIC_WRITE maps to MODIFY_STATE");
    // Queries.
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, n, 1, 8), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, n, 0, 4), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, n, 0, 9), NtStatus::INFO_LENGTH_MISMATCH);
    let c = RawCall::new(Sysno::NtQueryEvent, &[n.0, 0, QBUF + 2, 8, 0]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    let c = RawCall::new(Sysno::NtQueryEvent, &[n.0, 0, RO, 8, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, n, 0, 8), NtStatus::OBJECT_TYPE_MISMATCH);
}

// ------------------------------------------------------------ mutexes

#[test]
fn mutexes_count_recursion_and_check_the_owner() {
    let mut t = T::new("mutex");
    let m = ok(t.mutant(0, true));
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.mutant_basic(), (0, 1), "count 0, owned by the caller, not abandoned");
    assert_eq!(t.poll(m), NtStatus(0), "the owner acquires again");
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.mutant_basic().0, -1);
    assert_eq!(t.wait_as(&ctx(99), m, Some(0)), NtStatus::TIMEOUT, "another thread cannot");
    assert_eq!(t.release_mutant_as(&ctx(99), m).0, NtStatus::MUTANT_NOT_OWNED);
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::OWNER_INFORMATION, 16), NtStatus::SUCCESS);
    let owner = t.qbuf::<MutantOwnerInformation>().client_id;
    assert_eq!((owner.unique_process, owner.unique_thread), (8, 12), "the owner's CLIENT_ID");
    assert_eq!(t.release_mutant_as(&CTX, m), (NtStatus::SUCCESS, -1));
    assert_eq!(t.release_mutant_as(&CTX, m), (NtStatus::SUCCESS, 0));
    assert_eq!(t.release_mutant_as(&CTX, m).0, NtStatus::MUTANT_NOT_OWNED, "released as often as acquired");
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.mutant_basic(), (1, 0));
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::OWNER_INFORMATION, 16), NtStatus::SUCCESS);
    let owner = t.qbuf::<MutantOwnerInformation>().client_id;
    assert_eq!((owner.unique_process, owner.unique_thread), (0, 0), "no owner");
    assert_eq!(t.wait_as(&ctx(99), m, Some(0)), NtStatus(0));
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.mutant_basic(), (0, 0), "owned, but not by the caller");
    // Malicious.
    let e = ok(t.event(0, true, false));
    assert_eq!(t.release_mutant_as(&CTX, e).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.release_mutant_as(&CTX, Handle(0x9998)).0, NtStatus::INVALID_HANDLE);
    assert_eq!(t.release_mutant_as(&CTX, Handle::CURRENT_THREAD).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let c = RawCall::new(Sysno::NtReleaseMutant, &[m.0, PREV + 1]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::OWNER_INFORMATION, 8), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, 2, 8), NtStatus::INVALID_INFO_CLASS);
}

#[test]
fn an_exiting_thread_abandons_its_mutexes() {
    let mut t = T::new("abandon");
    let m = ok(t.mutant(0, false));
    let (h, tid) = t.running_thread();
    assert_eq!(t.wait_as(&ctx(tid), m, Some(0)), NtStatus(0));
    assert_eq!(t.wait_as(&ctx(tid), m, Some(0)), NtStatus(0), "twice");
    assert_eq!(t.poll(m), NtStatus::TIMEOUT);
    assert_eq!(t.exit_thread(tid, 4), NtReply::ExitThread { exit_status: 4 });
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.mutant_basic(), (1, 0x0100), "free, and abandoned");
    assert_eq!(t.poll(m), NtStatus(0x80), "STATUS_ABANDONED_WAIT_0");
    assert_eq!(t.query_sync(Sysno::NtQueryMutant, m, mutant::BASIC_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.mutant_basic(), (0, 1), "the new owner clears it");
    assert_eq!(t.poll(h), NtStatus(0), "the thread object is signaled");
    // In a wait-any the index rides on the abandoned status.
    let (_, tid2) = t.running_thread();
    let m2 = ok(t.mutant(0, false));
    assert_eq!(t.wait_as(&ctx(tid2), m2, Some(0)), NtStatus(0));
    t.exit_thread(tid2, 0);
    let e = ok(t.event(0, true, false));
    assert_eq!(t.wait_many(&[e, m2], false, Some(0)), NtStatus(0x81));
}

// ------------------------------------------------------------ semaphores

#[test]
fn semaphores_count_up_to_their_maximum() {
    let mut t = T::new("sem");
    let s = ok(t.semaphore(0, 1, 2));
    assert_eq!(t.release_semaphore(s, 1), (NtStatus::SUCCESS, 1));
    assert_eq!(t.release_semaphore(s, 1).0, NtStatus::SEMAPHORE_LIMIT_EXCEEDED);
    assert_eq!(t.query_sync(Sysno::NtQuerySemaphore, s, 0, 8), NtStatus::SUCCESS);
    let sem = t.qbuf::<SemaphoreBasicInformation>();
    assert_eq!((sem.current_count, sem.maximum_count), (2, 2), "a failed release changes nothing");
    assert_eq!(t.poll(s), NtStatus(0));
    assert_eq!(t.poll(s), NtStatus(0));
    assert_eq!(t.poll(s), NtStatus::TIMEOUT);
    assert_eq!(t.release_semaphore(s, 2), (NtStatus::SUCCESS, 0));
    // The extremes.
    let big = ok(t.semaphore(0, 0, i32::MAX));
    assert_eq!(t.release_semaphore(big, i32::MAX), (NtStatus::SUCCESS, 0));
    assert_eq!(t.release_semaphore(big, 1).0, NtStatus::SEMAPHORE_LIMIT_EXCEEDED);
    // Malicious.
    for (initial, max) in [(3, 2), (0, 0), (-1, 1), (0, -5), (i32::MIN, i32::MAX)] {
        assert_eq!(t.semaphore(0, initial, max).0, NtStatus::INVALID_PARAMETER, "{initial}/{max}");
    }
    assert_eq!(t.release_semaphore(s, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.release_semaphore(s, -1).0, NtStatus::INVALID_PARAMETER);
    let e = ok(t.event(0, true, false));
    assert_eq!(t.release_semaphore(e, 1).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.query_sync(Sysno::NtQuerySemaphore, s, 1, 8), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.query_sync(Sysno::NtQuerySemaphore, s, 0, 16), NtStatus::INFO_LENGTH_MISMATCH);
    let a = [OUT, semaphore::QUERY_STATE as u64 | acc::SYNCHRONIZE as u64, 0, 1, 1];
    let q = ok(t.handle_out(RawCall::new(Sysno::NtCreateSemaphore, &a)));
    assert_eq!(t.release_semaphore(q, 1).0, NtStatus::ACCESS_DENIED);
}

// ------------------------------------------------------------ names

#[test]
fn named_objects_live_in_two_flat_directories() {
    let mut t = T::new("names");
    let oa = t.named(r"\BaseNamedObjects\m6", 0);
    let e = ok(t.event(oa, true, false));
    assert_eq!(t.event(oa, true, false).0, NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(t.mutant(oa, false).0, NtStatus::OBJECT_NAME_COLLISION, "without OBJ_OPENIF, any type collides");
    let oa = t.named(r"\BaseNamedObjects\m6", OBJ_OPENIF);
    assert_eq!(t.mutant(oa, false).0, NtStatus::OBJECT_TYPE_MISMATCH, "a name has one type");
    let (s, e2) = t.event(oa, false, true);
    assert_eq!(s, NtStatus::OBJECT_NAME_EXISTS, "opened, and the parameters ignored");
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, e, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.event_basic(), (event::NOTIFICATION, 0));
    assert_eq!(t.event_op(Sysno::NtSetEvent, e2).0, NtStatus::SUCCESS);
    assert_eq!(t.poll(e), NtStatus(0), "both handles reach one object");
    // Opening: case-sensitive unless asked, the directory always not.
    let oa = t.named(r"\BaseNamedObjects\M6", 0);
    assert_eq!(t.open_sync(Sysno::NtOpenEvent, event::ALL_ACCESS, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let oa = t.named(r"\BaseNamedObjects\M6", OBJ_CASE_INSENSITIVE);
    let e3 = ok(t.open_sync(Sysno::NtOpenEvent, event::ALL_ACCESS, oa));
    let oa = t.named(r"\basenamedobjects\m6", 0);
    let e4 = ok(t.open_sync(Sysno::NtOpenEvent, acc::SYNCHRONIZE, oa));
    assert_eq!(t.event_op(Sysno::NtResetEvent, e4).0, NtStatus::ACCESS_DENIED, "the access asked for");
    assert_eq!(t.open_sync(Sysno::NtOpenMutant, mutant::ALL_ACCESS, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // The session's directory is another namespace.
    let oa = t.named(r"\Sessions\1\BaseNamedObjects\m6", 0);
    let m = ok(t.mutant(oa, false));
    assert_eq!(t.open_sync(Sysno::NtOpenMutant, mutant::ALL_ACCESS, oa).0, NtStatus::SUCCESS);
    // The name goes with the last handle.
    for h in [e, e2, e3, e4] {
        assert_eq!(t.close(h), NtStatus::SUCCESS);
    }
    let oa = t.named(r"\BaseNamedObjects\m6", 0);
    assert_eq!(t.open_sync(Sysno::NtOpenEvent, event::ALL_ACCESS, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.event(oa, true, false).0, NtStatus::SUCCESS, "free again");
    assert_eq!(t.close(m), NtStatus::SUCCESS);
    // An empty name is no name.
    let oa = t.named("", 0);
    assert_eq!(t.semaphore(oa, 0, 1).0, NtStatus::SUCCESS);
    assert_eq!(t.semaphore(oa, 0, 1).0, NtStatus::SUCCESS);
}

#[test]
fn bad_object_names() {
    let mut t = T::new("badnames");
    let f = t.file();
    for (name, s) in [
        ("m6", NtStatus::OBJECT_PATH_SYNTAX_BAD),
        (r"\Other\m6", NtStatus::OBJECT_PATH_NOT_FOUND),
        (r"\BaseNamedObjects\a\b", NtStatus::OBJECT_PATH_NOT_FOUND),
        (r"\BaseNamedObjects\", NtStatus::OBJECT_NAME_INVALID),
        (r"\BaseNamedObjects", NtStatus::OBJECT_TYPE_MISMATCH),
        (r"\Sessions\1\BaseNamedObjects", NtStatus::OBJECT_TYPE_MISMATCH),
        (r"\Sessions\2\BaseNamedObjects\m6", NtStatus::OBJECT_PATH_NOT_FOUND),
    ] {
        let oa = t.named(name, 0);
        // A directory is another type to open, and a name taken to create
        // (D1300).
        let taken = s == NtStatus::OBJECT_TYPE_MISMATCH;
        assert_eq!(t.event(oa, true, false).0, if taken { NtStatus::OBJECT_NAME_COLLISION } else { s }, "{name}");
        assert_eq!(t.open_sync(Sysno::NtOpenEvent, event::ALL_ACCESS, oa).0, s, "{name}");
    }
    // No directory objects: a root handle is the wrong type, or no handle.
    t.set_name(f.0, "m6");
    assert_eq!(t.event(OA, true, false).0, NtStatus::OBJECT_TYPE_MISMATCH);
    t.set_name(0x9998, "m6");
    assert_eq!(t.event(OA, true, false).0, NtStatus::INVALID_HANDLE);
    let oa = t.named(r"\BaseNamedObjects\m6", 0x8000_0000);
    assert_eq!(t.event(oa, true, false).0, NtStatus::INVALID_PARAMETER, "invalid attributes");
    let oa = t.unnamed();
    assert_eq!(t.open_sync(Sysno::NtOpenEvent, event::ALL_ACCESS, oa).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    let c = RawCall::new(Sysno::NtOpenEvent, &[OUT, 0, 0]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER, "opening needs attributes");
    assert_eq!(t.b.handles().len(), 4, "no handle leaked");
}

// ------------------------------------------------------------ waits

#[test]
fn waits_on_many_objects() {
    let mut t = T::new("waitmany");
    let unset = ok(t.event(0, true, false));
    let set = ok(t.event(0, true, true));
    let s = ok(t.semaphore(0, 1, 1));
    assert_eq!(t.wait_many(&[unset, s, set], false, Some(0)), NtStatus(1), "the first signaled");
    assert_eq!(t.wait_many(&[unset, s, set], false, Some(0)), NtStatus(2), "the semaphore was taken");
    assert_eq!(t.release_semaphore(s, 1).0, NtStatus::SUCCESS);
    assert_eq!(t.wait_many(&[unset, s], true, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.poll(s), NtStatus(0), "a failed wait-all takes nothing");
    assert_eq!(t.release_semaphore(s, 1).0, NtStatus::SUCCESS);
    assert_eq!(t.wait_many(&[set, s], true, Some(0)), NtStatus(0));
    assert_eq!(t.poll(s), NtStatus::TIMEOUT, "a wait-all takes everything");
    // The process and the current thread never signal while running.
    assert_eq!(t.poll(Handle::CURRENT_PROCESS), NtStatus::TIMEOUT);
    assert_eq!(t.poll(Handle::CURRENT_THREAD), NtStatus::TIMEOUT);
    // A synchronous file object is signaled between operations.
    let f = t.file();
    assert_eq!(t.poll(f), NtStatus(0));
    assert_eq!(t.poll(STD_OUTPUT), NtStatus(0));
    // The most handles, all one object, in a wait-any.
    assert_eq!(t.wait_many(&[set; 64], false, Some(0)), NtStatus(0));
    // Timeouts: relative, and absolute in the past.
    assert_eq!(t.wait_as(&CTX, unset, Some(-100_000)), NtStatus::TIMEOUT);
    assert_eq!(t.wait_as(&CTX, unset, Some(1)), NtStatus::TIMEOUT);
}

#[test]
fn wait_malicious_arguments() {
    let mut t = T::new("waitbad");
    let e = ok(t.event(0, true, true));
    let c = t.wait_many_raw(&[e], false, Some(0));
    let with = |c: &RawCall, i: usize, v: u64| {
        let mut a = c.args;
        a[i] = v;
        RawCall::new(Sysno::NtWaitForMultipleObjects, &a[..5])
    };
    assert_eq!(t.call(with(&c, 0, 0)), NtStatus::INVALID_PARAMETER_1, "no handles");
    assert_eq!(t.call(with(&c, 0, 65)), NtStatus::INVALID_PARAMETER_1, "too many");
    assert_eq!(t.call(with(&c, 0, 1 << 32 | 1)), NtStatus(0), "the count is a ULONG");
    assert_eq!(t.call(with(&c, 2, 2)), NtStatus::INVALID_PARAMETER_3, "no such wait type");
    assert_eq!(t.call(with(&c, 1, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(with(&c, 1, RO)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(with(&c, 4, TIME + 2)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(with(&c, 4, RO)), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, TIME + 4]);
    assert_eq!(t.call(c), NtStatus(0), "ULONG alignment is enough");
    // Duplicates are fine in a wait-any, not in a wait-all, even through
    // another handle to the same object.
    assert_eq!(t.wait_many(&[e, e], false, Some(0)), NtStatus(0));
    assert_eq!(t.wait_many(&[e, e], true, Some(0)), NtStatus::INVALID_PARAMETER_MIX);
    let oa = t.named(r"\BaseNamedObjects\w", 0);
    let a = ok(t.event(oa, true, true));
    let oa = t.named(r"\BaseNamedObjects\w", OBJ_OPENIF);
    let (_, b) = t.event(oa, true, true);
    assert_eq!(t.wait_many(&[a, b], true, Some(0)), NtStatus::INVALID_PARAMETER_MIX);
    // One bad handle fails the whole wait before it starts.
    let s = ok(t.semaphore(0, 1, 1));
    assert_eq!(t.wait_many(&[s, Handle(0x9998)], false, Some(0)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.wait_many(&[s, Handle::NULL], false, Some(0)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.poll(s), NtStatus(0), "and takes nothing");
}

#[test]
fn a_blocked_wait_all_wakes_when_the_last_object_signals() {
    let mut t = T::new("waitall");
    let (_, tid) = t.running_thread();
    let e = ok(t.event(0, false, false));
    let s = ok(t.semaphore(0, 0, 1));
    let c = t.wait_many_raw(&[e, s], true, None);
    let waiter = spawn_blocked(t.dispatch_as(&ctx(tid), c));
    assert_eq!(t.event_op(Sysno::NtSetEvent, e).0, NtStatus::SUCCESS);
    sleep(Duration::from_millis(20));
    assert!(!waiter.is_finished(), "half the objects are not enough");
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, e, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.event_basic().1, 1, "and the event is not taken yet");
    assert_eq!(t.release_semaphore(s, 1).0, NtStatus::SUCCESS);
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus(0)))));
    assert_eq!(t.query_sync(Sysno::NtQueryEvent, e, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.event_basic().1, 0, "now it is");
    assert_eq!(t.poll(s), NtStatus::TIMEOUT);
}

#[test]
fn signal_and_wait() {
    let mut t = T::new("signalwait");
    let saw = |t: &mut T, sig: Handle, wait: Handle| {
        let to = t.timeout(Some(0));
        t.call(RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[sig.0, wait.0, 0, to]))
    };
    let e = ok(t.event(0, false, false));
    assert_eq!(saw(&mut t, e, e), NtStatus(0), "set, then taken");
    assert_eq!(t.poll(e), NtStatus::TIMEOUT);
    let s = ok(t.semaphore(0, 0, 1));
    assert_eq!(saw(&mut t, s, s), NtStatus(0));
    assert_eq!(saw(&mut t, e, s), NtStatus::TIMEOUT, "the event is still signaled");
    assert_eq!(t.poll(e), NtStatus(0));
    let m = ok(t.mutant(0, true));
    assert_eq!(saw(&mut t, m, m), NtStatus(0), "released, then acquired again");
    assert_eq!(t.release_mutant_as(&CTX, m), (NtStatus::SUCCESS, 0));
    // Malicious.
    assert_eq!(saw(&mut t, m, e), NtStatus::MUTANT_NOT_OWNED);
    let full = ok(t.semaphore(0, 1, 1));
    assert_eq!(saw(&mut t, full, e), NtStatus::SEMAPHORE_LIMIT_EXCEEDED);
    let f = t.file();
    assert_eq!(saw(&mut t, f, e), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(saw(&mut t, Handle::CURRENT_PROCESS, e), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(saw(&mut t, Handle(0x9998), e), NtStatus::INVALID_HANDLE);
    let w = ok(t.event_with(acc::SYNCHRONIZE, 0, true, false));
    assert_eq!(saw(&mut t, w, e), NtStatus::ACCESS_DENIED);
    assert_eq!(saw(&mut t, e, Handle(0x9998)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.poll(e), NtStatus::TIMEOUT, "a failed wait signals nothing");
    let c = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[e.0, e.0, 0, TIME + 2]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
}

// ------------------------------------------------------------ threads

#[test]
fn threads_start_exit_and_are_waited_for() {
    let mut t = T::new("threads");
    let (s, h, tid) = t.create_thread(0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(tid, 16, "the next synthetic client id");
    assert_eq!(t.query_thread(h, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    let b = t.tbi();
    assert_eq!(b.exit_status, NtStatus::PENDING.to_raw(), "STILL_ACTIVE");
    assert_eq!(b.teb_base_address, 0, "not started yet");
    assert_eq!((b.client_id.unique_process, b.client_id.unique_thread), (8, 16));
    assert_eq!(b.affinity_mask, 0xF);
    assert_eq!((b.priority, b.base_priority), (8, 0));
    assert_eq!(t.b.handle(&ctx(tid), NtRequest::ThreadStart { teb: 0x7000 }), NtReply::Status(NtStatus::SUCCESS));
    let again = t.b.handle(&ctx(tid), NtRequest::ThreadStart { teb: 0x8000 });
    assert_eq!(again, NtReply::Status(NtStatus::ACCESS_DENIED), "once per thread");
    assert_eq!(t.b.handle(&ctx(99), NtRequest::ThreadStart { teb: 0 }), NtReply::Status(NtStatus::ACCESS_DENIED));
    assert_eq!(t.query_thread(h, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().teb_base_address, 0x7000);
    assert_eq!(t.query_thread(h, th::QUERY_SET_WIN32_START_ADDRESS, 8), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u64>(), 0x1234);
    assert_eq!(t.query_thread(Handle::CURRENT_THREAD, th::AM_I_LAST_THREAD, 4), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u32>(), 0);
    // Without a park state (D1106) a running thread cannot be reached.
    assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[h.0, 0])), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h.0, 1])), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[h.0, PREV])), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 0, "resuming a running thread does nothing");
    // A waiter on the thread wakes when it exits.
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&CTX, c));
    let r = t.b.handle(&ctx(tid), NtRequest::TerminateThread { thread: Handle::NULL, exit_status: 3 });
    assert_eq!(r, NtReply::ExitThread { exit_status: 3 }, "NULL is the current thread while others run");
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus(0)))));
    assert_eq!(t.query_thread(h, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().exit_status, 3);
    assert_eq!(t.query_thread(h, th::IS_TERMINATED, 4), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u32>(), 1);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h.0, 1])), NtStatus::THREAD_IS_TERMINATING);
    assert_eq!(t.query_thread(Handle::CURRENT_THREAD, th::AM_I_LAST_THREAD, 4), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u32>(), 1);
    // The exited thread's calls about itself fail.
    let r = t.b.handle(&ctx(tid), NtRequest::TerminateThread { thread: Handle::CURRENT_THREAD, exit_status: 0 });
    assert_eq!(r, NtReply::Status(NtStatus::THREAD_IS_TERMINATING));
}

#[test]
fn the_last_thread_to_exit_ends_the_process() {
    let mut t = T::new("lastthread");
    let (_, tid) = t.running_thread();
    let serving = t.b.serving();
    assert!(serving.serves(12) && serving.serves(tid));
    assert_eq!(t.exit_thread(12, 1), NtReply::ExitThread { exit_status: 1 }, "the main thread may go first");
    assert_eq!(t.b.exit_status(), None);
    let r = t.b.handle(&ctx(tid), NtRequest::TerminateThread { thread: Handle::NULL, exit_status: 2 });
    assert_eq!(r, NtReply::Status(NtStatus::CANT_TERMINATE_SELF), "NULL spares the last thread");
    assert_eq!(t.exit_thread(tid, 2), NtReply::ExitProcess { exit_status: 2 });
    assert_eq!(t.b.exit_status(), Some(2));
    assert!(!t.b.serves(tid));
    assert!(!serving.serves(tid) && !serving.serves(12), "the lock-free answer agrees (D323)");
    assert_eq!(t.create_thread(0).0, NtStatus::PROCESS_IS_TERMINATING);
}

#[test]
fn suspended_threads_wait_at_their_start_gate() {
    let mut t = T::new("suspended");
    let (_, h, tid) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(t.query_thread(h, th::SUSPEND_COUNT, 4), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u32>(), 1);
    assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[h.0, PREV])), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 1);
    let starter = spawn_blocked(t.b.dispatch(&ctx(tid), NtRequest::ThreadStart { teb: 0x7000 }));
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[h.0, PREV])), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 2);
    sleep(Duration::from_millis(20));
    assert!(!starter.is_finished(), "still suspended once");
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[h.0, PREV])), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 1);
    assert!(matches!(starter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus::SUCCESS))));
    assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[h.0, 0])), NtStatus::NOT_IMPLEMENTED, "it runs now");
    // The suspend count has a ceiling.
    let (_, h2, _) = t.create_thread(th::CREATE_SUSPENDED);
    for _ in 1..0x7F {
        assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[h2.0, 0])), NtStatus::SUCCESS);
    }
    assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[h2.0, 0])), NtStatus::SUSPEND_COUNT_EXCEEDED);
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[h2.0, PREV])), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 0x7F);
}

#[test]
fn a_thread_that_has_not_started_can_be_suspended_or_terminated() {
    let mut t = T::new("notstarted");
    let (_, h, tid) = t.create_thread(0);
    assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[h.0, PREV])), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 0);
    let starter = spawn_blocked(t.b.dispatch(&ctx(tid), NtRequest::ThreadStart { teb: 0x7000 }));
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[h.0, 0])), NtStatus::SUCCESS);
    assert!(matches!(starter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus::SUCCESS))));
    let (_, h2, tid2) = t.create_thread(0);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h2.0, 8])), NtStatus::SUCCESS);
    assert_eq!(t.b.handle(&ctx(tid2), NtRequest::ThreadStart { teb: 0 }), NtReply::ExitThread { exit_status: 8 });
}

#[test]
fn a_thread_terminated_before_it_ran_exits_at_its_gate() {
    let mut t = T::new("killed");
    let (_, h, tid) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h.0, 9])), NtStatus::SUCCESS);
    assert_eq!(t.poll(h), NtStatus(0));
    assert_eq!(t.b.handle(&ctx(tid), NtRequest::ThreadStart { teb: 0x7000 }), NtReply::ExitThread { exit_status: 9 });
    assert_eq!(t.query_thread(h, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().exit_status, 9);
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[h.0, 0])), NtStatus::SUCCESS, "does nothing");
    assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[h.0, 0])), NtStatus::THREAD_IS_TERMINATING);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h.0, 1])), NtStatus::THREAD_IS_TERMINATING);
    assert_eq!(t.b.threads_mut().live(), 1);
    // Its start may come before the termination, too: the gate opens.
    let (_, h2, tid2) = t.create_thread(th::CREATE_SUSPENDED);
    let starter = spawn_blocked(t.b.dispatch(&ctx(tid2), NtRequest::ThreadStart { teb: 0x7000 }));
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h2.0, 5])), NtStatus::SUCCESS);
    assert!(matches!(starter.join().unwrap(), Unblocked::Reply(NtReply::ExitThread { exit_status: 5 })));
}

#[test]
fn typed_threads_have_no_ring_ceiling_and_ids_are_not_slots() {
    let mut t = T::new("typed-threads");
    let mut registered = Vec::new();
    for i in 0..264 {
        let r = t.b.register_thread(0, 0, th::CREATE_SUSPENDED, 0x1234).unwrap();
        assert_eq!(r.tid, 16 + i * 4);
        registered.push(r);
    }
    assert_eq!(t.b.threads.live(), registered.len() + 1);
    for r in registered {
        // Access 0 has no terminate right: host rollback must not use the
        // guest-facing NtTerminateThread access check.
        t.b.abort_thread(r, NtStatus::NO_MEMORY.to_raw()).unwrap();
        assert_eq!(t.open_thread(th::ALL_ACCESS, 8, r.tid as u64).0, NtStatus::INVALID_CID);
    }
    assert_eq!(t.b.threads.live(), 1);
    assert_eq!(t.b.handles.len(), 3);
    let next = t.b.register_thread(0, 0, 0, 0).unwrap();
    assert_eq!(next.tid, 16 + 264 * 4, "retired ids are not reused");
    t.b.abort_thread(next, 1).unwrap();
}

#[test]
fn typed_registration_validation_and_rollback_preserve_other_threads() {
    let mut t = T::new("typed-abort");
    assert_eq!(t.b.register_thread(0, 0, !th::CREATE_FLAGS_VALID, 0), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(t.b.register_thread(0, !nt_types::file::OBJ_VALID_ATTRIBUTES, 0, 0), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!((t.b.threads.live(), t.b.handles.len()), (1, 3));
    let a = t.b.register_thread(0, 0, 0, 0).unwrap();
    let b = t.b.register_thread(0, 0, 0, 0).unwrap();
    let forged = ThreadRegistration { handle: b.handle, tid: a.tid };
    assert_eq!(t.b.abort_thread(forged, 1), Err(NtStatus::ACCESS_DENIED));
    t.b.abort_thread(a, 1).unwrap();
    assert_eq!(t.b.abort_thread(a, 1), Err(NtStatus::INVALID_CID));
    assert_eq!(t.b.handle(&ctx(b.tid), NtRequest::ThreadStart { teb: 0x7000 }), NtReply::Status(NtStatus::SUCCESS));
    assert_eq!(t.b.abort_thread(b, 1), Err(NtStatus::ACCESS_DENIED), "already started");
    assert_eq!(t.b.threads.live(), 2);
}

#[test]
fn typed_rollback_never_closes_a_reused_guest_handle() {
    let mut t = T::new("typed-reused-handle");
    let r = t.b.register_thread(0, 0, th::CREATE_SUSPENDED, 0).unwrap();
    assert_eq!(t.close(r.handle), NtStatus::SUCCESS);
    let replacement = t.b.handles.insert(Object::StdStream(StdStream::Stdout), Access(0)).unwrap();
    assert_eq!(replacement, r.handle);
    t.b.abort_thread(r, NtStatus::INSUFFICIENT_RESOURCES.to_raw()).unwrap();
    assert_eq!(t.b.threads.live(), 1);
    assert!(matches!(t.b.handles.get(replacement).unwrap().object, Object::StdStream(StdStream::Stdout)));
}

#[test]
fn opening_threads_by_client_id() {
    let mut t = T::new("openthread");
    let (h, tid) = t.running_thread();
    let s = ok(t.open_thread(acc::SYNCHRONIZE, 8, tid as u64));
    assert_eq!(t.poll(s), NtStatus::TIMEOUT);
    assert_eq!(t.query_thread(s, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::ACCESS_DENIED);
    let l = ok(t.open_thread(th::QUERY_LIMITED_INFORMATION, 0, tid as u64));
    assert_eq!(
        t.query_thread(l, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64),
        NtStatus::SUCCESS,
        "pid 0 is ours"
    );
    assert_eq!(t.query_thread(l, th::QUERY_SET_WIN32_START_ADDRESS, 8), NtStatus::ACCESS_DENIED);
    assert_eq!(t.poll(l), NtStatus::ACCESS_DENIED);
    let q = ok(t.open_thread(th::QUERY_INFORMATION, 8, 12));
    assert_eq!(
        t.query_thread(q, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64),
        NtStatus::SUCCESS,
        "full implies limited"
    );
    assert_eq!(t.tbi().client_id.unique_thread, 12);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[q.0, 0])), NtStatus::ACCESS_DENIED);
    // An exited thread can be opened while its object lives.
    t.exit_thread(tid, 6);
    let e = ok(t.open_thread(th::QUERY_LIMITED_INFORMATION | acc::SYNCHRONIZE, 8, tid as u64));
    assert_eq!(t.poll(e), NtStatus(0));
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    // Malicious.
    assert_eq!(t.open_thread(th::ALL_ACCESS, 9, tid as u64).0, NtStatus::INVALID_CID, "another process");
    assert_eq!(t.open_thread(th::ALL_ACCESS, 8, 999).0, NtStatus::INVALID_CID);
    assert_eq!(t.open_thread(th::ALL_ACCESS, 8, 1 << 32 | 12).0, NtStatus::INVALID_CID);
    assert_eq!(t.open_thread(th::ALL_ACCESS, 8, 8).0, NtStatus::INVALID_CID, "the process id is no thread");
    let oa = t.unnamed();
    let c = RawCall::new(Sysno::NtOpenThread, &[OUT, th::ALL_ACCESS as u64, oa, 0]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER_MIX, "no client id");
    t.named(r"\BaseNamedObjects\x", 0);
    let c = RawCall::new(Sysno::NtOpenThread, &[OUT, th::ALL_ACCESS as u64, OA, CID]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER_MIX, "a name and a client id");
    let c = RawCall::new(Sysno::NtOpenThread, &[OUT, th::ALL_ACCESS as u64, oa, RO]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtOpenThread, &[0, th::ALL_ACCESS as u64, oa, CID]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
}

#[test]
fn thread_information_is_recorded_not_applied() {
    let mut t = T::new("threadinfo");
    let me = Handle::CURRENT_THREAD;
    assert_eq!(t.set_thread(me, th::PRIORITY, &10u32.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!((t.tbi().priority, t.tbi().base_priority), (10, 2));
    assert_eq!(t.set_thread(me, th::BASE_PRIORITY, &16u32.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!((t.tbi().priority, t.tbi().base_priority), (15, 16));
    assert_eq!(t.set_thread(me, th::BASE_PRIORITY, &(-16i32).to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().priority, 1);
    assert_eq!(t.set_thread(me, th::AFFINITY_MASK, &3u64.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().affinity_mask, 3);
    // A mask beyond the process's processors keeps the ones it has (D1018).
    let all = t.tbi().affinity_mask | t.tbi().affinity_mask << 1 | 0xF;
    assert_eq!(t.set_thread(me, th::AFFINITY_MASK, &u64::MAX.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().affinity_mask & !all, 0);
    assert_ne!(t.tbi().affinity_mask, u64::MAX);
    assert_eq!(t.set_thread(me, th::IDEAL_PROCESSOR, &2u32.to_le_bytes()), NtStatus(0), "was 0");
    assert_eq!(t.set_thread(me, th::IDEAL_PROCESSOR, &64u32.to_le_bytes()), NtStatus(2), "64 only asks");
    assert_eq!(t.set_thread(me, th::IDEAL_PROCESSOR, &1u32.to_le_bytes()), NtStatus(2));
    assert_eq!(t.set_thread(me, th::PRIORITY_BOOST, &1u32.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::PRIORITY_BOOST, 4), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u32>(), 1);
    assert_eq!(t.set_thread(me, th::HIDE_FROM_DEBUGGER_CLASS, &[]), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::HIDE_FROM_DEBUGGER_CLASS, 1), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(QBUF).unwrap() & 0xFF, 1);
    assert_eq!(t.query_thread(me, th::IS_IO_PENDING, 4), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u32>(), 0);
    // The description: a UNICODE_STRING in, the same back.
    t.set_name(0, "worker");
    let c = RawCall::new(Sysno::NtSetInformationThread, &[me.0, th::NAME_INFORMATION as u64, NAME, 16]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(me, th::NAME_INFORMATION, 20), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 28, "the length needed");
    assert_eq!(t.query_thread(me, th::NAME_INFORMATION, 64), NtStatus::SUCCESS);
    let name = t.qbuf::<UnicodeString>();
    assert_eq!((name.length, name.buffer.addr()), (12, QBUF + 16));
    assert_eq!(
        t.m.read_vec(QBUF + 16, 12).unwrap(),
        "worker".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()
    );
    // Malicious values.
    for (class, data, s) in [
        (th::PRIORITY, 0u32.to_le_bytes().to_vec(), NtStatus::INVALID_PARAMETER),
        (th::PRIORITY, 16u32.to_le_bytes().to_vec(), NtStatus::PRIVILEGE_NOT_HELD),
        (th::PRIORITY, u32::MAX.to_le_bytes().to_vec(), NtStatus::INVALID_PARAMETER),
        (th::BASE_PRIORITY, 3u32.to_le_bytes().to_vec(), NtStatus::INVALID_PARAMETER),
        (th::BASE_PRIORITY, 15u32.to_le_bytes().to_vec(), NtStatus::INVALID_PARAMETER),
        (th::AFFINITY_MASK, 0u64.to_le_bytes().to_vec(), NtStatus::INVALID_PARAMETER),
        (th::AFFINITY_MASK, 0x10u64.to_le_bytes().to_vec(), NtStatus::INVALID_PARAMETER),
        (th::IDEAL_PROCESSOR, 4u32.to_le_bytes().to_vec(), NtStatus::INVALID_PARAMETER),
        (th::PRIORITY, vec![0; 8], NtStatus::INFO_LENGTH_MISMATCH),
        (th::AFFINITY_MASK, vec![0; 4], NtStatus::INFO_LENGTH_MISMATCH),
        (th::HIDE_FROM_DEBUGGER_CLASS, vec![1], NtStatus::INFO_LENGTH_MISMATCH),
        (th::NAME_INFORMATION, vec![0; 8], NtStatus::INFO_LENGTH_MISMATCH),
        (th::MAX_CLASS, vec![0; 4], NtStatus::INVALID_INFO_CLASS),
        (u32::MAX, vec![0; 4], NtStatus::INVALID_INFO_CLASS),
    ] {
        assert_eq!(t.set_thread(me, class, &data), s, "class {class}, {data:?}");
    }
    assert_eq!(t.query_thread(me, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().base_priority, -16, "failed sets change nothing");
    let c = RawCall::new(Sysno::NtSetInformationThread, &[me.0, th::PRIORITY as u64, 0, 4]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtSetInformationThread, &[me.0, th::PRIORITY as u64, QBUF, 65]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER, "longer than any class");
    t.m.write(NAME, &3u16.to_le_bytes()).unwrap();
    let c = RawCall::new(Sysno::NtSetInformationThread, &[me.0, th::NAME_INFORMATION as u64, NAME, 16]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER, "an odd length");
    for (class, len, s) in [
        (th::BASIC_INFORMATION, 40, NtStatus::INFO_LENGTH_MISMATCH),
        (th::IS_TERMINATED, 8, NtStatus::INFO_LENGTH_MISMATCH),
        // A class to set only.
        (th::ZERO_TLS_CELL, 4, NtStatus::INVALID_INFO_CLASS),
        (th::TIMES, 40, NtStatus::INFO_LENGTH_MISMATCH),
        (th::MAX_CLASS, 4, NtStatus::INVALID_INFO_CLASS),
    ] {
        assert_eq!(t.query_thread(me, class, len), s, "class {class}");
    }
    let c = RawCall::new(Sysno::NtQueryInformationThread, &[me.0, 0, QBUF + 2, ThreadBasicInformation::SIZE as u64, 0]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    let c = RawCall::new(Sysno::NtQueryInformationThread, &[me.0, 0, RO, ThreadBasicInformation::SIZE as u64, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    assert_eq!(
        t.query_thread(Handle::CURRENT_PROCESS, 0, ThreadBasicInformation::SIZE as u64),
        NtStatus::OBJECT_TYPE_MISMATCH
    );
    let e = ok(t.event(0, true, false));
    assert_eq!(t.query_thread(e, 0, ThreadBasicInformation::SIZE as u64), NtStatus::OBJECT_TYPE_MISMATCH);
    // A thread's handle opened for limited queries cannot set.
    let l = ok(t.open_thread(th::QUERY_LIMITED_INFORMATION, 8, 12));
    assert_eq!(t.set_thread(l, th::PRIORITY, &10u32.to_le_bytes()), NtStatus::ACCESS_DENIED);
}

/// `ThreadZeroTlsCell` (D1216): the cell goes to the runtime's hook, once the
/// arguments hold.
#[test]
fn zeroing_a_tls_cell_reaches_the_runtime_and_checks_its_arguments() {
    #[derive(Debug, Default)]
    struct Cells(std::sync::Mutex<Vec<u32>>);
    impl crate::threads::TlsCells for Cells {
        fn zero(&self, cell: u32) -> Result<(), NtStatus> {
            self.0.lock().unwrap().push(cell);
            if cell == 9 { Err(NtStatus::ACCESS_VIOLATION) } else { Ok(()) }
        }
    }
    let mut t = T::new("tlscell");
    let me = Handle::CURRENT_THREAD;
    let set = |t: &mut T, h, cell: u32| t.set_thread(h, th::ZERO_TLS_CELL, &cell.to_le_bytes());
    assert_eq!(set(&mut t, me, 3), NtStatus::NOT_IMPLEMENTED, "no runtime: not done, and not claimed");
    let cells = std::sync::Arc::new(Cells::default());
    t.b.set_tls_cells(cells.clone());
    assert_eq!(set(&mut t, me, 0), NtStatus::SUCCESS);
    assert_eq!(set(&mut t, me, 64 + 1023), NtStatus::SUCCESS);
    let own = ok(t.open_thread(th::SET_INFORMATION, 8, 12));
    assert_eq!(set(&mut t, own, 63), NtStatus::SUCCESS, "a real handle to the calling thread");
    assert_eq!(set(&mut t, me, 9), NtStatus::ACCESS_VIOLATION, "the hook's failure");
    assert_eq!(std::mem::take(&mut *cells.0.lock().unwrap()), [0, 1087, 63, 9]);

    // Cells nobody has (native run 51756426351, D1252).
    assert_eq!(set(&mut t, me, 64 + 1024), NtStatus::SUCCESS);
    assert_eq!(set(&mut t, me, u32::MAX), NtStatus::SUCCESS);
    for len in [0, 3, 5, 8] {
        let s = t.set_thread(me, th::ZERO_TLS_CELL, &vec![0; len]);
        assert_eq!(s, NtStatus::INFO_LENGTH_MISMATCH, "length {len}");
    }
    let (other, _) = t.running_thread();
    assert_eq!(set(&mut t, other, 3), NtStatus::INVALID_PARAMETER, "another thread's handle");
    assert_eq!(set(&mut t, other, u32::MAX), NtStatus::INVALID_PARAMETER, "whatever the cell");
    assert_eq!(set(&mut t, Handle::CURRENT_PROCESS, 3), NtStatus::OBJECT_TYPE_MISMATCH);
    let e = ok(t.event(0, true, false));
    assert_eq!(set(&mut t, e, 3), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(set(&mut t, Handle(0x9998), 3), NtStatus::INVALID_HANDLE);
    let weak = ok(t.open_thread(th::QUERY_LIMITED_INFORMATION, 8, 12));
    assert_eq!(set(&mut t, weak, 3), NtStatus::ACCESS_DENIED);
    let c = RawCall::new(Sysno::NtSetInformationThread, &[me.0, th::ZERO_TLS_CELL as u64, 0, 4]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    assert!(cells.0.lock().unwrap().is_empty(), "nothing was zeroed");
}

#[test]
fn create_thread_malicious_arguments() {
    let mut t = T::new("createbad");
    assert_eq!(t.b.register_thread(th::ALL_ACCESS, 0, 0x80, 0), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(t.b.register_thread(th::ALL_ACCESS, 0x8000_0000, 0, 0), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(t.b.threads_mut().live(), 1, "nothing was made");
    // Guest output-pointer validation and failed copy-out rollback belong
    // to the runtime's NtCreateThreadEx tests, where those pointers are used.
    // Terminate with odd handles.
    assert_eq!(
        t.call(RawCall::new(Sysno::NtTerminateThread, &[Handle::CURRENT_PROCESS.0, 0])),
        NtStatus::OBJECT_TYPE_MISMATCH
    );
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[0x9998, 0])), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[0, 0])), NtStatus::CANT_TERMINATE_SELF);
    assert_eq!(
        t.call(RawCall::new(Sysno::NtResumeThread, &[Handle::CURRENT_THREAD.0, PREV + 1])),
        NtStatus::DATATYPE_MISALIGNMENT
    );
}

// ------------------------------------------------------------ process exit

#[test]
fn process_exit_cancels_the_other_threads_waits() {
    let mut t = T::new("procexit");
    let (h, tid) = t.running_thread();
    let serving = t.b.serving();
    let m = ok(t.mutant(0, false));
    assert_eq!(t.wait_as(&ctx(tid), m, Some(0)), NtStatus(0));
    let e = ok(t.event(0, true, false));
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&ctx(tid), c));
    let r = t.b.handle(&CTX, NtRequest::TerminateProcess { process: Handle::NULL, exit_status: 0x55 });
    assert_eq!(r, NtReply::Status(NtStatus::SUCCESS));
    assert!(matches!(waiter.join().unwrap(), Unblocked::Cancelled));
    assert!(t.b.serves(12) && !t.b.serves(tid), "only the exiting thread is served");
    assert!(serving.serves(12) && !serving.serves(tid), "the lock-free answer agrees (D323)");
    assert_eq!(t.poll(h), NtStatus(0), "the other thread has ended");
    assert_eq!(t.query_thread(h, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    assert_eq!(t.tbi().exit_status, 0x55, "with the process's status");
    assert_eq!(t.poll(m), NtStatus(0x80), "abandoning its mutex");
    assert_eq!(t.create_thread(0).0, NtStatus::PROCESS_IS_TERMINATING);
    // A later wait of a cancelled thread ends at once; the exiting
    // thread's waits still work.
    let Handled::Block(w) = t.dispatch_as(&ctx(tid), c) else { panic!() };
    assert!(matches!(w.run(), Unblocked::Cancelled));
    assert_eq!(t.poll(e), NtStatus::TIMEOUT);
    assert_eq!(t.query_thread(Handle::CURRENT_THREAD, th::AM_I_LAST_THREAD, 4), NtStatus::SUCCESS);
    assert_eq!(t.qbuf::<u32>(), 1, "the exiting thread is the last one");
    let r = t.b.handle(&CTX, NtRequest::TerminateProcess { process: Handle::CURRENT_PROCESS, exit_status: 7 });
    assert_eq!(r, NtReply::ExitProcess { exit_status: 7 });
    assert!(!t.b.serves(12));
    assert!(!serving.serves(12));
}

// ------------------------------------------------------------ user APCs (M9 Task 07, D245)

fn apc(n: u64) -> crate::threads::UserApc {
    crate::threads::UserApc { routine: 0x1000 + n, context: n, argument1: n + 1, argument2: n + 2 }
}

impl T {
    fn alertable_wait_as(&mut self, c: &CallCtx, h: Handle, t: Option<i64>) -> NtStatus {
        let t = self.timeout(t);
        self.call_as(c, RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 1, t]))
    }

    fn next_apc(&mut self, c: &CallCtx) -> Option<u64> {
        self.b.next_user_apc(c).map(|a| {
            assert_eq!((a.routine, a.argument1, a.argument2), (0x1000 + a.context, a.context + 1, a.context + 2));
            a.context
        })
    }
}

#[test]
fn user_apcs_queue_fifo_and_end_only_alertable_waits() {
    let mut t = T::new("apc-queue");
    let (h, tid) = t.running_thread();
    let other = ctx(tid);
    let e = ok(t.event(0, true, false));
    // A non-alertable wait never ends for an APC.
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&other, c));
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(1)), Ok(()));
    sleep(Duration::from_millis(20));
    assert!(!waiter.is_finished(), "a non-alertable wait goes on");
    assert_eq!(t.event_op(Sysno::NtSetEvent, e).0, NtStatus::SUCCESS);
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus(0)))));
    assert_eq!(t.event_op(Sysno::NtResetEvent, e).0, NtStatus::SUCCESS);
    // The pending APC ends the thread's next alertable wait at once, and
    // only its own thread takes it.
    assert_eq!(t.alertable_wait_as(&other, e, None), NtStatus::ALERTED);
    assert_eq!(t.next_apc(&CTX), None, "the main thread has none");
    assert_eq!(t.next_apc(&other), Some(1));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT, "no stale alert");
    // FIFO; the alert stays pending while more wait (nested delivery), and
    // goes with the last one.
    for n in [2, 3, 4] {
        assert_eq!(t.b.queue_user_apc(&CTX, h, apc(n)), Ok(()));
    }
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED);
    assert_eq!(t.next_apc(&other), Some(2));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED, "nested");
    assert_eq!(t.next_apc(&other), Some(3));
    assert_eq!(t.next_apc(&other), Some(4));
    assert_eq!(t.next_apc(&other), None);
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    // A blocked alertable wait ends when an APC is queued.
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 1, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&other, c));
    assert_eq!(t.b.queue_user_apc_to(tid, apc(5)), Ok(()), "the typed producer API");
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus::ALERTED))));
    assert_eq!(t.next_apc(&other), Some(5));
    // Queued APCs win over a signalled object, which the wait leaves as it
    // is (D247, observed on Windows): an auto-reset event stays set, a
    // semaphore keeps its count, a mutex stays free; a later wait takes it.
    let auto = ok(t.event(0, false, true));
    let sem = ok(t.semaphore(0, 1, 1));
    let mutex = ok(t.mutant(0, false));
    for (n, o) in [(10, auto), (20, sem), (30, mutex)] {
        assert_eq!(t.b.queue_user_apc(&CTX, h, apc(n)), Ok(()));
        assert_eq!(t.alertable_wait_as(&other, o, None), NtStatus::ALERTED, "single {n}");
        assert_eq!(t.next_apc(&other), Some(n));
        for (k, all) in [(1, false), (2, true)] {
            assert_eq!(t.b.queue_user_apc(&CTX, h, apc(n + k)), Ok(()));
            let hs: &[Handle] = if all { &[o] } else { &[o, e] };
            let mut many = t.wait_many_raw(hs, all, None);
            many.args[3] = 1;
            assert_eq!(t.call_as(&other, many), NtStatus::ALERTED, "all={all} {n}");
            assert_eq!(t.next_apc(&other), Some(n + k));
        }
        // Nothing was taken: a non-alertable wait takes it now, once.
        assert_eq!(t.wait_as(&other, o, Some(0)), NtStatus(0), "not consumed {n}");
        if o != mutex {
            assert_eq!(t.wait_as(&other, o, Some(0)), NtStatus::TIMEOUT, "taken once {n}");
        }
    }
    let r = t.release_mutant_as(&other, mutex).0;
    assert_eq!(r, NtStatus::SUCCESS);
    // A non-alertable wait still takes the object and leaves the APC queued;
    // with no APC queued an alertable wait takes the object too.
    assert_eq!(t.event_op(Sysno::NtSetEvent, e).0, NtStatus::SUCCESS);
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(6)), Ok(()));
    assert_eq!(t.wait_as(&other, e, None), NtStatus(0));
    assert_eq!(t.alertable_wait_as(&other, e, None), NtStatus::ALERTED);
    assert_eq!(t.next_apc(&other), Some(6));
    assert_eq!(t.alertable_wait_as(&other, e, None), NtStatus(0), "no APC left: the object");
    assert_eq!(t.event_op(Sysno::NtResetEvent, e).0, NtStatus::SUCCESS);
    // Signal-and-wait: the signal happens and stays done, then the APC ends
    // the wait before the (signalled) object is tried.
    let s = ok(t.event(0, true, false));
    let target = ok(t.event(0, false, true));
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(7)), Ok(()));
    let saw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[s.0, target.0, 1, 0]);
    assert_eq!(t.call_as(&other, saw), NtStatus::ALERTED);
    assert_eq!(t.poll(s), NtStatus(0), "signalled");
    assert_eq!(t.next_apc(&other), Some(7));
    assert_eq!(t.poll(target), NtStatus(0), "the waited object was not taken");
    // Releasing a mutex as the signal: it stays released.
    assert_eq!(t.wait_as(&other, mutex, Some(0)), NtStatus(0));
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(8)), Ok(()));
    let saw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[mutex.0, target.0, 1, 0]);
    assert_eq!(t.call_as(&other, saw), NtStatus::ALERTED);
    assert_eq!(t.next_apc(&other), Some(8));
    assert_eq!(t.poll(mutex), NtStatus(0), "released by the signal");
    assert_eq!(t.release_mutant_as(&CTX, mutex).0, NtStatus::SUCCESS);
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT, "no stale alert");
    // CURRENT_THREAD queues on the caller.
    assert_eq!(t.b.queue_user_apc(&CTX, Handle::CURRENT_THREAD, apc(8)), Ok(()));
    assert_eq!(t.alertable_wait_as(&CTX, e, Some(0)), NtStatus::ALERTED);
    assert_eq!(t.next_apc(&CTX), Some(8));
}

#[test]
fn an_alertable_delay_ends_with_an_apc_or_its_timeout() {
    let mut t = T::new("apc-delay");
    let (h, tid) = t.running_thread();
    let other = ctx(tid);
    let op = t.b.alertable_delay(&other, -10_000);
    assert_eq!(op.run(), Some(NtReply::Status(NtStatus::TIMEOUT)));
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(1)), Ok(()));
    let op = t.b.alertable_delay(&other, i64::MIN);
    assert_eq!(op.run(), Some(NtReply::Status(NtStatus::ALERTED)), "a pending APC, even with no end");
    assert_eq!(t.next_apc(&other), Some(1));
    let op = t.b.alertable_delay(&other, 0);
    assert_eq!(op.run(), Some(NtReply::Status(NtStatus::TIMEOUT)), "a zero delay returns");
    let op = t.b.alertable_delay(&other, i64::MIN);
    let j = std::thread::spawn(move || op.run());
    sleep(Duration::from_millis(20));
    assert!(!j.is_finished());
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(2)), Ok(()));
    assert_eq!(j.join().unwrap(), Some(NtReply::Status(NtStatus::ALERTED)));
    assert_eq!(t.next_apc(&other), Some(2));
    // A non-alertable wait ignores a pending APC, which stays queued.
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(3)), Ok(()));
    let e = ok(t.event(0, true, false));
    assert_eq!(t.wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.next_apc(&other), Some(3));
}

#[test]
fn queue_user_apc_malicious_arguments() {
    let mut t = T::new("apc-args");
    let (h, tid) = t.running_thread();
    let e = ok(t.event(0, true, false));
    let q = |t: &mut T, h: Handle| t.b.queue_user_apc(&CTX, h, apc(1));
    assert_eq!(q(&mut t, Handle(0x7770)), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(q(&mut t, Handle::NULL), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(q(&mut t, e), Err(NtStatus::OBJECT_TYPE_MISMATCH), "an event");
    assert_eq!(q(&mut t, Handle::CURRENT_PROCESS), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    let f = t.file();
    assert_eq!(q(&mut t, f), Err(NtStatus::OBJECT_TYPE_MISMATCH), "a file");
    // THREAD_SET_CONTEXT is needed.
    let weak = ok(t.open_thread(
        nt_types::file::access::SYNCHRONIZE | th::QUERY_INFORMATION | th::SET_INFORMATION,
        0,
        tid as u64,
    ));
    assert_eq!(q(&mut t, weak), Err(NtStatus::ACCESS_DENIED));
    let strong = ok(t.open_thread(th::SET_CONTEXT, 0, tid as u64));
    assert_eq!(q(&mut t, strong), Ok(()));
    // A closed handle is stale.
    assert_eq!(t.close(strong), NtStatus::SUCCESS);
    assert_eq!(q(&mut t, strong), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(t.b.queue_user_apc_to(9999, apc(1)), Err(NtStatus::INVALID_CID));
    assert_eq!(t.next_apc(&ctx(tid)), Some(1));
    assert_eq!(t.next_apc(&ctx(9999)), None, "not a thread");
    assert_eq!(q(&mut t, h), Ok(()));
}

#[test]
fn a_thread_exit_drops_its_apcs_and_refuses_new_ones() {
    let mut t = T::new("apc-exit");
    // An exiting thread: its queue and pending alert go.
    let (h, tid) = t.running_thread();
    for n in [1, 2] {
        assert_eq!(t.b.queue_user_apc(&CTX, h, apc(n)), Ok(()));
    }
    assert_eq!(t.exit_thread(tid, 0), NtReply::ExitThread { exit_status: 0 });
    assert_eq!(t.next_apc(&ctx(tid)), None, "never delivered");
    assert!(!t.b.engine().take_alert(tid), "no pending alert left");
    assert!(!t.b.engine().has_user_apcs(tid), "no APC mark left (D247)");
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(3)), Err(NtStatus::UNSUCCESSFUL), "ERROR_GEN_FAILURE");
    assert_eq!(t.b.queue_user_apc_to(tid, apc(3)), Err(NtStatus::UNSUCCESSFUL));
    // A suspended thread takes APCs before it runs, and gets them at start;
    // one killed before it ran drops them.
    let (s, h2, tid2) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.b.queue_user_apc(&CTX, h2, apc(4)), Ok(()));
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h2.0, 9])), NtStatus::SUCCESS);
    assert_eq!(t.b.queue_user_apc(&CTX, h2, apc(5)), Err(NtStatus::UNSUCCESSFUL));
    assert!(!t.b.engine().take_alert(tid2));
    let (_, h3, tid3) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(t.b.queue_user_apc(&CTX, h3, apc(6)), Ok(()));
    let resume = RawCall::new(Sysno::NtResumeThread, &[h3.0, 0]);
    assert_eq!(t.call(resume), NtStatus::SUCCESS);
    assert_eq!(t.b.handle(&ctx(tid3), NtRequest::ThreadStart { teb: 0x7000 }), NtReply::Status(NtStatus::SUCCESS));
    assert_eq!(t.next_apc(&ctx(tid3)), Some(6), "delivered at its start");
    // At NtTerminateProcess(NULL) the other threads' APCs go too.
    assert_eq!(t.b.queue_user_apc(&CTX, h3, apc(7)), Ok(()));
    let r = t.b.handle(&CTX, NtRequest::TerminateProcess { process: Handle::NULL, exit_status: 1 });
    assert_eq!(r, NtReply::Status(NtStatus::SUCCESS));
    assert_eq!(t.next_apc(&ctx(tid3)), None);
    assert!(!t.b.engine().take_alert(tid3));
    assert!(!t.b.engine().has_user_apcs(tid3));
    assert_eq!(t.b.queue_user_apc(&CTX, h3, apc(8)), Err(NtStatus::UNSUCCESSFUL));
}

// ------------------------------------------------------------ the thread alert (M9 Task 07 follow-up, D246)

impl T {
    fn alert_thread_as(&mut self, c: &CallCtx, h: Handle) -> NtStatus {
        self.call_as(c, RawCall::new(Sysno::NtAlertThread, &[h.0]))
    }

    /// A real handle from duplicating the pseudo-handle `src` with the same access.
    fn duplicate_pseudo(&mut self, src: Handle) -> Handle {
        ok(self.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, src.0, u64::MAX, OUT, 0, 0, 2])))
    }
}

#[test]
fn nt_alert_thread_ends_an_alertable_wait_or_stays_pending() {
    let mut t = T::new("alert-thread");
    let (h, tid) = t.running_thread();
    let other = ctx(tid);
    let e = ok(t.event(0, true, false));
    // Pending: a non-alertable wait never sees it; the next alertable wait
    // ends at once, and the runtime takes the alert (NtTestAlert's step too).
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED);
    assert!(t.b.take_thread_alert(&other));
    assert!(!t.b.take_thread_alert(&other), "one shot");
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT, "consumed");
    // A blocked alertable wait ends with STATUS_ALERTED.
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 1, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&other, c));
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus::ALERTED))));
    assert!(t.b.take_thread_alert(&other));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    // A blocked non-alertable wait goes on; the alert stays for later.
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&other, c));
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    sleep(Duration::from_millis(20));
    assert!(!waiter.is_finished(), "a non-alertable wait goes on");
    assert_eq!(t.event_op(Sysno::NtSetEvent, e).0, NtStatus::SUCCESS);
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus(0)))));
    // An object that satisfies the wait wins; the alert stays pending (D243).
    assert_eq!(t.alertable_wait_as(&other, e, None), NtStatus(0));
    assert_eq!(t.event_op(Sysno::NtResetEvent, e).0, NtStatus::SUCCESS);
    // Two alerts before one is taken are one alert.
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED);
    assert!(t.b.take_thread_alert(&other));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    // An alertable delay ends for it too.
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.b.alertable_delay(&other, i64::MIN).run(), Some(NtReply::Status(NtStatus::ALERTED)));
    assert!(t.b.take_thread_alert(&other));
    // `-2` alerts the caller.
    assert_eq!(t.alert_thread_as(&CTX, Handle::CURRENT_THREAD), NtStatus::SUCCESS);
    assert!(!t.b.take_thread_alert(&other), "only its own thread");
    assert_eq!(t.alertable_wait_as(&CTX, e, Some(0)), NtStatus::ALERTED);
    assert!(t.b.take_thread_alert(&CTX));
    // Nothing set: NtTestAlert's first step finds nothing.
    assert!(!t.b.take_thread_alert(&other));
    assert_eq!(t.next_apc(&other), None);
}

#[test]
fn the_thread_alert_and_user_apcs_keep_each_other() {
    let mut t = T::new("alert-apc");
    let (h, tid) = t.running_thread();
    let other = ctx(tid);
    let e = ok(t.event(0, true, false));
    // Both pending: the alert is taken first, the APC stays queued and keeps
    // the engine alert pending for the next delivery point.
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(1)), Ok(()));
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED);
    assert!(t.b.take_thread_alert(&other));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED, "the APC still pending");
    assert!(!t.b.take_thread_alert(&other));
    assert_eq!(t.next_apc(&other), Some(1));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT, "nothing stale");
    // The same when the thread tests without waiting (NtTestAlert).
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(2)), Ok(()));
    assert!(t.b.take_thread_alert(&other));
    assert!(!t.b.take_thread_alert(&other));
    assert_eq!(t.next_apc(&other), Some(2));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    // An alert set while APCs are delivered survives the last one.
    for n in [3, 4] {
        assert_eq!(t.b.queue_user_apc(&CTX, h, apc(n)), Ok(()));
    }
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED);
    assert!(!t.b.take_thread_alert(&other));
    assert_eq!(t.next_apc(&other), Some(3));
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.next_apc(&other), Some(4));
    assert_eq!(t.next_apc(&other), None);
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED, "the alert is still pending");
    assert!(t.b.take_thread_alert(&other));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    // A blocked alertable wait that an APC ended, then an alert: each is
    // reported once.
    let c = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 1, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&other, c));
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(5)), Ok(()));
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(NtStatus::ALERTED))));
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert!(t.b.take_thread_alert(&other));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED, "the APC");
    assert_eq!(t.next_apc(&other), Some(5));
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    // Both pending and the object signalled: the APC ends the wait before
    // the object is tried (D247), then the alert is taken first (D246),
    // and the object is still there (a choice where Windows is unobserved).
    let auto = ok(t.event(0, false, true));
    assert_eq!(t.b.queue_user_apc(&CTX, h, apc(6)), Ok(()));
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.alertable_wait_as(&other, auto, None), NtStatus::ALERTED);
    assert!(t.b.take_thread_alert(&other));
    assert_eq!(t.alertable_wait_as(&other, auto, None), NtStatus::ALERTED, "the APC, again before the object");
    assert_eq!(t.next_apc(&other), Some(6));
    assert_eq!(t.alertable_wait_as(&other, auto, None), NtStatus(0), "then the object");
    // The alert alone still loses to the object (D243).
    assert_eq!(t.event_op(Sysno::NtSetEvent, auto).0, NtStatus::SUCCESS);
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.alertable_wait_as(&other, auto, None), NtStatus(0));
    assert!(t.b.take_thread_alert(&other));
    assert!(!t.b.engine().has_user_apcs(tid), "no stale APC mark");
}

#[test]
fn nt_alert_thread_malicious_arguments() {
    let mut t = T::new("alert-args");
    let (h, tid) = t.running_thread();
    let other = ctx(tid);
    let e = ok(t.event(0, true, false));
    assert_eq!(t.alert_thread_as(&CTX, Handle(0x7770)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.alert_thread_as(&CTX, Handle::NULL), NtStatus::INVALID_HANDLE);
    assert_eq!(t.alert_thread_as(&CTX, e), NtStatus::OBJECT_TYPE_MISMATCH, "an event");
    let f = t.file();
    assert_eq!(t.alert_thread_as(&CTX, f), NtStatus::OBJECT_TYPE_MISMATCH, "a file");
    assert_eq!(t.alert_thread_as(&CTX, Handle::CURRENT_PROCESS), NtStatus::OBJECT_TYPE_MISMATCH);
    let process = t.duplicate_pseudo(Handle::CURRENT_PROCESS);
    assert_eq!(t.alert_thread_as(&CTX, process), NtStatus::OBJECT_TYPE_MISMATCH, "a real process handle");
    assert!(!t.b.take_thread_alert(&CTX) && !t.b.take_thread_alert(&other), "nothing alerted");
    // THREAD_ALERT is needed: THREAD_SET_CONTEXT (NtQueueApcThread's) is not it.
    let weak = ok(t.open_thread(
        nt_types::file::access::SYNCHRONIZE | th::QUERY_INFORMATION | th::SET_CONTEXT | th::SUSPEND_RESUME,
        0,
        tid as u64,
    ));
    assert_eq!(t.alert_thread_as(&CTX, weak), NtStatus::ACCESS_DENIED);
    assert!(!t.b.take_thread_alert(&other), "not alerted");
    let strong = ok(t.open_thread(th::ALERT, 0, tid as u64));
    assert_eq!(t.alert_thread_as(&CTX, strong), NtStatus::SUCCESS);
    assert!(t.b.take_thread_alert(&other));
    // GENERIC_WRITE maps to THREAD_ALERT, as Windows' thread mapping does.
    let generic = ok(t.open_thread(nt_types::file::access::GENERIC_WRITE, 0, tid as u64));
    assert_eq!(t.alert_thread_as(&CTX, generic), NtStatus::SUCCESS);
    assert!(t.b.take_thread_alert(&other));
    // A real handle from duplicating `-2` names the caller.
    let me = t.duplicate_pseudo(Handle::CURRENT_THREAD);
    assert_eq!(t.alert_thread_as(&CTX, me), NtStatus::SUCCESS);
    assert!(t.b.take_thread_alert(&CTX));
    // A closed handle is stale.
    assert_eq!(t.close(strong), NtStatus::SUCCESS);
    assert_eq!(t.alert_thread_as(&CTX, strong), NtStatus::INVALID_HANDLE);
    // A caller with no NT thread object: `-2` names nothing, and it has no
    // alert to take.
    let stranger = ctx(9999);
    assert_eq!(t.alert_thread_as(&stranger, Handle::CURRENT_THREAD), NtStatus::THREAD_IS_TERMINATING);
    assert!(!t.b.take_thread_alert(&stranger));
    assert_eq!(t.alert_thread_as(&stranger, h), NtStatus::SUCCESS, "it may alert a thread by handle");
    assert!(t.b.take_thread_alert(&other));
}

#[test]
fn an_exited_thread_keeps_no_alert() {
    let mut t = T::new("alert-exit");
    // Alerted, then exits: the alert goes with it.
    let (h, tid) = t.running_thread();
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert_eq!(t.exit_thread(tid, 0), NtReply::ExitThread { exit_status: 0 });
    assert!(!t.b.take_thread_alert(&ctx(tid)));
    assert!(!t.b.engine().take_alert(tid), "no engine alert left");
    // Alerting it afterwards succeeds and changes nothing.
    assert_eq!(t.alert_thread_as(&CTX, h), NtStatus::SUCCESS);
    assert!(!t.b.engine().take_alert(tid));
    // A thread killed before it ran: the same.
    let (s, h2, tid2) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.alert_thread_as(&CTX, h2), NtStatus::SUCCESS, "not started yet: it may be alerted");
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[h2.0, 9])), NtStatus::SUCCESS);
    assert!(!t.b.engine().take_alert(tid2));
    assert_eq!(t.alert_thread_as(&CTX, h2), NtStatus::SUCCESS);
    assert!(!t.b.engine().take_alert(tid2));
    // At NtTerminateProcess(NULL) the other threads' alerts go too.
    let (h3, tid3) = t.running_thread();
    assert_eq!(t.alert_thread_as(&CTX, h3), NtStatus::SUCCESS);
    let r = t.b.handle(&CTX, NtRequest::TerminateProcess { process: Handle::NULL, exit_status: 1 });
    assert_eq!(r, NtReply::Status(NtStatus::SUCCESS));
    assert!(!t.b.engine().take_alert(tid3));
}

mod suspend;
mod timers;

// ------------------------------------------------------------ NtAlertResumeThread and NtQueueApcThreadEx (D349)

#[test]
fn alert_resume_and_apc_reserve_follow_runs_r1_r2() {
    let mut t = T::new("alert-resume");
    let ar = |t: &mut T, h: Handle| t.call(RawCall::new(Sysno::NtAlertResumeThread, &[h.0, OUT]));
    // A created-suspended thread: resumed, count 1; the alert is lost (the
    // thread's start takes it on Windows).
    let (_, hs, tids) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(ar(&mut t, hs), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 1);
    assert_eq!(t.b.handle(&ctx(tids), NtRequest::ThreadStart { teb: 0x7000 }), NtReply::Status(NtStatus::SUCCESS));
    let e = ok(t.event(0, true, false));
    assert_eq!(t.alertable_wait_as(&ctx(tids), e, Some(0)), NtStatus::TIMEOUT, "no alert after the start");
    // A running thread: count 0; its next alertable wait ends alerted; the
    // runtime's NtTestAlert step does not take it.
    let (h, tid) = t.running_thread();
    let other = ctx(tid);
    assert_eq!(ar(&mut t, h), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 0);
    assert!(!t.b.take_thread_alert(&other), "not NtAlertThread's alert");
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::ALERTED);
    assert!(t.b.take_kernel_alert(&other));
    assert!(!t.b.take_kernel_alert(&other), "one shot");
    assert_eq!(t.alertable_wait_as(&other, e, Some(0)), NtStatus::TIMEOUT);
    // NtAlertThread on a thread that has not run: lost too.
    let (_, hn, tidn) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(t.alert_thread_as(&CTX, hn), NtStatus::SUCCESS);
    assert!(!t.b.take_thread_alert(&ctx(tidn)));
    // Access: THREAD_SUSPEND_RESUME (r1 ar-access-*); bad and wrong handles.
    let weak = ok(t.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0x4, 0, 0])));
    assert_eq!(ar(&mut t, weak), NtStatus::ACCESS_DENIED);
    assert_eq!(ar(&mut t, Handle(0x7770)), NtStatus::INVALID_HANDLE);
    assert_eq!(ar(&mut t, e), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(ar(&mut t, Handle::CURRENT_PROCESS), NtStatus::OBJECT_TYPE_MISMATCH);
    // A bad count pointer: an access violation before anything changes.
    assert_eq!(t.call(RawCall::new(Sysno::NtAlertResumeThread, &[hn.0, 0x10])), NtStatus::ACCESS_VIOLATION);
    // An exited thread: success, count 0.
    let _ = t.exit_thread(tid, 0);
    assert_eq!(ar(&mut t, h), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 0);
    // NtQueueApcThreadEx's reserve handle (r2 qex-*).
    let (h2, _) = t.running_thread();
    assert_eq!(t.b.check_apc_reserve(&CTX, h2, 0), Ok(None));
    assert_eq!(t.b.check_apc_reserve(&CTX, h2, 1), Err(NtStatus::NOT_SUPPORTED));
    assert_eq!(t.b.check_apc_reserve(&CTX, h2, e.0), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(t.b.check_apc_reserve(&CTX, h2, u64::MAX), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(t.b.check_apc_reserve(&CTX, h2, 0x7770), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(t.b.check_apc_reserve(&CTX, Handle(0x7770), 0), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(t.b.check_apc_reserve(&CTX, e, 0), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(t.b.check_apc_reserve(&CTX, h, 0), Err(NtStatus::UNSUCCESSFUL), "an exited thread");
}

// ------------------------------------------------------------ ThreadTimes and NtIsProcessInJob (D907)

#[test]
fn thread_times_report_creation_exit_and_host_cpu_time() {
    let mut t = T::new("thread-times");
    let times = |t: &T| t.qbuf::<KernelUserTimes>();
    // The calling thread: the host thread's own times; the main thread's
    // creation is the process's.
    t.b.set_create_time(0x01DB_0000_0000_0000);
    assert_eq!(t.query_thread(Handle::CURRENT_THREAD, th::TIMES, KernelUserTimes::SIZE as u64), NtStatus::SUCCESS);
    let me = times(&t);
    assert_eq!((me.create_time, me.exit_time), (0x01DB_0000_0000_0000, 0));
    assert_eq!(t.m.read_u32(PREV).unwrap(), KernelUserTimes::SIZE as u32, "the return length");
    // A new thread: created now, no time run before it starts; its exit
    // time is kept once it ends.
    let (h, tid) = t.running_thread();
    assert_eq!(t.query_thread(h, th::TIMES, KernelUserTimes::SIZE as u64), NtStatus::SUCCESS);
    let other = times(&t);
    assert!(other.create_time > 0x01DB_0000_0000_0000, "created after the process");
    assert_eq!(other.exit_time, 0);
    let _ = t.exit_thread(tid, 0);
    assert_eq!(t.query_thread(h, th::TIMES, KernelUserTimes::SIZE as u64), NtStatus::SUCCESS);
    let ended = times(&t);
    assert!(ended.exit_time >= other.create_time);
    // A thread that never ran: killed at its gate, no time run.
    let (_, hs, _) = t.create_thread(th::CREATE_SUSPENDED);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateThread, &[hs.0, 3])), NtStatus::SUCCESS);
    assert_eq!(t.query_thread(hs, th::TIMES, KernelUserTimes::SIZE as u64), NtStatus::SUCCESS);
    let killed = times(&t);
    assert!(killed.exit_time > 0);
    assert_eq!((killed.kernel_time, killed.user_time), (0, 0));
    // Bad arguments.
    assert_eq!(t.query_thread(h, th::TIMES, 24), NtStatus::INFO_LENGTH_MISMATCH);
    let c = RawCall::new(Sysno::NtQueryInformationThread, &[h.0, th::TIMES as u64, QBUF + 2, 32, 0]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    let c = RawCall::new(Sysno::NtQueryInformationThread, &[h.0, th::TIMES as u64, 0, 32, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.query_thread(Handle(0x7770), th::TIMES, 32), NtStatus::INVALID_HANDLE);
    let e = ok(t.event(0, true, false));
    assert_eq!(t.query_thread(e, th::TIMES, 32), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.query_thread(Handle::CURRENT_PROCESS, th::TIMES, 32), NtStatus::OBJECT_TYPE_MISMATCH);
    // THREAD_QUERY_LIMITED_INFORMATION is needed.
    let weak = ok(t.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0x2, 0, 0])));
    assert_eq!(t.query_thread(weak, th::TIMES, 32), NtStatus::ACCESS_DENIED);
}

#[test]
fn is_process_in_job_answers_for_the_process_and_its_jobs() {
    use nt_types::sync::job;
    let mut t = T::new("in-job");
    let me = Handle::CURRENT_PROCESS;
    let in_job = |t: &mut T, p: Handle, j: Handle| t.call(RawCall::new(Sysno::NtIsProcessInJob, &[p.0, j.0]));
    let oa = t.unnamed();
    let j1 = ok(t.handle_out(RawCall::new(Sysno::NtCreateJobObject, &[OUT, job::ALL_ACCESS as u64, oa])));
    let oa = t.unnamed();
    let j2 = ok(t.handle_out(RawCall::new(Sysno::NtCreateJobObject, &[OUT, job::ALL_ACCESS as u64, oa])));
    assert_eq!(in_job(&mut t, me, Handle::NULL), NtStatus::PROCESS_NOT_IN_JOB);
    assert_eq!(in_job(&mut t, me, j1), NtStatus::PROCESS_NOT_IN_JOB);
    assert_eq!(t.call(RawCall::new(Sysno::NtAssignProcessToJobObject, &[j1.0, me.0])), NtStatus::SUCCESS);
    assert_eq!(in_job(&mut t, me, Handle::NULL), NtStatus::PROCESS_IN_JOB);
    assert_eq!(in_job(&mut t, me, j1), NtStatus::PROCESS_IN_JOB);
    assert_eq!(in_job(&mut t, me, j2), NtStatus::PROCESS_NOT_IN_JOB);
    // Bad handles and rights.
    let e = ok(t.event(0, true, false));
    assert_eq!(in_job(&mut t, me, e), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(in_job(&mut t, e, Handle::NULL), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(in_job(&mut t, Handle(0x7770), Handle::NULL), NtStatus::INVALID_HANDLE);
    assert_eq!(in_job(&mut t, me, Handle(0x7770)), NtStatus::INVALID_HANDLE);
    assert_eq!(in_job(&mut t, Handle::CURRENT_THREAD, Handle::NULL), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(in_job(&mut t, me, Handle::CURRENT_PROCESS), NtStatus::OBJECT_TYPE_MISMATCH);
    // JOB_OBJECT_QUERY on the job (0x4), PROCESS_QUERY_LIMITED_INFORMATION
    // on the process.
    let weak_job =
        ok(t.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, j1.0, u64::MAX, OUT, 0x1, 0, 0])));
    assert_eq!(in_job(&mut t, me, weak_job), NtStatus::ACCESS_DENIED);
    let weak_process =
        ok(t.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, me.0, u64::MAX, OUT, 0x1, 0, 0])));
    assert_eq!(in_job(&mut t, weak_process, Handle::NULL), NtStatus::ACCESS_DENIED);
}

// ------------------------------------------------------------ Thread tokens and NtAccessCheck (D909)

/// D1138: `TokenElevationType`, `TokenElevation` and the integrity level of
/// a process that runs elevated, and of one that does not.
#[test]
fn an_elevated_process_has_an_elevated_token() {
    const INFO: u64 = QBUF;
    const LEN: u64 = QBUF + 0x40;
    let mut t = T::new("elevated-token");
    let open = |t: &mut T| ok(t.handle_out(RawCall::new(Sysno::NtOpenProcessToken, &[u64::MAX, 0x8, OUT])));
    let class = |t: &mut T, class: u64, size: u64, word: usize| {
        let tok = open(t);
        let q = RawCall::new(Sysno::NtQueryInformationToken, &[tok.0, class, INFO, size, LEN]);
        assert_eq!(t.call(q), NtStatus::SUCCESS, "class {class}");
        assert_eq!(u64::from(t.m.read_u32(LEN).unwrap()), size, "class {class}");
        t.m.read_vec(INFO, size as usize).unwrap().as_chunks::<4>().0[word]
    };
    // Type (Default 1, Full 2), elevation, the label SID's sub-authority.
    for (elevated, want) in [(false, [1, 0, 0x2000u32]), (true, [2, 1, 0x3000])] {
        t.b.set_elevated(elevated);
        assert_eq!(
            [class(&mut t, 18, 4, 0), class(&mut t, 20, 4, 0), class(&mut t, 25, 28, 6)],
            want.map(u32::to_le_bytes)
        );
    }
    // A buffer too small, and a missing one.
    let tok = open(&mut t);
    let q = |buffer: u64, size: u64| RawCall::new(Sysno::NtQueryInformationToken, &[tok.0, 20, buffer, size, LEN]);
    assert_eq!(t.call(q(INFO, 3)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.m.read_u32(LEN).unwrap(), 4);
    assert_eq!(t.call(q(0xdead_0000, 4)), NtStatus::ACCESS_VIOLATION);
}

/// D1281: no token has restricting SIDs, an empty `TOKEN_GROUPS`.
#[test]
fn a_process_token_has_no_restricting_sids() {
    const INFO: u64 = QBUF;
    const LEN: u64 = QBUF + 0x40;
    let mut t = T::new("restricted-sids");
    let tok = ok(t.handle_out(RawCall::new(Sysno::NtOpenProcessToken, &[u64::MAX, 0x8, OUT])));
    let q = |tok: Handle, buffer: u64, size: u64| {
        RawCall::new(Sysno::NtQueryInformationToken, &[tok.0, 11, buffer, size, LEN])
    };
    assert_eq!(t.call(q(tok, 0, 0)), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.m.read_u32(LEN).unwrap(), 8);
    t.m.write(INFO, &[0xAA; 12]).unwrap();
    assert_eq!(t.call(q(tok, INFO, 12)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(INFO, 12).unwrap(), [0, 0, 0, 0, 0, 0, 0, 0, 0xAA, 0xAA, 0xAA, 0xAA]);
    assert_eq!(t.call(q(tok, 0xdead_0000, 8)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(Handle(0x7770), INFO, 8)), NtStatus::INVALID_HANDLE);
    let event = ok(t.event(0, true, false));
    assert_eq!(t.call(q(event, INFO, 8)), NtStatus::OBJECT_TYPE_MISMATCH);
}

#[test]
fn impersonation_thread_tokens_and_access_checks() {
    const SD: u64 = QBUF + 0x100; // a self-relative security descriptor
    const QOS: u64 = QBUF; // SECURITY_QUALITY_OF_SERVICE
    const MAP: u64 = QBUF + 0x20; // GENERIC_MAPPING
    const PRIV: u64 = QBUF + 0x40; // PRIVILEGE_SET
    const PLEN: u64 = QBUF + 0x60;
    const GRANTED: u64 = QBUF + 0x68;
    const STATUS: u64 = QBUF + 0x70;
    const INFO: u64 = QBUF + 0x200; // token information
    let mut t = T::new("thread-tokens");
    let me = Handle::CURRENT_THREAD;
    let open = |t: &mut T, th: Handle, access: u32| {
        t.handle_out(RawCall::new(Sysno::NtOpenThreadToken, &[th.0, u64::from(access), 0, OUT]))
    };
    let impersonate = |t: &mut T, level: u32| {
        t.m.write(QOS, &[12u32.to_le_bytes(), level.to_le_bytes(), 0u32.to_le_bytes()].concat()).unwrap();
        t.call(RawCall::new(Sysno::NtImpersonateThread, &[me.0, me.0, QOS]))
    };
    // Not impersonating: no token.
    assert_eq!(open(&mut t, me, 0x8).0, NtStatus::NO_TOKEN);
    // ImpersonateSelf's call: the thread by itself, SecurityImpersonation.
    assert_eq!(impersonate(&mut t, 2), NtStatus::SUCCESS);
    let tok = ok(open(&mut t, me, 0x8 | 0x4));
    t.m.write(INFO, &[0; 8]).unwrap();
    let q = RawCall::new(Sysno::NtQueryInformationToken, &[tok.0, 8, INFO, 4, PLEN]);
    assert_eq!(t.call(q), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(INFO).unwrap(), 2, "TokenImpersonation");
    let q = RawCall::new(Sysno::NtQueryInformationToken, &[tok.0, 9, INFO, 4, PLEN]);
    assert_eq!(t.call(q), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(INFO).unwrap(), 2, "SecurityImpersonation");
    // Its privileges are its own to adjust (D1300).
    let tok_all = ok(open(&mut t, me, 0x000F_01FF));
    let adj = RawCall::new(Sysno::NtAdjustPrivilegesToken, &[tok_all.0, 1, 0, 0, 0, 0]);
    assert_eq!(t.call(adj), NtStatus::SUCCESS);
    // A right that is no token right.
    assert_eq!(open(&mut t, me, 0x0100_0000).0, NtStatus::ACCESS_DENIED);

    // Descriptors: owner and group Everyone; a DACL allowing Everyone
    // FILE_GENERIC_READ, or one allowing a SID the token lacks.
    let everyone = [1u8, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
    let stranger = [1u8, 4, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0, 9, 0, 0, 0, 9, 0, 0, 0, 9, 0, 0, 0, 0xF4, 1, 0, 0];
    let sd = |sid: &[u8]| {
        let ace_len = 8 + sid.len();
        let mut v = vec![1u8, 0, 0x04, 0x80];
        v.extend_from_slice(&20u32.to_le_bytes()); // owner
        v.extend_from_slice(&20u32.to_le_bytes()); // group
        v.extend_from_slice(&0u32.to_le_bytes()); // no SACL
        v.extend_from_slice(&32u32.to_le_bytes()); // DACL
        v.extend_from_slice(&everyone);
        v.extend_from_slice(&[2, 0]);
        v.extend_from_slice(&((8 + ace_len) as u16).to_le_bytes());
        v.extend_from_slice(&[1, 0, 0, 0]);
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(&(ace_len as u16).to_le_bytes());
        v.extend_from_slice(&0x0012_0089u32.to_le_bytes());
        v.extend_from_slice(sid);
        v
    };
    // FILE_GENERIC_READ, _WRITE, _EXECUTE, FILE_ALL_ACCESS.
    let map: Vec<u8> =
        [0x0012_0089u32, 0x0012_0116, 0x0012_00A0, 0x001F_01FF].iter().flat_map(|m| m.to_le_bytes()).collect();
    t.m.write(MAP, &map).unwrap();
    let check = |t: &mut T, token: Handle, desired: u32, plen: u32| {
        t.m.write(PLEN, &plen.to_le_bytes()).unwrap();
        t.m.write(GRANTED, &[0xAA; 8]).unwrap();
        t.m.write(STATUS, &[0xAA; 4]).unwrap();
        t.call(RawCall::new(Sysno::NtAccessCheck, &[SD, token.0, u64::from(desired), MAP, PRIV, PLEN, GRANTED, STATUS]))
    };
    t.m.write(SD, &sd(&everyone)).unwrap();
    assert_eq!(check(&mut t, tok, 0x1, 20), NtStatus::SUCCESS);
    assert_eq!((t.m.read_u32(STATUS).unwrap(), t.m.read_u32(GRANTED).unwrap()), (0, 0x1));
    assert_eq!(t.m.read_u32(PRIV).unwrap(), 0, "no privilege used");
    // MAXIMUM_ALLOWED: what the entry allows, and the owner's (Everyone's)
    // READ_CONTROL and WRITE_DAC; GENERIC_READ is not mapped.
    assert_eq!(check(&mut t, tok, 0x0200_0000, 20), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(GRANTED).unwrap(), 0x0012_0089 | 0x0004_0000);
    assert_eq!(check(&mut t, tok, 0x8000_0000, 20), NtStatus::GENERIC_NOT_MAPPED);
    // Writing is not allowed: the call succeeds, the check denies.
    assert_eq!(check(&mut t, tok, 0x2, 20), NtStatus::SUCCESS);
    assert_eq!((t.m.read_u32(STATUS).unwrap(), t.m.read_u32(GRANTED).unwrap()), (NtStatus::ACCESS_DENIED.to_raw(), 0));
    t.m.write(SD, &sd(&stranger)).unwrap();
    assert_eq!(check(&mut t, tok, 0x1, 20), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(STATUS).unwrap(), NtStatus::ACCESS_DENIED.to_raw());
    // A short privilege set: its size back.
    assert_eq!(check(&mut t, tok, 0x1, 4), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.m.read_u32(PLEN).unwrap(), 20);
    // A primary token, a token without TOKEN_QUERY, bad handles, a bad
    // descriptor and a NULL mapping.
    let primary = ok(t.handle_out(RawCall::new(Sysno::NtOpenProcessToken, &[u64::MAX, 0x8, OUT])));
    assert_eq!(check(&mut t, primary, 0x1, 20), NtStatus::NO_IMPERSONATION_TOKEN);
    let weak = ok(open(&mut t, me, 0x4));
    assert_eq!(check(&mut t, weak, 0x1, 20), NtStatus::ACCESS_DENIED);
    assert_eq!(check(&mut t, Handle(0x7770), 0x1, 20), NtStatus::INVALID_HANDLE);
    let e = ok(t.event(0, true, false));
    assert_eq!(check(&mut t, e, 0x1, 20), NtStatus::OBJECT_TYPE_MISMATCH);
    t.m.write(SD, &[9u8; 20]).unwrap();
    assert_eq!(check(&mut t, tok, 0x1, 20), NtStatus::INVALID_SECURITY_DESCR);
    t.m.write(SD, &sd(&everyone)).unwrap();
    let c = RawCall::new(Sysno::NtAccessCheck, &[SD, tok.0, 1, 0, PRIV, PLEN, GRANTED, STATUS]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);

    // ThreadImpersonationToken: NULL ends the impersonation (RevertToSelf).
    let set = |t: &mut T, th: Handle, token: Handle| {
        t.m.write(QBUF + 0x300, &token.0.to_le_bytes()).unwrap();
        t.call(RawCall::new(Sysno::NtSetInformationThread, &[th.0, 5, QBUF + 0x300, 8]))
    };
    assert_eq!(set(&mut t, me, Handle::NULL), NtStatus::SUCCESS);
    assert_eq!(open(&mut t, me, 0x8).0, NtStatus::NO_TOKEN);
    // A token handle sets it again; it needs TOKEN_IMPERSONATE; a primary
    // token is the wrong kind.
    assert_eq!(set(&mut t, me, tok), NtStatus::SUCCESS);
    assert_ne!(ok(open(&mut t, me, 0x8)), Handle::NULL);
    let query_only = ok(open(&mut t, me, 0x8));
    assert_eq!(set(&mut t, me, query_only), NtStatus::ACCESS_DENIED);
    assert_eq!(set(&mut t, me, primary), NtStatus::ACCESS_DENIED);
    let primary = ok(t.handle_out(RawCall::new(Sysno::NtOpenProcessToken, &[u64::MAX, 0xC, OUT])));
    assert_eq!(set(&mut t, me, primary), NtStatus::BAD_TOKEN_TYPE);
    assert_eq!(set(&mut t, me, e), NtStatus::OBJECT_TYPE_MISMATCH);
    t.m.write(QBUF + 0x300, &[0; 8]).unwrap();
    let c = RawCall::new(Sysno::NtSetInformationThread, &[me.0, 5, QBUF + 0x300, 4]);
    assert_eq!(t.call(c), NtStatus::INFO_LENGTH_MISMATCH);
    // THREAD_SET_THREAD_TOKEN on the thread (0x80).
    let (h, _) = t.running_thread();
    let weak_thread =
        ok(t.handle_out(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0x1, 0, 0])));
    assert_eq!(set(&mut t, weak_thread, Handle::NULL), NtStatus::ACCESS_DENIED);
    assert_eq!(open(&mut t, h, 0x8).0, NtStatus::NO_TOKEN, "another thread is not impersonating");
    assert_eq!(open(&mut t, weak_thread, 0x8).0, NtStatus::ACCESS_DENIED, "QUERY_LIMITED_INFORMATION needed");

    // Anonymous: no token can be opened. A level past delegation, a NULL
    // quality of service, bad handles.
    assert_eq!(impersonate(&mut t, 0), NtStatus::SUCCESS);
    assert_eq!(open(&mut t, me, 0x8).0, NtStatus::CANT_OPEN_ANONYMOUS);
    assert_eq!(impersonate(&mut t, 4), NtStatus::BAD_IMPERSONATION_LEVEL);
    assert_eq!(t.call(RawCall::new(Sysno::NtImpersonateThread, &[me.0, me.0, 0])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(
        t.call(RawCall::new(Sysno::NtImpersonateThread, &[me.0, me.0, QOS + 2])),
        NtStatus::DATATYPE_MISALIGNMENT
    );
    t.m.write(QOS + 4, &2u32.to_le_bytes()).unwrap();
    assert_eq!(t.call(RawCall::new(Sysno::NtImpersonateThread, &[0x7770, me.0, QOS])), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(RawCall::new(Sysno::NtImpersonateThread, &[e.0, me.0, QOS])), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(open(&mut t, Handle(0x7770), 0x8).0, NtStatus::INVALID_HANDLE);
    assert_eq!(open(&mut t, e, 0x8).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(open(&mut t, Handle::CURRENT_PROCESS, 0x8).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let c = RawCall::new(Sysno::NtOpenThreadToken, &[me.0, 0x8, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
}
