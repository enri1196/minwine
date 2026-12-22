//! hyper's runtime on minwine's reactor (D750 item 3, D751 item 1).
//!
//! - [`Reactor`]: what the caller's reactor offers: one-shot readiness
//!   polls, one-shot timeouts and posted jobs, each run once on the
//!   reactor's thread. The NT layer gives the process's io_uring reactor
//!   (`Executor::poll_once`, `Executor::sleep_once`, `Executor::post`); the
//!   tests give a thread-based one.
//! - [`Exec`]: the process's executor. A woken task goes on a ready queue
//!   and one posted job polls the ready tasks on the reactor's thread. When
//!   the reactor refuses, the work waits for a waiter's [`Exec::turn`].
//! - [`TcpStream`]: a non-blocking host socket (`sys::ip`) as
//!   `hyper::rt::Read` and `hyper::rt::Write`; a call that would block arms
//!   a readiness poll whose sink wakes the task.
//! - [`ReactorTimer`] and [`Sleep`]: `hyper::rt::Timer` over the
//!   reactor's timeouts.
//! - [`Group`]: `hyper::rt::Executor`, a connection's tasks on the
//!   executor, cancelled together.

use nt_types::socket::{Addr, kind, proto, ready};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError, Weak};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

/// A sink a reactor runs once: when the descriptor is ready, the timeout
/// expires, the poll is removed, or a posted job's turn comes.
pub type Sink = Box<dyn FnOnce() + Send>;

/// The caller's reactor.
pub trait Reactor: Send + Sync + std::fmt::Debug {
    /// Arm a one-shot poll of `fd` for `interest` (`nt_types::socket::ready`
    /// bits); its key, or `None` when the reactor cannot.
    fn poll_once(&self, fd: Arc<OwnedFd>, interest: u32, sink: Sink) -> Option<u64>;
    /// Arm a one-shot timeout `after` from now.
    fn sleep_once(&self, after: Duration, sink: Sink) -> Option<u64>;
    /// Remove a poll or timeout; its sink runs unless it already ran.
    fn remove(&self, key: u64);
    /// Run `job` once on the reactor's thread, soon; `false` when the
    /// reactor cannot (the job is dropped).
    fn post(&self, job: Sink) -> bool;
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// One task of an [`Exec`].
struct Task {
    id: u64,
    exec: Weak<Exec>,
    fut: Mutex<Option<BoxFuture>>,
    /// On the ready queue.
    queued: AtomicBool,
    /// [`Exec::cancel`]: whoever holds `fut` next drops it.
    cancelled: AtomicBool,
    /// A thread came to poll it while another held `fut`: the holder queues
    /// it again after its poll.
    again: AtomicBool,
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if self.cancelled.load(Ordering::SeqCst) || self.queued.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(e) = self.exec.upgrade() {
            lock(&e.ready).push_back(self.clone());
            e.schedule();
        }
    }
}

impl Task {
    /// The future, unless another thread holds it. Never waits: the
    /// reactor's thread also serves the process's file I/O and timers.
    fn try_fut(&self) -> Option<MutexGuard<'_, Option<BoxFuture>>> {
        match self.fut.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Drop the future, unless another thread is polling it (that thread
    /// drops it after its poll).
    fn drop_future(&self) {
        let f = self.try_fut().and_then(|mut g| g.take());
        drop(f);
    }
}

/// Counters the tests read (D751's "no thread per request").
#[derive(Debug, Default)]
pub struct Stats {
    /// Tasks spawned.
    pub spawned: AtomicU64,
    /// Polls of tasks.
    pub polls: AtomicU64,
    /// The most tasks alive at once.
    pub most_live: AtomicUsize,
    /// Jobs posted to the reactor.
    pub posts: AtomicU64,
    /// Polls, timeouts or posts the reactor refused.
    pub refused: AtomicU64,
    /// Host threads made for name lookups (an IP literal makes none).
    pub lookups: AtomicU64,
    /// Host threads made to build a session's TLS configuration.
    pub tls_builds: AtomicU64,
    /// The distinct threads that polled tasks.
    threads: Mutex<Vec<std::thread::ThreadId>>,
}

impl Stats {
    /// How many distinct threads polled tasks.
    pub fn poll_threads(&self) -> usize {
        lock(&self.threads).len()
    }

