//! Pending I/O requests (M9 Task 09, D255): ownership, the request state
//! machine and terminal publication, with no I/O backend.
//!
//! A read or write becomes a [`Request`] in the process's [`Requests`]
//! registry under the NT-layer lock:
//!
//! ```text
//! Prepared --submit--> Submitted --complete--> Terminal --publish--> Published --retire--> Retired
//!     \                    |  (cancel requested: a competing request,
//!      `--cancel--> Terminal   never a retirement; the executor decides)
//! ```
//!
//! - **Ownership.** The request owns the resolved file object (never the
//!   numeric handle, D95), the event object, the APC descriptor, the guest
//!   addresses of the `IO_STATUS_BLOCK` and the buffer, and its host staging
//!   memory (a write's data, copied in at decode; a read's destination). An
//!   executor owns the staging only while the request is `Submitted`, and
//!   hands it back with the one terminal completion of the original
//!   operation. A cancel completion carries no staging and never ends a
//!   request, so it cannot free memory the operation still uses.
//! - **Identity.** A [`RequestId`] is a slot and a generation; a retired slot
//!   takes a new generation, so an old id (a late or repeated completion) is
//!   refused as stale instead of reaching a newer request.
//! - **Publication** ([`Requests::publish`]), under the NT-layer lock, in
//!   this order: a read's data, then the `IO_STATUS_BLOCK`, then the event,
//!   then the APC or the completion-port packet (D267). Exactly one
//!   publication per request. After the process's shutdown commits, or for a
//!   thread the process no longer serves, nothing is written to the guest
//!   and nothing is signalled or queued.
//!
//! The registry never touches guest memory or the sync engine itself: the
//! caller passes a [`CopyOut`] (the gateway's guarded copies) and a
//! [`Notify`] (the NT layer's engine and threads), so tests drive every
//! transition with an injected executor.

use nt_types::NtStatus;

use crate::sockets::overlapped::{Call, SocketJob};
use crate::sync::SyncObject;
use crate::threads::UserApc;
use crate::{Access, CallCtx, Object};

/// A request's identity: its slot and the slot's generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RequestId {
    index: u32,
    generation: u32,
}

impl RequestId {
    /// The id as 64 bits: the slot in bits 63..32, the generation in 31..0.
    /// An executor may carry it in a host token (D257's `user_data`); an id
    /// rebuilt from bits that no longer name a live request is refused as
    /// stale.
    pub fn to_raw(self) -> u64 {
        (u64::from(self.index) << 32) | u64::from(self.generation)
    }

    /// The inverse of [`RequestId::to_raw`].
    pub fn from_raw(raw: u64) -> RequestId {
        RequestId { index: (raw >> 32) as u32, generation: raw as u32 }
    }
}

/// Where a request is in its life (D255).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Validated and owned; nothing has happened to the guest yet.
    Prepared,
    /// Handed to an executor, which owns its staging.
    Submitted,
    /// The executor reported the one terminal outcome of the operation.
    Terminal,
    /// The outcome was published (or its publication suppressed).
    Published,
    /// Its slot is free; its id is stale.
    Retired,
}

/// The file object's I/O mode: whether the I/O manager keeps a file
/// position and the call waits for the operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `FILE_SYNCHRONOUS_IO_ALERT` or `_NONALERT`: the call returns the
    /// final status, never `STATUS_PENDING`.
    Synchronous,
    /// Neither: the call may return `STATUS_PENDING`. No such file object
    /// can be opened before Task 11 (`NtCreateFile` refuses it).
    Asynchronous,
}

/// The operation and its owned data.
#[derive(Debug, PartialEq, Eq)]
pub enum Operation {
    /// `length` is the caller's whole length: a regular file's read stages
    /// it in rounds of at most [`RequestLimits::round`] bytes (D985); any
    /// other object's is shortened to one round.
    Read { offset: Option<i64>, length: usize },
    /// `data` is the host staging copy of the guest buffer's first round;
    /// `length` the caller's whole length, whose later rounds stay in guest
    /// memory until they run (D985).
    Write { offset: Option<i64>, data: Vec<u8>, length: usize },
    /// `FSCTL_PIPE_LISTEN` (`ConnectNamedPipe`) on a named pipe's server
    /// end (D284): no data; it ends when a client connects.
    Listen,
    /// `NtNotifyChangeDirectoryFile` (D297): `FILE_NOTIFY_INFORMATION`
    /// records, published as a read's data; `length` is already bounded by
    /// `dirnotify::MAX_BUFFER`.
    Notify { length: usize },
    /// `NtFsControlFile` on a file (D302): `input` validated, its output
    /// (at most `length` bytes) published as a read's data; `source` is the
    /// other file of a range copy.
    Control { code: u32, input: Vec<u8>, length: usize, source: Option<SourceFile> },
    /// `NtNotifyChangeKey` (D306): no data; the registry completes it.
    KeyNotify,
    /// `NtFlushBuffersFile` of a file (D361): no data; the reactor's
    /// `fdatasync`, which its caller waits for.
    Flush,
    /// `IOCTL_KSEC_RNG` on `\Device\CNG` (D575): `length` random bytes
    /// (at most `cng::MAX_OUTPUT`), published as a read's data; the staging
    /// is zeroed when the request retires.
    Random { length: usize, entropy: crate::cng::Entropy },
    /// An overlapped call of a socket (D1657), whose job the executor gets by
    /// itself ([`Executor::submit_socket`]).
    Socket(std::sync::Arc<Call>),
}

/// The source file of a range copy (D302), compared by identity.
#[derive(Clone)]
pub struct SourceFile(pub std::sync::Arc<crate::handles::FileObject>);

impl PartialEq for SourceFile {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SourceFile {}

impl std::fmt::Debug for SourceFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SourceFile")
    }
}

impl Operation {
    /// The staging bytes it needs: a read of at most one `round` at a time
    /// (D985).
    pub(crate) fn staging(&self, round: usize) -> usize {
        match self {
            Operation::Read { length, .. } => (*length).min(round),
            Operation::Notify { length } | Operation::Control { length, .. } | Operation::Random { length, .. } => {
                *length
            }
            Operation::Write { data, .. } => data.len(),
            Operation::Listen | Operation::KeyNotify | Operation::Flush => 0,
            Operation::Socket(c) => c.room,
        }
    }
}

