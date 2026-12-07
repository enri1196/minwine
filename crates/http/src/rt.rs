//! hyper's runtime on minwine's reactor (D750 item 3).
//!
//! - [`Reactor`]: what the caller's reactor offers, one-shot readiness
//!   polls and one-shot timeouts whose sinks run once. The NT layer gives
//!   the process's io_uring reactor (`Executor::poll_once`,
//!   `Executor::sleep_once`); the tests give a thread-based one.
//! - [`TcpStream`]: a non-blocking host socket (`sys::ip`) as
//!   `hyper::rt::Read` and `hyper::rt::Write`; a call that would block arms
//!   a readiness poll whose sink wakes the task.
//! - [`ReactorTimer`] and [`Sleep`]: `hyper::rt::Timer` over the
//!   reactor's timeouts.
//! - [`Tasks`]: `hyper::rt::Executor`, the request's task set (its
//!   connection), polled whenever the request is driven.
//! - [`block_on`]: drive a future and the task set on the calling thread,
//!   parking through [`Park`] between wakes.

use nt_types::socket::{Addr, kind, proto, ready};
use std::future::Future;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

/// A sink a reactor runs once: when the descriptor is ready, the timeout
/// expires, or the poll is removed.
pub type Sink = Box<dyn FnOnce() + Send>;

/// The caller's reactor.
pub trait Reactor: Send + Sync + std::fmt::Debug {
    /// Arm a one-shot poll of `fd` for `interest` (`nt_types::socket::ready`
    /// bits); its key, or `None` when the reactor cannot (the caller then
    /// re-polls on a short park, [`IoCtx::degraded`]).
    fn poll_once(&self, fd: Arc<OwnedFd>, interest: u32, sink: Sink) -> Option<u64>;
    /// Arm a one-shot timeout `after` from now.
    fn sleep_once(&self, after: Duration, sink: Sink) -> Option<u64>;
    /// Remove a poll or timeout; its sink runs unless it already ran.
    fn remove(&self, key: u64);
}

/// Why a parked thread stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped;

/// How the driving thread waits between wakes.
pub trait Park {
    /// The waker that ends a [`Park::park`].
    fn waker(&self) -> Waker;
    /// Wait for a wake, at most `limit`; `Err` when the thread is being
    /// torn down (process or thread exit) and must not continue.
    fn park(&self, limit: Option<Duration>) -> Result<(), Stopped>;
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// What a request's I/O shares: the reactor, and whether it refused.
#[derive(Debug)]
pub struct IoCtx {
    pub reactor: Arc<dyn Reactor>,
    /// A poll or timeout was refused: park briefly instead of forever.
    pub degraded: AtomicBool,
}

impl IoCtx {
    pub fn new(reactor: Arc<dyn Reactor>) -> Arc<IoCtx> {
        Arc::new(IoCtx { reactor, degraded: AtomicBool::new(false) })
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
    fn wait(self: &Arc<Self>, ctx: &IoCtx, cx: &Context<'_>, arm: impl FnOnce(Sink) -> Option<u64>) {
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
                ctx.degraded.store(true, Ordering::Release);
                cx.waker().wake_by_ref();
            }
        }
    }