    fn note_thread(&self) {
        let me = std::thread::current().id();
        let mut g = lock(&self.threads);
        if !g.contains(&me) {
            g.push(me);
        }
    }
}

/// The most tasks one posted run polls before it posts itself again.
const BUDGET: usize = 256;
/// How long deferred work waits when the reactor refused a poll.
pub const DEFERRED: Duration = Duration::from_millis(10);

/// The process's executor (D751 item 1).
pub struct Exec {
    reactor: Arc<dyn Reactor>,
    me: Weak<Exec>,
    tasks: Mutex<HashMap<u64, Arc<Task>>>,
    next: AtomicU64,
    /// No more tasks: the process is ending.
    closed: AtomicBool,
    ready: Mutex<VecDeque<Arc<Task>>>,
    /// A run is posted and has not finished.
    scheduled: AtomicBool,
    /// The last post was refused: ready tasks wait for a turn.
    stalled: AtomicBool,
    /// Tasks whose poll or timeout the reactor refused: woken at the next
    /// tick or turn.
    deferred: Mutex<Vec<Waker>>,
    tick_armed: AtomicBool,
    /// Who to tell when work waits for a turn: the waiting threads.
    nudges: Mutex<Vec<(u64, Waker)>>,
    next_nudge: AtomicU64,
    pub stats: Stats,
}

impl std::fmt::Debug for Exec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Exec").field("tasks", &self.live()).finish_non_exhaustive()
    }
}

impl Exec {
    pub fn new(reactor: Arc<dyn Reactor>) -> Arc<Exec> {
        Arc::new_cyclic(|me| Exec {
            reactor,
            me: me.clone(),
            tasks: Mutex::default(),
            next: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            ready: Mutex::default(),
            scheduled: AtomicBool::new(false),
            stalled: AtomicBool::new(false),
            deferred: Mutex::default(),
            tick_armed: AtomicBool::new(false),
            nudges: Mutex::default(),
            next_nudge: AtomicU64::new(0),
            stats: Stats::default(),
        })
    }

    pub fn reactor(&self) -> &Arc<dyn Reactor> {
        &self.reactor
    }

    /// Tasks alive.
    pub fn live(&self) -> usize {
        lock(&self.tasks).len()
    }

