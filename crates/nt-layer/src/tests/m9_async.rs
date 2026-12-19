//! M9 Tasks 10 and 11 (D257, D258, D260, D261): requests of asynchronous file objects go to an
//! injected executor and return `STATUS_PENDING`; their completion is
//! published later; `NtCancelIoFileEx` reaches them; executor refusals and
//! cancel/complete permutations through the decoder.

use std::sync::Mutex as StdMutex;

use nt_types::sync::event;

use super::*;
use crate::pending::{AsyncJob, CancelTicket, CopyFault, CopyOut, Executor};
use crate::sync::SyncBackend;

const OFF: u64 = BUF + 0x8000;
/// An address no request uses as its `IO_STATUS_BLOCK`.
const NO_REQUEST: u64 = 0x30_0020;
const ROUTINE: u64 = 0x7000_1000;
/// Reads of an asynchronous file object are tried on the calling thread
/// first and complete there when the page cache holds their bytes (D392).
/// These tests drive the executor, so they read where the try finds
/// nothing: past the end of the file. The executor here is a fake, and the
/// data its completions publish is what each test hands it.
const PAST_END: i64 = 1 << 20;

/// An injected executor: it holds the jobs and the tickets; the test is its
/// completion queue.
#[derive(Debug, Default)]
struct Fake {
    jobs: StdMutex<Vec<AsyncJob>>,
    tickets: StdMutex<Vec<CancelTicket>>,
    /// `ready` answers this.
    refuse_ready: StdMutex<Option<NtStatus>>,
    /// `submit` hands the job back with this.
    refuse_submit: StdMutex<Option<NtStatus>>,
    /// `cancel` cannot take tickets.
    refuse_cancel: StdMutex<bool>,
    /// Jobs taken by `submit_unwoken`, and the wakes since.
    unwoken: StdMutex<usize>,
    wakes: StdMutex<usize>,
}

impl Executor for Fake {
    fn ready(&self) -> Result<(), NtStatus> {
        match *self.refuse_ready.lock().unwrap() {
            Some(s) => Err(s),
            None => Ok(()),
        }
    }
    fn submit(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        if let Some(s) = *self.refuse_submit.lock().unwrap() {
            return Err((job, s));
        }
        self.jobs.lock().unwrap().push(job);
        Ok(())
    }
    fn submit_unwoken(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        self.submit(job)?;
        *self.unwoken.lock().unwrap() += 1;
        Ok(())
    }
    fn wake(&self) {
        *self.wakes.lock().unwrap() += 1;
    }
    fn cancel(&self, ticket: CancelTicket) -> bool {
        if *self.refuse_cancel.lock().unwrap() {
            return false;
        }
        self.tickets.lock().unwrap().push(ticket);
        true
    }
}

/// Guarded copies into the test's guest memory.
struct Mem<'a>(&'a VecMemory);
impl CopyOut for Mem<'_> {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault> {
        GuestMemory::write(self.0, addr, data).map_err(|_| CopyFault)
    }
}

impl T {
    fn with_fake(name: &str) -> (T, Arc<Fake>) {
        let mut t = T::new(name);
        let fake = Arc::new(Fake::default());
        t.b.set_executor(fake.clone());
        (t, fake)
    }

    fn async_file(&mut self, rel: &str, data: &[u8], access: u32) -> Handle {
        std::fs::write(self._dirs.path(rel), data).unwrap();
        let f = std::fs::OpenOptions::new().read(true).write(true).open(self._dirs.path(rel)).unwrap();
        self.b.insert_host_file(f, rel, 0, access).unwrap()
    }

    fn async_event(&mut self, signaled: bool) -> Handle {
        let call = RawCall::new(
            Sysno::NtCreateEvent,
            &[OUT, event::ALL_ACCESS as u64, 0, event::NOTIFICATION as u64, signaled as u64],
        );
        assert_eq!(self.call(call), NtStatus::SUCCESS);
        Handle(self.m.read_u64(OUT).unwrap())
    }

    fn is_set(&self, h: Handle) -> bool {
        let Ok(Object::Sync(s)) = self.b.handles().get(h).map(|e| e.object.clone()) else { panic!("an event") };
        self.b.engine().read_event(&s.obj).unwrap().1
    }

    fn rw(&mut self, nr: Sysno, h: Handle, e: Handle, iosb: u64, len: u64, offset: i64) -> NtStatus {
        self.m.write_u64(OFF, offset as u64).unwrap();
        self.call(RawCall::new(nr, &[h.0, e.0, ROUTINE, 0x55, iosb, BUF, len, OFF, 0]))
    }

