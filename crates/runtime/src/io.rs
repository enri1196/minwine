//! The io_uring reactor (M9 Task 10, D257): one ring and one thread per
//! process, the second executor of pending read and write requests (D255).
//!
//! - **Ownership.** The ring ([`sys::uring::Ring`]) holds a request's staging
//!   buffer and its file object from the push of its first operation to the
//!   completion of its last; the reactor hands the staging back to the
//!   registry only with the request's one terminal completion
//!   ([`gateway::InProcessGateway::complete_request`]), which publishes it
//!   under the NT-layer lock in D255's order.
//! - **Threads and locks.** The NT layer calls [`Executor`] under its lock:
//!   `submit` and `cancel` only push to the bounded command queue and write
//!   the eventfd. The reactor thread takes the queue lock only to swap the
//!   queue out, and the NT-layer lock only to publish, never both.
//! - **Identity.** `user_data` is the kind in bits 63..56 and the request's
//!   id (slot in 55..32, generation in 31..0); a cancel operation has its own
//!   kind, so its completion never ends the request.
//! - **Failure and stop.** A ring error or a stop cancels what is in flight,
//!   waits at most [`WIND_DOWN`], completes every request still held with a
//!   failure (so no guest waiter is left waiting), answers every cancel
//!   ticket and every poll, and leaks the buffers the kernel may still use.
//!
//! - **Waitable timers (D722).** The reactor fires the waitable timers and
//!   the host timer sinks (D253, D254). It keeps one absolute
//!   `IORING_OP_TIMEOUT` armed per clock (monotonic, realtime), each with a
//!   generation in its `user_data`. A pass (`fire_due`, then
//!   `timer_deadlines`, under the NT-layer lock, [`Sink::timer_pass`]) runs
//!   when the current timeout expires or when a set asked for one
//!   ([`Reactor::wake_timers`]); after it, a clock whose earliest deadline is
//!   earlier than its armed timeout is re-armed (cancel, then a new timeout of
//!   the next generation). A later deadline keeps the armed timeout, whose
//!   expiry runs a pass that fires nothing and re-arms. Stale and cancelled
//!   timeout completions are ignored. Timer operations never wait in the
//!   backlog: the data path's room check keeps their slots.
//!
//! The ring starts at the first asynchronous request or timer set;
//! `MINWINE_IO_URING=off` disables it (D257, D722: such requests and timer
//! sets then fail with `STATUS_NOT_SUPPORTED`, and the reason is logged
//! once). `MINWINE_IO_URING_HOLD_MS=<n>` keeps each
//! data request in the reactor's backlog for `n` ms before the kernel sees
//! it, a diagnostic that makes a guest's requests stay pending (D262); it
//! also turns off D392's cached-read try, which would bypass the reactor.

use std::collections::{HashMap, VecDeque};
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gateway::InProcessGateway;
use nt_layer::pending::{AsyncJob, CancelTicket, Completion, Executor, Operation, Readable, RequestId};
use nt_layer::sockets::overlapped::{Next, SocketJob};
use nt_types::NtStatus;
use sys::uring::{Cqe, Holder, Op, PushError, Ring, codes};

use crate::dispatch::lock;

/// Submission entries of the process's ring (D257).
pub(crate) const RING_ENTRIES: u32 = 256;
/// The operations it may hold at once (D1657): every request the NT layer may
/// have waiting, the polls, and their cancels. A reactor with another number of
/// entries (tests) holds no more than those.
const IN_FLIGHT: u32 = 8192;
/// Most readiness polls registered at once.
pub(crate) const MAX_POLLS: usize = 1024;
/// The command queue's bound: a job and a cancel per request (the
/// registry's 4096), and the polls.
pub(crate) const QUEUE_CAPACITY: usize = 2 * 4096 + MAX_POLLS;
/// How long a stop or a failure waits for cancelled operations.
pub(crate) const WIND_DOWN: Duration = Duration::from_secs(1);
/// Retries of `EINTR` or of a write that wrote nothing.
const MAX_RETRIES: u8 = 8;
/// The environment switch that disables the ring (D257).
pub const DISABLE_VAR: &str = "MINWINE_IO_URING";
/// The diagnostic hold of each data request, in milliseconds (D262).
pub const HOLD_VAR: &str = "MINWINE_IO_URING_HOLD_MS";
/// The longest hold [`HOLD_VAR`] accepts.
const MAX_HOLD_MS: u64 = 60_000;

const KIND_DATA: u64 = 1;
const KIND_CANCEL: u64 = 2;
const KIND_POLL: u64 = 3;
const KIND_WAKE: u64 = 4;
const KIND_POLL_REMOVE: u64 = 5;
/// A readiness wait before an `EAGAIN` operation is resubmitted.
const KIND_RETRY: u64 = 6;
/// A waitable-timer timeout (D722): the clock in bit 55, the generation
/// below.
const KIND_TIMER: u64 = 7;
/// The cancel of a [`KIND_TIMER`] timeout, with the same id as its target.
const KIND_TIMER_CANCEL: u64 = 8;
/// The operation of a socket's call (D1657).
const KIND_SOCKET: u64 = 9;

/// The ring slots the timers keep: per clock, the armed timeout, its cancel
/// and the new timeout (D722).
const TIMER_SLOTS: usize = 6;
/// The realtime clock's index in [`Deadlines`] (the monotonic one is 0).
const REALTIME: usize = 1;
const GEN_BITS: u64 = (1 << 55) - 1;

/// The reactor's wait on its eventfd (D723): an 8-byte read, which empties
/// the counter and completes once per burst of writes.
fn wake_read(wake: &Holder, buf: Vec<u8>) -> Op {
    Op::Read { fd: wake.clone(), offset: 0, buf, start: 0 }
}

/// The id of clock `clock`'s timeout of generation `generation`.
fn timer_id(clock: usize, generation: u64) -> u64 {
    ((clock as u64) << 55) | (generation & GEN_BITS)
}

const ID_BITS: u64 = (1 << 56) - 1;

/// `user_data` of an operation of `kind` for request (or poll) `raw`.
fn user_data(kind: u64, raw: u64) -> u64 {
    debug_assert!(raw >> 56 == 0, "a registry slot below 2^24");
    (kind << 56) | (raw & ID_BITS)
}

/// The kind and the id of a `user_data`.
fn split(ud: u64) -> (u64, u64) {
    (ud >> 56, ud & ID_BITS)
}

