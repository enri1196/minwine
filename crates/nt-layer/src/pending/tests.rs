//! The pending-request state machine driven by an injected executor (D255):
//! every transition, out-of-order and repeated completions, short I/O, end
//! of file, stale ids, copy-out faults, cancellation races, the bounds and
//! shutdown.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use super::*;
use crate::handles::DeviceFile;
use crate::sync::{Engine, SyncBackend};

const CTX: CallCtx = CallCtx { pid: 8, tid: 12 };
const IOSB: u64 = 0x2000;
const BUF: u64 = 0x3000;

/// One observable step of a publication, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Copy(u64, Vec<u8>),
    Reset,
    Set,
    Apc(u32, UserApc),
    Port(NtStatus, u64),
}

type Log = Rc<RefCell<Vec<Step>>>;

/// Guest memory as a map of faulting addresses; copies go to the log.
struct Mem {
    log: Log,
    faults: Vec<u64>,
}

impl CopyOut for Mem {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault> {
        if self.faults.contains(&addr) {
            return Err(CopyFault);
        }
        self.log.borrow_mut().push(Step::Copy(addr, data.to_vec()));
        Ok(())
    }
}

struct Notes {
    log: Log,
    engine: Engine,
    /// Threads that still take APCs.
    live: Vec<u32>,
}

impl Notify for Notes {
    fn reset_event(&mut self, e: &SyncObject) {
        self.engine.reset_event(e).unwrap();
        self.log.borrow_mut().push(Step::Reset);
    }
    fn set_event(&mut self, e: &SyncObject) {
        self.engine.set_event(e).unwrap();
        self.log.borrow_mut().push(Step::Set);
    }
    fn queue_apc(&mut self, tid: u32, apc: UserApc) -> Result<(), NtStatus> {
        if !self.live.contains(&tid) {
            return Err(NtStatus::INVALID_CID);
        }
        self.log.borrow_mut().push(Step::Apc(tid, apc));
        Ok(())
    }
    fn post_port(&mut self, _: &PortAssociation, status: NtStatus, information: u64) -> Result<(), NtStatus> {
        self.log.borrow_mut().push(Step::Port(status, information));
        Ok(())
    }
}

/// The registry, a log, guest memory and notifications: an injected
/// executor is the test itself, holding the jobs.
struct T {
    reqs: Requests,
    log: Log,
    mem: Mem,
    notes: Notes,
}

fn t() -> T {
    t_with(RequestLimits::default())
}

fn t_with(limits: RequestLimits) -> T {
    let log: Log = Rc::default();
    let engine = Engine::new();
    T {
        reqs: Requests::new(limits),
        mem: Mem { log: log.clone(), faults: Vec::new() },
        notes: Notes { log: log.clone(), engine, live: vec![CTX.tid] },
        log,
    }
}

fn read(length: usize) -> Operation {
    Operation::Read { offset: Some(0), length }
}

fn write(data: &[u8]) -> Operation {
    Operation::Write { offset: Some(0), data: data.to_vec(), length: data.len() }
}

/// An `IO_STATUS_BLOCK` is published as two copies, `Information` then
/// `Status` (D263).
fn info_bytes(information: u64) -> Vec<u8> {
    information.to_le_bytes().to_vec()
}

fn status_bytes(status: NtStatus) -> Vec<u8> {
    (status.to_raw() as u64).to_le_bytes().to_vec()
}

impl T {
    fn event(&self, signaled: bool) -> SyncObject {
        self.notes.engine.create_event(true, signaled).unwrap()
    }

    fn signaled(&self, e: &SyncObject) -> bool {
        // Setting reports the previous state; restore it.
        let was = self.notes.engine.set_event(e).unwrap();
        if !was {
            self.notes.engine.reset_event(e).unwrap();
        }
        was
    }

    fn prepare(&mut self, operation: Operation, event: Option<SyncObject>, apc: Option<ApcDescriptor>) -> RequestId {
        self.prepare_mode(operation, event, apc, Mode::Synchronous, true)
    }

    fn prepare_mode(
        &mut self,
        operation: Operation,
        event: Option<SyncObject>,
        apc: Option<ApcDescriptor>,
        mode: Mode,
        cancellable: bool,
    ) -> RequestId {
        self.reqs
            .prepare(Prepare {
                initiator: CTX,
                file: Object::NullDevice(DeviceFile::default()),
                access: Access(0x12_019F),
                mode,
                operation,
                io_status: IOSB,
                buffer: BUF,
                event,
                apc,
                port: None,
                cancellable,
            })
            .unwrap()
    }

    fn submit(&mut self, id: RequestId) -> Job {
        self.reqs.submit(id, &mut self.notes).unwrap()
    }

    fn publish(&mut self, id: RequestId) -> Report {
        self.reqs.publish(id, false, &mut self.mem, &mut self.notes).unwrap()
    }

    fn steps(&self) -> Vec<Step> {
        self.log.borrow().clone()
    }

    fn clear(&self) {
        self.log.borrow_mut().clear();
    }
}

/// Run a read job: `data` is what the "device" returns.
fn read_done(job: Job, data: &[u8]) -> Completion {
    let Operation::Read { length, .. } = job.operation else { panic!("a read") };
    let mut staging = vec![0u8; length];
    let n = data.len().min(length);
    staging[..n].copy_from_slice(&data[..n]);
    staging.truncate(n);
    let result = if n == 0 && length > 0 { Ok((NtStatus::END_OF_FILE, 0)) } else { Ok((NtStatus::SUCCESS, n as u64)) };
    Completion { id: job.id, result, staging }
}

#[test]
fn a_read_walks_every_state_in_order_and_publishes_data_iosb_event_then_apc() {
    let mut t = t();
    let event = t.event(true);
    let apc = ApcDescriptor { routine: 0x7000, context: 0x55 };
    let id = t.prepare(read(8), Some(event.clone()), Some(apc));
    assert_eq!(t.reqs.state(id), State::Prepared);
    assert!(t.signaled(&event), "nothing happens at prepare");

    let job = t.submit(id);
    assert_eq!(t.reqs.state(id), State::Submitted);
    assert!(!t.signaled(&event), "the event is reset when the operation begins");
    assert!(!t.reqs.get(id).unwrap().holds_staging(), "the executor holds the staging");

    t.reqs.complete(read_done(job, b"abcdefgh")).unwrap();
    assert_eq!(t.reqs.state(id), State::Terminal);
    assert!(!t.signaled(&event), "nothing is published at the terminal completion");

    t.clear();
    let report = t.publish(id);
    assert_eq!(t.reqs.state(id), State::Published);
    assert_eq!(
        t.steps(),
        vec![
            Step::Copy(BUF, b"abcdefgh".to_vec()),
            Step::Copy(IOSB + 8, info_bytes(8)),
            Step::Copy(IOSB, status_bytes(NtStatus::SUCCESS)),
            Step::Set,
            Step::Apc(CTX.tid, UserApc { routine: 0x7000, context: 0x55, argument1: IOSB, argument2: 0 }),
        ],
        "data and IOSB before the event, the event before the APC"
    );
    assert_eq!(report.status, NtStatus::SUCCESS);
    assert_eq!((report.copy, report.event, report.apc), (CopyOutcome::Written, true, Some(Ok(()))));
    assert!(t.signaled(&event));

    assert_eq!(t.reqs.retire(id), Ok(true));
    assert_eq!(t.reqs.state(id), State::Retired);
    assert!(t.reqs.is_empty() && t.reqs.staged() == 0, "slot and staging released");
}