    fn cancel(&mut self, h: Handle, request: u64) -> NtStatus {
        self.call(RawCall::new(Sysno::NtCancelIoFileEx, &[h.0, request, OUT]))
    }

    fn iosb_at(&self, at: u64) -> (NtStatus, u64) {
        (NtStatus(self.m.read_u32(at).unwrap()), self.m.read_pod(information(at)).unwrap())
    }

    fn take_job(fake: &Fake) -> AsyncJob {
        fake.jobs.lock().unwrap().remove(0)
    }

    fn finish(&mut self, job: AsyncJob, result: Result<(NtStatus, u64), NtStatus>, data: &[u8]) -> pending::Report {
        let c = pending::Completion { id: job.job.id, result, staging: data.to_vec() };
        self.b.complete_request(c, &mut Mem(&self.m)).unwrap()
    }
}

const RW_ACCESS: u32 = acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE;

#[test]
fn an_asynchronous_read_pends_with_the_executor_and_publishes_at_its_completion() {
    let (mut t, fake) = T::with_fake("async-pend");
    let f = t.async_file("work/a.bin", b"0123456789", RW_ACCESS);
    let e = t.async_event(true);
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 4, PAST_END + 3), NtStatus::PENDING);
    assert!(!t.is_set(e), "reset when the operation began");
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), vec![0xEE; 16], "the IOSB is not written at STATUS_PENDING");
    assert!(t.b.next_user_apc(&CTX).is_none());
    let job = T::take_job(&fake);
    assert_eq!(job.job.operation, pending::Operation::Read { offset: Some(PAST_END + 3), length: 4 });
    assert_eq!(t.b.requests().state(job.job.id), pending::State::Submitted);
    let r = t.finish(job, Ok((NtStatus::SUCCESS, 4)), b"3456");
    assert_eq!((r.status, r.event, r.apc), (NtStatus::SUCCESS, true, Some(Ok(()))));
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), b"3456");
    assert_eq!(t.iosb_at(IOSB), (NtStatus::SUCCESS, 4));
    assert!(t.is_set(e));
    assert_eq!(t.b.next_user_apc(&CTX).map(|a| (a.routine, a.argument1)), Some((ROUTINE, IOSB)));
    assert!(t.b.requests().is_empty());
}

#[test]
fn a_pended_failure_still_writes_the_iosb_and_notifies_once() {
    let (mut t, fake) = T::with_fake("async-fail");
    let f = t.async_file("work/a.bin", b"", RW_ACCESS);
    let e = t.async_event(false);
    t.m.write(BUF, b"data").unwrap();
    assert_eq!(t.rw(Sysno::NtWriteFile, f, e, IOSB, 4, 0), NtStatus::PENDING);
    let job = T::take_job(&fake);
    let id = job.job.id;
    let r = t.finish(job, Err(NtStatus::DISK_FULL), b"data");
    assert_eq!((r.status, r.event), (NtStatus::DISK_FULL, true));
    assert_eq!(t.iosb_at(IOSB), (NtStatus::DISK_FULL, 0));
    // A repeated (or late) completion of the same id is stale.
    let again = pending::Completion { id, result: Ok((NtStatus::SUCCESS, 4)), staging: Vec::new() };
    assert_eq!(t.b.complete_request(again, &mut Mem(&t.m)).map(|_| ()), Err(pending::IoError::Stale));
    assert_eq!(t.iosb_at(IOSB), (NtStatus::DISK_FULL, 0), "unchanged");
}

#[test]
fn executor_refusals_fail_the_call_without_a_guest_write() {
    let (mut t, fake) = T::with_fake("async-refuse");
    let f = t.async_file("work/a.bin", b"abc", RW_ACCESS);
    let e = t.async_event(true);
    // A disabled ring: refused before anything happens (D257).
    *fake.refuse_ready.lock().unwrap() = Some(NtStatus::NOT_SUPPORTED);
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 3, PAST_END), NtStatus::NOT_SUPPORTED);
    assert!(t.is_set(e), "nothing reset");
    assert!(t.b.requests().is_empty());
    // A full queue: the job comes back; an immediate failure (D255).
    *fake.refuse_ready.lock().unwrap() = None;
    *fake.refuse_submit.lock().unwrap() = Some(NtStatus::INSUFFICIENT_RESOURCES);
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 3, PAST_END), NtStatus::INSUFFICIENT_RESOURCES);
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), vec![0xEE; 16]);
    assert!(!t.is_set(e), "reset at submission, not set after an immediate error");
    assert!(t.b.next_user_apc(&CTX).is_none());
    assert!(t.b.requests().is_empty() && t.b.requests().staged() == 0);
}