/// An `errno` from a ring result as the NTSTATUS a read or write reports
/// (as `files::io_status` maps the blocking executor's errors, D257).
pub(crate) fn errno_status(errno: i32) -> NtStatus {
    match errno {
        codes::EPIPE => NtStatus::PIPE_BROKEN,
        codes::ENOSPC | codes::EDQUOT | codes::EFBIG => NtStatus::DISK_FULL,
        codes::EACCES | codes::EPERM => NtStatus::ACCESS_DENIED,
        codes::EISDIR => NtStatus::INVALID_DEVICE_REQUEST,
        codes::EBADF => NtStatus::INVALID_HANDLE,
        codes::EIO => NtStatus::IO_DEVICE_ERROR,
        codes::ECANCELED => NtStatus::CANCELLED,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

/// The earliest timer deadline per clock, in nanoseconds: `CLOCK_MONOTONIC`,
/// then `CLOCK_REALTIME` since 1970 (D722).
pub(crate) type Deadlines = [Option<u64>; 2];

/// Where completions go: the gateway in production, a recorder in tests.
pub(crate) trait Sink: Send + Sync {
    fn complete(&self, c: Completion);
    fn cancel_done(&self, ticket: CancelTicket, found: bool);
    /// A timer pass (D253, D722): fire what is due and read the next
    /// deadlines, under the NT-layer lock. `None` when the NT layer is gone.
    fn timer_pass(&self) -> Option<Deadlines>;
    /// A read round of request `id` that is not its last (D985): `data` to
    /// guest memory at `addr`, while the request is live and served.
    fn round_out(&self, id: RequestId, addr: u64, data: &[u8]) -> Result<(), NtStatus> {
        let _ = (id, addr, data);
        Err(NtStatus::NOT_SUPPORTED)
    }
    /// A write round of request `id` after its first (D985): `buf` from
    /// guest memory at `addr`, likewise.
    fn round_in(&self, id: RequestId, addr: u64, buf: &mut [u8]) -> Result<(), NtStatus> {
        let _ = (id, addr, buf);
        Err(NtStatus::NOT_SUPPORTED)
    }
}

impl Sink for Weak<InProcessGateway> {
    fn complete(&self, c: Completion) {
        // A gateway that is gone ended the process: the staging just drops.
        if let Some(gw) = self.upgrade() {
            let _ = gw.complete_request(c);
        }
    }
    fn cancel_done(&self, ticket: CancelTicket, found: bool) {
        if let Some(gw) = self.upgrade() {
            let _ = gw.cancel_completed(ticket, found);
        }
    }
    fn timer_pass(&self) -> Option<Deadlines> {
        // The process's last reference is dropped at once, never held
        // across the wait.
        self.upgrade().map(|gw| crate::timers::pass(&gw))
    }
    fn round_out(&self, id: RequestId, addr: u64, data: &[u8]) -> Result<(), NtStatus> {
        let gw = self.upgrade().ok_or(NtStatus::THREAD_IS_TERMINATING)?;
        gw.transfer_round(id, &mut |m| m.write(addr, data))
    }
    fn round_in(&self, id: RequestId, addr: u64, buf: &mut [u8]) -> Result<(), NtStatus> {
        let gw = self.upgrade().ok_or(NtStatus::THREAD_IS_TERMINATING)?;
        gw.transfer_round(id, &mut |m| m.read(addr, buf))
    }
}

/// What a readiness poll reports: `revents`, or `-errno` (`-ECANCELED`
/// after [`Reactor::remove_poll`] or a stop).
pub type PollSink = Box<dyn FnOnce(i32) + Send>;

/// A registered poll's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PollKey(u64);

enum Command {
    Submit(AsyncJob),
    /// A socket's call (D1657).
    Socket(SocketJob),
    Cancel(CancelTicket),
    Poll {
        key: PollKey,
        fd: Holder,
        events: u32,
        sink: PollSink,
    },
    /// A one-shot timeout on the poll table (D750): `at` in nanoseconds on
    /// `CLOCK_MONOTONIC`; its sink runs with `-ETIME`, or `-ECANCELED`.
    Sleep {
        key: PollKey,
        at: u64,
        sink: PollSink,
    },
    RemovePoll(PollKey),
    /// Something about a serial port changed (D1305): its requests step.
    Recheck(Arc<nt_layer::FileObject>),
    /// A job for the reactor's thread (D751): winhttp's executor runs its
    /// ready futures here.
    Run(Box<dyn FnOnce() + Send>),
}

/// Injected faults (tests only build them): rewritten completion results
/// and refused submissions.
#[derive(Debug, Default)]
pub(crate) struct Faults {
    /// The next data completions' results are replaced by these.
    pub(crate) cqe: Mutex<VecDeque<i32>>,
    /// The next submissions fail with these `errno` values.
    pub(crate) submit: Mutex<VecDeque<i32>>,
    /// This many more pushes find the ring full (backpressure).
    pub(crate) full: AtomicUsize,
}

/// How the reactor is built.
#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub(crate) disabled: Option<String>,
    pub(crate) entries: u32,
    pub(crate) faults: Option<Arc<Faults>>,
    /// Hold each data request this long before its first operation (D262).
    pub(crate) hold: Option<Duration>,
}

impl Config {
    /// Production: `MINWINE_IO_URING=off` (or `0`) disables the ring.
    pub(crate) fn from_env() -> Config {
        let disabled = std::env::var(DISABLE_VAR)
            .ok()
            .filter(|v| matches!(v.as_str(), "off" | "0"))
            .map(|v| format!("{DISABLE_VAR}={v}"));
        let hold = std::env::var(HOLD_VAR).ok().and_then(|v| parse_hold(&v));
        Config { disabled, entries: RING_ENTRIES, faults: None, hold }
    }
}

/// A [`HOLD_VAR`] value: a whole number of milliseconds from 1 to
/// [`MAX_HOLD_MS`]; anything else is ignored (D262).
pub(crate) fn parse_hold(v: &str) -> Option<Duration> {
    let ms: u64 = v.trim().parse().ok()?;
    (1..=MAX_HOLD_MS).contains(&ms).then(|| Duration::from_millis(ms))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Running,
    /// The ring failed or was never made; the reason is in `failure`.
    Failed,
    Stopped,
}

/// Counters the tests read.
#[derive(Debug, Default)]
pub(crate) struct Stats {
    pub(crate) stale: AtomicU64,
    pub(crate) most_in_flight: AtomicUsize,
    pub(crate) most_backlog: AtomicUsize,
    /// The most requests' timers at once ([`Loop::timer`]).
    pub(crate) most_timers: AtomicUsize,
    pub(crate) resubmitted: AtomicU64,
    pub(crate) completed: AtomicU64,
    /// Timer passes run (D722).
    pub(crate) timer_passes: AtomicU64,
    /// Eventfd writes made by [`Reactor::wake_timers`].
    pub(crate) timer_wakes: AtomicU64,
    /// Timeouts submitted, per clock.
    pub(crate) timer_arms: [AtomicU64; 2],
    /// The most timeouts of one clock in the ring at once (an armed one and
    /// one being cancelled at most).
    pub(crate) most_timeouts: AtomicUsize,
    /// Timeout completions of an older generation, or cancelled.
    pub(crate) timer_stale: AtomicU64,
    /// Sets that asked for no pass: their deadline was at or after the armed
    /// one (D723).
    pub(crate) timer_wakes_skipped: AtomicU64,
    /// Completions of the wake read, and the counts they read (D723).
    pub(crate) wake_reads: AtomicU64,
    pub(crate) wake_count: AtomicU64,
    /// Loop passes, and `io_uring_enter` calls made by them (D723).
    pub(crate) loops: AtomicU64,
    pub(crate) enters: AtomicU64,
}

struct Queue {
    commands: VecDeque<Command>,
    run: Run,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: OwnedFd,
    failure: Mutex<Option<String>>,
    /// The failure has not been logged yet.
    unreported: AtomicBool,
    stop: AtomicBool,
    thread: Mutex<Option<JoinHandle<()>>>,
    started: OnceLock<Result<(), String>>,
    config: Config,
    sink: Arc<dyn Sink>,
    polls: AtomicUsize,
    next_poll: AtomicU64,
    /// The NT layer's background watches (D298), each with its stop flag.
    watches: Mutex<HashMap<u64, Arc<Mutex<bool>>>>,
    /// A timer was set: the reactor runs a pass (D722). Set by
    /// [`Reactor::wake_timers`], cleared by the reactor before the pass.
    timer_pending: AtomicBool,
    /// Each clock's armed deadline in nanoseconds, [`NO_DEADLINE`] when
    /// none is armed (D723): stored "none" when the reactor takes an expiry,
    /// before its pass takes the NT-layer lock, and the new deadline after
    /// arming.
    published: [AtomicU64; 2],
    stats: Stats,
}

/// A published deadline that says nothing is armed.
const NO_DEADLINE: u64 = 0;

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reactor").field("failure", &*lock(&self.failure)).finish_non_exhaustive()
    }
}

/// The process's reactor (D257). The runtime keeps it; the NT layer gets
/// its [`Executor`] ([`Reactor::executor`]). Dropping it stops the thread.
#[derive(Debug)]
pub struct Reactor {
    shared: Arc<Shared>,
}

/// The NT layer's handle on the reactor: it never joins the thread, so the
/// thread may drop the last reference to the NT layer.
#[derive(Debug)]
struct Handle(Arc<Shared>);