#[test]
fn each_transition_is_refused_from_any_other_state_and_publication_happens_once() {
    let mut t = t();
    let id = t.prepare(write(b"xy"), None, None);
    let wrong = |s| Err(IoError::WrongState(s));
    assert_eq!(t.reqs.publish(id, false, &mut t.mem, &mut t.notes).map(|_| ()), wrong(State::Prepared));
    assert_eq!(t.reqs.retire(id).map(|_| ()), wrong(State::Prepared));
    assert_eq!(t.reqs.pend(id), wrong(State::Prepared));
    let job = t.submit(id);
    assert_eq!(t.reqs.submit(id, &mut t.notes).map(|_| ()), wrong(State::Submitted));
    assert_eq!(t.reqs.publish(id, false, &mut t.mem, &mut t.notes).map(|_| ()), wrong(State::Submitted));
    let Operation::Write { data, .. } = job.operation else { panic!() };
    assert_eq!(data, b"xy", "the executor owns the copied-in data");
    t.reqs.complete(Completion { id, result: Ok((NtStatus::SUCCESS, 2)), staging: data }).unwrap();
    // A repeated completion (a duplicate CQE) changes nothing.
    let again = Completion { id, result: Ok((NtStatus::SUCCESS, 99)), staging: Vec::new() };
    assert_eq!(t.reqs.complete(again), wrong(State::Terminal));
    assert_eq!(t.reqs.retire(id).map(|_| ()), wrong(State::Terminal));
    t.clear();
    t.publish(id);
    assert_eq!(
        t.steps(),
        vec![Step::Copy(IOSB + 8, info_bytes(2)), Step::Copy(IOSB, status_bytes(NtStatus::SUCCESS))],
        "a write copies only its IOSB"
    );
    assert_eq!(t.reqs.publish(id, false, &mut t.mem, &mut t.notes).map(|_| ()), wrong(State::Published));
    assert_eq!(t.steps().len(), 2, "exactly one terminal publication");
    assert_eq!(t.reqs.retire(id), Ok(true));
    assert_eq!(t.reqs.retire(id), Err(IoError::Stale));
}

#[test]
fn stale_ids_never_reach_a_newer_request_in_the_same_slot() {
    let mut t = t();
    let old = t.prepare(read(4), None, None);
    let job = t.submit(old);
    t.reqs.complete(read_done(job, b"1234")).unwrap();
    t.publish(old);
    t.reqs.retire(old).unwrap();

    let new = t.prepare(read(4), None, None);
    assert_ne!(old, new, "same slot, new generation");
    let job = t.submit(new);
    // A late completion of the old id is refused; the new request is intact.
    let late = Completion { id: old, result: Ok((NtStatus::SUCCESS, 4)), staging: b"OLD!".to_vec() };
    assert_eq!(t.reqs.complete(late), Err(IoError::Stale));
    assert_eq!(t.reqs.request_cancel(old), Err(IoError::Stale));
    assert_eq!(t.reqs.state(old), State::Retired);
    assert_eq!(t.reqs.state(new), State::Submitted);
    t.reqs.complete(read_done(job, b"new!")).unwrap();
    t.clear();
    t.publish(new);
    assert_eq!(t.steps()[0], Step::Copy(BUF, b"new!".to_vec()));
}

#[test]
fn completions_out_of_order_publish_each_request_its_own_data() {
    let mut t = t();
    let ids: Vec<_> = (0..4).map(|_| t.prepare(read(4), None, None)).collect();
    let mut jobs: Vec<_> = ids.iter().map(|&id| t.submit(id)).collect();
    // The executor finishes them last first.
    jobs.reverse();
    for (i, job) in jobs.into_iter().enumerate() {
        let tag = [b'a' + i as u8; 4];
        let id = job.id;
        t.reqs.complete(read_done(job, &tag)).unwrap();
        t.clear();
        t.publish(id);
        assert_eq!(t.steps()[0], Step::Copy(BUF, tag.to_vec()));
        assert_eq!(t.reqs.retire(id), Ok(true));
    }
    assert!(t.reqs.is_empty());
    for id in ids {
        assert_eq!(t.reqs.state(id), State::Retired);
    }
}

#[test]
fn short_reads_copy_what_was_read_and_end_of_file_publishes_no_notification() {
    let mut t = t();
    let event = t.event(false);
    // Short: 3 of 8 bytes.
    let id = t.prepare(read(8), Some(event.clone()), None);
    let job = t.submit(id);
    t.reqs.complete(read_done(job, b"abc")).unwrap();
    t.clear();
    let r = t.publish(id);
    assert_eq!(
        t.steps()[..3],
        [
            Step::Copy(BUF, b"abc".to_vec()),
            Step::Copy(IOSB + 8, info_bytes(3)),
            Step::Copy(IOSB, status_bytes(NtStatus::SUCCESS))
        ]
    );
    assert!(r.event && t.signaled(&event));
    t.reqs.retire(id).unwrap();

    // End of file: the IOSB says so (D45), the status is an error, so an
    // immediate request sets no event and queues no APC.
    let id = t.prepare(read(8), Some(event.clone()), Some(ApcDescriptor { routine: 1, context: 2 }));
    let job = t.submit(id);
    assert!(!t.signaled(&event));
    t.reqs.complete(read_done(job, b"")).unwrap();
    t.clear();
    let r = t.publish(id);
    assert_eq!(
        t.steps(),
        vec![Step::Copy(IOSB + 8, info_bytes(0)), Step::Copy(IOSB, status_bytes(NtStatus::END_OF_FILE))]
    );
    assert_eq!((r.status, r.event, r.apc), (NtStatus::END_OF_FILE, false, None));
    assert!(!t.signaled(&event), "left reset");
}