/// Inside `with_deferred_wake` a submitted job is queued unwoken and the
/// executor is woken once, by `wake_deferred`, after the dispatch; outside
/// it the ordinary `submit` wakes it.
#[test]
fn a_deferred_wake_reaches_the_executor_after_the_dispatch() {
    let (mut t, fake) = T::with_fake("async-defer");
    let f = t.async_file("work/a.bin", b"abc", RW_ACCESS);
    let e = t.async_event(true);
    let st = pending::with_deferred_wake(|| t.rw(Sysno::NtWriteFile, f, e, IOSB, 3, PAST_END));
    assert_eq!(st, NtStatus::PENDING);
    assert_eq!((*fake.unwoken.lock().unwrap(), *fake.wakes.lock().unwrap()), (1, 0), "queued, not yet woken");
    pending::wake_deferred();
    assert_eq!(*fake.wakes.lock().unwrap(), 1);
    pending::wake_deferred();
    assert_eq!(*fake.wakes.lock().unwrap(), 1, "one wake per deferral");
    assert_eq!(t.rw(Sysno::NtWriteFile, f, e, IOSB + 0x40, 3, PAST_END), NtStatus::PENDING);
    assert_eq!(*fake.unwoken.lock().unwrap(), 1, "outside a deferral: `submit`");
    assert_eq!(fake.jobs.lock().unwrap().len(), 2);
    // A refusal inside a deferral owes no wake.
    *fake.refuse_submit.lock().unwrap() = Some(NtStatus::INSUFFICIENT_RESOURCES);
    let st = pending::with_deferred_wake(|| t.rw(Sysno::NtWriteFile, f, e, IOSB + 0x80, 3, PAST_END));
    assert_eq!(st, NtStatus::INSUFFICIENT_RESOURCES);
    pending::wake_deferred();
    assert_eq!(*fake.wakes.lock().unwrap(), 1);
}

#[test]
fn what_the_executor_cannot_express_completes_on_the_calling_thread() {
    let (mut t, fake) = T::with_fake("async-blocking");
    let f = t.async_file("work/a.bin", b"abc", RW_ACCESS);
    // Write to the end of the file: the end is chosen with the other writers.
    t.m.write(BUF, b"de").unwrap();
    let end = nt_types::file::FILE_WRITE_TO_END_OF_FILE;
    assert_eq!(t.rw(Sysno::NtWriteFile, f, Handle::NULL, IOSB, 2, end), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(t._dirs.path("work/a.bin")).unwrap(), b"abcde");
    // An append-only handle.
    let g = t.async_file("work/b.bin", b"x", acc::FILE_APPEND_DATA | acc::SYNCHRONIZE);
    t.m.write(BUF, b"y").unwrap();
    assert_eq!(t.rw(Sysno::NtWriteFile, g, Handle::NULL, IOSB, 1, 0), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(t._dirs.path("work/b.bin")).unwrap(), b"xy");
    assert!(fake.jobs.lock().unwrap().is_empty(), "none reached the executor");
    // A zero-length write completes before its call returns (D264).
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.rw(Sysno::NtWriteFile, f, Handle::NULL, IOSB, 0, 3), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), [0u8; 16], "(STATUS_SUCCESS, 0)");
    assert!(fake.jobs.lock().unwrap().is_empty(), "none reached the executor");
    assert_eq!(std::fs::read(t._dirs.path("work/a.bin")).unwrap(), b"abcde");
}