/// `ApcRoutine(ApcContext, IoStatusBlock, 0)`, queued on the initiating
/// thread at publication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApcDescriptor {
    pub routine: u64,
    pub context: u64,
}

/// The completion port a request posts its packet to (D267 item 5): its
/// file object's port and key, and the call's `ApcContext`. A request has
/// one only if its file object has a port, the call has no `ApcRoutine`
/// and its `ApcContext` is not 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortAssociation {
    pub port: SyncObject,
    pub key: u64,
    pub context: u64,
    /// An asynchronous file object with `FILE_SKIP_COMPLETION_PORT_ON_SUCCESS`:
    /// an immediate success posts nothing.
    pub skip_on_success: bool,
}

/// What [`Requests::prepare`] takes.
#[derive(Debug)]
pub struct Prepare {
    pub initiator: CallCtx,
    pub file: Object,
    pub access: Access,
    pub mode: Mode,
    pub operation: Operation,
    /// Guest address of the `IO_STATUS_BLOCK` (checked non-NULL and aligned
    /// at decode).
    pub io_status: u64,
    /// Guest address a read's data goes to, or a write's data comes from
    /// (its later rounds, D985).
    pub buffer: u64,
    pub event: Option<SyncObject>,
    pub apc: Option<ApcDescriptor>,
    pub port: Option<PortAssociation>,
    /// Can the executor be asked to cancel it? The blocking executor (the
    /// calling thread's host read or write, D95) cannot.
    pub cancellable: bool,
}

/// What an executor runs: the operation and its staging, owned until the
/// terminal [`Completion`] hands the staging back.
#[derive(Debug)]
pub struct Job {
    pub id: RequestId,
    pub operation: Operation,
    /// The most one round of a read or write stages (D985).
    pub round: usize,
    /// The guest buffer: a read's destination, a write's data (whose later
    /// rounds the executor copies in, D985).
    pub buffer: u64,
}

/// An operation's outcome: `Ok((status, information))` or a failure.
pub type IoResult = Result<(NtStatus, u64), NtStatus>;

/// The one terminal completion of an original operation.
#[derive(Debug)]
pub struct Completion {
    pub id: RequestId,
    /// `Ok((status, information))`: the operation ran and its
    /// `IO_STATUS_BLOCK` is written (`STATUS_END_OF_FILE` too, D45).
    /// `Err(status)`: it failed without a transfer; an immediate request
    /// writes no `IO_STATUS_BLOCK`.
    pub result: Result<(NtStatus, u64), NtStatus>,
    /// The staging handed back: a read's data (its first `information`
    /// bytes are copied out), a write's data. A read longer than one round
    /// (D985) hands back its last round only, the earlier ones being in
    /// guest memory already: those bytes end the transfer's `information`.
    pub staging: Vec<u8>,
}

/// The identity of a cancel operation, separate from its request's
/// completion: its own completion ([`Requests::cancel_done`]) never ends
/// the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CancelTicket {
    request: RequestId,
    serial: u32,
}

impl CancelTicket {
    /// The request it cancels.
    pub fn request(&self) -> RequestId {
        self.request
    }
}

/// A submitted request for an asynchronous executor (D257): the job and the
/// file object it runs on, kept alive until the job's terminal completion.
#[derive(Debug)]
pub struct AsyncJob {
    pub job: Job,
    pub file: std::sync::Arc<crate::FileObject>,
}

thread_local! {
    /// Set while [`with_deferred_wake`] runs on this thread.
    static DEFER_WAKE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The executor owed a wake by a job submitted meanwhile.
    static OWED_WAKE: std::cell::Cell<Option<std::sync::Arc<dyn Executor>>> = const { std::cell::Cell::new(None) };
}

/// Run `f` (a dispatch under the NT-layer lock) so that an executor it
/// hands a job is not woken from inside it: the caller calls
/// [`wake_deferred`] once the lock is released. Thread-local, so a call
/// that submits nothing writes no shared state for it.
pub fn with_deferred_wake<R>(f: impl FnOnce() -> R) -> R {
    DEFER_WAKE.set(true);
    let r = f();
    DEFER_WAKE.set(false);
    r
}

/// Wake the executor a job submitted under [`with_deferred_wake`] is owed
/// to, if any. Called without the NT-layer lock.
#[inline(never)]
pub fn wake_deferred() {
    if let Some(executor) = OWED_WAKE.take() {
        executor.wake();
    }
}

/// Submit `job` to `executor`, waking it now, or, inside
/// [`with_deferred_wake`], once the caller has released the lock.
pub(crate) fn submit_job(executor: &std::sync::Arc<dyn Executor>, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
    if !DEFER_WAKE.get() {
        return executor.submit(job);
    }
    executor.submit_unwoken(job)?;
    OWED_WAKE.set(Some(executor.clone()));
    Ok(())
}

/// Wake `executor` for a job it took by [`Executor::submit_socket`], as
/// [`submit_job`] does.
pub(crate) fn wake(executor: &std::sync::Arc<dyn Executor>) {
    if DEFER_WAKE.get() {
        OWED_WAKE.set(Some(executor.clone()));
    } else {
        executor.wake();
    }
}