impl Reactor {
    pub(crate) fn new(sink: Arc<dyn Sink>, config: Config) -> std::io::Result<Reactor> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue { commands: VecDeque::new(), run: Run::Running }),
            // Blocking (D723): the reactor waits on it with a ring read,
            // which a nonblocking eventfd would answer -EAGAIN. Its writers
            // add 1, so they never fill the counter and never block.
            wake: sys::notify::eventfd()?,
            failure: Mutex::new(None),
            unreported: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            thread: Mutex::new(None),
            started: OnceLock::new(),
            config,
            sink,
            polls: AtomicUsize::new(0),
            next_poll: AtomicU64::new(1),
            watches: Mutex::new(HashMap::new()),
            timer_pending: AtomicBool::new(false),
            published: [AtomicU64::new(NO_DEADLINE), AtomicU64::new(NO_DEADLINE)],
            stats: Stats::default(),
        });
        Ok(Reactor { shared })
    }

    /// For the gateway's NT layer.
    pub fn for_gateway(gateway: &Arc<InProcessGateway>) -> std::io::Result<Reactor> {
        Reactor::new(Arc::new(Arc::downgrade(gateway)), Config::from_env())
    }

    /// The executor the NT layer calls (D257).
    pub fn executor(&self) -> Arc<dyn Executor> {
        Arc::new(Handle(self.shared.clone()))
    }

    /// Is D262's diagnostic hold set ([`HOLD_VAR`])?
    pub fn holds(&self) -> bool {
        self.shared.config.hold.is_some()
    }

    /// Why the ring is unavailable, once: the caller logs it (D257).
    pub fn take_unreported_failure(&self) -> Option<String> {
        // A plain load first: the swap's exclusive access only when set.
        if self.shared.unreported.load(Ordering::Acquire) && self.shared.unreported.swap(false, Ordering::AcqRel) {
            lock(&self.shared.failure).clone()
        } else {
            None
        }
    }

    /// Why the ring is unavailable, if it is.
    pub fn failure(&self) -> Option<String> {
        lock(&self.shared.failure).clone()
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> &Stats {
        &self.shared.stats
    }

    /// Can the reactor fire timers (D722)? It starts the ring and its thread
    /// if they do not run yet. `STATUS_NOT_SUPPORTED` when the ring is
    /// unavailable (its reason is then taken once with
    /// [`Reactor::take_unreported_failure`]), `STATUS_INSUFFICIENT_RESOURCES`
    /// when the reactor has failed or stopped since.
    pub fn timers_ready(&self) -> Result<(), NtStatus> {
        start(&self.shared).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        match lock(&self.shared.queue).run {
            Run::Running => Ok(()),
            Run::Failed | Run::Stopped => Err(NtStatus::INSUFFICIENT_RESOURCES),
        }
    }

    /// A timer was set: ask for a pass (D722). The eventfd is written only
    /// when no pass was pending, so a burst of sets costs one wake. Starts
    /// the reactor as [`Reactor::timers_ready`] does, and fails as it does.
    pub fn wake_timers(&self) -> Result<(), NtStatus> {
        self.timers_ready()?;
        if !self.shared.timer_pending.swap(true, Ordering::AcqRel) {
            self.shared.stats.timer_wakes.fetch_add(1, Ordering::Relaxed);
            let _ = sys::notify::signal(&self.shared.wake);
        }
        Ok(())
    }

    /// Does a set whose NT layer now has `deadlines` need a pass (D723)? Yes
    /// when a clock's earliest deadline is earlier than its published armed
    /// one, or nothing is armed for it; otherwise the armed timeout fires
    /// first and its pass sees the new deadline. Called after the set
    /// changed the NT layer, with the deadlines read under that lock.
    pub fn wants_pass(&self, deadlines: Deadlines) -> bool {
        deadlines.iter().zip(&self.shared.published).any(|(d, p)| {
            d.is_some_and(|d| {
                let armed = p.load(Ordering::SeqCst);
                armed == NO_DEADLINE || d < armed
            })
        })
    }

    /// A set asked for no pass (D723): counted.
    pub(crate) fn skipped_wake(&self) {
        self.shared.stats.timer_wakes_skipped.fetch_add(1, Ordering::Relaxed);
    }

    /// Make the ring unavailable before it starts, as a disabled one is
    /// (tests of D722's disabled ring).
    #[cfg(test)]
    pub(crate) fn refuse_start(&self, why: &str) {
        let _ = self.shared.started.set(Err(why.to_string()));
        *lock(&self.shared.failure) = Some(why.to_string());
        self.shared.unreported.store(true, Ordering::Release);
        lock(&self.shared.queue).run = Run::Failed;
    }

    /// Has the thread ended?
    #[cfg(test)]
    pub(crate) fn finished(&self) -> bool {
        lock(&self.shared.thread).as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Arm a one-shot readiness poll of `fd` for `events` (`POLLIN`,
    /// `POLLOUT`); `sink` runs once on the reactor thread, without the
    /// NT-layer lock, with `revents` or `-errno`. For descriptors the runtime
    /// owns (eventfd, inotify, pidfd): never SDL's Wayland
    /// descriptor (D257).
    pub fn poll(&self, fd: Holder, events: u32, sink: PollSink) -> Result<PollKey, NtStatus> {
        start(&self.shared).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        if self.shared.polls.fetch_add(1, Ordering::AcqRel) >= MAX_POLLS {
            self.shared.polls.fetch_sub(1, Ordering::AcqRel);
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let key = PollKey(self.shared.next_poll.fetch_add(1, Ordering::Relaxed) & ((1 << 56) - 1));
        if let Err(Command::Poll { .. }) = push(&self.shared, Command::Poll { key, fd, events, sink }) {
            self.shared.polls.fetch_sub(1, Ordering::AcqRel);
            return Err(NtStatus::IO_DEVICE_ERROR);
        }
        Ok(key)
    }

    /// Cancel a poll; its sink runs with `-ECANCELED` unless it already ran.
    pub fn remove_poll(&self, key: PollKey) {
        let _ = push(&self.shared, Command::RemovePoll(key));
    }
}

impl Drop for Reactor {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        let _ = sys::notify::signal(&self.shared.wake);
        let thread = lock(&self.shared.thread).take();
        if let Some(t) = thread
            && t.thread().id() != std::thread::current().id()
        {
            let _ = t.join();
        }
    }
}

/// Queue a command and wake the thread; the command back if the reactor
/// does not run or the queue is full.
fn push(shared: &Shared, c: Command) -> Result<(), Command> {
    push_unwoken(shared, c)?;
    let _ = sys::notify::signal(&shared.wake);
    Ok(())
}

/// [`push`] without the eventfd write: the caller signals later.
fn push_unwoken(shared: &Shared, c: Command) -> Result<(), Command> {
    let mut q = lock(&shared.queue);
    if q.run != Run::Running || q.commands.len() >= QUEUE_CAPACITY {
        return Err(c);
    }
    q.commands.push_back(c);
    Ok(())
}

/// Start the ring and its thread at the first use (D257).
fn start(shared: &Arc<Shared>) -> Result<(), String> {
    shared
        .started
        .get_or_init(|| {
            let r = make(shared);
            if let Err(e) = &r {
                *lock(&shared.failure) = Some(e.clone());
                shared.unreported.store(true, Ordering::Release);
                lock(&shared.queue).run = Run::Failed;
            }
            r
        })
        .clone()
}

fn make(shared: &Arc<Shared>) -> Result<(), String> {
    if shared.stop.load(Ordering::Acquire) {
        return Err("the io_uring reactor has stopped".into());
    }
    if let Some(why) = &shared.config.disabled {
        return Err(format!(
            "io_uring is disabled ({why}): asynchronous file I/O and waitable timers fail with STATUS_NOT_SUPPORTED"
        ));
    }
    let ring = match shared.config.entries {
        RING_ENTRIES => Ring::with_room(RING_ENTRIES, IN_FLIGHT),
        n => Ring::new(n),
    };
    let ring = ring.map_err(|e| {
        let sysctl = sys::uring::disabled_sysctl().map_or(String::new(), |v| format!(", kernel.io_uring_disabled={v}"));
        format!(
            "io_uring is unavailable ({e}{sysctl}): asynchronous file I/O and waitable timers fail with STATUS_NOT_SUPPORTED"
        )
    })?;
    let s = shared.clone();
    let thread = std::thread::Builder::new()
        .name("minwine-io".into())
        .spawn(move || Loop::new(s, ring).run())
        .map_err(|e| format!("the io_uring reactor thread did not start: {e}"))?;
    *lock(&shared.thread) = Some(thread);
    Ok(())
}

impl Executor for Handle {
    fn ready(&self) -> Result<(), NtStatus> {
        start(&self.0).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        match lock(&self.0.queue).run {
            Run::Running => Ok(()),
            Run::Failed | Run::Stopped => Err(NtStatus::IO_DEVICE_ERROR),
        }
    }

    fn submit(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        self.submit_unwoken(job)?;
        self.wake();
        Ok(())
    }

    fn submit_unwoken(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        match push_unwoken(&self.0, Command::Submit(job)) {
            Ok(()) => Ok(()),
            Err(Command::Submit(job)) => Err((job, NtStatus::INSUFFICIENT_RESOURCES)),
            Err(_) => unreachable!("the command given back"),
        }
    }

    fn submit_socket(&self, job: SocketJob) -> Result<(), SocketJob> {
        match push_unwoken(&self.0, Command::Socket(job)) {
            Ok(()) => Ok(()),
            Err(Command::Socket(job)) => Err(job),
            Err(_) => unreachable!("the command given back"),
        }
    }

    fn wake(&self) {
        let _ = sys::notify::signal(&self.0.wake);
    }

    fn cancel(&self, ticket: CancelTicket) -> bool {
        push(&self.0, Command::Cancel(ticket)).is_ok()
    }

    /// A background watch (D298): a one-shot poll that its sink arms again
    /// after each `readable`, under the watch's stop flag, so a stop and a
    /// re-arm are queued in one order and the stop's poll removal always
    /// finds the armed poll.
    fn watch(&self, fd: Holder, target: Arc<dyn Readable>) -> Result<u64, NtStatus> {
        start(&self.0).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        let key = PollKey(self.0.next_poll.fetch_add(1, Ordering::Relaxed) & ((1 << 56) - 1));
        let stop = Arc::new(Mutex::new(false));
        lock(&self.0.watches).insert(key.0, stop.clone());
        if let Err(s) = arm_watch(&self.0, key, fd, target, stop) {
            lock(&self.0.watches).remove(&key.0);
            return Err(s);
        }
        Ok(key.0)
    }

    /// A one-shot readiness poll for a Winsock wait or event selection
    /// (D749), on the same path as [`Reactor::poll`].
    fn poll_once(&self, fd: Holder, events: u32, sink: Box<dyn FnOnce(i32) + Send>) -> Result<u64, NtStatus> {
        start(&self.0).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        if self.0.polls.fetch_add(1, Ordering::AcqRel) >= MAX_POLLS {
            self.0.polls.fetch_sub(1, Ordering::AcqRel);
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let key = PollKey(self.0.next_poll.fetch_add(1, Ordering::Relaxed) & ((1 << 56) - 1));
        if let Err(Command::Poll { .. }) = push(&self.0, Command::Poll { key, fd, events, sink }) {
            self.0.polls.fetch_sub(1, Ordering::AcqRel);
            return Err(NtStatus::IO_DEVICE_ERROR);
        }
        Ok(key.0)
    }

    /// A one-shot timeout for winhttp's requests (D750 item 3): an
    /// `IORING_OP_TIMEOUT` on the poll table, so `remove_poll` cancels it.
    fn sleep_once(&self, after: Duration, sink: Box<dyn FnOnce(i32) + Send>) -> Result<u64, NtStatus> {
        start(&self.0).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        if self.0.polls.fetch_add(1, Ordering::AcqRel) >= MAX_POLLS {
            self.0.polls.fetch_sub(1, Ordering::AcqRel);
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let key = PollKey(self.0.next_poll.fetch_add(1, Ordering::Relaxed) & ((1 << 56) - 1));
        let at = sys::timer::monotonic_ns().saturating_add(u64::try_from(after.as_nanos()).unwrap_or(u64::MAX));
        if let Err(Command::Sleep { .. }) = push(&self.0, Command::Sleep { key, at, sink }) {
            self.0.polls.fetch_sub(1, Ordering::AcqRel);
            return Err(NtStatus::IO_DEVICE_ERROR);
        }
        Ok(key.0)
    }

    fn remove_poll(&self, key: u64) {
        let _ = push(&self.0, Command::RemovePoll(PollKey(key)));
    }

    fn recheck(&self, file: &Arc<nt_layer::FileObject>) {
        let _ = push(&self.0, Command::Recheck(file.clone()));
    }

    /// A job on the reactor's thread (D751), run with the next commands.
    fn post(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), NtStatus> {
        start(&self.0).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        push(&self.0, Command::Run(job)).map_err(|_| NtStatus::IO_DEVICE_ERROR)
    }

    fn unwatch(&self, key: u64) {
        let Some(stop) = lock(&self.0.watches).remove(&key) else { return };
        let mut stopped = lock(&stop);
        *stopped = true;
        let _ = push(&self.0, Command::RemovePoll(PollKey(key)));
    }
}

/// Arm one poll of a background watch (D298); its sink calls `readable`
/// and arms the next unless the watch stopped.
fn arm_watch(
    shared: &Arc<Shared>,
    key: PollKey,
    fd: Holder,
    target: Arc<dyn Readable>,
    stop: Arc<Mutex<bool>>,
) -> Result<(), NtStatus> {
    if shared.polls.fetch_add(1, Ordering::AcqRel) >= MAX_POLLS {
        shared.polls.fetch_sub(1, Ordering::AcqRel);
        return Err(NtStatus::INSUFFICIENT_RESOURCES);
    }
    let weak = Arc::downgrade(shared);
    let again = fd.clone();
    let sink: PollSink = Box::new(move |r: i32| {
        // Removed, stopped, or failed: the watch ends.
        if r <= 0 {
            return;
        }
        let more = target.readable();
        let Some(shared) = weak.upgrade() else { return };
        let flag = stop.clone();
        let stopped = lock(&flag);
        if more && !*stopped {
            let _ = arm_watch(&shared, key, again, target, stop);
        }
        drop(stopped);
    });
    if push(shared, Command::Poll { key, fd, events: codes::POLLIN, sink }).is_err() {
        shared.polls.fetch_sub(1, Ordering::AcqRel);
        return Err(NtStatus::IO_DEVICE_ERROR);
    }
    Ok(())
}

/// Where a request's current operation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// Held before its first operation (D262).
    Held,
    /// In the ring or in the backlog, as a data operation.
    Data,
    /// Waiting for readiness after `EAGAIN`.
    Retry,
    /// A named pipe write outside the ring (D285): waiting for its turn
    /// among its end's writes, or for a timer. Or a readiness request behind
    /// an older one of its file object.
    Parked,
}

/// The bound of a named pipe write's futex wait: a reader that died never
/// wakes it (D285; the ring always has the opcode, D728).
const WRITE_RECHECK: Duration = Duration::from_millis(50);

/// One request the reactor holds.
struct Entry {
    id: RequestId,
    file: Holder,
    write: bool,
    stream: bool,
    offset: u64,
    /// The caller's whole length.
    len: usize,
    done: usize,
    /// A transfer longer than one round (D985): the bytes of the rounds
    /// before the staged one, the most a round stages, and the guest buffer
    /// the rounds go to or come from.
    base: usize,
    round: usize,
    buffer: u64,
    /// The staging while no operation holds it.
    buf: Option<Vec<u8>>,
    at: At,
    retries: u8,
    /// A cancel was asked.
    cancelled: bool,
    /// A request that completes on readiness, not with a ring read (D284):
    /// its file object and what to do when the descriptor is ready.
    ready: Option<(Arc<nt_layer::FileObject>, nt_layer::pipes::PollOp)>,
    /// A named pipe write run step by step (D285): its file object and
    /// its progress, which holds the staging.
    pipe_write: Option<(Arc<nt_layer::FileObject>, nt_layer::pipes::PipeWrite)>,
    /// A serial port's request (D1305), which the port keeps: it is always
    /// parked here.
    serial: Option<Arc<nt_layer::FileObject>>,
    /// The shared word its futex wait is armed on, for the recheck.
    armed: Option<(Arc<sys::shm::SharedMap>, usize)>,
    /// The timer that may wake it (older timers are stale).
    timer: u64,
    /// A flush (D361): its one operation is an `fdatasync`.
    flush: bool,
    /// Its time is up (D1301): it ends with `STATUS_IO_TIMEOUT`.
    expired: bool,
}

/// A file object (its address: the entries keep it) and what its readiness
/// requests wait for.
type Waits = (usize, std::mem::Discriminant<nt_layer::pipes::PollOp>);

fn waits(file: &Arc<nt_layer::FileObject>, op: &nt_layer::pipes::PollOp) -> Waits {
    (Arc::as_ptr(file) as usize, std::mem::discriminant(op))
}

/// The reactor thread's state.
struct Loop {
    shared: Arc<Shared>,
    ring: Ring,
    entries: HashMap<u64, Entry>,
    /// The sockets' calls (D1657), and whether a cancel was asked. Each has one
    /// operation in the ring or the backlog.
    sockets: HashMap<u64, (SocketJob, bool)>,
    /// Operations the ring had no room for, in order.
    backlog: VecDeque<(u64, Op)>,
    /// Outstanding cancel operations, by request.
    tickets: HashMap<u64, CancelTicket>,
    polls: HashMap<u64, PollSink>,
    cqes: Vec<Cqe>,
    winding: bool,
    /// Requests held by [`Config::hold`], in order, with their release time.
    held: VecDeque<(Instant, u64)>,
    /// The named pipe writes of each file object, in submission order: only
    /// the first may send (D285's lock rule).
    order: HashMap<usize, VecDeque<u64>>,
    /// The readiness requests of each file object, by kind, in submission
    /// order: only the first polls, so what comes goes to the oldest.
    waiting: HashMap<Waits, VecDeque<u64>>,
    /// Serial ports whose requests are to step (D1305).
    rechecks: VecDeque<Arc<nt_layer::FileObject>>,
    /// Rechecks of named pipe writes: (when, request, timer).
    timers: Vec<(Instant, u64, u64)>,
    next_timer: u64,
    /// Per clock (D722): the generation of the newest timeout, and the
    /// armed one's generation and deadline.
    timer_generation: [u64; 2],
    armed: [Option<(u64, u64)>; 2],
    /// A current timeout expired: run a pass after this round's completions.
    timer_due: bool,
}

impl Loop {
    fn new(shared: Arc<Shared>, ring: Ring) -> Loop {
        Loop {
            shared,
            ring,
            entries: HashMap::new(),
            sockets: HashMap::new(),
            backlog: VecDeque::new(),
            tickets: HashMap::new(),
            polls: HashMap::new(),
            cqes: Vec::new(),
            winding: false,
            held: VecDeque::new(),
            order: HashMap::new(),
            waiting: HashMap::new(),
            rechecks: VecDeque::new(),
            timers: Vec::new(),
            next_timer: 0,
            timer_generation: [0; 2],
            armed: [None; 2],
            timer_due: false,
        }
    }

    fn run(mut self) {
        // Publication copies to guest memory from this thread (D255, D257):
        // the guarded copies need its alternate stack and the fault
        // handlers, as on every guest thread. Without them every copy would
        // fail as unprepared.
        let _alt = match sys::signals::install_fault_handlers() {
            Ok(alt) => alt,
            Err(e) => return self.fail(format!("the reactor thread could not guard guest copies: {e}")),
        };
        let wake: Holder = Arc::new(self.shared.wake.try_clone().expect("dup of the reactor's eventfd"));
        if let Err(e) = self.ring.push(user_data(KIND_WAKE, 0), wake_read(&wake, vec![0; 8])) {
            return self.fail(format!("the wake read could not be queued: {e:?}"));
        }
        loop {
            if self.shared.stop.load(Ordering::Acquire) {
                return self.wind_down(Run::Stopped, "stopped".into());
            }
            self.shared.stats.loops.fetch_add(1, Ordering::Relaxed);
            let commands = std::mem::take(&mut lock(&self.shared.queue).commands);
            for c in commands {
                self.command(c);
            }
            // Cleared before the pass takes the NT-layer lock: a set that
            // lands during the pass asks for another (D722).
            let asked = self.shared.timer_pending.swap(false, Ordering::AcqRel);
            let due = std::mem::take(&mut self.timer_due);
            if (asked || due)
                && let Err(e) = self.timer_pass()
            {
                return self.fail(e);
            }
            let next_release = self.release_held();
            self.fire_timers();
            // What those steps let go on, before the wait.
            while let Some(file) = self.rechecks.pop_front() {
                self.recheck(&file);
            }
            let next_timer = self.until_timer();
            let next_release = match (next_release, next_timer) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            self.refill();
            // One io_uring_enter submits what is queued and waits (D723).
            if let Err(e) = self.enter(next_release) {
                return self.fail(e);
            }
            self.ring.reap(&mut self.cqes);
            let mut batch: VecDeque<Cqe> = std::mem::take(&mut self.cqes).into();
            if let Err(e) = self.publish(&mut batch, &wake) {
                return self.fail(e);
            }
        }
    }

    /// Handle a batch of completions, timers first (D723): an expiry's pass
    /// runs before the batch's other completions, and between completions
    /// the completion queue is read again (shared memory, no system call),
    /// so a later expiry waits behind at most one publication.
    fn publish(&mut self, batch: &mut VecDeque<Cqe>, wake: &Holder) -> Result<(), String> {
        self.timers_first(batch)?;
        while let Some(c) = batch.pop_front() {
            match split(c.user_data) {
                (KIND_WAKE, _) => {
                    // The read emptied the counter in the kernel (D723): one
                    // completion per burst of writes, and no read call.
                    let buf = c.buf.unwrap_or_else(|| vec![0; 8]);
                    match c.result {
                        8 => {
                            let n = u64::from_ne_bytes(buf[..8].try_into().unwrap_or([0; 8])); // byte-offset: an eventfd read is one native-endian u64, not a layout
                            self.shared.stats.wake_reads.fetch_add(1, Ordering::Relaxed);
                            self.shared.stats.wake_count.fetch_add(n, Ordering::Relaxed);
                        }
                        r if r == -codes::EINTR => {}
                        r => return Err(format!("the wake read failed: {r}")),
                    }
                    if self.ring.push(c.user_data, wake_read(wake, buf)).is_err() {
                        return Err("the wake read could not be queued again".into());
                    }
                }
                _ => self.completion(c)?,
            }
            self.ring.reap(&mut self.cqes);
            if !self.cqes.is_empty() {
                batch.extend(self.cqes.drain(..));
                self.timers_first(batch)?;
            }
        }
        Ok(())
    }

    /// Take the batch's timer completions now; run the pass an expiry asks
    /// for.
    fn timers_first(&mut self, batch: &mut VecDeque<Cqe>) -> Result<(), String> {
        if !batch.iter().any(|c| split(c.user_data).0 == KIND_TIMER) {
            return Ok(());
        }
        let (timers, rest): (VecDeque<Cqe>, VecDeque<Cqe>) =
            std::mem::take(batch).into_iter().partition(|c| split(c.user_data).0 == KIND_TIMER);
        *batch = rest;
        for c in timers {
            self.timer_completion(split(c.user_data).1, c.result);
        }
        if std::mem::take(&mut self.timer_due) {
            self.timer_pass()?;
        }
        Ok(())
    }

    /// Issue the held requests whose time has come; how long until the
    /// next one is due, if any is still held.
    fn release_held(&mut self) -> Option<Duration> {
        let now = Instant::now();
        while let Some(&(at, raw)) = self.held.front() {
            if at > now {
                return Some(at - now);
            }
            self.held.pop_front();
            self.issue(raw);
        }
        None
    }

    fn note_sizes(&self) {
        let s = &self.shared.stats;
        s.most_in_flight.fetch_max(self.ring.in_flight(), Ordering::Relaxed);
        s.most_backlog.fetch_max(self.backlog.len(), Ordering::Relaxed);
    }

    /// Push now, or keep it in order behind the backlog.
    fn push(&mut self, ud: u64, op: Op) {
        let full = self
            .shared
            .config
            .faults
            .as_ref()
            .is_some_and(|f| f.full.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok());
        if full || !self.backlog.is_empty() || !self.room() {
            self.backlog.push_back((ud, op));
        } else {
            match self.ring.push(ud, op) {
                Ok(()) => {}
                Err(PushError::Full(op) | PushError::Busy(op)) => self.backlog.push_back((ud, op)),
            }
        }
        self.note_sizes();
    }

    /// Room for one more operation, keeping a slot for the wake read and
    /// the timers' slots (D722).
    fn room(&self) -> bool {
        self.ring.in_flight() + 1 + TIMER_SLOTS < self.ring.capacity()
    }

    /// A timer pass (D722), then each clock re-armed if its earliest
    /// deadline is earlier than its armed timeout.
    fn timer_pass(&mut self) -> Result<(), String> {
        self.shared.stats.timer_passes.fetch_add(1, Ordering::Relaxed);
        // The NT layer is gone: the process is ending, nothing to fire.
        let Some(deadlines) = self.shared.sink.timer_pass() else { return Ok(()) };
        for (clock, at) in deadlines.into_iter().enumerate() {
            if let Some(at) = at {
                self.arm_timer(clock, at)?;
            }
            // After arming: a set at or after this deadline needs no wake.
            let armed = self.armed[clock].map_or(NO_DEADLINE, |(_, at)| at);
            self.shared.published[clock].store(armed, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Arm clock `clock`'s timeout to `at`, unless the armed one is as early.
    fn arm_timer(&mut self, clock: usize, at: u64) -> Result<(), String> {
        if let Some((generation, armed_at)) = self.armed[clock] {
            if armed_at <= at {
                return Ok(());
            }
            let id = timer_id(clock, generation);
            self.push_timer(user_data(KIND_TIMER_CANCEL, id), Op::Cancel { target: user_data(KIND_TIMER, id) })?;
        }
        self.timer_generation[clock] += 1;
        let generation = self.timer_generation[clock];
        // Never the "none" of a published deadline.
        let at = at.max(1);
        let op = Op::Timeout { at, realtime: clock == REALTIME };
        self.push_timer(user_data(KIND_TIMER, timer_id(clock, generation)), op)?;
        self.armed[clock] = Some((generation, at));
        let s = &self.shared.stats;
        s.timer_arms[clock].fetch_add(1, Ordering::Relaxed);
        s.most_timeouts.fetch_max(self.timeouts_in_ring(clock), Ordering::Relaxed);
        Ok(())
    }

    /// Push a timer operation now: never into the backlog (D722). The data
    /// path keeps [`TIMER_SLOTS`] free, so a full ring here is a fault.
    fn push_timer(&mut self, ud: u64, op: Op) -> Result<(), String> {
        match self.ring.push(ud, op) {
            Ok(()) => Ok(()),
            Err(e) => Err(format!("a timer operation found no room in the ring: {e:?}")),
        }
    }

    /// Clock `clock`'s timeouts in the ring (the tests' bound).
    fn timeouts_in_ring(&self, clock: usize) -> usize {
        let newest = self.timer_generation[clock];
        (newest.saturating_sub(2)..=newest)
            .filter(|&g| g > 0 && self.ring.holds(user_data(KIND_TIMER, timer_id(clock, g))))
            .count()
    }

    /// A timeout completed: an expiry of the armed one asks for a pass.
    fn timer_completion(&mut self, raw: u64, result: i32) {
        let clock = (raw >> 55) as usize & 1;
        let generation = raw & GEN_BITS;
        let current = self.armed[clock].is_some_and(|(g, _)| g == generation);
        if !current || result == -codes::ECANCELED {
            self.shared.stats.timer_stale.fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.armed[clock] = None;
        // Before the pass takes the NT-layer lock: a set after it wakes.
        self.shared.published[clock].store(NO_DEADLINE, Ordering::SeqCst);
        if !self.winding {
            self.timer_due = true;
        }
    }

    /// Move the backlog into the ring while it has room.
    fn refill(&mut self) {
        while self.room()
            && let Some((ud, op)) = self.backlog.pop_front()
        {
            if let Op::Cancel { target } = op
                && !self.ring.holds(target)
            {
                // Its target already completed: nothing to cancel.
                let (_, raw) = split(ud);
                if let Some(t) = self.tickets.remove(&raw) {
                    self.shared.sink.cancel_done(t, false);
                }
                continue;
            }
            if let Err(PushError::Full(op) | PushError::Busy(op)) = self.ring.push(ud, op) {
                self.backlog.push_front((ud, op));
                break;
            }
        }
        self.note_sizes();
    }

    /// One `io_uring_enter` (D723): hand the queued entries to the kernel
    /// and wait for a completion, at most `timeout`. Entries the kernel did
    /// not take stay queued for the next pass. A refused submission (the
    /// kernel wants completions reaped first) reaps, then retries, bounded.
    fn enter(&mut self, timeout: Option<Duration>) -> Result<(), String> {
        let mut busy = 0;
        loop {
            let injected = if self.ring.unsubmitted() > 0 {
                self.shared.config.faults.as_ref().and_then(|f| lock(&f.submit).pop_front())
            } else {
                None
            };
            self.shared.stats.enters.fetch_add(1, Ordering::Relaxed);
            let r = match injected {
                Some(errno) => Err(std::io::Error::from_raw_os_error(errno)),
                None => self.ring.wait(if busy == 0 { timeout } else { Some(Duration::from_millis(10)) }),
            };
            match r {
                Ok(_) => break,
                Err(e) if matches!(e.raw_os_error(), Some(codes::EAGAIN | codes::EBUSY)) && busy < 100 => {
                    busy += 1;
                    self.ring.reap(&mut self.cqes);
                    if !self.cqes.is_empty() {
                        // Completions to handle first; the rest goes in
                        // with the next pass.
                        break;
                    }
                }
                Err(e) => return Err(format!("io_uring_enter: {e}")),
            }
        }
        if self.ring.overflowed() {
            self.ring.reap(&mut self.cqes);
        }
        Ok(())
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Submit(job) => self.start_job(job),
            Command::Socket(job) => self.step_socket(job, false, None),
            Command::Cancel(ticket) => self.cancel(ticket),
            Command::Poll { key, fd, events, sink } => {
                self.polls.insert(key.0, sink);
                self.push(user_data(KIND_POLL, key.0), Op::Poll { fd, events });
            }
            Command::Sleep { key, at, sink } => {
                self.polls.insert(key.0, sink);
                self.push(user_data(KIND_POLL, key.0), Op::Timeout { at, realtime: false });
            }
            Command::RemovePoll(key) => {
                if self.polls.contains_key(&key.0) {
                    let target = user_data(KIND_POLL, key.0);
                    if let Some(i) = self.backlog.iter().position(|(ud, _)| *ud == target) {
                        self.backlog.remove(i);
                        self.end_poll(key.0, -codes::ECANCELED);
                    } else {
                        self.push(user_data(KIND_POLL_REMOVE, key.0), Op::Cancel { target });
                    }
                }
            }
            Command::Recheck(file) => self.recheck(&file),
            Command::Run(job) => job(),
        }
    }

    fn end_poll(&mut self, key: u64, result: i32) {
        if let Some(sink) = self.polls.remove(&key) {
            self.shared.polls.fetch_sub(1, Ordering::AcqRel);
            sink(result);
        }
    }

    fn start_job(&mut self, job: AsyncJob) {
        let AsyncJob { job, file } = job;
        let (id, round, buffer) = (job.id, job.round.max(1), job.buffer);
        if nt_layer::serial::is_port(&file) {
            return self.start_serial(id, file);
        }
        // A zero-length pipe read, a message pipe's read, a listen and a
        // directory notify request (D297) wait for readiness, then the NT
        // layer completes them without the NT-layer lock (D284).
        if let Some(op) = nt_layer::pipes::poll_op(&file, &job.operation) {
            return self.start_ready(id, file, op);
        }
        // A named pipe write pends until the reader has read enough (D285).
        if nt_layer::pipes::write_op(&file, &job.operation) {
            let Operation::Write { data, .. } = job.operation else { unreachable!("a write") };
            return self.start_write(id, file, data);
        }
        if matches!(job.operation, Operation::Flush) {
            return self.start_flush(id, file);
        }
        let stream = file.file.metadata().map(|m| !m.is_file()).unwrap_or(false);
        let file: Holder = file;
        // A transfer longer than one round stages one round at a time
        // (D985): a read's first, a write's first (copied in at decode).
        let (write, offset, buf, len) = match job.operation {
            Operation::Read { offset, length } => (false, offset, vec![0u8; length.min(round)], length),
            Operation::Write { offset, data, length } => (true, offset, data, length),
            Operation::Listen | Operation::Notify { .. } => unreachable!("completes on readiness"),
            Operation::Control { .. } => unreachable!("runs on the blocking executor (D302)"),
            Operation::Random { .. } => unreachable!("runs on the blocking executor (D575)"),
            Operation::KeyNotify => unreachable!("completed by the registry (D306)"),
            Operation::Flush => unreachable!("started above"),
            Operation::Socket(_) => unreachable!("comes as a SocketJob (D1657)"),
        };
        let offset = if stream { 0 } else { offset.and_then(|o| u64::try_from(o).ok()).unwrap_or(0) };
        if len == 0 {
            self.shared.stats.completed.fetch_add(1, Ordering::Relaxed);
            self.shared.sink.complete(Completion { id, result: Ok((NtStatus::SUCCESS, 0)), staging: buf });
            return;
        }
        let raw = id.to_raw();
        self.entries.insert(
            raw,
            Entry {
                id,
                file,
                write,
                stream,
                offset,
                len,
                done: 0,
                base: 0,
                round,
                buffer,
                buf: Some(buf),
                at: At::Data,
                retries: 0,
                cancelled: false,
                ready: None,
                pipe_write: None,
                serial: None,
                armed: None,
                timer: 0,
                flush: false,
                expired: false,
            },
        );
        match self.shared.config.hold {
            Some(hold) => {
                if let Some(e) = self.entries.get_mut(&raw) {
                    e.at = At::Held;
                }
                self.held.push_back((Instant::now() + hold, raw));
            }
            None => self.issue(raw),
        }
    }

    /// A socket's call (D1657) goes on with what came of its operation: another
    /// one, or its end, which is at hand when it was `cancelled` meanwhile.
    fn step_socket(&mut self, mut job: SocketJob, cancelled: bool, came: Option<Cqe>) {
        let c = match job.next(came) {
            Next::Ring(op) if !cancelled && !self.winding => {
                let raw = job.id.to_raw();
                self.sockets.insert(raw, (job, false));
                return self.push(user_data(KIND_SOCKET, raw), op);
            }
            Next::Ring(_) => job.stop(),
            Next::Done(c) => c,
        };
        // Its host socket is free before the program knows of the end.
        drop(job);
        self.shared.stats.completed.fetch_add(1, Ordering::Relaxed);
        self.shared.sink.complete(c);
    }

    /// Cancel socket call `raw`.
    fn cancel_socket(&mut self, raw: u64, ticket: CancelTicket) {
        let target = user_data(KIND_SOCKET, raw);
        if let Some(i) = self.backlog.iter().position(|(ud, _)| *ud == target) {
            // Never reached the kernel.
            self.backlog.remove(i);
            self.shared.sink.cancel_done(ticket, true);
            return self.stop_socket(raw);
        }
        if let Some((_, cancelled)) = self.sockets.get_mut(&raw) {
            *cancelled = true;
        }
        self.tickets.insert(raw, ticket);
        self.push(user_data(KIND_CANCEL, raw), Op::Cancel { target });
    }

    /// End socket call `raw`, which has nothing in the ring.
    fn stop_socket(&mut self, raw: u64) {
        if let Some((mut job, _)) = self.sockets.remove(&raw) {
            let c = job.stop();
            drop(job);
            self.shared.sink.complete(c);
        }
    }

    /// A serial port's request (D1305): its first step.
    fn start_serial(&mut self, id: RequestId, file: Arc<nt_layer::FileObject>) {
        let raw = id.to_raw();
        self.entries.insert(
            raw,
            Entry {
                id,
                file: file.clone(),
                write: false,
                stream: true,
                offset: 0,
                len: 0,
                done: 0,
                base: 0,
                round: 0,
                buffer: 0,
                buf: None,
                at: At::Parked,
                retries: 0,
                cancelled: false,
                ready: None,
                pipe_write: None,
                serial: Some(file),
                armed: None,
                timer: 0,
                flush: false,
                expired: false,
            },
        );
        self.step_serial(raw);
    }

    /// One step of serial request `raw`; then wait as it asks: for a time
    /// here, for the device or the port through [`Command::Recheck`].
    fn step_serial(&mut self, raw: u64) {
        let Some(e) = self.entries.get_mut(&raw) else { return };
        let Some(file) = e.serial.clone() else { return };
        match nt_layer::serial::step(&file, e.id, true) {
            nt_layer::serial::Step::Done(result, staging) => {
                e.buf = Some(staging);
                self.finish(raw, result);
            }
            nt_layer::serial::Step::Wait(Some(d)) => self.timer(raw, d),
            // An older timer has nothing to say any more.
            nt_layer::serial::Step::Wait(None) => self.drop_timer(raw),
        }
        self.serial_changed(&file);
    }

    /// Have the port's requests step, if something about it changed.
    fn serial_changed(&mut self, file: &Arc<nt_layer::FileObject>) {
        if nt_layer::serial::take_changed(file) && !self.rechecks.iter().any(|f| Arc::ptr_eq(f, file)) {
            self.rechecks.push_back(file.clone());
        }
    }

    /// Step every request of a serial port, in the port's order.
    fn recheck(&mut self, file: &Arc<nt_layer::FileObject>) {
        for id in nt_layer::serial::requests(file) {
            self.step_serial(id.to_raw());
        }
    }

    /// A flush (D361): one `fdatasync`, never held (D262 holds data).
    fn start_flush(&mut self, id: RequestId, file: Arc<nt_layer::FileObject>) {
        let raw = id.to_raw();
        self.entries.insert(
            raw,
            Entry {
                id,
                file,
                write: true,
                stream: false,
                offset: 0,
                len: 0,
                done: 0,
                base: 0,
                round: 0,
                buffer: 0,
                buf: None,
                at: At::Data,
                retries: 0,
                cancelled: false,
                ready: None,
                pipe_write: None,
                serial: None,
                armed: None,
                timer: 0,
                flush: true,
                expired: false,
            },
        );
        self.issue(raw);
    }

    /// A readiness request (D284): it may be ready at once; otherwise a
    /// poll for input, which [`Loop::check_ready`] answers. Behind an older
    /// one of its file object it waits for its turn.
    fn start_ready(&mut self, id: RequestId, file: Arc<nt_layer::FileObject>, op: nt_layer::pipes::PollOp) {
        let key = waits(&file, &op);
        let first = !self.waiting.contains_key(&key);
        if first && let Some((result, staging)) = nt_layer::pipes::poll_ready(&file, op) {
            self.shared.stats.completed.fetch_add(1, Ordering::Relaxed);
            self.shared.sink.complete(Completion { id, result, staging });
            return;
        }
        let raw = id.to_raw();
        let bound = nt_layer::pipes::poll_bound(&file, op);
        // A notify request polls its watch's inotify instance (D297).
        let holder: Holder = nt_layer::pipes::poll_fd(&file, op);
        self.entries.insert(
            raw,
            Entry {
                id,
                file: holder,
                write: false,
                stream: true,
                offset: 0,
                len: 0,
                done: 0,
                base: 0,
                round: 0,
                buffer: 0,
                buf: Some(Vec::new()),
                at: At::Parked,
                retries: 0,
                cancelled: false,
                ready: Some((file, op)),
                pipe_write: None,
                serial: None,
                armed: None,
                timer: 0,
                flush: false,
                expired: false,
            },
        );
        self.waiting.entry(key).or_default().push_back(raw);
        if first {
            self.arm_ready(raw);
        }
        if let Some(d) = bound {
            self.timer(raw, d);
        }
    }

    /// A named pipe write (D285): in its end's order; the first steps now.
    fn start_write(&mut self, id: RequestId, file: Arc<nt_layer::FileObject>, data: Vec<u8>) {
        let raw = id.to_raw();
        let key = Arc::as_ptr(&file) as usize;
        let holder: Holder = file.clone();
        let len = data.len();
        self.entries.insert(
            raw,
            Entry {
                id,
                file: holder,
                write: true,
                stream: true,
                offset: 0,
                len,
                done: 0,
                base: 0,
                round: 0,
                buffer: 0,
                buf: None,
                at: At::Parked,
                retries: 0,
                cancelled: false,
                ready: None,
                pipe_write: Some((file, nt_layer::pipes::PipeWrite::new(data))),
                serial: None,
                armed: None,
                timer: 0,
                flush: false,
                expired: false,
            },
        );
        let q = self.order.entry(key).or_default();
        q.push_back(raw);
        if q.len() == 1 {
            self.step_write(raw);
        }
    }

    /// One step of named pipe write `raw`; then wait as it asks (D285).
    fn step_write(&mut self, raw: u64) {
        let Some(e) = self.entries.get_mut(&raw) else { return };
        let Some((file, w)) = e.pipe_write.as_mut() else { return };
        e.armed = None;
        let step = nt_layer::pipes::write_step(file, w);
        let key = Arc::as_ptr(file) as usize;
        let sent = w.fully_sent();
        match step {
            nt_layer::pipes::WriteStep::Done(result) => {
                self.finish(raw, result);
                return;
            }
            nt_layer::pipes::WriteStep::Writable => {
                e.at = At::Retry;
                let fd = e.file.clone();
                self.push(user_data(KIND_RETRY, raw), Op::Poll { fd, events: codes::POLLOUT });
            }
            nt_layer::pipes::WriteStep::Drain { map, offset, val } => {
                e.at = At::Retry;
                e.armed = Some((map.clone(), offset));
                self.push(user_data(KIND_RETRY, raw), Op::FutexWait { map, offset, val });
                self.timer(raw, WRITE_RECHECK);
            }
            nt_layer::pipes::WriteStep::Later(d) => {
                e.at = At::Parked;
                self.timer(raw, d);
            }
        }
        if sent {
            self.release_turn(key, raw);
        }
    }

    /// Recheck request `raw` after `d`, and at no time set before: a request
    /// has one timer at most.
    fn timer(&mut self, raw: u64, d: Duration) {
        self.drop_timer(raw);
        self.next_timer += 1;
        let t = self.next_timer;
        if let Some(e) = self.entries.get_mut(&raw) {
            e.timer = t;
        }
        self.timers.push((Instant::now() + d, raw, t));
        self.shared.stats.most_timers.fetch_max(self.timers.len(), Ordering::Relaxed);
    }

    /// Request `raw` waits for no time any more. A timer left behind would stay
    /// until it is due, which a program's timeouts may put days away.
    fn drop_timer(&mut self, raw: u64) {
        let old = self.entries.get_mut(&raw).map_or(0, |e| std::mem::take(&mut e.timer));
        if old != 0 {
            self.timers.retain(|t| t.2 != old);
        }
    }

    /// Run the timers that are due.
    fn fire_timers(&mut self) {
        let now = Instant::now();
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timers).into_iter().partition(|t| t.0 <= now);
        self.timers = later;
        for (_, raw, t) in due {
            let Some(e) = self.entries.get(&raw) else { continue };
            if e.timer != t {
                continue;
            }
            match (e.at, &e.armed) {
                (At::Parked, _) if e.serial.is_some() => self.step_serial(raw),
                (At::Parked, _) if e.ready.is_some() => self.expire(raw),
                (At::Parked, _) => self.step_write(raw),
                // The futex wait wakes and the write steps again: a reader
                // that died wakes nobody (D285).
                (At::Retry, Some((map, offset))) => {
                    sys::shm::futex_wake(map.u32_at(*offset), u32::MAX);
                }
                (At::Retry, None) if e.ready.is_some() => self.expire(raw),
                _ => {}
            }
        }
    }

    /// How long until the next timer.
    fn until_timer(&self) -> Option<Duration> {
        self.timers.iter().map(|t| t.0).min().map(|at| at.saturating_duration_since(Instant::now()))
    }

    /// The time of readiness request `raw` is up: its poll ends, and it with
    /// it.
    fn expire(&mut self, raw: u64) {
        let Some(e) = self.entries.get_mut(&raw) else { return };
        e.expired = true;
        if e.at == At::Parked {
            // Behind an older one: nothing polls for it.
            return self.finish_cancelled(raw);
        }
        let target = user_data(KIND_RETRY, raw);
        if let Some(i) = self.backlog.iter().position(|(ud, _)| *ud == target) {
            // Never reached the kernel.
            self.backlog.remove(i);
            return self.finish_cancelled(raw);
        }
        self.push(user_data(KIND_CANCEL, raw), Op::Cancel { target });
    }

    /// Write `raw` of the file object `key` has sent every byte, or ended:
    /// the next write of that end may send.
    fn release_turn(&mut self, key: usize, raw: u64) {
        let Some(q) = self.order.get_mut(&key) else { return };
        let head = q.front() == Some(&raw);
        q.retain(|&r| r != raw);
        let next = q.front().copied();
        if q.is_empty() {
            self.order.remove(&key);
        }
        if head
            && let Some(next) = next
            && self.entries.get(&next).is_some_and(|e| {
                e.at == At::Parked && e.pipe_write.as_ref().is_some_and(|(_, w)| !w.fully_sent() && !w.sending())
            })
        {
            self.step_write(next);
        }
    }

    fn arm_ready(&mut self, raw: u64) {
        let Some(e) = self.entries.get_mut(&raw) else { return };
        e.at = At::Retry;
        let fd = e.file.clone();
        self.push(user_data(KIND_RETRY, raw), Op::Poll { fd, events: codes::POLLIN });
    }

    /// A readiness request's poll fired: complete it, or poll again.
    fn check_ready(&mut self, raw: u64) {
        let Some((file, op)) = self.entries.get(&raw).and_then(|e| e.ready.clone()) else { return };
        match nt_layer::pipes::poll_ready(&file, op) {
            Some((result, staging)) => {
                if let Some(e) = self.entries.get_mut(&raw) {
                    e.buf = Some(staging);
                }
                self.finish(raw, result);
            }
            // The poll fired as its time was up.
            None if self.entries.get(&raw).is_some_and(|e| e.expired) => self.finish_cancelled(raw),
            None => {
                self.shared.stats.resubmitted.fetch_add(1, Ordering::Relaxed);
                self.arm_ready(raw);
            }
        }
    }

    /// The oldest readiness request of `key` ended: the next ones take what is
    /// there, in order, and the first that finds nothing polls.
    fn next_ready(&mut self, key: Waits) {
        while let Some(&raw) = self.waiting.get(&key).and_then(VecDeque::front) {
            let ready = self.entries.get(&raw).and_then(|e| e.ready.clone());
            match ready.and_then(|(file, op)| nt_layer::pipes::poll_ready(&file, op)) {
                Some((result, staging)) => {
                    self.leave_waiting(key, raw);
                    if let Some(e) = self.entries.get_mut(&raw) {
                        e.buf = Some(staging);
                    }
                    self.finish(raw, result);
                }
                None => return self.arm_ready(raw),
            }
        }
    }

    /// Take `raw` out of its queue: was it the first?
    fn leave_waiting(&mut self, key: Waits, raw: u64) -> bool {
        let Some(q) = self.waiting.get_mut(&key) else { return false };
        let first = q.front() == Some(&raw);
        q.retain(|&r| r != raw);
        if q.is_empty() {
            self.waiting.remove(&key);
        }
        first
    }

    /// Push the data operation for what is left of request `raw`.
    fn issue(&mut self, raw: u64) {
        let Some(e) = self.entries.get_mut(&raw) else { return };
        if e.flush {
            e.at = At::Data;
            let fd = e.file.clone();
            return self.push(user_data(KIND_DATA, raw), Op::Fsync { fd });
        }
        let buf = e.buf.take().expect("the staging is not in flight");
        let (fd, offset, start) =
            (e.file.clone(), e.offset + if e.stream { 0 } else { e.done as u64 }, e.done - e.base);
        e.at = At::Data;
        let op = if e.write { Op::Write { fd, offset, buf, start } } else { Op::Read { fd, offset, buf, start } };
        self.push(user_data(KIND_DATA, raw), op);
    }

    fn cancel(&mut self, ticket: CancelTicket) {
        let raw = ticket.request().to_raw();
        if self.sockets.contains_key(&raw) {
            return self.cancel_socket(raw, ticket);
        }
        let Some(e) = self.entries.get_mut(&raw) else {
            // Its original completion was already reported.
            return self.shared.sink.cancel_done(ticket, false);
        };
        e.cancelled = true;
        if matches!(e.at, At::Held | At::Parked) {
            // Never reached the kernel (D262): it ends now, with its staging.
            self.held.retain(|&(_, r)| r != raw);
            self.shared.sink.cancel_done(ticket, true);
            return self.finish_cancelled(raw);
        }
        let target = user_data(if e.at == At::Retry { KIND_RETRY } else { KIND_DATA }, raw);
        if let Some(i) = self.backlog.iter().position(|(ud, _)| *ud == target) {
            // Never reached the kernel: it ends now, with its staging.
            let (_, op) = self.backlog.remove(i).expect("found");
            if let Some(e) = self.entries.get_mut(&raw) {
                e.buf = match op {
                    Op::Read { buf, .. } | Op::Write { buf, .. } => Some(buf),
                    _ => e.buf.take(),
                };
            }
            self.shared.sink.cancel_done(ticket, true);
            return self.finish_cancelled(raw);
        }
        self.tickets.insert(raw, ticket);
        self.push(user_data(KIND_CANCEL, raw), Op::Cancel { target });
    }

    /// End request `raw` cancelled, with the bytes already moved.
    fn finish_cancelled(&mut self, raw: u64) {
        if let Some(e) = self.entries.get_mut(&raw)
            && let Some(file) = e.serial.clone()
        {
            // With what it moved.
            let over = || (Err(NtStatus::CANCELLED), Vec::new());
            let (result, staging) = nt_layer::serial::cancel(&file, e.id).unwrap_or_else(over);
            e.buf = Some(staging);
            self.finish(raw, result);
            return self.serial_changed(&file);
        }
        if let Some(e) = self.entries.get_mut(&raw)
            && let Some((file, w)) = e.pipe_write.as_mut()
        {
            let result = nt_layer::pipes::write_cancel(file, w);
            return self.finish(raw, result);
        }
        if self.entries.get(&raw).is_some_and(|e| e.expired && !e.cancelled) {
            return self.finish(raw, Err(NtStatus::IO_TIMEOUT));
        }
        let done = self.entries.get(&raw).map_or(0, |e| e.done);
        let result = if done > 0 { Ok((NtStatus::CANCELLED, done as u64)) } else { Err(NtStatus::CANCELLED) };
        self.finish(raw, result);
    }

    fn finish(&mut self, raw: u64, result: Result<(NtStatus, u64), NtStatus>) {
        self.drop_timer(raw);
        let Some(e) = self.entries.remove(&raw) else { return };
        if let Some(file) = &e.serial {
            // One that ends without its port (a wind-down) leaves it too.
            nt_layer::serial::cancel(file, e.id);
        }
        let ready = e.ready.as_ref().map(|(file, op)| waits(file, op));
        self.shared.stats.completed.fetch_add(1, Ordering::Relaxed);
        let (staging, turn) = match e.pipe_write {
            Some((file, mut w)) => {
                // A write that ends any other way stops sending (D285).
                if !w.fully_sent() {
                    let _ = nt_layer::pipes::write_cancel(&file, &mut w);
                }
                (w.into_data(), Some(Arc::as_ptr(&file) as usize))
            }
            None => {
                let mut staging = e.buf.unwrap_or_default();
                // A read longer than one round hands back its last round's
                // bytes only, which end the transfer (D985).
                if !e.write && e.base > 0 {
                    staging.truncate(e.done - e.base);
                }
                (staging, None)
            }
        };
        self.shared.sink.complete(Completion { id: e.id, result, staging });
        if let Some(key) = turn {
            self.release_turn(key, raw);
        }
        if let Some(key) = ready
            && self.leave_waiting(key, raw)
            && !self.winding
        {
            self.next_ready(key);
        }
    }

    fn completion(&mut self, c: Cqe) -> Result<(), String> {
        let (kind, raw) = split(c.user_data);
        match kind {
            KIND_DATA => self.data(raw, c),
            KIND_SOCKET => match self.sockets.remove(&raw) {
                Some((job, cancelled)) => self.step_socket(job, cancelled, Some(c)),
                None => {
                    self.shared.stats.stale.fetch_add(1, Ordering::Relaxed);
                }
            },
            KIND_RETRY => {
                if !self.entries.contains_key(&raw) {
                    self.shared.stats.stale.fetch_add(1, Ordering::Relaxed);
                } else if c.result == -codes::ECANCELED || self.entries.get(&raw).is_some_and(|e| e.cancelled) {
                    self.finish_cancelled(raw);
                } else if self.entries.get(&raw).is_some_and(|e| e.ready.is_some()) {
                    self.check_ready(raw);
                } else if self.entries.get(&raw).is_some_and(|e| e.pipe_write.is_some()) {
                    self.step_write(raw);
                } else {
                    self.shared.stats.resubmitted.fetch_add(1, Ordering::Relaxed);
                    self.issue(raw);
                }
            }
            KIND_CANCEL => {
                if let Some(t) = self.tickets.remove(&raw) {
                    // 0: found and cancelled; -EALREADY: found, running.
                    let found = c.result == 0 || c.result == -codes::EALREADY;
                    self.shared.sink.cancel_done(t, found);
                } else {
                    self.shared.stats.stale.fetch_add(1, Ordering::Relaxed);
                }
            }
            KIND_POLL => self.end_poll(raw, c.result),
            KIND_POLL_REMOVE | KIND_TIMER_CANCEL => {}
            KIND_TIMER => self.timer_completion(raw, c.result),
            _ => return Err(format!("a completion of unknown kind: user_data {:#x}", c.user_data)),
        }
        Ok(())
    }

    fn data(&mut self, raw: u64, c: Cqe) {
        let injected = self.shared.config.faults.as_ref().and_then(|f| lock(&f.cqe).pop_front());
        let res = injected.unwrap_or(c.result);
        let Some(e) = self.entries.get_mut(&raw) else {
            self.shared.stats.stale.fetch_add(1, Ordering::Relaxed);
            return;
        };
        e.buf = c.buf;
        let winding = self.winding;
        if e.flush {
            let stop = e.cancelled || winding;
            match res {
                0 => self.finish(raw, Ok((NtStatus::SUCCESS, 0))),
                n if n == -codes::EINTR && !stop => {
                    e.retries += 1;
                    if e.retries > MAX_RETRIES {
                        self.finish(raw, Err(NtStatus::IO_DEVICE_ERROR));
                    } else {
                        self.shared.stats.resubmitted.fetch_add(1, Ordering::Relaxed);
                        self.issue(raw);
                    }
                }
                n if n == -codes::EINTR || n == -codes::ECANCELED => self.finish_cancelled(raw),
                n => self.finish(raw, Err(errno_status(-n))),
            }
            return;
        }
        match res {
            n if n > 0 => {
                e.done = (e.done + n as usize).min(e.len);
                e.retries = 0;
                let whole = e.done == e.len;
                let stream_read = e.stream && !e.write;
                let round_full = e.done - e.base == e.buf.as_ref().map_or(0, Vec::len);
                if whole || stream_read {
                    let done = e.done as u64;
                    self.finish(raw, Ok((NtStatus::SUCCESS, done)));
                } else if e.cancelled || winding {
                    self.finish_cancelled(raw);
                } else if round_full && !self.next_round(raw) {
                    // The round's guest copy failed: the request has ended.
                } else {
                    self.shared.stats.resubmitted.fetch_add(1, Ordering::Relaxed);
                    self.issue(raw);
                }
            }
            0 if !e.write => {
                // The end of the file.
                let done = e.done as u64;
                let r = if done == 0 { Ok((NtStatus::END_OF_FILE, 0)) } else { Ok((NtStatus::SUCCESS, done)) };
                self.finish(raw, r);
            }
            n if (n == 0 || n == -codes::EINTR) && !e.cancelled && !winding => {
                e.retries += 1;
                if e.retries > MAX_RETRIES {
                    self.finish(raw, Err(NtStatus::IO_DEVICE_ERROR));
                } else {
                    self.shared.stats.resubmitted.fetch_add(1, Ordering::Relaxed);
                    self.issue(raw);
                }
            }
            n if n == -codes::EAGAIN && !e.cancelled && !winding => {
                // Wait for readiness, then resubmit: a non-blocking
                // descriptor never spins.
                e.at = At::Retry;
                let events = if e.write { codes::POLLOUT } else { codes::POLLIN };
                let fd = e.file.clone();
                self.push(user_data(KIND_RETRY, raw), Op::Poll { fd, events });
            }
            n if n == 0 || n == -codes::EINTR || n == -codes::EAGAIN || n == -codes::ECANCELED => {
                self.finish_cancelled(raw)
            }
            n => self.finish(raw, Err(errno_status(-n))),
        }
    }

    /// Request `raw` filled its staged round and has more to move (D985): a
    /// read's round goes to the guest, then the staging takes the next
    /// round, which a write copies in from the guest. A failed copy ends
    /// the request with its status (`STATUS_ACCESS_VIOLATION` for a fault)
    /// and returns `false`.
    fn next_round(&mut self, raw: u64) -> bool {
        let Some(e) = self.entries.get_mut(&raw) else { return false };
        let mut buf = e.buf.take().expect("the staging is back");
        let (id, write) = (e.id, e.write);
        let copied = if write { Ok(()) } else { self.shared.sink.round_out(id, e.buffer + e.base as u64, &buf) };
        e.base = e.done;
        buf.resize((e.len - e.done).min(e.round), 0);
        let copied = copied.and_then(|()| {
            if write { self.shared.sink.round_in(id, e.buffer + e.base as u64, &mut buf) } else { Ok(()) }
        });
        e.buf = Some(buf);
        match copied {
            Ok(()) => true,
            Err(s) => {
                self.finish(raw, Err(s));
                false
            }
        }
    }

    /// A ring error: wind down with every waiter released (D257).
    fn fail(self, reason: String) {
        *lock(&self.shared.failure) = Some(reason.clone());
        self.shared.unreported.store(true, Ordering::Release);
        self.wind_down(Run::Failed, reason)
    }

    /// Stop taking commands, cancel what is in flight, wait at most
    /// [`WIND_DOWN`], then complete everything still held.
    fn wind_down(mut self, run: Run, _reason: String) {
        self.winding = true;
        let commands = {
            let mut q = lock(&self.shared.queue);
            q.run = run;
            std::mem::take(&mut q.commands)
        };
        for c in commands {
            match c {
                Command::Submit(job) => {
                    let staging = match job.job.operation {
                        Operation::Write { data, .. } => data,
                        Operation::Read { .. }
                        | Operation::Listen
                        | Operation::Notify { .. }
                        | Operation::Control { .. }
                        | Operation::Random { .. }
                        | Operation::KeyNotify
                        | Operation::Flush
                        | Operation::Socket(_) => Vec::new(),
                    };
                    let c = Completion { id: job.job.id, result: Err(NtStatus::IO_DEVICE_ERROR), staging };
                    self.shared.sink.complete(c);
                }
                Command::Socket(job) => self.step_socket(job, true, None),
                Command::Cancel(t) => {
                    // Answered below, as not found, with every other ticket.
                    let raw = t.request().to_raw();
                    if let Some(e) = self.entries.get_mut(&raw) {
                        e.cancelled = true;
                    }
                    self.tickets.insert(raw, t);
                }
                Command::Poll { sink, .. } | Command::Sleep { sink, .. } => {
                    self.shared.polls.fetch_sub(1, Ordering::AcqRel);
                    sink(-codes::ECANCELED)
                }
                Command::RemovePoll(key) => self.end_poll(key.0, -codes::ECANCELED),
                Command::Recheck(_) => {}
                // Run, so what it wakes learns the reactor is gone.
                Command::Run(job) => job(),
            }
        }
        // What never reached the kernel ends now, with its buffers.
        for (_, raw) in std::mem::take(&mut self.held) {
            self.finish_cancelled(raw);
        }
        for (ud, op) in std::mem::take(&mut self.backlog) {
            let (kind, raw) = split(ud);
            match (kind, op) {
                (KIND_DATA, Op::Read { buf, .. } | Op::Write { buf, .. }) => {
                    if let Some(e) = self.entries.get_mut(&raw) {
                        e.buf = Some(buf);
                    }
                    self.finish_cancelled(raw);
                }
                (KIND_RETRY, _) | (KIND_DATA, Op::Fsync { .. }) => self.finish_cancelled(raw),
                (KIND_POLL, _) => self.end_poll(raw, -codes::ECANCELED),
                (KIND_SOCKET, _) => self.stop_socket(raw),
                _ => {}
            }
        }
        // Ask the kernel to cancel what it has, and wait a bounded time.
        let targets: Vec<u64> = self
            .entries
            .iter()
            .map(|(raw, e)| user_data(if e.at == At::Retry { KIND_RETRY } else { KIND_DATA }, *raw))
            .chain(self.sockets.keys().map(|k| user_data(KIND_SOCKET, *k)))
            .chain(self.polls.keys().map(|k| user_data(KIND_POLL, *k)))
            // The armed timeouts too: a far deadline is not waited out (D722).
            .chain(
                self.armed
                    .iter()
                    .enumerate()
                    .filter_map(|(c, a)| a.map(|(g, _)| user_data(KIND_TIMER, timer_id(c, g)))),
            )
            .chain(std::iter::once(user_data(KIND_WAKE, 0)))
            .collect();
        let mut cancels: VecDeque<(u64, u64)> = targets
            .into_iter()
            .enumerate()
            .map(|(i, target)| (user_data(KIND_POLL_REMOVE, (1 << 55) | i as u64), target))
            .collect();
        let deadline = Instant::now() + WIND_DOWN;
        // Until everything in the ring has completed (the wake read too), so
        // nothing is left for the ring to leak, or the bound passes. The
        // cancels go in as completions make room.
        while self.ring.in_flight() > 0 && Instant::now() < deadline {
            while let Some((ud, target)) = cancels.pop_front() {
                if !self.ring.holds(target) {
                    continue;
                }
                if let Err(PushError::Full(_) | PushError::Busy(_)) = self.ring.push(ud, Op::Cancel { target }) {
                    cancels.push_front((ud, target));
                    break;
                }
            }
            if self.ring.submit().is_err() {
                break;
            }
            if self.ring.wait(Some(deadline.saturating_duration_since(Instant::now()))).is_err() {
                break;
            }
            self.ring.reap(&mut self.cqes);
            for c in std::mem::take(&mut self.cqes) {
                if split(c.user_data).0 != KIND_WAKE {
                    let _ = self.completion(c);
                }
            }
        }
        // The rest: the kernel may still hold their buffers, which the ring
        // leaks when it drops; the requests end now (D257).
        let rest: Vec<u64> = self.entries.keys().copied().collect();
        for raw in rest {
            self.finish(raw, Err(NtStatus::IO_DEVICE_ERROR));
        }
        let rest: Vec<u64> = self.sockets.keys().copied().collect();
        for raw in rest {
            self.stop_socket(raw);
        }
        for (_, t) in std::mem::take(&mut self.tickets) {
            self.shared.sink.cancel_done(t, false);
        }
        let polls: Vec<u64> = self.polls.keys().copied().collect();
        for key in polls {
            self.end_poll(key, -codes::ECANCELED);
        }
    }
}

#[cfg(test)]
mod tests;