    /// Run `fut` as a task; its id (0 when the executor is closed and the
    /// future was dropped).
    pub fn spawn<F: Future<Output = ()> + Send + 'static>(&self, fut: F) -> u64 {
        let Some(task) = self.add(fut) else { return 0 };
        task.wake_by_ref();
        task.id
    }

    /// Run `fut` as a task whose first poll happens now, on this thread
    /// (D1025): its id while it is pending, 0 when that poll finished it
    /// (or the executor is closed and the future was dropped).
    ///
    /// The poll uses the task's own waker, the one the executor's polls
    /// use, so whatever the future registers in it (a readiness poll, a
    /// timeout, another task's wake) queues the task for the executor as
    /// usual; a wake during the poll queues it too, and if the executor
    /// gets to it before this poll ends, it goes on with other work and
    /// this thread queues the task again after the poll. No wake-up is lost
    /// and the future is never polled by two threads at once.
    pub fn spawn_polled<F: Future<Output = ()> + Send + 'static>(&self, fut: F) -> u64 {
        let Some(task) = self.add(fut) else { return 0 };
        if self.poll_task(&task) { 0 } else { task.id }
    }

    /// A new task for `fut`, not yet queued; `None` when the executor is
    /// closed (the future is dropped).
    fn add<F: Future<Output = ()> + Send + 'static>(&self, fut: F) -> Option<Arc<Task>> {
        let task = {
            let mut tasks = lock(&self.tasks);
            if self.closed.load(Ordering::SeqCst) {
                drop(tasks);
                drop(fut);
                return None;
            }
            let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
            let t = Arc::new(Task {
                id,
                exec: self.me.clone(),
                fut: Mutex::new(Some(Box::pin(fut))),
                queued: AtomicBool::new(false),
                cancelled: AtomicBool::new(false),
                again: AtomicBool::new(false),
            });
            tasks.insert(id, t.clone());
            self.stats.most_live.fetch_max(tasks.len(), Ordering::Relaxed);
            t
        };
        self.stats.spawned.fetch_add(1, Ordering::Relaxed);
        Some(task)
    }

    /// Drop task `id`'s future: now, or right after a poll in progress on
    /// another thread. Never waits.
    pub fn cancel(&self, id: u64) {
        let t = lock(&self.tasks).remove(&id);
        if let Some(t) = t {
            t.cancelled.store(true, Ordering::SeqCst);
            t.drop_future();
        }
    }

    /// The process ends (D751 item 5): every task's future is dropped and
    /// no new task starts.
    pub fn shutdown(&self) {
        let all: Vec<Arc<Task>> = {
            let mut tasks = lock(&self.tasks);
            self.closed.store(true, Ordering::SeqCst);
            tasks.drain().map(|(_, t)| t).collect()
        };
        for t in &all {
            t.cancelled.store(true, Ordering::SeqCst);
            t.drop_future();
        }
        lock(&self.ready).clear();
        drop(std::mem::take(&mut *lock(&self.deferred)));
        drop(std::mem::take(&mut *lock(&self.nudges)));
    }

    /// Post a run unless one is posted.
    fn schedule(&self) {
        if self.scheduled.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(me) = self.me.upgrade() else { return };
        self.stats.posts.fetch_add(1, Ordering::Relaxed);
        if self.reactor.post(Box::new(move || me.posted())) {
            self.stalled.store(false, Ordering::SeqCst);
            return;
        }
        self.stats.refused.fetch_add(1, Ordering::Relaxed);
        self.scheduled.store(false, Ordering::SeqCst);
        self.stalled.store(true, Ordering::SeqCst);
        self.nudge();
    }

    /// The posted run, on the reactor's thread.
    fn posted(&self) {
        self.run_ready(BUDGET);
        self.scheduled.store(false, Ordering::SeqCst);
        if !lock(&self.ready).is_empty() {
            self.schedule();
        }
    }

    /// Poll at most `budget` ready tasks on this thread.
    fn run_ready(&self, budget: usize) {
        for _ in 0..budget {
            let Some(t) = lock(&self.ready).pop_front() else { return };
            t.queued.store(false, Ordering::SeqCst);
            let _ = self.poll_task(&t);
        }
    }

    /// Poll task `t` once; true when it is over (finished, cancelled, or
    /// its future already gone). Never waits for a poll on another thread:
    /// that thread then queues the task again.
    fn poll_task(&self, t: &Arc<Task>) -> bool {
        if t.cancelled.load(Ordering::SeqCst) {
            t.drop_future();
            return true;
        }
        let waker = Waker::from(t.clone());
        let mut cx = Context::from_waker(&waker);
        let finished = {
            // Set before the try: a holder that this try still finds clears
            // it only after it let `fut` go, so it sees it. Cleared before
            // the poll, which then sees what any skipped wake announced.
            t.again.swap(true, Ordering::SeqCst);
            let Some(mut g) = t.try_fut() else { return false };
            t.again.swap(false, Ordering::SeqCst);
            let Some(f) = g.as_mut() else { return true };
            self.stats.polls.fetch_add(1, Ordering::Relaxed);
            self.stats.note_thread();
            match f.as_mut().poll(&mut cx) {
                Poll::Ready(()) => {
                    let f = g.take();
                    drop(g);
                    drop(f);
                    true
                }
                Poll::Pending => false,
            }
        };
        if finished {
            lock(&self.tasks).remove(&t.id);
            return true;
        }
        if t.cancelled.load(Ordering::SeqCst) {
            // Cancelled while this thread polled it.
            t.drop_future();
            return true;
        }
        if t.again.swap(false, Ordering::SeqCst) {
            t.wake_by_ref();
        }
        false
    }

    /// The reactor refused a poll or a timeout for the task behind
    /// `waker`: wake it at the next tick (a reactor timeout, if one can be
    /// armed) or the next waiter's [`Exec::turn`].
    pub fn defer(&self, waker: Waker) {
        self.stats.refused.fetch_add(1, Ordering::Relaxed);
        lock(&self.deferred).push(waker);
        if self.tick_armed.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.me.clone();
        let tick: Sink = Box::new(move || {
            if let Some(e) = me.upgrade() {
                e.tick();
            }
        });
        if self.reactor.sleep_once(DEFERRED, tick).is_none() {
            self.tick_armed.store(false, Ordering::SeqCst);
            self.nudge();
        }
    }

    /// Wake the deferred tasks.
    fn tick(&self) {
        self.tick_armed.store(false, Ordering::SeqCst);
        let d = std::mem::take(&mut *lock(&self.deferred));
        for w in d {
            w.wake();
        }
    }

    /// Does work wait for a waiter's [`Exec::turn`]? Its waiters then wait
    /// at most [`DEFERRED`].
    pub fn needs_turns(&self) -> bool {
        let deferred = !lock(&self.deferred).is_empty() && !self.tick_armed.load(Ordering::SeqCst);
        deferred || (self.stalled.load(Ordering::SeqCst) && !lock(&self.ready).is_empty())
    }

    /// A waiting thread's turn (no reactor, D751 item 1): wake the
    /// deferred tasks and poll the ready ones on this thread.
    pub fn turn(&self) {
        if !self.tick_armed.load(Ordering::SeqCst) {
            self.tick();
        }
        self.run_ready(BUDGET);
    }

    /// Tell `waker` whenever work starts waiting for a turn, until
    /// [`Exec::forget`] with the returned key.
    pub fn watch(&self, waker: Waker) -> u64 {
        let key = self.next_nudge.fetch_add(1, Ordering::Relaxed);
        lock(&self.nudges).push((key, waker));
        key
    }

    pub fn forget(&self, key: u64) {
        lock(&self.nudges).retain(|(k, _)| *k != key);
    }

    fn nudge(&self) {
        let all: Vec<Waker> = lock(&self.nudges).iter().map(|(_, w)| w.clone()).collect();
        for w in all {
            w.wake();
        }
    }
}