#[test]
fn a_zero_length_read_pends_with_the_executor_and_a_zero_length_write_does_not() {
    // D264 (native: Windows Server 2025 24H2 pended a zero-length overlapped
    // read and completed a zero-length overlapped write at once).
    let (mut t, fake) = T::with_fake("async-zero");
    let f = t.async_file("work/a.bin", b"0123456789", RW_ACCESS);
    let e = t.async_event(true);
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    t.m.write(BUF, &[0xEE; 4]).unwrap();
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 0, 5), NtStatus::PENDING);
    assert!(!t.is_set(e), "reset when the operation began");
    assert_eq!(t.poll_handle(f), NtStatus::TIMEOUT, "the file object's event is reset too");
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), vec![0xEE; 16], "the IOSB is not written at STATUS_PENDING");
    assert!(t.b.next_user_apc(&CTX).is_none(), "no APC before completion");
    let job = T::take_job(&fake);
    assert_eq!(job.job.operation, pending::Operation::Read { offset: Some(5), length: 0 });
    assert_eq!(t.b.requests().state(job.job.id), pending::State::Submitted);
    // Its completion: 0 bytes, published in D255's order.
    let r = t.finish(job, Ok((NtStatus::SUCCESS, 0)), b"");
    assert_eq!((r.status, r.event, r.apc), (NtStatus::SUCCESS, true, Some(Ok(()))));
    assert_eq!(t.iosb_at(IOSB), (NtStatus::SUCCESS, 0));
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), vec![0xEE; 4], "no byte written");
    assert!(t.is_set(e));
    assert_eq!(t.poll_handle(f), NtStatus::SUCCESS);
    assert_eq!(
        t.b.next_user_apc(&CTX).map(|a| (a.routine, a.argument1)),
        Some((ROUTINE, IOSB)),
        "on the issuing thread"
    );
    assert!(t.b.requests().is_empty());

    // A zero-length write: before the call returns, without the executor,
    // with its event set and its APC queued.
    let e2 = t.async_event(false);
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.rw(Sysno::NtWriteFile, f, e2, IOSB, 0, 3), NtStatus::SUCCESS);
    assert_eq!(t.iosb_at(IOSB), (NtStatus::SUCCESS, 0));
    assert!(t.is_set(e2));
    assert_eq!(t.b.next_user_apc(&CTX).map(|a| (a.routine, a.argument1)), Some((ROUTINE, IOSB)));
    assert!(fake.jobs.lock().unwrap().is_empty(), "the write never reached the executor");
    assert_eq!(std::fs::read(t._dirs.path("work/a.bin")).unwrap(), b"0123456789");

    // A disabled ring refuses a zero-length read as any other (D257, D264).
    *fake.refuse_ready.lock().unwrap() = Some(NtStatus::NOT_SUPPORTED);
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 0, 0), NtStatus::NOT_SUPPORTED);
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), vec![0xEE; 16]);
    assert!(t.is_set(e), "nothing reset");
    assert_eq!(t.rw(Sysno::NtWriteFile, f, Handle::NULL, IOSB, 0, 0), NtStatus::SUCCESS, "a write does not need it");
    assert!(t.b.requests().is_empty());
}

#[test]
fn nt_cancel_io_file_ex_finds_pending_requests_by_file_and_iosb() {
    let (mut t, fake) = T::with_fake("async-cancel");
    let f = t.async_file("work/a.bin", b"abcdef", RW_ACCESS);
    let other = t.async_file("work/b.bin", b"zz", RW_ACCESS);
    assert_eq!(t.cancel(f, 0), NtStatus::NOT_FOUND, "nothing pending");
    t.m.map(0x30_0000, 32);
    let (a, b) = (0x30_0000, 0x30_0010);
    assert_eq!(t.rw(Sysno::NtReadFile, f, Handle::NULL, a, 2, PAST_END), NtStatus::PENDING);
    assert_eq!(t.rw(Sysno::NtReadFile, f, Handle::NULL, b, 2, PAST_END + 2), NtStatus::PENDING);
    assert_eq!(t.cancel(other, 0), NtStatus::NOT_FOUND, "another file's requests are not reached");
    assert_eq!(t.cancel(f, NO_REQUEST), NtStatus::NOT_FOUND, "no request has that IO_STATUS_BLOCK");
    t.m.write(OUT, &[0xEE; 16]).unwrap();
    assert_eq!(t.cancel(f, b), NtStatus::SUCCESS);
    assert_eq!(t.iosb_at(OUT), (NtStatus::SUCCESS, 0), "its own IO_STATUS_BLOCK");
    let tickets = fake.tickets.lock().unwrap().clone();
    let jobs: Vec<AsyncJob> = std::mem::take(&mut *fake.jobs.lock().unwrap());
    assert_eq!(tickets.len(), 1);
    assert_eq!(tickets[0].request(), jobs[1].job.id, "only the request at b");
    // Asked again before the cancel completes: still found.
    assert_eq!(t.cancel(f, b), NtStatus::SUCCESS);
    assert_eq!(fake.tickets.lock().unwrap().len(), 1, "one cancel operation per request");
    // Every request on the file, from another thread of the process.
    let reg = t.b.register_thread(0x1F_FFFF, 0, 0, 0).unwrap();
    assert_eq!(
        t.call_as(&CallCtx { pid: 8, tid: reg.tid }, RawCall::new(Sysno::NtCancelIoFileEx, &[f.0, 0, OUT])),
        NtStatus::SUCCESS
    );
    assert_eq!(fake.tickets.lock().unwrap().len(), 2);
    let mut jobs = jobs.into_iter();
    let (ja, jb) = (jobs.next().unwrap(), jobs.next().unwrap());
    // The operation at a won: it completed normally after the cancel.
    let r = t.finish(ja, Ok((NtStatus::SUCCESS, 2)), b"ab");
    assert_eq!(r.status, NtStatus::SUCCESS, "a cancel never overrides a completed operation");
    assert_eq!(t.iosb_at(a), (NtStatus::SUCCESS, 2));
    // The one at b lost: cancelled with nothing moved.
    let r = t.finish(jb, Err(NtStatus::CANCELLED), b"");
    assert_eq!(r.status, NtStatus::CANCELLED);
    assert_eq!(t.iosb_at(b), (NtStatus::CANCELLED, 0));
    // Both stay until their cancels complete; a cancel now is too late.
    assert_eq!(t.b.requests().len(), 2);
    assert_eq!(t.cancel(f, 0), NtStatus::NOT_FOUND, "terminal requests are not found");
    let tickets = fake.tickets.lock().unwrap().clone();
    for (i, ticket) in tickets.iter().enumerate() {
        assert_eq!(t.b.cancel_completed(*ticket, i == 0), Ok(true), "each cancel's completion retires its request");
    }
    assert!(t.b.requests().is_empty() && t.b.requests().staged() == 0);
}