#[test]
fn an_immediate_failure_writes_nothing_and_notifies_nothing() {
    let mut t = t();
    let event = t.event(true);
    let id = t.prepare(write(b"z"), Some(event.clone()), Some(ApcDescriptor { routine: 1, context: 2 }));
    let job = t.submit(id);
    let Operation::Write { data, .. } = job.operation else { panic!() };
    t.reqs.complete(Completion { id, result: Err(NtStatus::DISK_FULL), staging: data }).unwrap();
    t.clear();
    let r = t.publish(id);
    assert!(t.steps().is_empty());
    assert_eq!((r.status, r.copy), (NtStatus::DISK_FULL, CopyOutcome::NotWritten));
    assert!(!t.signaled(&event), "reset at submission, not set");
}

#[test]
fn a_pended_request_always_publishes_once_with_its_iosb() {
    let mut t = t();
    let event = t.event(false);
    let apc = ApcDescriptor { routine: 0x7000, context: 9 };
    let id = t.prepare_mode(read(4), Some(event.clone()), Some(apc), Mode::Asynchronous, true);
    let job = t.submit(id);
    t.reqs.pend(id).unwrap();
    // A pended failure: the caller learns it only through the IOSB, the
    // event and the APC.
    t.reqs.complete(Completion { id: job.id, result: Err(NtStatus::END_OF_FILE), staging: Vec::new() }).unwrap();
    t.clear();
    let r = t.publish(id);
    assert_eq!(
        t.steps(),
        vec![
            Step::Copy(IOSB + 8, info_bytes(0)),
            Step::Copy(IOSB, status_bytes(NtStatus::END_OF_FILE)),
            Step::Set,
            Step::Apc(CTX.tid, UserApc { routine: 0x7000, context: 9, argument1: IOSB, argument2: 0 }),
        ]
    );
    assert!(r.event);
    // A synchronous file object's call never pends.
    let id = t.prepare(read(4), None, None);
    t.submit(id);
    assert_eq!(t.reqs.pend(id), Err(IoError::WrongState(State::Submitted)));
}

#[test]
fn copy_out_faults_are_recorded_and_stop_the_later_guest_copies() {
    // Data buffer unmapped (or protected) after submission: the staging is
    // host memory, so the operation is unaffected; publication records the
    // fault, writes no IOSB after it (D45) and the immediate caller gets an
    // access violation, with no event or APC.
    let mut t = t();
    let event = t.event(false);
    t.mem.faults = vec![BUF];
    let id = t.prepare(read(4), Some(event.clone()), Some(ApcDescriptor { routine: 1, context: 2 }));
    let job = t.submit(id);
    t.reqs.complete(read_done(job, b"data")).unwrap();
    t.clear();
    let r = t.publish(id);
    assert!(t.steps().is_empty());
    assert_eq!((r.status, r.copy), (NtStatus::ACCESS_VIOLATION, CopyOutcome::Faulted { addr: BUF }));
    assert!(!r.event && r.apc.is_none());
    assert_eq!(t.reqs.retire(id), Ok(true), "the staging is still released");

    // The IOSB itself invalid at completion.
    t.mem.faults = vec![IOSB];
    let id = t.prepare(write(b"w"), Some(event.clone()), None);
    let job = t.submit(id);
    let Operation::Write { data, .. } = job.operation else { panic!() };
    t.reqs.complete(Completion { id, result: Ok((NtStatus::SUCCESS, 1)), staging: data }).unwrap();
    let r = t.publish(id);
    assert_eq!((r.status, r.copy), (NtStatus::ACCESS_VIOLATION, CopyOutcome::Faulted { addr: IOSB }));
    assert!(!t.signaled(&event));

    // A pended request whose buffer faults: the IOSB still reports the
    // fault and the waiters are released, once.
    t.mem.faults = vec![BUF];
    let id = t.prepare_mode(read(4), Some(event.clone()), None, Mode::Asynchronous, true);
    let job = t.submit(id);
    t.reqs.pend(id).unwrap();
    t.reqs.complete(read_done(job, b"data")).unwrap();
    t.clear();
    let r = t.publish(id);
    assert_eq!(
        t.steps(),
        vec![
            Step::Copy(IOSB + 8, info_bytes(0)),
            Step::Copy(IOSB, status_bytes(NtStatus::ACCESS_VIOLATION)),
            Step::Set
        ]
    );
    assert_eq!(r.copy, CopyOutcome::Faulted { addr: BUF });
}

#[test]
fn an_apc_to_a_thread_that_ended_is_recorded_as_lost() {
    let mut t = t();
    t.notes.live.clear();
    let id = t.prepare(write(b"a"), None, Some(ApcDescriptor { routine: 1, context: 2 }));
    let job = t.submit(id);
    let Operation::Write { data, .. } = job.operation else { panic!() };
    t.reqs.complete(Completion { id, result: Ok((NtStatus::SUCCESS, 1)), staging: data }).unwrap();
    assert_eq!(t.publish(id).apc, Some(Err(NtStatus::INVALID_CID)));
}

impl T {
    /// A request of an asynchronous file object with a port (D267 item 5).
    fn prepare_port(&mut self, operation: Operation, skip_on_success: bool) -> RequestId {
        let port = PortAssociation {
            port: self.notes.engine.create_port(1),
            key: 0xFFFF_0000_1234_5678,
            context: 0x8000_0000_0000_0040,
            skip_on_success,
        };
        self.reqs
            .prepare(Prepare {
                initiator: CTX,
                file: Object::NullDevice(DeviceFile::default()),
                access: Access(0x12_019F),
                mode: Mode::Asynchronous,
                operation,
                io_status: IOSB,
                buffer: BUF,
                event: Some(self.event(false)),
                apc: None,
                port: Some(port),
                cancellable: true,
            })
            .unwrap()
    }
}

#[test]
fn a_port_packet_follows_the_event_and_never_accompanies_an_apc() {
    let mut t = t();
    let id = t.prepare_port(write(b"pp"), false);
    let job = t.submit(id);
    let Operation::Write { data, .. } = job.operation else { panic!() };
    t.reqs.complete(Completion { id, result: Ok((NtStatus::SUCCESS, 2)), staging: data }).unwrap();
    t.clear();
    let r = t.publish(id);
    assert_eq!(
        t.steps(),
        vec![
            Step::Copy(IOSB + 8, info_bytes(2)),
            Step::Copy(IOSB, status_bytes(NtStatus::SUCCESS)),
            Step::Set,
            Step::Port(NtStatus::SUCCESS, 2)
        ]
    );
    assert_eq!((r.apc, r.port), (None, Some(Ok(()))));
}