/// One armed wait: the waker to call and whether a poll is out.
#[derive(Debug, Default)]
struct Interest {
    waker: Mutex<Option<Waker>>,
    armed: AtomicBool,
    key: AtomicU64,
}

impl Interest {
    /// Remember `cx`'s waker and arm with `arm` unless already armed.
    fn wait(self: &Arc<Self>, exec: &Exec, cx: &Context<'_>, arm: impl FnOnce(Sink) -> Option<u64>) {
        *lock(&self.waker) = Some(cx.waker().clone());
        if self.armed.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = self.clone();
        let sink: Sink = Box::new(move || {
            me.armed.store(false, Ordering::Release);
            if let Some(w) = lock(&me.waker).take() {
                w.wake();
            }
        });
        match arm(sink) {
            Some(k) => self.key.store(k, Ordering::Release),
            None => {
                self.armed.store(false, Ordering::Release);
                exec.defer(cx.waker().clone());
            }
        }
    }

    fn disarm(&self, exec: &Exec) {
        if self.armed.load(Ordering::Acquire) {
            exec.reactor.remove(self.key.load(Ordering::Acquire));
        }
    }
}

fn os(errno: i32) -> io::Error {
    io::Error::from_raw_os_error(errno)
}

/// A connected non-blocking TCP socket on the reactor.
#[derive(Debug)]
pub struct TcpStream {
    fd: Arc<OwnedFd>,
    exec: Arc<Exec>,
    rd: Arc<Interest>,
    wr: Arc<Interest>,
    /// Bytes are read here, then copied to hyper's cursor (its unfilled
    /// part is not initialised, and this crate has no `unsafe`).
    scratch: Vec<u8>,
}

const SCRATCH: usize = 16 * 1024;