#[test]
fn cancel_before_completion_keeps_the_staging_until_the_original_completion() {
    let (mut t, fake) = T::with_fake("async-cancel-first");
    let f = t.async_file("work/a.bin", b"abcdef", RW_ACCESS);
    let e = t.async_event(false);
    t.m.write(BUF, b"wxyz").unwrap();
    assert_eq!(t.rw(Sysno::NtWriteFile, f, e, IOSB, 4, 0), NtStatus::PENDING);
    assert_eq!(t.cancel(f, 0), NtStatus::SUCCESS);
    let ticket = fake.tickets.lock().unwrap()[0];
    // The cancel's own completion first: the request is not ended.
    assert_eq!(t.b.cancel_completed(ticket, true), Ok(false));
    let job = T::take_job(&fake);
    assert_eq!(t.b.requests().state(job.job.id), pending::State::Submitted, "the executor still owns the staging");
    assert_eq!(t.b.requests().staged(), 4);
    assert!(!t.is_set(e));
    let r = t.finish(job, Err(NtStatus::CANCELLED), b"wxyz");
    assert_eq!((r.status, r.event), (NtStatus::CANCELLED, true));
    assert!(t.b.requests().is_empty(), "retired with its original completion");
    // The cancel's completion again: stale.
    assert_eq!(t.b.cancel_completed(ticket, true), Err(pending::IoError::Stale));
}

#[test]
fn a_cancel_the_executor_cannot_take_completes_as_not_found() {
    let (mut t, fake) = T::with_fake("async-cancel-refused");
    let f = t.async_file("work/a.bin", b"abc", RW_ACCESS);
    assert_eq!(t.rw(Sysno::NtReadFile, f, Handle::NULL, IOSB, 1, PAST_END), NtStatus::PENDING);
    *fake.refuse_cancel.lock().unwrap() = true;
    assert_eq!(t.cancel(f, 0), NtStatus::SUCCESS, "the request was reached; the executor decides");
    let job = T::take_job(&fake);
    let id = job.job.id;
    t.finish(job, Ok((NtStatus::SUCCESS, 1)), b"a");
    assert_eq!(t.b.requests().state(id), pending::State::Retired, "no ticket left outstanding");
}

#[test]
fn closing_the_last_handle_asks_the_executor_to_cancel_and_the_request_keeps_its_file() {
    let (mut t, fake) = T::with_fake("async-close");
    let f = t.async_file("work/a.bin", b"abc", RW_ACCESS);
    let e = t.async_event(false);
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 3, PAST_END), NtStatus::PENDING);
    assert_eq!(t.call(RawCall::new(Sysno::NtClose, &[f.0])), NtStatus::SUCCESS);
    assert_eq!(fake.tickets.lock().unwrap().len(), 1, "the last close asked to cancel (D258)");
    // The handle number is reused by another object; the request still
    // names its own file object.
    let g = t.async_file("work/b.bin", b"zzz", RW_ACCESS);
    let job = T::take_job(&fake);
    let Object::File(obj) = t.b.requests().get(job.job.id).unwrap().file().clone() else { panic!() };
    assert_eq!(
        *obj.path.lock().unwrap(),
        vfs::NtPath::File { root: vfs::Root::C, components: vec!["work/a.bin".into()], trailing_separator: false }
    );
    let _ = g;
    t.finish(job, Err(NtStatus::CANCELLED), b"");
    assert!(t.is_set(e));
    let ticket = fake.tickets.lock().unwrap()[0];
    assert_eq!(t.b.cancel_completed(ticket, true), Ok(true));
}