#[test]
fn skip_on_success_drops_only_an_immediate_success_and_a_fault_posts_its_status() {
    // An immediate success with FILE_SKIP_COMPLETION_PORT_ON_SUCCESS posts
    // nothing; the same request pended posts (D267 item 5).
    for pended in [false, true] {
        let mut t = t();
        let id = t.prepare_port(write(b"abc"), true);
        let job = t.submit(id);
        if pended {
            t.reqs.pend(id).unwrap();
        }
        let Operation::Write { data, .. } = job.operation else { panic!() };
        t.reqs.complete(Completion { id, result: Ok((NtStatus::SUCCESS, 3)), staging: data }).unwrap();
        let r = t.publish(id);
        assert_eq!(r.port, pended.then_some(Ok(())), "pended={pended}");
    }
    // An immediate error posts nothing; a pended one posts its status.
    for pended in [false, true] {
        let mut t = t();
        let id = t.prepare_port(read(4), false);
        let job = t.submit(id);
        if pended {
            t.reqs.pend(id).unwrap();
        }
        t.reqs.complete(Completion { id: job.id, result: Err(NtStatus::ACCESS_DENIED), staging: Vec::new() }).unwrap();
        t.clear();
        let r = t.publish(id);
        assert_eq!(r.port.is_some(), pended);
        assert_eq!(t.steps().contains(&Step::Port(NtStatus::ACCESS_DENIED, 0)), pended);
    }
    // A pended read whose buffer faults posts what its IOSB got.
    let mut t = t();
    t.mem.faults.push(BUF);
    let id = t.prepare_port(read(4), false);
    let job = t.submit(id);
    t.reqs.pend(id).unwrap();
    t.reqs.complete(read_done(job, b"wxyz")).unwrap();
    t.clear();
    t.publish(id);
    assert_eq!(
        t.steps(),
        vec![
            Step::Copy(IOSB + 8, info_bytes(0)),
            Step::Copy(IOSB, status_bytes(NtStatus::ACCESS_VIOLATION)),
            Step::Set,
            Step::Port(NtStatus::ACCESS_VIOLATION, 0)
        ]
    );
}

#[test]
fn cancel_competes_with_completion_and_never_frees_the_staging_early() {
    // Cancel first, then the cancel's own completion, then the original's:
    // the request stays submitted (the executor still owns its staging)
    // until the original completion hands the staging back.
    let mut t = t();
    let id = t.prepare(write(b"payload"), None, None);
    let job = t.submit(id);
    let CancelOutcome::Requested(ticket) = t.reqs.request_cancel(id).unwrap() else { panic!() };
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::AlreadyRequested));
    assert_eq!(t.reqs.cancel_done(ticket, true), Ok(false));
    assert_eq!(t.reqs.state(id), State::Submitted, "a cancel completion is not a terminal completion");
    assert!(!t.reqs.get(id).unwrap().holds_staging());
    assert_eq!(t.reqs.staged(), 7, "the staging budget is still held");
    assert_eq!(t.reqs.cancel_done(ticket, true), Err(IoError::Stale), "one completion per cancel");
    let Operation::Write { data, .. } = job.operation else { panic!() };
    t.reqs.complete(Completion { id, result: Err(NtStatus::CANCELLED), staging: data }).unwrap();
    assert_eq!(t.reqs.get(id).unwrap().cancel_found(), Some(true));
    t.publish(id);
    assert_eq!(t.reqs.retire(id), Ok(true));
    assert_eq!(t.reqs.staged(), 0);

    // The original wins: it completes and is published before the cancel's
    // completion; retirement waits for the cancel's completion, so its
    // ticket stays valid.
    let id = t.prepare(write(b"won"), None, None);
    let job = t.submit(id);
    let CancelOutcome::Requested(ticket) = t.reqs.request_cancel(id).unwrap() else { panic!() };
    let Operation::Write { data, .. } = job.operation else { panic!() };
    t.reqs.complete(Completion { id, result: Ok((NtStatus::SUCCESS, 3)), staging: data }).unwrap();
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::TooLate));
    t.clear();
    let r = t.publish(id);
    assert_eq!(r.status, NtStatus::SUCCESS, "a cancel never overrides a completed operation");
    assert_eq!(t.reqs.retire(id), Ok(false), "the cancel operation is still outstanding");
    assert_eq!(t.reqs.state(id), State::Published);
    assert_eq!(t.reqs.cancel_done(ticket, false), Ok(true), "its completion retires the request");
    assert_eq!(t.reqs.state(id), State::Retired);
    assert!(t.reqs.is_empty());
}

#[test]
fn a_prepared_request_cancels_at_once_and_the_blocking_executor_cannot_cancel() {
    let mut t = t();
    let id = t.prepare(write(b"never"), None, None);
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::Cancelled));
    assert_eq!(t.reqs.state(id), State::Terminal);
    assert_eq!(t.reqs.submit(id, &mut t.notes).map(|_| ()), Err(IoError::WrongState(State::Terminal)));
    t.clear();
    let r = t.publish(id);
    assert_eq!((r.status, r.copy), (NtStatus::CANCELLED, CopyOutcome::NotWritten));
    assert!(t.steps().is_empty());
    assert_eq!(t.reqs.retire(id), Ok(true));

    let id = t.prepare_mode(read(1), None, None, Mode::Synchronous, false);
    t.submit(id);
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::NotCancellable));
}

#[test]
fn closing_a_file_or_ending_a_thread_requests_cancellation_of_its_requests_only() {
    let mut t = t();
    let file = |name: &str| {
        let dir = std::env::temp_dir();
        let f = std::fs::File::open(&dir).unwrap();
        let path = crate::vfs::NtPath::File {
            root: crate::vfs::Root::C,
            components: vec![name.into()],
            trailing_separator: false,
        };
        Arc::new(crate::FileObject::new(f, path, true, 0, None))
    };
    let (a, b) = (file("a"), file("b"));
    let mut ids = Vec::new();
    for (f, tid) in [(&a, 12), (&b, 12), (&a, 16)] {
        let id = t
            .reqs
            .prepare(Prepare {
                initiator: CallCtx { pid: 8, tid },
                file: Object::File(f.clone()),
                access: Access(0x12_019F),
                mode: Mode::Synchronous,
                operation: read(1),
                io_status: IOSB,
                buffer: BUF,
                event: None,
                apc: None,
                port: None,
                cancellable: true,
            })
            .unwrap();
        t.submit(id);
        ids.push(id);
    }
    let cancelled: Vec<_> = t.reqs.cancel_file(&a).into_iter().map(|(id, _)| id).collect();
    assert_eq!(cancelled, vec![ids[0], ids[2]]);
    let by_thread: Vec<_> = t.reqs.cancel_thread(12).into_iter().collect();
    assert_eq!(by_thread[0], (ids[0], CancelOutcome::AlreadyRequested));
    assert!(matches!(by_thread[1], (id, CancelOutcome::Requested(_)) if id == ids[1]));
    // The request keeps its file object whatever happens to handles.
    assert!(matches!(t.reqs.get(ids[0]).unwrap().file(), Object::File(f) if Arc::ptr_eq(f, &a)));
}