impl TcpStream {
    /// Connect to `addr`; `Err` is the host errno.
    pub fn connect(exec: &Arc<Exec>, addr: &Addr) -> impl Future<Output = Result<TcpStream, i32>> + Send + use<> {
        let exec = exec.clone();
        let addr = *addr;
        let mut st: Option<TcpStream> = None;
        let mut started = false;
        std::future::poll_fn(move |cx| {
            if st.is_none() {
                let fd = sys::ip::open(addr.family, kind::STREAM, proto::TCP)?;
                st = Some(TcpStream {
                    fd: Arc::new(fd),
                    exec: exec.clone(),
                    rd: Arc::default(),
                    wr: Arc::default(),
                    scratch: Vec::new(),
                });
            }
            let s = st.as_ref().expect("made above");
            if !started {
                started = true;
                match sys::ip::connect(s.fd.as_fd(), &addr) {
                    Ok(()) => return Poll::Ready(Ok(st.take().expect("made above"))),
                    Err(e) if e == libc::EINPROGRESS || e == libc::EAGAIN => {}
                    Err(e) => return Poll::Ready(Err(e)),
                }
            }
            let ready = sys::ip::poll_now(&[(s.fd.as_fd(), ready::WRITE)])?;
            if ready[0] & (ready::WRITE | ready::ERR | ready::HUP) != 0 {
                return Poll::Ready(match sys::ip::take_error(s.fd.as_fd()) {
                    Ok(0) => Ok(st.take().expect("made above")),
                    Ok(e) | Err(e) => Err(e),
                });
            }
            s.arm(&s.wr.clone(), ready::WRITE, cx);
            Poll::Pending
        })
    }

    /// The descriptor, to shut it down from another thread.
    pub fn descriptor(&self) -> Arc<OwnedFd> {
        self.fd.clone()
    }

    fn arm(&self, which: &Arc<Interest>, interest: u32, cx: &Context<'_>) {
        let fd = self.fd.clone();
        which.wait(&self.exec, cx, |sink| self.exec.reactor.poll_once(fd, interest, sink));
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        self.rd.disarm(&self.exec);
        self.wr.disarm(&self.exec);
    }
}

impl hyper::rt::Read for TcpStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        let want = buf.remaining().min(SCRATCH);
        if want == 0 {
            return Poll::Ready(Ok(()));
        }
        me.scratch.resize(SCRATCH, 0);
        loop {
            match sys::ip::recv(me.fd.as_fd(), &mut me.scratch[..want], 0, false, false) {
                Ok((n, _, _)) => {
                    buf.put_slice(&me.scratch[..n]);
                    return Poll::Ready(Ok(()));
                }
                Err(e) if e == libc::EINTR => continue,
                Err(e) if e == libc::EAGAIN => {
                    let rd = me.rd.clone();
                    me.arm(&rd, ready::READ, cx);
                    return Poll::Pending;
                }
                Err(e) => return Poll::Ready(Err(os(e))),
            }
        }
    }
}

impl hyper::rt::Write for TcpStream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        let me = self.get_mut();
        loop {
            match sys::ip::send(me.fd.as_fd(), data, 0, None) {
                Ok(n) => return Poll::Ready(Ok(n)),
                Err(e) if e == libc::EINTR => continue,
                Err(e) if e == libc::EAGAIN => {
                    let wr = me.wr.clone();
                    me.arm(&wr, ready::WRITE, cx);
                    return Poll::Pending;
                }
                Err(e) => return Poll::Ready(Err(os(e))),
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let r = sys::ip::shutdown(self.fd.as_fd(), nt_types::socket::SHUT_SEND);
        Poll::Ready(match r {
            Ok(()) | Err(libc::ENOTCONN) => Ok(()),
            Err(e) => Err(os(e)),
        })
    }
}

/// A reactor timeout as a future: `hyper::rt::Sleep`.
#[derive(Debug)]
pub struct Sleep {
    deadline: Instant,
    exec: Arc<Exec>,
    at: Arc<Interest>,
}

impl Sleep {
    pub fn until(exec: &Arc<Exec>, deadline: Instant) -> Sleep {
        Sleep { deadline, exec: exec.clone(), at: Arc::default() }
    }
}

impl Future for Sleep {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let now = Instant::now();
        if now >= self.deadline {
            return Poll::Ready(());
        }
        let after = self.deadline - now;
        let exec = self.exec.clone();
        self.at.wait(&exec, cx, |sink| exec.reactor.sleep_once(after, sink));
        Poll::Pending
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        self.at.disarm(&self.exec);
    }
}

impl hyper::rt::Sleep for Sleep {}

/// `hyper::rt::Timer` on the reactor.
#[derive(Clone, Debug)]
pub struct ReactorTimer(pub Arc<Exec>);