#[test]
fn a_request_survives_its_thread_and_shutdown_suppresses_publication() {
    let (mut t, fake) = T::with_fake("async-thread");
    let f = t.async_file("work/a.bin", b"abc", RW_ACCESS);
    let e = t.async_event(false);
    let reg = t.b.register_thread(0x1F_FFFF, 0, 0, 0).unwrap();
    let other = CallCtx { pid: 8, tid: reg.tid };
    t.m.write_u64(OFF, PAST_END as u64).unwrap();
    let read = RawCall::new(Sysno::NtReadFile, &[f.0, e.0, 0, 0, IOSB, BUF, 3, OFF, 0]);
    assert_eq!(t.call_as(&other, read), NtStatus::PENDING);
    // The thread ends (D258: its request is not cancelled).
    let exit = RawCall::new(Sysno::NtTerminateThread, &[Handle::CURRENT_THREAD.0, 0]);
    let _ = t.call_as(&other, exit);
    assert!(fake.tickets.lock().unwrap().is_empty(), "no cancel at thread exit");
    let job = T::take_job(&fake);
    let r = t.finish(job, Ok((NtStatus::SUCCESS, 3)), b"abc");
    assert!(!r.suppressed && r.event);
    assert_eq!(t.iosb_at(IOSB), (NtStatus::SUCCESS, 3));
    assert!(t.is_set(e));

    // After the exit commits, a late completion writes and signals nothing.
    let e2 = t.async_event(false);
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.rw(Sysno::NtReadFile, f, e2, IOSB, 3, PAST_END), NtStatus::PENDING);
    let exit = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 0]);
    let _ = t.call(exit);
    let job = T::take_job(&fake);
    let r = t.finish(job, Ok((NtStatus::SUCCESS, 3)), b"abc");
    assert!(r.suppressed);
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), vec![0xEE; 16]);
    assert!(!t.is_set(e2));
    assert!(t.b.requests().is_empty());
}

// ---- M9 Task 11 (D260, D261)

impl T {
    /// A wait on `h` that must not block: `STATUS_SUCCESS` or `STATUS_TIMEOUT`.
    fn poll_handle(&mut self, h: Handle) -> NtStatus {
        let timeout = field!(buf(), Buf.slot_a).cast::<i64>();
        self.m.write_pod(timeout, &0).unwrap();
        self.call(RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, timeout.addr()]))
    }

    fn cancel_mine(&mut self, ctx: &CallCtx, h: Handle) -> NtStatus {
        self.call_as(ctx, RawCall::new(Sysno::NtCancelIoFile, &[h.0, OUT]))
    }
}