#[test]
fn admission_checks_the_bounds_and_records_nothing() {
    let mut t = t_with(RequestLimits { max_requests: 2, max_staging: 10, ..RequestLimits::default() });
    assert_eq!(t.reqs.admits(10), Ok(()));
    assert_eq!(t.reqs.admits(11), Err(NtStatus::INSUFFICIENT_RESOURCES));
    assert!(t.reqs.is_empty() && t.reqs.staged() == 0, "admission records nothing (D312)");
    let _a = t.prepare(read(6), None, None);
    assert_eq!(t.reqs.admits(4), Ok(()));
    assert_eq!(t.reqs.admits(5), Err(NtStatus::INSUFFICIENT_RESOURCES), "6 staged, 4 left");
    let _b = t.prepare(read(0), None, None);
    assert_eq!(t.reqs.admits(0), Err(NtStatus::INSUFFICIENT_RESOURCES), "two requests at most");
    t.reqs.close();
    assert_eq!(t.reqs.admits(0), Err(NtStatus::PROCESS_IS_TERMINATING));
}

#[test]
fn the_request_and_staging_bounds_refuse_before_anything_happens() {
    let mut t = t_with(RequestLimits { max_requests: 2, max_staging: 10, ..RequestLimits::default() });
    let event = t.event(true);
    let a = t.prepare(read(6), None, None);
    let over = Prepare {
        initiator: CTX,
        file: Object::NullDevice(DeviceFile::default()),
        access: Access(0),
        mode: Mode::Synchronous,
        operation: read(5),
        io_status: IOSB,
        buffer: BUF,
        event: Some(event.clone()),
        apc: None,
        port: None,
        cancellable: true,
    };
    assert_eq!(t.reqs.prepare(over), Err(NtStatus::INSUFFICIENT_RESOURCES), "11 bytes of staging over 10");
    assert!(t.signaled(&event), "a refused request resets nothing");
    let b = t.prepare(read(4), None, None);
    assert_eq!(t.reqs.staged(), 10);
    let mut third = t.reqs.prepare(Prepare {
        initiator: CTX,
        file: Object::NullDevice(DeviceFile::default()),
        access: Access(0),
        mode: Mode::Synchronous,
        operation: read(0),
        io_status: IOSB,
        buffer: BUF,
        event: None,
        apc: None,
        port: None,
        cancellable: true,
    });
    assert_eq!(third, Err(NtStatus::INSUFFICIENT_RESOURCES), "two requests at most");
    for id in [a, b] {
        assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::Cancelled));
        t.publish(id);
        t.reqs.retire(id).unwrap();
    }
    third = Ok(t.prepare(read(10), None, None));
    assert!(third.is_ok(), "retirement gives the budget back");
}

#[test]
fn after_shutdown_commits_nothing_is_written_or_notified_and_requests_still_retire() {
    let mut t = t();
    let event = t.event(false);
    let apc = ApcDescriptor { routine: 1, context: 2 };
    let id = t.prepare_mode(read(4), Some(event.clone()), Some(apc), Mode::Asynchronous, true);
    let job = t.submit(id);
    t.reqs.pend(id).unwrap();
    t.reqs.close();
    assert_eq!(
        t.reqs.prepare(Prepare {
            initiator: CTX,
            file: Object::NullDevice(DeviceFile::default()),
            access: Access(0),
            mode: Mode::Synchronous,
            operation: read(1),
            io_status: IOSB,
            buffer: BUF,
            event: None,
            apc: None,
            port: None,
            cancellable: true,
        }),
        Err(NtStatus::PROCESS_IS_TERMINATING)
    );
    // The executor's late completion still returns the staging.
    t.reqs.complete(read_done(job, b"late")).unwrap();
    t.clear();
    let r = t.publish(id);
    assert!(r.suppressed && t.steps().is_empty(), "no guest write and no notification after the commit");
    assert!(!t.signaled(&event));
    assert_eq!(t.reqs.retire(id), Ok(true));

    // The same for a thread the process no longer serves (D72).
    let mut t = self::t();
    let id = t.prepare(read(4), None, Some(apc));
    let job = t.submit(id);
    t.reqs.complete(read_done(job, b"late")).unwrap();
    let r = t.reqs.publish(id, true, &mut t.mem, &mut t.notes).unwrap();
    assert!(r.suppressed && t.steps().iter().all(|s| *s == Step::Reset || !matches!(s, Step::Copy(..))));
}

/// D1415.
#[test]
fn a_request_whose_stack_is_gone_writes_nothing_and_still_tells_its_event() {
    let block32 = nt_abi::iosb32(0x5000);
    for (io_status, range, gone) in [
        (IOSB, IOSB..IOSB + 16, true),
        (IOSB, BUF..BUF + 1, true),
        (IOSB, IOSB + 16..IOSB + 32, false),
        (block32, 0x4000..0x6000, true),
        (block32, 0x6000..0x7000, false),
    ] {
        let mut t = t();
        let e = t.event(false);
        let id = t
            .reqs
            .prepare(Prepare {
                initiator: CTX,
                file: Object::NullDevice(DeviceFile::default()),
                access: Access(0x12_019F),
                mode: Mode::Asynchronous,
                operation: read(4),
                io_status,
                buffer: BUF,
                event: Some(e.clone()),
                apc: None,
                port: None,
                cancellable: true,
            })
            .unwrap();
        let job = t.submit(id);
        t.reqs.pend(id).unwrap();
        let asked = t.reqs.memory_gone(range);
        assert_eq!(asked.iter().map(|(id, _)| *id).collect::<Vec<_>>(), if gone { vec![id] } else { vec![] });
        assert_eq!(t.reqs.get(id).unwrap().has_memory(), !gone);
        t.clear();
        // The operation wins over the cancel.
        t.reqs.complete(read_done(job, b"data")).unwrap();
        let report = t.publish(id);
        assert_eq!(report.copy, if gone { CopyOutcome::NotWritten } else { CopyOutcome::Written });
        assert_eq!(t.steps().iter().any(|s| matches!(s, Step::Copy(..))), !gone);
        assert!(report.event && t.signaled(&e));
    }
}