    fn disarm(&self, ctx: &IoCtx) {
        if self.armed.load(Ordering::Acquire) {
            ctx.reactor.remove(self.key.load(Ordering::Acquire));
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
    ctx: Arc<IoCtx>,
    rd: Arc<Interest>,
    wr: Arc<Interest>,
    /// Bytes are read here, then copied to hyper's cursor (its unfilled
    /// part is not initialised, and this crate has no `unsafe`).
    scratch: Vec<u8>,
}

const SCRATCH: usize = 16 * 1024;

impl TcpStream {
    /// Connect to `addr`; `Err` is the host errno.
    pub fn connect(ctx: &Arc<IoCtx>, addr: &Addr) -> impl Future<Output = Result<TcpStream, i32>> + Send + use<> {
        let ctx = ctx.clone();
        let addr = *addr;
        let mut st: Option<TcpStream> = None;
        let mut started = false;
        std::future::poll_fn(move |cx| {
            if st.is_none() {
                let fd = sys::ip::open(addr.family, kind::STREAM, proto::TCP)?;
                st = Some(TcpStream {
                    fd: Arc::new(fd),
                    ctx: ctx.clone(),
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
            let fd = s.fd.clone();
            let c = s.ctx.clone();
            s.wr.wait(&c, cx, |sink| c.reactor.poll_once(fd, ready::WRITE, sink));
            Poll::Pending
        })
    }

    /// The descriptor, to shut it down from another thread.
    pub fn descriptor(&self) -> Arc<OwnedFd> {
        self.fd.clone()
    }

    fn arm(&self, which: &Arc<Interest>, interest: u32, cx: &Context<'_>) {
        let fd = self.fd.clone();
        which.wait(&self.ctx, cx, |sink| self.ctx.reactor.poll_once(fd, interest, sink));
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        self.rd.disarm(&self.ctx);
        self.wr.disarm(&self.ctx);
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
    ctx: Arc<IoCtx>,
    at: Arc<Interest>,
}

impl Sleep {
    pub fn until(ctx: &Arc<IoCtx>, deadline: Instant) -> Sleep {
        Sleep { deadline, ctx: ctx.clone(), at: Arc::default() }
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
        let ctx = self.ctx.clone();
        self.at.wait(&ctx, cx, |sink| ctx.reactor.sleep_once(after, sink));
        Poll::Pending
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        self.at.disarm(&self.ctx);
    }
}

impl hyper::rt::Sleep for Sleep {}

/// `hyper::rt::Timer` on the reactor.
#[derive(Clone, Debug)]
pub struct ReactorTimer(pub Arc<IoCtx>);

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

type Task = Pin<Box<dyn Future<Output = ()> + Send>>;

/// A request's task set: `hyper::rt::Executor`. Its tasks (the
/// connection, a tunnel's) run whenever the request is driven.
#[derive(Clone, Default)]
pub struct Tasks(Arc<Mutex<Vec<Task>>>);

impl std::fmt::Debug for Tasks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tasks({})", lock(&self.0).len())
    }
}

impl<F: Future<Output = ()> + Send + 'static> hyper::rt::Executor<F> for Tasks {
    fn execute(&self, fut: F) {
        lock(&self.0).push(Box::pin(fut));
    }
}

impl Tasks {
    /// Poll every task once; finished ones go.
    fn poll(&self, cx: &mut Context<'_>) {
        let mut running = std::mem::take(&mut *lock(&self.0));
        running.retain_mut(|t| t.as_mut().poll(cx).is_pending());
        let mut g = lock(&self.0);
        // Tasks spawned while these ran come after them.
        running.append(&mut g);
        *g = running;
    }

    /// Drop every task (their connections close).
    pub fn clear(&self) {
        let old = std::mem::take(&mut *lock(&self.0));
        drop(old);
    }
}

/// A cancel shared between a request's operations and whoever cancels
/// them (D750 item 9: `WinHttpCloseHandle`).
#[derive(Debug, Default)]
pub struct Cancel {
    set: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Cancel {
    pub fn cancel(&self) {
        self.set.store(true, Ordering::Release);
        if let Some(w) = lock(&self.waker).take() {
            w.wake();
        }
    }

    pub fn is_set(&self) -> bool {
        self.set.load(Ordering::Acquire)
    }

    fn register(&self, w: &Waker) {
        *lock(&self.waker) = Some(w.clone());
    }
}

/// How [`block_on`] stopped without the future's output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// [`Cancel::cancel`].
    Cancelled,
    /// The thread is being torn down ([`Park::park`]'s `Err`).
    Stopped,
}

/// How long a park waits when the reactor refused a poll or a timeout.
const DEGRADED_PARK: Duration = Duration::from_millis(10);

/// Drive `fut` and `tasks` on this thread until `fut` is ready.
pub fn block_on<F: Future>(
    fut: Pin<&mut F>,
    tasks: &Tasks,
    ctx: &IoCtx,
    park: &dyn Park,
    cancel: &Cancel,
) -> Result<F::Output, Halt> {
    let mut fut = fut;
    let waker = park.waker();
    let mut cx = Context::from_waker(&waker);
    cancel.register(&waker);
    loop {
        if cancel.is_set() {
            return Err(Halt::Cancelled);
        }
        tasks.poll(&mut cx);
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            // The connection may have work left that the result made
            // possible (a flush after the last frame): one more turn.
            tasks.poll(&mut cx);
            return Ok(v);
        }
        let limit = ctx.degraded.load(Ordering::Acquire).then_some(DEGRADED_PARK);
        park.park(limit).map_err(|Stopped| Halt::Stopped)?;
    }
}