impl hyper::rt::Timer for ReactorTimer {
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn hyper::rt::Sleep>> {
        Box::pin(Sleep::until(&self.0, Instant::now() + duration))
    }

    fn sleep_until(&self, deadline: Instant) -> Pin<Box<dyn hyper::rt::Sleep>> {
        Box::pin(Sleep::until(&self.0, deadline))
    }
}

/// Why a timed phase ended without its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedOut;

/// `fut` bounded by `limit` (none: unbounded), on `timer`.
pub async fn timeout<F: Future>(timer: &ReactorTimer, limit: Option<Duration>, fut: F) -> Result<F::Output, TimedOut> {
    let Some(limit) = limit else { return Ok(fut.await) };
    let mut sleep = hyper::rt::Timer::sleep(timer, limit);
    let mut fut = std::pin::pin!(fut);
    std::future::poll_fn(move |cx| {
        if let Poll::Ready(v) = fut.as_mut().poll(cx) {
            return Poll::Ready(Ok(v));
        }
        if sleep.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(TimedOut));
        }
        Poll::Pending
    })
    .await
}

/// A connection's tasks (`hyper::rt::Executor`): spawned on the process's
/// executor, cancelled together when the group is dropped.
pub struct Group {
    exec: Arc<Exec>,
    ids: Mutex<Vec<u64>>,
}

impl std::fmt::Debug for Group {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Group({})", lock(&self.ids).len())
    }
}

impl Group {
    pub fn new(exec: &Arc<Exec>) -> Group {
        Group { exec: exec.clone(), ids: Mutex::default() }
    }
}

impl<F: Future<Output = ()> + Send + 'static> hyper::rt::Executor<F> for Group {
    fn execute(&self, fut: F) {
        let id = self.exec.spawn(fut);
        lock(&self.ids).push(id);
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        for id in std::mem::take(&mut *lock(&self.ids)) {
            self.exec.cancel(id);
        }
    }
}

/// A one-way flag with a waker: a request's cancel (D750 item 9), or "the
/// request is written" (D750 item 4).
#[derive(Debug, Default)]
pub struct Signal {
    set: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Signal {
    pub fn set(&self) {
        self.set.store(true, Ordering::SeqCst);
        if let Some(w) = lock(&self.waker).take() {
            w.wake();
        }
    }

    pub fn is_set(&self) -> bool {
        self.set.load(Ordering::SeqCst)
    }

    /// Ready once set; else `cx` is woken when it is.
    pub fn poll_set(&self, cx: &Context<'_>) -> Poll<()> {
        if self.is_set() {
            return Poll::Ready(());
        }
        *lock(&self.waker) = Some(cx.waker().clone());
        if self.is_set() { Poll::Ready(()) } else { Poll::Pending }
    }
}

/// `f`, which may block, on a short-lived host thread named `name` whose
/// result wakes the task; `Err` when the thread cannot be made.
pub fn off_thread<T: Send + 'static>(
    name: &'static str,
    f: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = io::Result<T>> + Send {
    let slot: Arc<Mutex<(Option<T>, Option<Waker>)>> = Arc::new(Mutex::new((None, None)));
    let mut start = Some(f);
    std::future::poll_fn(move |cx| {
        {
            let mut g = lock(&slot);
            if let Some(r) = g.0.take() {
                return Poll::Ready(Ok(r));
            }
            g.1 = Some(cx.waker().clone());
        }
        if let Some(f) = start.take() {
            let s = slot.clone();
            let spawned = std::thread::Builder::new().name(name.into()).spawn(move || {
                let r = f();
                let mut g = lock(&s);
                g.0 = Some(r);
                let waker = g.1.take();
                drop(g);
                if let Some(w) = waker {
                    w.wake();
                }
            });
            if let Err(e) = spawned {
                return Poll::Ready(Err(e));
            }
        }
        Poll::Pending
    })
}

/// `fut`, unless `cancel` is set first.
pub async fn unless<F: Future>(cancel: &Signal, fut: F) -> Option<F::Output> {
    let mut fut = std::pin::pin!(fut);
    std::future::poll_fn(move |cx| {
        if cancel.poll_set(cx).is_ready() {
            return Poll::Ready(None);
        }
        fut.as_mut().poll(cx).map(Some)
    })
    .await
}