#[test]
fn a_completion_from_another_thread_races_publication_exactly_once() {
    // Executors on other threads finish requests in any order while the
    // owner publishes; every request is published exactly once and the
    // registry ends empty. The registry itself is used under one lock, as
    // the NT layer uses it.
    struct Shared {
        reqs: Requests,
        published: Vec<RequestId>,
    }
    struct NoMem;
    impl CopyOut for NoMem {
        fn write(&mut self, _: u64, _: &[u8]) -> Result<(), CopyFault> {
            Ok(())
        }
    }
    struct NoNotes;
    impl Notify for NoNotes {
        fn reset_event(&mut self, _: &SyncObject) {}
        fn set_event(&mut self, _: &SyncObject) {}
        fn queue_apc(&mut self, _: u32, _: UserApc) -> Result<(), NtStatus> {
            Ok(())
        }
        fn post_port(&mut self, _: &PortAssociation, _: NtStatus, _: u64) -> Result<(), NtStatus> {
            Ok(())
        }
    }
    for round in 0..50 {
        let shared = Arc::new(Mutex::new(Shared { reqs: Requests::default(), published: Vec::new() }));
        let mut jobs = Vec::new();
        for _ in 0..16 {
            let mut s = shared.lock().unwrap();
            let id = s
                .reqs
                .prepare(Prepare {
                    initiator: CTX,
                    file: Object::NullDevice(DeviceFile::default()),
                    access: Access(0),
                    mode: Mode::Asynchronous,
                    operation: read(16),
                    io_status: IOSB,
                    buffer: BUF,
                    event: None,
                    apc: None,
                    port: None,
                    cancellable: true,
                })
                .unwrap();
            jobs.push(s.reqs.submit(id, &mut NoNotes).unwrap());
            s.reqs.pend(id).unwrap();
        }
        let workers: Vec<_> = jobs
            .into_iter()
            .enumerate()
            .map(|(i, job)| {
                let shared = shared.clone();
                std::thread::spawn(move || {
                    if (i + round) % 3 == 0 {
                        std::thread::yield_now();
                    }
                    let id = job.id;
                    let mut s = shared.lock().unwrap();
                    // Odd requests also get a cancel racing their completion.
                    let ticket = match i % 2 {
                        1 => match s.reqs.request_cancel(id) {
                            Ok(CancelOutcome::Requested(t)) => Some(t),
                            other => panic!("{other:?}"),
                        },
                        _ => None,
                    };
                    s.reqs.complete(read_done(job, &[i as u8; 16])).unwrap();
                    s.reqs.publish(id, false, &mut NoMem, &mut NoNotes).unwrap();
                    s.published.push(id);
                    let retired = s.reqs.retire(id).unwrap();
                    if let Some(t) = ticket {
                        assert!(!retired);
                        drop(s);
                        std::thread::yield_now();
                        let mut s = shared.lock().unwrap();
                        assert_eq!(s.reqs.cancel_done(t, false), Ok(true));
                    }
                })
            })
            .collect();
        for w in workers {
            w.join().unwrap();
        }
        let s = shared.lock().unwrap();
        let mut seen = s.published.clone();
        seen.sort_by_key(|id| (id.index, id.generation));
        seen.dedup();
        assert_eq!(seen.len(), 16, "each request published exactly once");
        assert!(s.reqs.is_empty() && s.reqs.staged() == 0);
    }
}

/// Everything a request owns is owned: no lifetime ties a request, a job or
/// a completion to the frame that prepared it (D256).
fn owned<T: Send + 'static>() {}