#[test]
fn nt_create_file_opens_an_asynchronous_file_object_whose_handle_waits_for_its_requests() {
    let (mut t, fake) = T::with_fake("async-open");
    std::fs::write(t._dirs.path("work/a.bin"), b"0123456789").unwrap();
    // Neither FILE_SYNCHRONOUS_IO_* option (D260); SYNCHRONIZE is not needed.
    let (s, f) = t.create(0, r"\??\C:\work\a.bin", RW_ACCESS, disp::FILE_OPEN, opt::FILE_NON_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.query_file(f, info_class::FILE_MODE_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap() & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT), 0);
    // Its own event: not signalled when it is created.
    assert_eq!(t.poll_handle(f), NtStatus::TIMEOUT);
    // A read with no offset is refused before anything happens (D255).
    let s = t.call(RawCall::new(Sysno::NtReadFile, &[f.0, 0, 0, 0, IOSB, BUF, 4, 0, 0]));
    assert_eq!(s, NtStatus::INVALID_PARAMETER);
    // A pended read: the handle is reset at submission and set at publication,
    // also when the request has an event of its own.
    let e = t.async_event(true);
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 4, PAST_END + 2), NtStatus::PENDING);
    assert_eq!(t.poll_handle(f), NtStatus::TIMEOUT, "pending");
    let job = T::take_job(&fake);
    t.finish(job, Ok((NtStatus::SUCCESS, 4)), b"2345");
    assert_eq!(t.poll_handle(f), NtStatus::SUCCESS, "set at publication");
    assert!(t.is_set(e));
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), b"2345");
    // An immediate error leaves it reset (the request's event rule, D255).
    let g = t.create(0, r"\??\C:\work\a.bin", acc::FILE_READ_DATA | acc::SYNCHRONIZE, disp::FILE_OPEN, 0).1;
    t.m.write(BUF, b"zz").unwrap();
    assert_eq!(t.rw(Sysno::NtWriteFile, g, Handle::NULL, IOSB, 2, 0), NtStatus::ACCESS_DENIED);
    assert_eq!(t.poll_handle(g), NtStatus::TIMEOUT, "refused before it began: never reset or set");
    *fake.refuse_submit.lock().unwrap() = Some(NtStatus::INSUFFICIENT_RESOURCES);
    assert_eq!(t.rw(Sysno::NtReadFile, f, Handle::NULL, IOSB, 2, PAST_END), NtStatus::INSUFFICIENT_RESOURCES);
    assert_eq!(t.poll_handle(f), NtStatus::TIMEOUT, "reset at submission, not set after an immediate error");
    *fake.refuse_submit.lock().unwrap() = None;
    // An immediate success (a zero-length write, D264): set before the call
    // returns.
    assert_eq!(t.rw(Sysno::NtWriteFile, f, Handle::NULL, IOSB, 0, 0), NtStatus::SUCCESS);
    assert_eq!(t.poll_handle(f), NtStatus::SUCCESS);
    // A duplicate handle names the same object and the same event.
    t.m.write_u64(OUT, 0).unwrap();
    let dup = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, f.0, u64::MAX, OUT, 0, 0, 2]);
    assert_eq!(t.call(dup), NtStatus::SUCCESS);
    let d = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.rw(Sysno::NtReadFile, f, Handle::NULL, IOSB, 1, PAST_END), NtStatus::PENDING);
    assert_eq!(t.poll_handle(d), NtStatus::TIMEOUT);
    let job = T::take_job(&fake);
    t.finish(job, Ok((NtStatus::SUCCESS, 1)), b"0");
    assert_eq!(t.poll_handle(d), NtStatus::SUCCESS);
    // A synchronous file object stays always signalled.
    let s = t.open(r"\??\C:\work\a.bin", acc::FILE_READ_DATA);
    assert_eq!(t.poll_handle(s), NtStatus::SUCCESS);
    assert!(fake.jobs.lock().unwrap().is_empty());
}