/// An executor that runs requests after their call has returned
/// `STATUS_PENDING` (Task 10's io_uring reactor, D257). Its methods are
/// called under the NT-layer lock: none may wait. It reports each job's one
/// terminal completion, and each cancel's completion, back through
/// `NtLayer::complete_request` and `NtLayer::cancel_completed`.
pub trait Executor: Send + Sync + std::fmt::Debug {
    /// Can it take a request? `Err(status)` refuses the call before
    /// anything happens (a disabled or failed ring, D257).
    fn ready(&self) -> Result<(), NtStatus>;
    /// Take a submitted job. `Err` hands it back: it never began, and the
    /// call fails with the status.
    fn submit(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)>;
    /// [`Executor::submit`] without waking the executor's thread: the
    /// caller calls [`Executor::wake`] once it has released the NT-layer
    /// lock. By default the same as `submit`.
    fn submit_unwoken(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        self.submit(job)
    }
    /// Take the job of a socket's call (D1657), which [`SocketJob::next`] leads
    /// to its completion, without waking the executor's thread. `Err` hands it
    /// back. An executor that cannot (the default) refuses.
    fn submit_socket(&self, job: SocketJob) -> Result<(), SocketJob> {
        Err(job)
    }
    /// Wake the executor's thread for jobs taken by
    /// [`Executor::submit_unwoken`] or [`Executor::submit_socket`].
    fn wake(&self) {}
    /// Ask it to cancel a job of its. `false` if it cannot take the ticket
    /// (stopped): the caller then completes the ticket as not found.
    fn cancel(&self, ticket: CancelTicket) -> bool;
    /// Keep `fd` polled for input, with no request waiting (D298): each
    /// time it is readable, `target.readable()` runs on the executor's
    /// thread without the NT-layer lock, until it returns `false` or
    /// [`Executor::unwatch`] is called with the returned key. An executor
    /// that cannot (the default) refuses.
    fn watch(&self, fd: sys::uring::Holder, target: std::sync::Arc<dyn Readable>) -> Result<u64, NtStatus> {
        let _ = (fd, target);
        Err(NtStatus::NOT_SUPPORTED)
    }
    /// Arm a one-shot readiness poll of `fd` for host `events` (D749):
    /// `sink` runs once on the executor's thread, without the NT-layer
    /// lock, with the host's `revents` or `-errno` (`-ECANCELED` after
    /// [`Executor::remove_poll`]). Returns the poll's key. An executor that
    /// cannot (the default) refuses, and the caller polls on a timer.
    fn poll_once(
        &self,
        fd: sys::uring::Holder,
        events: u32,
        sink: Box<dyn FnOnce(i32) + Send>,
    ) -> Result<u64, NtStatus> {
        let _ = (fd, events, sink);
        Err(NtStatus::NOT_SUPPORTED)
    }
    /// Arm a one-shot timeout `after` from now on the monotonic clock
    /// (D750): `sink` runs once on the executor's thread, without the
    /// NT-layer lock, with `-ETIME` at the expiry (`-ECANCELED` after
    /// [`Executor::remove_poll`]). Returns its key. An executor that cannot
    /// (the default) refuses.
    fn sleep_once(&self, after: std::time::Duration, sink: Box<dyn FnOnce(i32) + Send>) -> Result<u64, NtStatus> {
        let _ = (after, sink);
        Err(NtStatus::NOT_SUPPORTED)
    }
    /// Cancel a [`Executor::poll_once`] poll or a [`Executor::sleep_once`]
    /// timeout; its sink runs with `-ECANCELED` unless it already ran.
    fn remove_poll(&self, key: u64) {
        let _ = key;
    }
    /// Run `job` once on the executor's thread, without the NT-layer lock,
    /// before its next wait (D751: winhttp's futures). An executor that
    /// cannot (the default, or a stopped one) refuses and drops the job.
    fn post(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), NtStatus> {
        drop(job);
        Err(NtStatus::NOT_SUPPORTED)
    }
    /// Step the requests of a serial port again (D1305): something about the
    /// port changed. An executor that has none (the default) does nothing.
    fn recheck(&self, file: &std::sync::Arc<crate::FileObject>) {
        let _ = file;
    }
    /// Stop a watch; after this returns, `readable` is called at most once
    /// more (a readiness already being handled) and the watch is not armed
    /// again.
    fn unwatch(&self, key: u64) {
        let _ = key;
    }
}

/// What an executor's watch calls when its descriptor is readable (D298).
pub trait Readable: Send + Sync {
    /// Take what is there; `false` ends the watch.
    fn readable(&self) -> bool;
}

/// What a cancel request did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelOutcome {
    /// Never submitted: it is terminal now, `STATUS_CANCELLED`.
    Cancelled,
    /// Submitted: ask the executor; the operation may still win.
    Requested(CancelTicket),
    /// A cancel is already outstanding.
    AlreadyRequested,
    /// Its executor cannot cancel (the blocking executor): the operation
    /// ends normally.
    NotCancellable,
    /// Its calling thread holds it, trying it without waiting before it
    /// hands it to the executor (D361): found. Unless that try completes
    /// it, it ends `STATUS_CANCELLED` at the hand-off, with no transfer.
    Deferred,
    /// It is already terminal.
    TooLate,
}

impl CancelOutcome {
    /// Did the cancel reach a request that was not yet terminal (what
    /// `NtCancelIoFileEx` and `NtCancelSynchronousIoFile` count as found)?
    pub fn found(&self) -> bool {
        matches!(
            self,
            CancelOutcome::Cancelled
                | CancelOutcome::Requested(_)
                | CancelOutcome::AlreadyRequested
                | CancelOutcome::Deferred
        )
    }
}

/// Refused transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoError {
    /// The id names no live request (retired, or never issued).
    Stale,
    /// The request is not in the state this transition starts from.
    WrongState(State),
}

/// A failed guest copy (the gateway's guarded copy faulted).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyFault;

/// Guest copy-out at publication. The NT layer never touches guest memory;
/// the gateway implements this with its guarded copies.
pub trait CopyOut {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault>;

    /// Each part in order, stopping at the first fault (the gateway batches
    /// them under one ownership lease).
    fn write_parts(&mut self, parts: &[(u64, &[u8])]) -> Result<(), CopyFault> {
        parts.iter().try_for_each(|&(addr, data)| self.write(addr, data))
    }
}

/// A [`CopyOut`] that records the copies in order and never faults, for
/// callers that write guest memory afterwards (`NtLayer::handle`).
#[derive(Debug, Default)]
pub struct Recorder {
    pub outputs: Vec<nt_abi::Output>,
}

impl CopyOut for Recorder {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault> {
        self.outputs.push(nt_abi::Output::new(addr, data.to_vec()));
        Ok(())
    }
}