#[test]
fn a_pended_request_publishes_only_to_what_it_captured_after_the_submitting_frame_returns() {
    // D256 (Task 09 item 3): a request of an asynchronous file object that
    // has returned pending keeps no reference into its caller's frame. The
    // frame below prepares, submits and pends two requests from locals,
    // then returns and drops every local; another thread completes them.
    // Each publication goes only to the guest addresses and the event
    // captured at submission, the APC gets the captured IOSB address, a
    // stale id is refused and a racing cancel keeps the staging alive until
    // the original completion.
    owned::<Requests>();
    owned::<Job>();
    owned::<Completion>();

    /// Guest memory: what was written where, in order.
    type Writes = Vec<(u64, Vec<u8>)>;
    #[derive(Clone, Default)]
    struct Guest(Arc<Mutex<Writes>>);
    impl CopyOut for Guest {
        fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault> {
            self.0.lock().unwrap().push((addr, data.to_vec()));
            Ok(())
        }
    }
    struct SendNotes {
        engine: Engine,
        steps: Arc<Mutex<Vec<Step>>>,
    }
    impl Notify for SendNotes {
        fn reset_event(&mut self, e: &SyncObject) {
            self.engine.reset_event(e).unwrap();
            self.steps.lock().unwrap().push(Step::Reset);
        }
        fn set_event(&mut self, e: &SyncObject) {
            self.engine.set_event(e).unwrap();
            self.steps.lock().unwrap().push(Step::Set);
        }
        fn queue_apc(&mut self, tid: u32, apc: UserApc) -> Result<(), NtStatus> {
            self.steps.lock().unwrap().push(Step::Apc(tid, apc));
            Ok(())
        }
        fn post_port(&mut self, _: &PortAssociation, status: NtStatus, information: u64) -> Result<(), NtStatus> {
            self.steps.lock().unwrap().push(Step::Port(status, information));
            Ok(())
        }
    }
    struct Owner {
        reqs: Requests,
        notes: SendNotes,
    }

    // Guest addresses of two OVERLAPPED-like blocks and a read buffer; the
    // frame's own guest stack is elsewhere and is never written.
    const READ_IOSB: u64 = 0x5_0000;
    const READ_BUF: u64 = 0x5_1000;
    const WRITE_IOSB: u64 = 0x5_2000;
    const FRAME: std::ops::Range<u64> = 0x7_0000..0x8_0000;
    let engine = Engine::new();
    let read_event = engine.create_event(true, true).unwrap();
    let write_event = engine.create_event(true, true).unwrap();
    let owner = Arc::new(Mutex::new(Owner {
        reqs: Requests::default(),
        notes: SendNotes { engine: engine.clone(), steps: Arc::default() },
    }));

    /// The submitting frame: every argument lives in a local, the write's
    /// source in a host copy of guest memory the frame then overwrites (its
    /// stack is reused) and drops. It returns only the ids and jobs, as the
    /// NT layer returns `STATUS_PENDING`.
    fn submit_frame(owner: &Mutex<Owner>, read_event: &SyncObject, write_event: &SyncObject) -> [(RequestId, Job); 2] {
        let mut frame_bytes = b"frame data".to_vec();
        let read_args = Box::new((READ_IOSB, READ_BUF, 6usize, read_event.clone()));
        let write_args = Box::new((WRITE_IOSB, write_event.clone()));
        let mut o = owner.lock().unwrap();
        let Owner { reqs, notes } = &mut *o;
        let mut go = |io_status, buffer, operation, event: &SyncObject, routine| {
            let id = reqs
                .prepare(Prepare {
                    initiator: CTX,
                    file: Object::NullDevice(DeviceFile::default()),
                    access: Access(0x12_019F),
                    mode: Mode::Asynchronous,
                    operation,
                    io_status,
                    buffer,
                    event: Some(event.clone()),
                    apc: Some(ApcDescriptor { routine, context: io_status ^ 1 }),
                    port: None,
                    cancellable: true,
                })
                .unwrap();
            let job = reqs.submit(id, notes).unwrap();
            reqs.pend(id).unwrap();
            (id, job)
        };
        let read = go(
            read_args.0,
            read_args.1,
            Operation::Read { offset: Some(0), length: read_args.2 },
            &read_args.3,
            0x7100,
        );
        let write = go(
            write_args.0,
            0,
            Operation::Write { offset: Some(0), data: frame_bytes.clone(), length: frame_bytes.len() },
            &write_args.1,
            0x7200,
        );
        // The frame's stack is reused before it returns.
        frame_bytes.fill(0xCC);
        drop((frame_bytes, read_args, write_args));
        [read, write]
    }

    let [(read_id, read_job), (write_id, write_job)] = submit_frame(&owner, &read_event, &write_event);
    {
        let o = owner.lock().unwrap();
        assert_eq!(*o.notes.steps.lock().unwrap(), vec![Step::Reset, Step::Reset]);
        assert_eq!((o.reqs.state(read_id), o.reqs.state(write_id)), (State::Submitted, State::Submitted));
    }
    assert!(!engine.set_event(&read_event).unwrap() && !engine.set_event(&write_event).unwrap());
    engine.reset_event(&read_event).unwrap();
    engine.reset_event(&write_event).unwrap();
    let Operation::Write { data: write_data, .. } = &write_job.operation else { panic!("a write") };
    assert_eq!(write_data, b"frame data", "the write owns a copy, not the frame's bytes");

    // Another thread is the executor: the read completes normally; the
    // write gets a cancel first, the cancel's own completion, then the
    // original's (the operation lost the race).
    let guest = Guest::default();
    let executor = {
        let (owner, mut guest) = (owner.clone(), guest.clone());
        std::thread::spawn(move || {
            let mut o = owner.lock().unwrap();
            let Owner { reqs, notes } = &mut *o;
            reqs.complete(read_done(read_job, b"pended")).unwrap();
            let report = reqs.publish(read_id, false, &mut guest, notes).unwrap();
            assert_eq!((report.status, report.copy, report.event), (NtStatus::SUCCESS, CopyOutcome::Written, true));
            assert_eq!(reqs.retire(read_id), Ok(true));

            let CancelOutcome::Requested(ticket) = reqs.request_cancel(write_id).unwrap() else { panic!("requested") };
            assert_eq!(reqs.cancel_done(ticket, true), Ok(false));
            assert_eq!(reqs.state(write_id), State::Submitted, "the executor still owns the staging");
            assert_eq!(reqs.staged(), 10);
            let Operation::Write { data, .. } = write_job.operation else { panic!("a write") };
            reqs.complete(Completion { id: write_id, result: Err(NtStatus::CANCELLED), staging: data }).unwrap();
            let report = reqs.publish(write_id, false, &mut guest, notes).unwrap();
            assert_eq!((report.status, report.event), (NtStatus::CANCELLED, true));
            assert_eq!(reqs.retire(write_id), Ok(true));

            // Late and repeated completions of the retired ids are stale.
            let late = Completion { id: read_id, result: Ok((NtStatus::SUCCESS, 1)), staging: b"x".to_vec() };
            assert_eq!(reqs.complete(late), Err(IoError::Stale));
            assert_eq!(reqs.request_cancel(write_id), Err(IoError::Stale));
            assert_eq!(reqs.cancel_done(ticket, true), Err(IoError::Stale));
        })
    };
    executor.join().unwrap();

    let writes = guest.0.lock().unwrap().clone();
    assert_eq!(
        writes,
        vec![
            (READ_BUF, b"pended".to_vec()),
            (READ_IOSB + 8, info_bytes(6)),
            (READ_IOSB, status_bytes(NtStatus::SUCCESS)),
            (WRITE_IOSB + 8, info_bytes(0)),
            (WRITE_IOSB, status_bytes(NtStatus::CANCELLED)),
        ],
        "only the captured addresses, data before IOSB"
    );
    assert!(writes.iter().all(|(a, _)| !FRAME.contains(a)), "the frame's stack is never written");
    let o = owner.lock().unwrap();
    let apc = |routine, io_status: u64| {
        Step::Apc(CTX.tid, UserApc { routine, context: io_status ^ 1, argument1: io_status, argument2: 0 })
    };
    assert_eq!(
        o.notes.steps.lock().unwrap()[2..],
        [Step::Set, apc(0x7100, READ_IOSB), Step::Set, apc(0x7200, WRITE_IOSB)],
        "each event and APC is the one captured, the APC naming the captured IOSB"
    );
    assert!(
        engine.set_event(&read_event).unwrap() && engine.set_event(&write_event).unwrap(),
        "both captured events set"
    );
    assert!(o.reqs.is_empty() && o.reqs.staged() == 0);
}

// D361, D362: requests their calling thread waits for on the executor.

const WAITED: Waited = Waited { close_cancels: false, file_event: true };

#[test]
fn a_cancel_while_the_caller_holds_a_waited_request_is_deferred_to_the_hand_off() {
    let mut t = t();
    let id = t.prepare(read(8), None, None);
    t.reqs.set_waited(id, WAITED).unwrap();
    let _job = t.submit(id);
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::Deferred));
    assert!(CancelOutcome::Deferred.found());
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::AlreadyRequested), "twice: one cancel");
    // The hand-off ends it: no executor, no waiter.
    let w = Arc::new(Waiter::default());
    assert_eq!(t.reqs.hand_off(id, w), Ok(Err(())));
    assert!(t.reqs.take_waiter(id).is_none());
    t.reqs.complete(Completion { id, result: Err(NtStatus::CANCELLED), staging: Vec::new() }).unwrap();
    t.clear();
    let r = t.publish(id);
    // The call waited: a pended failure, its IO_STATUS_BLOCK written (D363).
    assert_eq!((r.status, r.copy), (NtStatus::CANCELLED, CopyOutcome::Written));
    assert_eq!(
        t.steps(),
        vec![Step::Copy(IOSB + 8, info_bytes(0)), Step::Copy(IOSB, status_bytes(NtStatus::CANCELLED))]
    );
    assert_eq!(t.reqs.retire(id), Ok(true), "nothing outstanding");
    assert_eq!(t.reqs.hand_off(id, Arc::new(Waiter::default())), Err(IoError::Stale));
}