#[test]
fn nt_cancel_io_file_reaches_only_the_calling_threads_requests_on_the_file() {
    let (mut t, fake) = T::with_fake("async-cancel-mine");
    let f = t.async_file("work/a.bin", b"abcdef", RW_ACCESS);
    let other = t.async_file("work/b.bin", b"zz", RW_ACCESS);
    let reg = t.b.register_thread(0x1F_FFFF, 0, 0, 0).unwrap();
    let them = CallCtx { pid: 8, tid: reg.tid };
    // Nothing pending: still success, with its IO_STATUS_BLOCK written (D261).
    t.m.write(OUT, &[0xEE; 16]).unwrap();
    assert_eq!(t.cancel_mine(&CTX, f), NtStatus::SUCCESS);
    assert_eq!(t.iosb_at(OUT), (NtStatus::SUCCESS, 0));
    t.m.map(0x30_0000, 48);
    let (a, b, c) = (0x30_0000, 0x30_0010, 0x30_0020);
    // a: mine on f; b: theirs on f; c: mine on the other file.
    assert_eq!(t.rw(Sysno::NtReadFile, f, Handle::NULL, a, 2, PAST_END), NtStatus::PENDING);
    t.m.write_u64(OFF, PAST_END as u64 + 2).unwrap();
    let theirs = RawCall::new(Sysno::NtReadFile, &[f.0, 0, 0, 0, b, BUF, 2, OFF, 0]);
    assert_eq!(t.call_as(&them, theirs), NtStatus::PENDING);
    assert_eq!(t.rw(Sysno::NtReadFile, other, Handle::NULL, c, 2, PAST_END), NtStatus::PENDING);
    let jobs: Vec<AsyncJob> = std::mem::take(&mut *fake.jobs.lock().unwrap());
    assert_eq!(t.cancel_mine(&CTX, f), NtStatus::SUCCESS);
    let tickets = fake.tickets.lock().unwrap().clone();
    assert_eq!(tickets.len(), 1, "only this thread's request on this file");
    assert_eq!(tickets[0].request(), jobs[0].job.id);
    // Asked again before it completes: no second cancel operation.
    assert_eq!(t.cancel_mine(&CTX, f), NtStatus::SUCCESS);
    assert_eq!(fake.tickets.lock().unwrap().len(), 1);
    // The other thread's CancelIo reaches its own request only.
    assert_eq!(t.cancel_mine(&them, f), NtStatus::SUCCESS);
    let tickets = fake.tickets.lock().unwrap().clone();
    assert_eq!(tickets.len(), 2);
    assert_eq!(tickets[1].request(), jobs[1].job.id);
    // The call did not wait: every request is still submitted.
    for j in &jobs {
        assert_eq!(t.b.requests().state(j.job.id), pending::State::Submitted);
    }
    // Completion as usual: one cancelled, one won, the untouched one done.
    let mut it = jobs.into_iter();
    let (ja, jb, jc) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
    assert_eq!(t.finish(ja, Err(NtStatus::CANCELLED), b"").status, NtStatus::CANCELLED);
    assert_eq!(t.iosb_at(a), (NtStatus::CANCELLED, 0));
    assert_eq!(t.finish(jb, Ok((NtStatus::SUCCESS, 2)), b"cd").status, NtStatus::SUCCESS);
    assert_eq!(t.finish(jc, Ok((NtStatus::SUCCESS, 2)), b"zz").status, NtStatus::SUCCESS);
    for ticket in tickets {
        assert_eq!(t.b.cancel_completed(ticket, true), Ok(true));
    }
    assert!(t.b.requests().is_empty());
    // Handles that are not files.
    let e = t.async_event(false);
    assert_eq!(t.cancel_mine(&CTX, e), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.cancel_mine(&CTX, Handle::CURRENT_THREAD), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.cancel_mine(&CTX, Handle(0x7FF0)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(RawCall::new(Sysno::NtCancelIoFile, &[f.0, 0])), NtStatus::ACCESS_VIOLATION);
}

/// A transfer of a regular file longer than one round (D985) reaches the
/// executor whole: the job carries the caller's length, the round and the
/// guest buffer, only one round is staged, and the completion's staging is
/// the last round, published at its place in the buffer; the status block
/// reports the whole count, and the event and APC come once.
#[test]
fn a_transfer_longer_than_a_round_reaches_the_executor_whole_and_publishes_its_last_round() {
    let (mut t, fake) = T::with_fake("async-rounds");
    t.b.set_io_round(4);
    let f = t.async_file("work/a.bin", b"", RW_ACCESS);
    let e = t.async_event(false);
    t.m.write(BUF, &[0xEE; 12]).unwrap();
    assert_eq!(t.rw(Sysno::NtReadFile, f, e, IOSB, 10, PAST_END), NtStatus::PENDING);
    let job = T::take_job(&fake);
    assert_eq!(job.job.operation, pending::Operation::Read { offset: Some(PAST_END), length: 10 });
    assert_eq!((job.job.round, job.job.buffer), (4, BUF));
    assert_eq!(t.b.requests().staged(), 4, "one round staged");
    // The executor wrote rounds one and two itself; the third (2 bytes)
    // comes back as staging and lands at BUF + 8.
    let r = t.finish(job, Ok((NtStatus::SUCCESS, 10)), b"89");
    assert_eq!((r.status, r.event, r.apc), (NtStatus::SUCCESS, true, Some(Ok(()))));
    assert_eq!(t.m.read_vec(BUF, 12).unwrap(), [[0xEE; 8].as_slice(), b"89", &[0xEE; 2]].concat());
    assert_eq!(t.iosb_at(IOSB), (NtStatus::SUCCESS, 10));
    assert_eq!(t.b.next_user_apc(&CTX).map(|a| (a.routine, a.argument1)), Some((ROUTINE, IOSB)));
    assert!(t.b.next_user_apc(&CTX).is_none());
    assert!(t.b.requests().is_empty());
    // A write: what decode staged (its own bound, 64 KiB in these tests;
    // the gateway sets the round to that bound) and the whole length.
    t.m.write(BUF, b"0123456789").unwrap();
    assert_eq!(t.rw(Sysno::NtWriteFile, f, e, IOSB, 10, 0), NtStatus::PENDING);
    let job = T::take_job(&fake);
    let data = b"0123456789".to_vec();
    assert_eq!(job.job.operation, pending::Operation::Write { offset: Some(0), data, length: 10 });
    let r = t.finish(job, Ok((NtStatus::SUCCESS, 10)), b"");
    assert_eq!(r.status, NtStatus::SUCCESS);
    assert_eq!(t.iosb_at(IOSB), (NtStatus::SUCCESS, 10));
}