/// The notifications a request makes. The NT layer implements them with
/// its sync engine and thread APC queues.
pub trait Notify {
    /// At submission: the event is reset before the operation begins.
    fn reset_event(&mut self, event: &SyncObject);
    /// At publication, after the guest copies.
    fn set_event(&mut self, event: &SyncObject);
    /// At publication, after the event: queue on thread `tid`.
    fn queue_apc(&mut self, tid: u32, apc: UserApc) -> Result<(), NtStatus>;
    /// At publication, after the event, for a request with a port (D267):
    /// its one packet.
    fn post_port(&mut self, port: &PortAssociation, status: NtStatus, information: u64) -> Result<(), NtStatus>;
}

/// What the guest copies did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOutcome {
    /// Data (if any) and `IO_STATUS_BLOCK` written.
    Written,
    /// Nothing to write: an immediate failure, or a suppressed publication.
    NotWritten,
    /// The copy to `addr` faulted; nothing after it in the order was copied
    /// (for a pended request the `IO_STATUS_BLOCK` is still tried).
    Faulted { addr: u64 },
}

/// The record of a publication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// What an immediate caller returns: the terminal status, or
    /// `STATUS_ACCESS_VIOLATION` after a copy fault.
    pub status: NtStatus,
    pub copy: CopyOutcome,
    /// The process stopped serving the initiator, or its shutdown
    /// committed: no guest write and no notification.
    pub suppressed: bool,
    /// Event set, APC queued (its result), port posted (its result).
    pub event: bool,
    pub apc: Option<Result<(), NtStatus>>,
    pub port: Option<Result<(), NtStatus>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cancel {
    None,
    /// Asked of the executor; its completion has not come back.
    Outstanding(u32),
    /// Its completion came back (`true`: the executor found the operation).
    Done(bool),
    /// Asked while the calling thread held the operation (D361): its
    /// hand-off to the executor ends it instead.
    Early,
}

/// How a calling thread waits for its own request on the executor (D361):
/// the executor's terminal completion is handed to it instead of being
/// published from the executor's thread, and the caller publishes it as an
/// immediate request.
#[derive(Debug, Default)]
pub struct Waiter {
    slot: std::sync::Mutex<Option<Completion>>,
    ready: std::sync::Condvar,
}

impl Waiter {
    /// Hand the completion over and wake the caller.
    pub fn deliver(&self, c: Completion) {
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
        self.ready.notify_all();
    }

    /// Wait for the completion, without the NT-layer lock. Not alertable
    /// (the blocking executor's waits never were).
    pub fn wait(&self) -> Completion {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(c) = slot.take() {
                return c;
            }
            slot = self.ready.wait(slot).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// What a request its calling thread waits for does differently (D361).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waited {
    /// The last close of its file object cancels it (D255's rule), else the
    /// operation goes on, as the blocking executor's did.
    pub close_cancels: bool,
    /// It resets and sets an asynchronous file object's own event (D260); a
    /// flush does not.
    pub file_event: bool,
}

/// One request.
#[derive(Debug)]
pub struct Request {
    state: State,
    initiator: CallCtx,
    file: Object,
    access: Access,
    mode: Mode,
    /// `None` while the executor holds it.
    operation: Option<Operation>,
    is_read: bool,
    listen: bool,
    io_status: u64,
    buffer: u64,
    /// A read longer than one round (D985): its staging at publication is
    /// its last round, which ends at `buffer + information`.
    tail: bool,
    event: Option<SyncObject>,
    apc: Option<ApcDescriptor>,
    port: Option<PortAssociation>,
    cancellable: bool,
    cancel: Cancel,
    /// The call returned `STATUS_PENDING`: the caller learns the outcome
    /// only through the publication.
    pended: bool,
    /// The calling thread waits for it (D361), and how.
    waited: Option<Waited>,
    /// The calling thread holds the operation: it is trying it before it
    /// hands it to the executor (D361).
    held: bool,
    /// Where the executor's completion goes while the caller waits (D361).
    waiter: Option<std::sync::Arc<Waiter>>,
    reserved: usize,
    result: Option<Result<(NtStatus, u64), NtStatus>>,
    staging: Option<Vec<u8>>,
    report: Option<Report>,
    /// Its staging holds random bytes (D575): zeroed when it retires.
    wipe: bool,
    /// Its `IO_STATUS_BLOCK` or buffer went with a thread's stack
    /// ([`Requests::memory_gone`]): nothing is written.
    gone: bool,
    /// A socket's call (D1657).
    call: Option<std::sync::Arc<Call>>,
}

impl Request {
    pub fn state(&self) -> State {
        self.state
    }
    pub fn initiator(&self) -> CallCtx {
        self.initiator
    }
    pub fn file(&self) -> &Object {
        &self.file
    }
    pub fn access(&self) -> Access {
        self.access
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    /// A read (else a write).
    /// A `FSCTL_PIPE_LISTEN` request (D284)?
    pub fn is_listen(&self) -> bool {
        self.listen
    }

    pub fn is_read(&self) -> bool {
        self.is_read
    }
    /// The socket's call it is (D1657).
    pub(crate) fn call(&self) -> Option<&std::sync::Arc<Call>> {
        self.call.as_ref()
    }
    /// Did its call return `STATUS_PENDING`?
    pub(crate) fn pended(&self) -> bool {
        self.pended
    }
    pub fn report(&self) -> Option<Report> {
        self.report
    }
    /// May its data and `IO_STATUS_BLOCK` still be written?
    pub fn has_memory(&self) -> bool {
        !self.gone
    }
    /// What the executor said of a cancel it completed: `Some(true)` if it
    /// found the operation.
    pub fn cancel_found(&self) -> Option<bool> {
        match self.cancel {
            Cancel::Done(found) => Some(found),
            _ => None,
        }
    }
    /// Does the registry hold the staging now (not lent to an executor)?
    pub fn holds_staging(&self) -> bool {
        self.state != State::Submitted
    }
}

/// Bounds on outstanding requests and their staging memory (plan §8,
/// invariant 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestLimits {
    pub max_requests: usize,
    pub max_staging: usize,
    /// The most one round of a read or write stages; a longer transfer of a
    /// regular file runs in rounds (D985). The gateway sets it to
    /// `Limits::max_io_len`.
    pub round: usize,
}

impl Default for RequestLimits {
    /// As many requests as handles (`HandleTable::DEFAULT_LIMIT`), and four
    /// rounds (`Limits::max_io_len`, 64 MiB) of staging.
    fn default() -> Self {
        RequestLimits { max_requests: 4096, max_staging: 256 << 20, round: 64 << 20 }
    }
}

#[derive(Debug, Default)]
struct Slot {
    generation: u32,
    request: Option<Request>,
}

/// The process's pending I/O requests (D255).
#[derive(Debug, Default)]
pub struct Requests {
    slots: Vec<Slot>,
    free: Vec<u32>,
    live: usize,
    staged: usize,
    limits: RequestLimits,
    /// The process's shutdown committed: no new request, no publication.
    closed: bool,
    cancel_serial: u32,
}

impl Requests {
    pub fn new(limits: RequestLimits) -> Self {
        Requests { limits, ..Default::default() }
    }