#[test]
fn a_held_request_whose_try_completes_wins_over_a_deferred_cancel() {
    let mut t = t();
    let id = t.prepare(read(8), None, None);
    t.reqs.set_waited(id, WAITED).unwrap();
    let job = t.submit(id);
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::Deferred));
    // The caller's try had data: the operation completes normally.
    t.reqs.complete(read_done(job, b"data")).unwrap();
    assert_eq!(t.reqs.request_cancel(id), Ok(CancelOutcome::TooLate));
    let r = t.publish(id);
    assert_eq!((r.status, r.copy), (NtStatus::SUCCESS, CopyOutcome::Written));
    assert_eq!(t.reqs.retire(id), Ok(true));
}

#[test]
fn after_the_hand_off_a_cancel_is_a_ticket_and_the_completion_goes_to_the_waiter() {
    let mut t = t();
    let id = t.prepare(read(8), None, None);
    assert_eq!(t.reqs.hand_off(id, Arc::new(Waiter::default())), Err(IoError::WrongState(State::Prepared)));
    t.reqs.set_waited(id, WAITED).unwrap();
    assert_eq!(t.reqs.set_waited(id, WAITED), Ok(()), "still prepared");
    let job = t.submit(id);
    assert_eq!(t.reqs.set_waited(id, WAITED), Err(IoError::WrongState(State::Submitted)));
    let w = Arc::new(Waiter::default());
    assert_eq!(t.reqs.hand_off(id, w.clone()), Ok(Ok(())));
    assert_eq!(t.reqs.hand_off(id, w.clone()), Err(IoError::WrongState(State::Submitted)), "once");
    let CancelOutcome::Requested(ticket) = t.reqs.request_cancel(id).unwrap() else { panic!("a ticket") };
    // The executor's completion goes to the waiting thread, once.
    let waiter = t.reqs.take_waiter(id).expect("the waiter");
    assert!(t.reqs.take_waiter(id).is_none());
    let caller = std::thread::spawn(move || w.wait());
    waiter.deliver(Completion { id: job.id, result: Err(NtStatus::CANCELLED), staging: vec![0; 8] });
    let c = caller.join().unwrap();
    assert_eq!(c.result, Err(NtStatus::CANCELLED));
    t.reqs.complete(c).unwrap();
    t.publish(id);
    assert_eq!(t.reqs.retire(id), Ok(false), "its cancel is outstanding");
    assert_eq!(t.reqs.cancel_done(ticket, true), Ok(true));
}

#[test]
fn cancel_synchronous_reaches_only_the_thread_s_waited_synchronous_requests() {
    let mut t = t();
    let plain = t.prepare(read(1), None, None);
    t.submit(plain);
    let asynchronous = t.prepare_mode(read(1), None, None, Mode::Asynchronous, true);
    t.submit(asynchronous);
    let waited = t.prepare(read(1), None, None);
    t.reqs.set_waited(waited, WAITED).unwrap();
    t.submit(waited);
    assert!(t.reqs.cancel_synchronous(CTX.tid + 4, None).is_empty(), "another thread");
    assert!(t.reqs.cancel_synchronous(CTX.tid, Some(IOSB + 16)).is_empty(), "another status block");
    let found = t.reqs.cancel_synchronous(CTX.tid, Some(IOSB));
    assert_eq!(found, vec![(waited, CancelOutcome::Deferred)]);
}

#[test]
fn the_last_close_cancels_a_waited_request_only_when_it_says_so() {
    let mut t = t();
    let file = Arc::new(crate::FileObject::new(
        tempfile(),
        crate::vfs::NtPath::File { root: crate::vfs::Root::C, components: vec!["f".into()], trailing_separator: false },
        false,
        0x20,
        None,
    ));
    let mut go = |close_cancels| {
        let id = t
            .reqs
            .prepare(Prepare {
                initiator: CTX,
                file: Object::File(file.clone()),
                access: Access(0x12_019F),
                mode: Mode::Synchronous,
                operation: read(1),
                io_status: IOSB,
                buffer: BUF,
                event: None,
                apc: None,
                port: None,
                cancellable: true,
            })
            .unwrap();
        t.reqs.set_waited(id, Waited { close_cancels, file_event: true }).unwrap();
        t.reqs.submit(id, &mut t.notes).unwrap();
        id
    };
    let stays = go(false);
    let ends = go(true);
    assert_eq!(t.reqs.cancel_file(&file), vec![(ends, CancelOutcome::Deferred)]);
    assert_eq!(t.reqs.state(stays), State::Submitted);
}

fn tempfile() -> std::fs::File {
    let path =
        std::env::temp_dir().join(format!("minwine-pending-{}-{:?}", std::process::id(), std::thread::current().id()));
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    f
}

/// D392: a held asynchronous request (its caller tries it first) defers a
/// cancel to its release, which then ends it without the executor; one
/// released without a cancel goes on to pend; one its caller completes is
/// no longer held.
#[test]
fn a_held_asynchronous_request_defers_a_cancel_to_its_release() {
    let mut t = t();
    // A cancel while held: deferred, then the release reports it.
    let id = t.prepare_mode(read(4), None, None, Mode::Asynchronous, true);
    t.reqs.hold(id).unwrap();
    let _job = t.submit(id);
    assert!(matches!(t.reqs.request_cancel(id).unwrap(), CancelOutcome::Deferred));
    assert_eq!(t.reqs.release(id).unwrap(), Err(()));
    assert!(matches!(t.reqs.release(id), Err(IoError::WrongState(_))), "released once");
    // No cancel: released, then pended for the executor.
    let id = t.prepare_mode(read(4), None, None, Mode::Asynchronous, true);
    t.reqs.hold(id).unwrap();
    let _job = t.submit(id);
    assert_eq!(t.reqs.release(id).unwrap(), Ok(()));
    t.reqs.pend(id).unwrap();
    assert!(matches!(t.reqs.request_cancel(id).unwrap(), CancelOutcome::Requested(_)), "the executor's now");
    // Completed by its caller: terminal, no longer held.
    let id = t.prepare_mode(read(4), None, None, Mode::Asynchronous, true);
    t.reqs.hold(id).unwrap();
    let job = t.submit(id);
    t.reqs.complete(read_done(job, b"abcd")).unwrap();
    assert!(matches!(t.reqs.release(id), Err(IoError::WrongState(State::Terminal))));
    // Only a prepared asynchronous request can be held.
    let id = t.prepare_mode(read(4), None, None, Mode::Asynchronous, true);
    let _job = t.submit(id);
    assert!(matches!(t.reqs.hold(id), Err(IoError::WrongState(State::Submitted))));
    let id = t.prepare(read(4), None, None);
    assert!(matches!(t.reqs.hold(id), Err(IoError::WrongState(State::Prepared))), "not a synchronous one");
}