    /// Live (not retired) requests.
    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Staging bytes reserved by live requests.
    pub fn staged(&self) -> usize {
        self.staged
    }

    /// The most one round of a read or write stages (D985).
    pub fn round(&self) -> usize {
        self.limits.round
    }

    /// Set the round size (D985); at least one byte.
    pub fn set_round(&mut self, round: usize) {
        self.limits.round = round.max(1);
    }

    pub fn get(&self, id: RequestId) -> Option<&Request> {
        let slot = self.slots.get(id.index as usize)?;
        (slot.generation == id.generation).then_some(slot.request.as_ref()).flatten()
    }

    fn get_mut(&mut self, id: RequestId) -> Result<&mut Request, IoError> {
        let slot = self.slots.get_mut(id.index as usize).ok_or(IoError::Stale)?;
        if slot.generation != id.generation {
            return Err(IoError::Stale);
        }
        slot.request.as_mut().ok_or(IoError::Stale)
    }

    /// The state of `id`: `Retired` for a stale id.
    pub fn state(&self, id: RequestId) -> State {
        self.get(id).map_or(State::Retired, Request::state)
    }

    /// Does a read of `file` wait on its executor? A later one is behind it.
    pub fn read_waits(&self, file: &std::sync::Arc<crate::FileObject>) -> bool {
        self.slots.iter().filter_map(|s| s.request.as_ref()).any(|r| {
            r.is_read
                && r.state == State::Submitted
                && matches!(&r.file, Object::File(f) if std::sync::Arc::ptr_eq(f, file))
        })
    }

    /// Could a request for `op` be recorded now? The checks of
    /// [`Requests::prepare`], without recording anything: a synchronous
    /// transfer that runs on its calling thread outside this table (D312).
    pub fn admits(&self, staging: usize) -> Result<(), NtStatus> {
        if self.closed {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        if self.live >= self.limits.max_requests || staging > self.limits.max_staging - self.staged {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        Ok(())
    }

    /// Record a request. `STATUS_INSUFFICIENT_RESOURCES` past the request or
    /// staging bound (nothing is reset or published: the call fails before
    /// the operation, D255); `STATUS_PROCESS_IS_TERMINATING` after shutdown.
    pub fn prepare(&mut self, p: Prepare) -> Result<RequestId, NtStatus> {
        if self.closed {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        let need = p.operation.staging(self.limits.round);
        if self.live >= self.limits.max_requests || need > self.limits.max_staging - self.staged {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let index = match self.free.pop() {
            Some(i) => i,
            None => {
                let i = u32::try_from(self.slots.len()).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
                self.slots.push(Slot::default());
                i
            }
        };
        // A notify request's records are copied out as a read's data (D297).
        // A control request's output too (D302).
        // A device's random bytes too (D575).
        let is_read = matches!(
            p.operation,
            Operation::Read { .. } | Operation::Notify { .. } | Operation::Control { .. } | Operation::Random { .. }
        );
        let listen = matches!(p.operation, Operation::Listen);
        let wipe = matches!(p.operation, Operation::Random { .. });
        let tail = matches!(p.operation, Operation::Read { length, .. } if length > self.limits.round);
        let call = if let Operation::Socket(c) = &p.operation { Some(c.clone()) } else { None };
        let slot = &mut self.slots[index as usize];
        slot.request = Some(Request {
            state: State::Prepared,
            initiator: p.initiator,
            file: p.file,
            access: p.access,
            mode: p.mode,
            operation: Some(p.operation),
            is_read,
            listen,
            io_status: p.io_status,
            buffer: p.buffer,
            tail,
            event: p.event,
            apc: p.apc,
            port: p.port,
            cancellable: p.cancellable,
            cancel: Cancel::None,
            pended: false,
            waited: None,
            held: false,
            waiter: None,
            reserved: need,
            result: None,
            staging: None,
            report: None,
            wipe,
            gone: false,
            call,
        });
        self.live += 1;
        self.staged += need;
        Ok(RequestId { index, generation: slot.generation })
    }

    /// Its calling thread waits for it on the executor (D361), trying it
    /// first: from its submission until [`Requests::hand_off`], a cancel
    /// finds it held by the caller ([`CancelOutcome::Deferred`]). Only
    /// before the submission.
    pub fn set_waited(&mut self, id: RequestId, w: Waited) -> Result<(), IoError> {
        let r = self.get_mut(id)?;
        if r.state != State::Prepared {
            return Err(IoError::WrongState(r.state));
        }
        r.waited = Some(w);
        r.held = true;
        Ok(())
    }

    /// Its calling thread tries an asynchronous request itself before it
    /// gives it to the executor (D392): from its submission until
    /// [`Requests::release`], a cancel finds it held by the caller
    /// ([`CancelOutcome::Deferred`]). Only before the submission, and not
    /// for a waited request.
    pub fn hold(&mut self, id: RequestId) -> Result<(), IoError> {
        let r = self.get_mut(id)?;
        if r.state != State::Prepared || r.mode != Mode::Asynchronous || r.waited.is_some() {
            return Err(IoError::WrongState(r.state));
        }
        r.held = true;
        Ok(())
    }

    /// The calling thread could not complete a held asynchronous request
    /// (D392) and lets it go to the executor: `Ok(())`, or `Err(())` if a
    /// cancel came while the caller held it; the request then ends
    /// `STATUS_CANCELLED` without reaching the executor, which the caller
    /// completes as an immediate request. Only for a submitted held one.
    pub fn release(&mut self, id: RequestId) -> Result<Result<(), ()>, IoError> {
        let r = self.get_mut(id)?;
        if r.state != State::Submitted || r.waited.is_some() || !r.held {
            return Err(IoError::WrongState(r.state));
        }
        r.held = false;
        if r.cancel == Cancel::Early {
            r.cancel = Cancel::Done(true);
            return Ok(Err(()));
        }
        Ok(Ok(()))
    }

    /// The calling thread gives a waited request to the executor (D361):
    /// `Ok(())` and the completion will go to `waiter`, or `Err(())` if a
    /// cancel came while the caller held it: the request then ends
    /// `STATUS_CANCELLED`, which the caller completes. Only for a submitted
    /// waited request.
    pub fn hand_off(&mut self, id: RequestId, waiter: std::sync::Arc<Waiter>) -> Result<Result<(), ()>, IoError> {
        let r = self.get_mut(id)?;
        if r.state != State::Submitted || r.waited.is_none() || !r.held {
            return Err(IoError::WrongState(r.state));
        }
        r.held = false;
        // From here the call has waited: as for an I/O request the I/O
        // manager saw pend, its outcome is published with the pended rules,
        // a failure included (the IO_STATUS_BLOCK of a cancelled
        // synchronous read is written on Windows, D363).
        r.pended = true;
        if r.cancel == Cancel::Early {
            r.cancel = Cancel::Done(true);
            return Ok(Err(()));
        }
        r.waiter = Some(waiter);
        Ok(Ok(()))
    }

    /// The calling thread waits for a waited request itself, with no
    /// executor (a console read, D652 item 3): it is not held any more, so
    /// a cancel is asked of it ([`CancelOutcome::Requested`]), and its
    /// outcome is published with the pended rules, as a hand-off's. Only
    /// for a submitted waited request.
    pub fn wait_here(&mut self, id: RequestId) -> Result<(), IoError> {
        let r = self.get_mut(id)?;
        if r.state != State::Submitted || r.waited.is_none() || !r.held {
            return Err(IoError::WrongState(r.state));
        }
        r.held = false;
        r.pended = true;
        Ok(())
    }

    /// The waiter of a request its caller waits for on the executor
    /// (D361), taken: the executor's completion goes there, once.
    pub fn take_waiter(&mut self, id: RequestId) -> Option<std::sync::Arc<Waiter>> {
        self.get_mut(id).ok()?.waiter.take()
    }

    /// Prepared -> Submitted: reset the event (before the operation begins,
    /// as `ReadFile`/`WriteFile` document for `OVERLAPPED.hEvent`) and lend
    /// the operation and its staging to the executor.
    pub fn submit(&mut self, id: RequestId, n: &mut dyn Notify) -> Result<Job, IoError> {
        let round = self.limits.round;
        let r = self.get_mut(id)?;
        if r.state != State::Prepared {
            return Err(IoError::WrongState(r.state));
        }
        if let Some(e) = &r.event {
            n.reset_event(e);
        }
        // An asynchronous file object's own event goes with it (D260).
        if let Some(e) = file_signal(&r.file).filter(|_| r.waited.is_none_or(|w| w.file_event)) {
            n.reset_event(e);
        }
        r.state = State::Submitted;
        let operation = r.operation.take().expect("a prepared request owns its operation");
        Ok(Job { id, operation, round, buffer: r.buffer })
    }

    /// The call returns `STATUS_PENDING` for a submitted request of an
    /// asynchronous file object: its outcome reaches the caller only by
    /// publication, which then always happens (D255).
    pub fn pend(&mut self, id: RequestId) -> Result<(), IoError> {
        let r = self.get_mut(id)?;
        if r.state != State::Submitted {
            return Err(IoError::WrongState(r.state));
        }
        if r.mode != Mode::Asynchronous {
            // A synchronous file object's call waits for the outcome.
            return Err(IoError::WrongState(r.state));
        }
        r.pended = true;
        Ok(())
    }

    /// Submitted -> Terminal: the original operation's one completion, with
    /// its staging back. A second completion, or one for a stale id, is
    /// refused and changes nothing.
    pub fn complete(&mut self, c: Completion) -> Result<(), IoError> {
        let r = self.get_mut(c.id)?;
        if r.state != State::Submitted {
            return Err(IoError::WrongState(r.state));
        }
        r.state = State::Terminal;
        // A request its caller completed itself is no longer held.
        r.held = false;
        r.result = Some(c.result);
        r.staging = Some(c.staging);
        Ok(())
    }

    /// A cancel: a competing request, never a retirement. A prepared
    /// request ends at once (`STATUS_CANCELLED`, no transfer); a submitted
    /// one is asked of its executor, and its operation may still complete
    /// normally (as `CancelIoEx` documents).
    pub fn request_cancel(&mut self, id: RequestId) -> Result<CancelOutcome, IoError> {
        self.cancel_serial = self.cancel_serial.wrapping_add(1);
        let serial = self.cancel_serial;
        let r = self.get_mut(id)?;
        Ok(match (r.state, r.cancel) {
            (State::Prepared, _) => {
                r.state = State::Terminal;
                r.result = Some(Err(NtStatus::CANCELLED));
                r.staging = r.operation.take().map(|op| match op {
                    Operation::Write { data, .. } => data,
                    Operation::Read { .. }
                    | Operation::Listen
                    | Operation::Notify { .. }
                    | Operation::Control { .. }
                    | Operation::Random { .. }
                    | Operation::KeyNotify
                    | Operation::Flush
                    | Operation::Socket(_) => Vec::new(),
                });
                CancelOutcome::Cancelled
            }
            (State::Submitted, Cancel::Outstanding(_) | Cancel::Early) => CancelOutcome::AlreadyRequested,
            (State::Submitted, _) if !r.cancellable => CancelOutcome::NotCancellable,
            (State::Submitted, _) if r.held => {
                r.cancel = Cancel::Early;
                CancelOutcome::Deferred
            }
            (State::Submitted, _) => {
                r.cancel = Cancel::Outstanding(serial);
                CancelOutcome::Requested(CancelTicket { request: id, serial })
            }
            _ => CancelOutcome::TooLate,
        })
    }

    /// The cancel operation's own completion. It only records what the
    /// executor said; the request ends with its original completion. A
    /// published request waiting for it retires now. `Ok(true)` if that
    /// retired the request.
    pub fn cancel_done(&mut self, t: CancelTicket, found: bool) -> Result<bool, IoError> {
        let r = self.get_mut(t.request)?;
        if r.cancel != Cancel::Outstanding(t.serial) {
            return Err(IoError::Stale);
        }
        r.cancel = Cancel::Done(found);
        if r.state == State::Published {
            return self.retire(t.request);
        }
        Ok(false)
    }

    /// Request cancellation of every live request on `file` (its last handle
    /// closed, D255), except a waited one whose close does not cancel it
    /// (D361). The tickets for the executor.
    pub fn cancel_file(&mut self, file: &std::sync::Arc<crate::FileObject>) -> Vec<(RequestId, CancelOutcome)> {
        self.cancel_where(|r| {
            matches!(&r.file, Object::File(f) if std::sync::Arc::ptr_eq(f, file))
                && r.waited.is_none_or(|w| w.close_cancels)
        })
    }

    /// `NtCancelSynchronousIoFile` (D362): request cancellation of the
    /// synchronous request thread `tid` waits in, or only the one whose
    /// `IO_STATUS_BLOCK` is at `io_status`.
    pub fn cancel_synchronous(&mut self, tid: u32, io_status: Option<u64>) -> Vec<(RequestId, CancelOutcome)> {
        self.cancel_where(|r| {
            r.initiator.tid == tid
                && r.mode == Mode::Synchronous
                && r.waited.is_some()
                && io_status.is_none_or(|a| a == r.io_status)
        })
    }

    /// `NtCancelIoFileEx` (D258): request cancellation of the live requests
    /// on `file`, from any thread, or only the one whose `IO_STATUS_BLOCK`
    /// is at `io_status`.
    pub fn cancel_matching(
        &mut self,
        file: &std::sync::Arc<crate::FileObject>,
        io_status: Option<u64>,
    ) -> Vec<(RequestId, CancelOutcome)> {
        self.cancel_where(|r| {
            matches!(&r.file, Object::File(f) if std::sync::Arc::ptr_eq(f, file))
                && io_status.is_none_or(|a| a == r.io_status)
        })
    }

    /// `NtCancelIoFileEx` and `NtCancelIoFile` of an object that is not a
    /// file (a console handle, D652): the live requests whose object `same`
    /// accepts, of thread `tid` if given, or only the one whose
    /// `IO_STATUS_BLOCK` is at `io_status`.
    pub fn cancel_object(
        &mut self,
        same: impl Fn(&Object) -> bool,
        tid: Option<u32>,
        io_status: Option<u64>,
    ) -> Vec<(RequestId, CancelOutcome)> {
        self.cancel_where(|r| {
            same(&r.file) && tid.is_none_or(|t| t == r.initiator.tid) && io_status.is_none_or(|a| a == r.io_status)
        })
    }

    /// Request cancellation of every live request thread `tid` issued.
    pub fn cancel_thread(&mut self, tid: u32) -> Vec<(RequestId, CancelOutcome)> {
        self.cancel_where(|r| r.initiator.tid == tid)
    }

    /// `NtCancelIoFile` (D261): request cancellation of the live requests on
    /// `file` that thread `tid` issued.
    pub fn cancel_thread_file(
        &mut self,
        file: &std::sync::Arc<crate::FileObject>,
        tid: u32,
    ) -> Vec<(RequestId, CancelOutcome)> {
        self.cancel_where(|r| {
            r.initiator.tid == tid && matches!(&r.file, Object::File(f) if std::sync::Arc::ptr_eq(f, file))
        })
    }

    /// Request cancellation of the sockets' calls (D1657) that `pick` takes, by
    /// object, call and initiator.
    pub(crate) fn cancel_sockets(
        &mut self,
        pick: impl Fn(&Object, &Call, u32) -> bool,
    ) -> Vec<(RequestId, CancelOutcome)> {
        self.cancel_where(|r| r.call.as_ref().is_some_and(|c| pick(&r.file, c, r.initiator.tid)))
    }

    /// The guest memory of `range`, a thread's stack, is about to go (D1415):
    /// the requests that would write there write nothing any more, and are
    /// asked to cancel.
    pub fn memory_gone(&mut self, range: std::ops::Range<u64>) -> Vec<(RequestId, CancelOutcome)> {
        for r in self.slots.iter_mut().filter_map(|s| s.request.as_mut()) {
            r.gone |= range.contains(&nt_abi::iosb_layout(r.io_status).0)
                || range.contains(&r.buffer)
                || r.call.as_ref().is_some_and(|c| c.writes_to(&range));
        }
        self.cancel_where(|r| r.gone)
    }

    fn cancel_where(&mut self, pick: impl Fn(&Request) -> bool) -> Vec<(RequestId, CancelOutcome)> {
        let ids: Vec<RequestId> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let r = s.request.as_ref()?;
                pick(r).then_some(RequestId { index: i as u32, generation: s.generation })
            })
            .collect();
        ids.into_iter().filter_map(|id| self.request_cancel(id).ok().map(|o| (id, o))).collect()
    }

    /// The process's shutdown committed: no new request is prepared, and
    /// every later publication is suppressed (no guest write after the
    /// commit). Executors still return their staging; requests retire.
    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Terminal -> Published, exactly once, in this order (D255):
    ///
    /// 1. unless `suppress`, the registry is closed or the memory is gone
    ///    ([`Requests::memory_gone`]): a read's data to its buffer, then the
    ///    `IO_STATUS_BLOCK` (status, information). A fault stops the guest copies (D45: the IOSB is not written after a data
    ///    fault) and the caller of an immediate request gets
    ///    `STATUS_ACCESS_VIOLATION`; a pended request's IOSB is still tried,
    ///    with `STATUS_ACCESS_VIOLATION` and 0;
    /// 2. the event is set, then the APC queued on the initiator or the port
    ///    packet posted: for a pended request always, for an immediate one
    ///    only when the status its caller gets is not an error.
    pub fn publish(
        &mut self,
        id: RequestId,
        suppress: bool,
        out: &mut dyn CopyOut,
        n: &mut dyn Notify,
    ) -> Result<Report, IoError> {
        let closed = self.closed;
        let r = self.get_mut(id)?;
        if r.state != State::Terminal {
            return Err(IoError::WrongState(r.state));
        }
        r.state = State::Published;
        let result = r.result.expect("a terminal request has its result");
        let mut report = Report {
            status: NtStatus::SUCCESS,
            copy: CopyOutcome::NotWritten,
            suppressed: false,
            event: false,
            apc: None,
            port: None,
        };
        if suppress || closed {
            report.suppressed = true;
            report.status = NtStatus::THREAD_IS_TERMINATING;
            r.report = Some(report);
            return Ok(report);
        }
        let (status, information, write_iosb) = match result {
            Ok((s, i)) => (s, i, true),
            // An immediate failure reports through the return value only.
            Err(s) => (s, 0, r.pended),
        };
        report.status = status;
        if write_iosb && !r.gone {
            report.copy = CopyOutcome::Written;
            let data = r.staging.as_deref().unwrap_or_default();
            let n_data = (information as usize).min(data.len());
            // A read longer than one round hands back its last round, which
            // ends the transfer (D985).
            let at = if r.tail { r.buffer + (information - n_data as u64) } else { r.buffer };
            let fault = match &r.call {
                // A socket's data goes to its parts, with what else it tells.
                Some(c) => {
                    let writes = c.writes(&result, data, r.pended);
                    writes.iter().find(|(at, bytes)| out.write(*at, bytes).is_err()).map(|w| w.0)
                }
                None => (r.is_read && n_data > 0 && out.write(at, &data[..n_data]).is_err()).then_some(at),
            };
            if let Some(at) = fault {
                report.copy = CopyOutcome::Faulted { addr: at };
                report.status = NtStatus::ACCESS_VIOLATION;
                if r.pended {
                    let _ = write_iosb_ordered(out, r.io_status, NtStatus::ACCESS_VIOLATION, 0);
                }
            } else if write_iosb_ordered(out, r.io_status, status, information).is_err() {
                report.copy = CopyOutcome::Faulted { addr: r.io_status };
                report.status = NtStatus::ACCESS_VIOLATION;
            }
        }
        if r.pended || !report.status.is_error() {
            if let Some(e) = &r.event {
                n.set_event(e);
                report.event = true;
            }
            // FILE_SKIP_SET_EVENT_ON_HANDLE stops the file object's event
            // only (D267 item 5); a flush leaves it (D361).
            if let Some(e) =
                file_signal(&r.file).filter(|_| !skips_file_event(&r.file) && r.waited.is_none_or(|w| w.file_event))
            {
                n.set_event(e);
            }
            if let Some(apc) = r.apc {
                let apc = UserApc { routine: apc.routine, context: apc.context, argument1: r.io_status, argument2: 0 };
                report.apc = Some(n.queue_apc(r.initiator.tid, apc));
            } else if let Some(port) = &r.port
                && !(port.skip_on_success && !r.pended && report.status.is_success())
            {
                // The packet carries what the IO_STATUS_BLOCK got.
                let information = if matches!(report.copy, CopyOutcome::Faulted { .. }) { 0 } else { information };
                report.port = Some(n.post_port(port, report.status, information));
            }
        }
        r.report = Some(report);
        Ok(report)
    }

    /// Published -> Retired: the slot is freed (a new generation) and the
    /// staging released, unless a cancel operation is still outstanding,
    /// whose completion retires it ([`Requests::cancel_done`]). `Ok(true)`
    /// if it retired now.
    pub fn retire(&mut self, id: RequestId) -> Result<bool, IoError> {
        let r = self.get_mut(id)?;
        if r.state != State::Published {
            return Err(IoError::WrongState(r.state));
        }
        if matches!(r.cancel, Cancel::Outstanding(_)) {
            return Ok(false);
        }
        if r.wipe
            && let Some(s) = r.staging.as_mut()
        {
            crate::cng::wipe(s);
        }
        let reserved = r.reserved;
        let slot = &mut self.slots[id.index as usize];
        slot.request = None;
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(id.index);
        self.live -= 1;
        self.staged -= reserved;
        Ok(true)
    }
}

/// The file object's own event, if it is an asynchronous one (D260).
fn file_signal(file: &Object) -> Option<&SyncObject> {
    match file {
        Object::File(f) => f.signal.as_ref(),
        _ => None,
    }
}

/// Does the file object have `FILE_SKIP_SET_EVENT_ON_HANDLE` (D267)?
fn skips_file_event(file: &Object) -> bool {
    use nt_types::file::completion_modes::SKIP_SET_EVENT_ON_HANDLE;
    match file {
        Object::File(f) => {
            f.completion_modes.load(std::sync::atomic::Ordering::Relaxed) & SKIP_SET_EVENT_ON_HANDLE != 0
        }
        _ => false,
    }
}

/// Write an `IO_STATUS_BLOCK` as two copies, `Information` then `Status`
/// (D263), so a thread that polls the status never reads a stale count.
pub(crate) fn write_iosb_ordered(
    out: &mut dyn CopyOut,
    at: u64,
    status: NtStatus,
    information: u64,
) -> Result<(), CopyFault> {
    let b = nt_abi::IosbImage::new(at, status, information);
    let (information, status) = (b.information(), b.status());
    out.write(information.0, information.1)?;
    out.write(status.0, status.1)
}

#[cfg(test)]
mod tests;
