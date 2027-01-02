//! io_uring: capability probes (M9 Task 02, D218, D227) and the reactor's
//! ring (Task 10, D257), whose absolute timeouts fire the waitable timers
//! (D722).
//!
//! Built on the `io-uring` crate. A probe creates a ring, asks the kernel which
//! opcodes it implements, and drops the ring, which closes it. The probe
//! submits no request.
//!
//! [`Ring`] is the only place that pushes submission-queue entries. Pushing
//! is `unsafe` in the crate because the kernel reads and writes the memory
//! an entry names until its completion arrives. `Ring` makes that safe: it
//! takes ownership of the buffer and of an `Arc` of the descriptor with the
//! entry, and gives them back only with the entry's completion; a ring
//! dropped with entries still in flight leaks their buffers and descriptors
//! instead of freeing them (the kernel may still use them after the ring's
//! descriptor closes). It never holds more entries than its submission
//! queue, which is half the completion queue, so the completion queue
//! cannot overflow.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use nt_types::socket::{Addr, family, msg};
use rustix::event::{PollFd, PollFlags};

use io_uring::types::{self, Fd, SubmitArgs, TimeoutFlags, Timespec};
use io_uring::{IoUring, Probe, opcode, squeue};

/// Opcode numbers the reactor needs (D218), from the crate's opcode table.
pub const OP_READ: u8 = opcode::Read::CODE;
pub const OP_WRITE: u8 = opcode::Write::CODE;
pub const OP_POLL_ADD: u8 = opcode::PollAdd::CODE;
pub const OP_TIMEOUT: u8 = opcode::Timeout::CODE;
pub const OP_ASYNC_CANCEL: u8 = opcode::AsyncCancel::CODE;
/// `fsync`/`fdatasync` in the ring (D361): a flush the caller waits for and
/// can cancel.
pub const OP_FSYNC: u8 = opcode::Fsync::CODE;
/// A futex wait in the ring (Linux 6.7, D285): the asynchronous pipe
/// writer's quota wait. Required since D728.
pub const OP_FUTEX_WAIT: u8 = opcode::FutexWait::CODE;

/// `futex2` flags: a 32-bit word, not process-private (it may be shared).
const FUTEX2_SIZE_U32: u32 = 0x02;
/// `FUTEX_BITSET_MATCH_ANY`.
const FUTEX_MATCH_ANY: u64 = 0xFFFF_FFFF;

/// The opcodes a kernel reports as implemented.
pub struct Opcodes(Probe);

impl std::fmt::Debug for Opcodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opcodes(..)")
    }
}

impl Opcodes {
    /// Whether the kernel implements `op`.
    pub fn supported(&self, op: u8) -> bool {
        self.0.is_supported(op)
    }
}

/// Create a ring with `entries` submission slots. Dropping it closes it.
pub fn setup(entries: u32) -> io::Result<IoUring> {
    IoUring::new(entries)
}

/// Ask a live ring which opcodes the kernel implements.
pub fn opcodes(ring: &IoUring) -> io::Result<Opcodes> {
    let mut probe = Probe::new();
    ring.submitter().register_probe(&mut probe)?;
    Ok(Opcodes(probe))
}

/// The value of `/proc/sys/kernel/io_uring_disabled` (0 enabled, 1 for
/// unprivileged users only, 2 disabled), or `None` if it is absent.
pub fn disabled_sysctl() -> Option<u32> {
    fs::read_to_string("/proc/sys/kernel/io_uring_disabled").ok()?.trim().parse().ok()
}

/// The `io_uring.timeout` capability check (D722, R5): on a fresh ring, an
/// absolute timeout on each clock, 1 ms ahead, must complete with `-ETIME`
/// within a second.
pub fn timeout_probe() -> io::Result<()> {
    let mut ring = Ring::new(4)?;
    let soon = [crate::timer::monotonic_ns(), crate::timer::realtime_ns()].map(|now| now + 1_000_000);
    for (i, at) in soon.into_iter().enumerate() {
        let op = Op::Timeout { at, realtime: i == 1 };
        if ring.push(i as u64, op).is_err() {
            return Err(io::Error::other("a fresh ring refused a timeout"));
        }
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    let mut done = Vec::new();
    while done.len() < 2 {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "an armed io_uring timeout did not expire within 1 s"));
        }
        ring.wait(Some(left))?;
        ring.reap(&mut done);
    }
    match done.iter().find(|c| c.result != -libc::ETIME) {
        Some(c) => Err(io::Error::other(format!("an io_uring timeout completed with {} instead of -ETIME", c.result))),
        None => Ok(()),
    }
}

/// The `errno` values and poll bits a ring's results carry, for callers
/// with no `libc` of their own.
pub mod codes {
    pub const EINTR: i32 = libc::EINTR;
    pub const EAGAIN: i32 = libc::EAGAIN;
    pub const ECANCELED: i32 = libc::ECANCELED;
    pub const ENOENT: i32 = libc::ENOENT;
    pub const EALREADY: i32 = libc::EALREADY;
    pub const EPIPE: i32 = libc::EPIPE;
    pub const ENOSPC: i32 = libc::ENOSPC;
    pub const EDQUOT: i32 = libc::EDQUOT;
    pub const EFBIG: i32 = libc::EFBIG;
    pub const EACCES: i32 = libc::EACCES;
    pub const EPERM: i32 = libc::EPERM;
    pub const EISDIR: i32 = libc::EISDIR;
    pub const EBADF: i32 = libc::EBADF;
    pub const EIO: i32 = libc::EIO;
    pub const EBUSY: i32 = libc::EBUSY;
    pub const ETIME: i32 = libc::ETIME;
    pub const EINPROGRESS: i32 = libc::EINPROGRESS;
    pub const POLLIN: u32 = libc::POLLIN as u32;
    pub const POLLOUT: u32 = libc::POLLOUT as u32;
    pub const POLLPRI: u32 = libc::POLLPRI as u32;
    pub const POLLERR: u32 = libc::POLLERR as u32;
    pub const POLLHUP: u32 = libc::POLLHUP as u32;
    pub const POLLRDHUP: u32 = libc::POLLRDHUP as u32;
}

/// A descriptor kept open while an operation uses it.
pub type Holder = Arc<dyn AsFd + Send + Sync>;

/// One operation for the ring.
pub enum Op {
    /// Read into `buf[start..]` at `offset` (0 for a stream).
    Read { fd: Holder, offset: u64, buf: Vec<u8>, start: usize },
    /// Write `buf[start..]` at `offset` (0 for a stream).
    Write { fd: Holder, offset: u64, buf: Vec<u8>, start: usize },
    /// One-shot readiness of `fd` for `events` (`POLLIN`, `POLLOUT`, ...).
    Poll { fd: Holder, events: u32 },
    /// Cancel the operation whose `user_data` is `target`.
    Cancel { target: u64 },
    /// `fdatasync` of `fd` (D361): completes 0 or `-errno`.
    Fsync { fd: Holder },
    /// Wait while the shared 32-bit word at `offset` of `map` holds `val`
    /// (D285): completes 0 when woken, `-EAGAIN` if the word already
    /// differs.
    FutexWait { map: Arc<crate::shm::SharedMap>, offset: usize, val: u32 },
    /// A pure timer (D722): completes `-ETIME` when its clock reaches `at`
    /// (nanoseconds on `CLOCK_MONOTONIC`, or since 1970 on `CLOCK_REALTIME`,
    /// where a clock step moves it), or `-ECANCELED` when cancelled. A time
    /// at or before now expires at once.
    Timeout { at: u64, realtime: bool },
    /// Take a connection of listening socket `fd` (D1657): completes with
    /// [`Cqe::fd`], non-blocking and close-on-exec.
    Accept { fd: Holder },
    /// Connect socket `fd`: completes 0 or `-errno`.
    Connect { fd: Holder, to: Addr },
    /// Receive into `buf[start..]` from socket `fd`, with [`msg`]'s `OOB` and
    /// `PEEK`. `datagram`: the result is the datagram's whole length, which may
    /// be more than the room. The sender is [`Cqe::from`].
    Receive { fd: Holder, buf: Vec<u8>, start: usize, flags: u32, datagram: bool },
    /// Send `buf[start..]` on socket `fd`, with [`msg`]'s `OOB` and `DONTROUTE`.
    /// Never raises `SIGPIPE`.
    Send { fd: Holder, buf: Vec<u8>, start: usize, flags: u32, to: Option<Addr> },
    /// Shut socket `fd` down, `how` as [`crate::ip::shutdown`] takes it.
    Shutdown { fd: Holder, how: u32 },
}

impl Op {
    /// Do a receive, a send or a poll here and now, without waiting: what the ring
    /// would say, or `-EAGAIN`. Any other operation comes back.
    pub fn now(self) -> Result<Cqe, Op> {
        let (r, buf, from) = match self {
            Op::Receive { fd, mut buf, start, flags, datagram } => {
                let start = start.min(buf.len());
                let r = crate::ip::recv(fd.as_fd(), &mut buf[start..], flags, datagram, datagram);
                let (r, from) = match r {
                    Ok((n, full, from)) => (Ok(if datagram { full } else { n }), Some(from)),
                    Err(e) => (Err(e), None),
                };
                (r, buf, from)
            }
            Op::Send { fd, buf, start, flags, to } => {
                let r = crate::ip::send(fd.as_fd(), &buf[start.min(buf.len())..], flags, to.as_ref());
                (r, buf, None)
            }
            Op::Poll { fd, events } => {
                let fds = &mut [PollFd::from_borrowed_fd(fd.as_fd(), PollFlags::from_bits_retain(events as u16))];
                let zero = rustix::time::Timespec { tv_sec: 0, tv_nsec: 0 };
                let r = match rustix::event::poll(fds, Some(&zero)) {
                    Ok(0) => Err(libc::EAGAIN),
                    Ok(_) => Ok(usize::from(fds[0].revents().bits())),
                    Err(e) => Err(e.raw_os_error()),
                };
                (r, Vec::new(), None)
            }
            other => return Err(other),
        };
        let result = match r {
            Ok(n) => i32::try_from(n).unwrap_or(i32::MAX),
            Err(e) => -e,
        };
        Ok(Cqe { user_data: 0, result, buf: Some(buf), from, fd: None })
    }
}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Op::Read { offset, buf, start, .. } => {
                write!(f, "Read {{ offset: {offset}, len: {}, start: {start} }}", buf.len())
            }
            Op::Write { offset, buf, start, .. } => {
                write!(f, "Write {{ offset: {offset}, len: {}, start: {start} }}", buf.len())
            }
            Op::Poll { events, .. } => write!(f, "Poll {{ events: {events:#x} }}"),
            Op::Cancel { target } => write!(f, "Cancel {{ target: {target:#x} }}"),
            Op::Fsync { .. } => f.write_str("Fsync"),
            Op::FutexWait { offset, val, .. } => write!(f, "FutexWait {{ offset: {offset:#x}, val: {val} }}"),
            Op::Timeout { at, realtime } => write!(f, "Timeout {{ at: {at}, realtime: {realtime} }}"),
            Op::Accept { .. } => f.write_str("Accept"),
            Op::Connect { to, .. } => write!(f, "Connect {{ to: {to:?} }}"),
            Op::Receive { buf, start, flags, .. } => {
                write!(f, "Receive {{ len: {}, start: {start}, flags: {flags:#x} }}", buf.len())
            }
            Op::Shutdown { how, .. } => write!(f, "Shutdown {{ how: {how} }}"),
            Op::Send { buf, start, flags, .. } => {
                write!(f, "Send {{ len: {}, start: {start}, flags: {flags:#x} }}", buf.len())
            }
        }
    }
}

/// Why [`Ring::push`] refused an operation, with the operation back.
#[derive(Debug)]
pub enum PushError {
    /// As many operations are in flight as the ring takes.
    Full(Op),
    /// An operation with this `user_data` is already in flight.
    Busy(Op),
}

/// A completion, with what the ring held for its operation.
pub struct Cqe {
    pub user_data: u64,
    /// The kernel's result: a count, a poll mask, or `-errno`.
    pub result: i32,
    /// A read's or write's buffer, back.
    pub buf: Option<Vec<u8>>,
    /// The sender of what a [`Op::Receive`] took.
    pub from: Option<Addr>,
    /// The connection an [`Op::Accept`] took.
    pub fd: Option<OwnedFd>,
}

impl std::fmt::Debug for Cqe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cqe")
            .field("user_data", &format_args!("{:#x}", self.user_data))
            .field("result", &self.result)
            .field("buf", &self.buf.as_ref().map(Vec::len))
            .finish()
    }
}

/// What a socket operation points the kernel at. It stays where it is until the
/// operation completes: boxed in [`Held`].
struct Net {
    /// A `sockaddr_in6`, or a `sockaddr_in` in its first 16 bytes ([`raw_addr`]).
    name: libc::sockaddr_in6,
    part: libc::iovec,
    message: libc::msghdr,
}

// SAFETY: the pointers in it name its own fields and the buffer held beside it,
// which move between threads with it; only the kernel follows them.
unsafe impl Send for Net {}

/// `a` as a host address and its length. A `sockaddr_in` has its port where a
/// `sockaddr_in6` has it, and its address where that has the flow label.
fn raw_addr(a: &Addr) -> (libc::sockaddr_in6, libc::socklen_t) {
    let mut r = no_addr();
    r.sin6_port = a.port.to_be();
    if a.family == family::V6 {
        r.sin6_family = libc::AF_INET6 as libc::sa_family_t;
        r.sin6_flowinfo = a.flowinfo;
        r.sin6_addr.s6_addr = a.ip;
        r.sin6_scope_id = a.scope_id;
        return (r, size_of::<libc::sockaddr_in6>() as libc::socklen_t);
    }
    r.sin6_family = libc::AF_INET as libc::sa_family_t;
    r.sin6_flowinfo = u32::from_ne_bytes(a.v4_ip());
    (r, size_of::<libc::sockaddr_in>() as libc::socklen_t)
}

fn no_addr() -> libc::sockaddr_in6 {
    libc::sockaddr_in6 {
        sin6_family: 0,
        sin6_port: 0,
        sin6_flowinfo: 0,
        sin6_addr: libc::in6_addr { s6_addr: [0; 16] },
        sin6_scope_id: 0,
    }
}

/// The inverse of [`raw_addr`]; no address for another family.
fn from_raw(r: &libc::sockaddr_in6) -> Addr {
    let port = u16::from_be(r.sin6_port);
    match i32::from(r.sin6_family) {
        libc::AF_INET => Addr::v4(r.sin6_flowinfo.to_ne_bytes(), port),
        libc::AF_INET6 => Addr::v6(r.sin6_addr.s6_addr, port, r.sin6_flowinfo, r.sin6_scope_id),
        _ => Addr::default(),
    }
}

/// What the ring holds for an operation in flight.
#[derive(Default)]
struct Held {
    buf: Option<Vec<u8>>,
    _fd: Option<Holder>,
    _map: Option<Arc<crate::shm::SharedMap>>,
    /// A timeout's `timespec`, which the kernel reads at submission.
    _ts: Option<Box<Timespec>>,
    net: Option<Box<Net>>,
    /// Its result is a new descriptor.
    accepts: bool,
}

/// Buffers leaked by rings dropped with operations in flight.
static LEAKED: AtomicUsize = AtomicUsize::new(0);

/// Buffers and descriptors leaked so far because a ring was dropped with
/// their operations in flight (D257).
pub fn leaked() -> usize {
    LEAKED.load(Ordering::Relaxed)
}

/// The opcodes a [`Ring`] needs (D218, D257; `FSYNC` since D361, a Linux
/// 5.1 opcode, older than `READ` and `WRITE`; `FUTEX_WAIT` since D728).
pub const REQUIRED: [u8; 7] = [OP_READ, OP_WRITE, OP_POLL_ADD, OP_TIMEOUT, OP_ASYNC_CANCEL, OP_FSYNC, OP_FUTEX_WAIT];

/// A ring that owns what its operations use (D257). No setup flag is set:
/// no SQPOLL, IOPOLL, registered buffers or files.
pub struct Ring {
    ring: IoUring,
    held: HashMap<u64, Held>,
    limit: usize,
}

impl std::fmt::Debug for Ring {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ring").field("in_flight", &self.held.len()).field("limit", &self.limit).finish()
    }
}

impl Ring {
    /// A ring with `entries` submission slots; fails if the kernel lacks a
    /// [`REQUIRED`] opcode (`ENOSYS`, naming none: the caller reports it).
    pub fn new(entries: u32) -> io::Result<Ring> {
        Ring::of(setup(entries)?)
    }

    /// As [`Ring::new`], with up to `in_flight` operations at once, for those
    /// that wait long (D1657): the submission queue only holds what the kernel
    /// has not been given.
    pub fn with_room(entries: u32, in_flight: u32) -> io::Result<Ring> {
        let mut r = Ring::of(IoUring::builder().setup_cqsize(in_flight * 2).build(entries)?)?;
        r.limit = r.ring.params().cq_entries() as usize / 2;
        Ok(r)
    }

    fn of(ring: IoUring) -> io::Result<Ring> {
        let ops = opcodes(&ring)?;
        if let Some(op) = REQUIRED.iter().find(|&&op| !ops.supported(op)) {
            return Err(io::Error::new(io::ErrorKind::Unsupported, format!("io_uring opcode {op} is not supported")));
        }
        let limit = (ring.params().sq_entries() as usize).min(ring.params().cq_entries() as usize / 2);
        Ok(Ring { ring, held: HashMap::new(), limit })
    }

    /// Operations pushed and not yet completed.
    pub fn in_flight(&self) -> usize {
        self.held.len()
    }

    /// The most operations in flight at once.
    pub fn capacity(&self) -> usize {
        self.limit
    }

    /// Is an operation with this `user_data` in flight?
    pub fn holds(&self, user_data: u64) -> bool {
        self.held.contains_key(&user_data)
    }

    /// Queue `op`; [`Ring::submit`] hands it to the kernel. The ring keeps its
    /// buffer and descriptor until its completion.
    pub fn push(&mut self, user_data: u64, op: Op) -> Result<(), PushError> {
        if self.held.contains_key(&user_data) {
            return Err(PushError::Busy(op));
        }
        if self.held.len() >= self.limit {
            return Err(PushError::Full(op));
        }
        // Room in the queue: what is in it goes to the kernel first.
        if self.ring.submission().is_full() {
            let _ = self.ring.submit();
            if self.ring.submission().is_full() {
                return Err(PushError::Full(op));
            }
        }
        let (entry, held) = match op {
            Op::Read { fd, offset, mut buf, start } => {
                let start = start.min(buf.len());
                let rest = &mut buf[start..];
                let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
                let e = opcode::Read::new(Fd(fd.as_fd().as_raw_fd()), rest.as_mut_ptr(), len).offset(offset).build();
                (e, Held { buf: Some(buf), _fd: Some(fd), ..Held::default() })
            }
            Op::Write { fd, offset, buf, start } => {
                let start = start.min(buf.len());
                let rest = &buf[start..];
                let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
                let e = opcode::Write::new(Fd(fd.as_fd().as_raw_fd()), rest.as_ptr(), len).offset(offset).build();
                (e, Held { buf: Some(buf), _fd: Some(fd), ..Held::default() })
            }
            Op::Poll { fd, events } => {
                let e = opcode::PollAdd::new(Fd(fd.as_fd().as_raw_fd()), events).build();
                (e, Held { _fd: Some(fd), ..Held::default() })
            }
            Op::Cancel { target } => (opcode::AsyncCancel::new(target).build(), Held::default()),
            Op::Timeout { at, realtime } => {
                // An absolute zero is still the past; 1 ns keeps it nonzero.
                let at = at.max(1);
                let ts = Box::new(Timespec::new().sec(at / 1_000_000_000).nsec((at % 1_000_000_000) as u32));
                let flags = if realtime { TimeoutFlags::ABS | TimeoutFlags::REALTIME } else { TimeoutFlags::ABS };
                // Completion count 0: a pure timer, never ended by other completions.
                let e = opcode::Timeout::new(&*ts as *const Timespec).count(0).flags(flags).build();
                (e, Held { _ts: Some(ts), ..Held::default() })
            }
            Op::Fsync { fd } => {
                let e = opcode::Fsync::new(Fd(fd.as_fd().as_raw_fd())).flags(types::FsyncFlags::DATASYNC).build();
                (e, Held { _fd: Some(fd), ..Held::default() })
            }
            Op::FutexWait { map, offset, val } => {
                // Checked in range and aligned; the mapping is held below.
                let word = map.u32_at(offset) as *const std::sync::atomic::AtomicU32 as *const u32;
                let e = opcode::FutexWait::new(word, val as u64, FUTEX_MATCH_ANY, FUTEX2_SIZE_U32).build();
                (e, Held { _map: Some(map), ..Held::default() })
            }
            Op::Accept { fd } => {
                let e = opcode::Accept::new(Fd(fd.as_fd().as_raw_fd()), std::ptr::null_mut(), std::ptr::null_mut())
                    .flags(libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC)
                    .build();
                (e, Held { _fd: Some(fd), accepts: true, ..Held::default() })
            }
            Op::Connect { fd, to } => {
                let (name, len) = raw_addr(&to);
                let net = net(name, std::ptr::null_mut(), 0);
                let e = opcode::Connect::new(Fd(fd.as_fd().as_raw_fd()), (&raw const net.name).cast(), len).build();
                (e, Held { _fd: Some(fd), net: Some(net), ..Held::default() })
            }
            Op::Receive { fd, mut buf, start, flags, datagram } => {
                let start = start.min(buf.len());
                let rest = &mut buf[start..];
                let net = net(no_addr(), rest.as_mut_ptr(), rest.len());
                let mut f = 0;
                for (ours, host) in [(msg::OOB, libc::MSG_OOB), (msg::PEEK, libc::MSG_PEEK)] {
                    if flags & ours != 0 {
                        f |= host;
                    }
                }
                if datagram {
                    f |= libc::MSG_TRUNC;
                }
                let e = opcode::RecvMsg::new(Fd(fd.as_fd().as_raw_fd()), (&raw const net.message).cast_mut())
                    .flags(f as u32)
                    .build();
                (e, Held { buf: Some(buf), _fd: Some(fd), net: Some(net), ..Held::default() })
            }
            Op::Shutdown { fd, how } => {
                let how = match how {
                    nt_types::socket::SHUT_RECV => libc::SHUT_RD,
                    nt_types::socket::SHUT_SEND => libc::SHUT_WR,
                    _ => libc::SHUT_RDWR,
                };
                let e = opcode::Shutdown::new(Fd(fd.as_fd().as_raw_fd()), how).build();
                (e, Held { _fd: Some(fd), ..Held::default() })
            }
            Op::Send { fd, buf, start, flags, to } => {
                let start = start.min(buf.len());
                let rest = &buf[start..];
                let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
                let mut f = libc::MSG_NOSIGNAL;
                for (ours, host) in [(msg::OOB, libc::MSG_OOB), (msg::DONTROUTE, libc::MSG_DONTROUTE)] {
                    if flags & ours != 0 {
                        f |= host;
                    }
                }
                let mut e = opcode::Send::new(Fd(fd.as_fd().as_raw_fd()), rest.as_ptr(), len).flags(f);
                let mut held = Held::default();
                if let Some(to) = to {
                    let (name, len) = raw_addr(&to);
                    let net = net(name, std::ptr::null_mut(), 0);
                    e = e.dest_addr((&raw const net.name).cast()).dest_addr_len(len);
                    held.net = Some(net);
                }
                (e.build(), Held { buf: Some(buf), _fd: Some(fd), ..held })
            }
        };
        let entry: squeue::Entry = entry.user_data(user_data);
        let mut sq = self.ring.submission();
        // Made room for above.
        // SAFETY: the buffer, the descriptor, the shared mapping, the
        // timespec and the socket address and message (`Net`) the entry names
        // are moved into `self.held` below and stay there, unmoved on the heap, until `reap` sees this entry's completion; a ring dropped
        // before then leaks them (`Drop`), so the kernel never uses freed
        // memory, an unmapped word or a reused descriptor number.
        let pushed = unsafe { sq.push(&entry) };
        drop(sq);
        if pushed.is_err() {
            unreachable!("the submission queue has room for every held entry");
        }
        self.held.insert(user_data, held);
        Ok(())
    }

    /// Entries queued and not yet handed to the kernel.
    pub fn unsubmitted(&mut self) -> usize {
        self.ring.submission().len()
    }

    /// Hand the queued entries to the kernel; how many it took (fewer than
    /// queued is a partial submission: the rest stay queued).
    pub fn submit(&mut self) -> io::Result<usize> {
        self.ring.submit()
    }

    /// Submit and wait for at least one completion, or until `timeout`
    /// passes (`Ok(false)`), or a signal (`Ok(false)`).
    pub fn wait(&mut self, timeout: Option<Duration>) -> io::Result<bool> {
        let r = match timeout {
            None => self.ring.submit_and_wait(1),
            Some(t) => {
                let ts = Timespec::from(t);
                let args = SubmitArgs::new().timespec(&ts);
                self.ring.submitter().submit_with_args(1, &args)
            }
        };
        match r {
            Ok(_) => Ok(true),
            Err(e) if matches!(e.raw_os_error(), Some(libc::ETIME | libc::EINTR)) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Move every completion out, with what the ring held for it.
    pub fn reap(&mut self, out: &mut Vec<Cqe>) {
        let mut cq = self.ring.completion();
        cq.sync();
        for c in &mut cq {
            let held = self.held.remove(&c.user_data()).unwrap_or_default();
            let from = held.net.as_ref().map(|n| from_raw(&n.name));
            let fd = (held.accepts && c.result() >= 0).then(|| {
                // SAFETY: an accept's result is a descriptor the kernel made
                // for it, which nothing else has.
                unsafe { OwnedFd::from_raw_fd(c.result()) }
            });
            out.push(Cqe { user_data: c.user_data(), result: c.result(), buf: held.buf, from, fd });
        }
    }

    /// Completions the kernel had to keep because the completion queue was
    /// full (never expected: see the module comment).
    pub fn overflowed(&mut self) -> bool {
        self.ring.submission().cq_overflow()
    }
}

/// A [`Net`] with the address `name`, and a message of `len` bytes at `data`
/// that has it as its name.
fn net(name: libc::sockaddr_in6, data: *mut u8, len: usize) -> Box<Net> {
    let part = libc::iovec { iov_base: data.cast(), iov_len: len };
    let message = libc::msghdr {
        msg_name: std::ptr::null_mut(),
        msg_namelen: size_of::<libc::sockaddr_in6>() as libc::socklen_t,
        msg_iov: std::ptr::null_mut(),
        msg_iovlen: 1,
        msg_control: std::ptr::null_mut(),
        msg_controllen: 0,
        msg_flags: 0,
    };
    let mut n = Box::new(Net { name, part, message });
    n.message.msg_name = (&raw mut n.name).cast();
    n.message.msg_iov = &raw mut n.part;
    n
}

impl Drop for Ring {
    fn drop(&mut self) {
        // The kernel may still read or write these after the ring closes.
        for (_, held) in self.held.drain() {
            LEAKED.fetch_add(1, Ordering::Relaxed);
            std::mem::forget(held);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_and_probe_when_the_kernel_offers_io_uring() {
        // A host without io_uring is classified by `platform`; only an
        // unexpected error kind fails here.
        match setup(8) {
            Ok(ring) => {
                let ops = opcodes(&ring).expect("a live ring answers the probe");
                assert!(ops.supported(OP_READ) && ops.supported(OP_WRITE));
                assert!(!ops.supported(255), "no opcode 255 exists");
            }
            Err(e) => assert!(matches!(e.raw_os_error(), Some(38 | 1 | 13)), "unexpected io_uring_setup error: {e}"),
        }
    }

    #[test]
    fn opcode_numbers_match_the_uapi_enum() {
        assert_eq!((OP_POLL_ADD, OP_TIMEOUT, OP_ASYNC_CANCEL, OP_READ, OP_WRITE), (6, 11, 14, 22, 23));
        assert_eq!((OP_FSYNC, OP_FUTEX_WAIT), (3, 51));
        assert!(REQUIRED.contains(&OP_FUTEX_WAIT), "a ring requires FUTEX_WAIT (D728)");
    }

    #[test]
    fn a_zero_entry_ring_is_refused_without_leaking() {
        assert!(setup(0).is_err());
    }

    mod ring {
        use super::*;
        use std::io::Write;
        use std::os::fd::OwnedFd;

        fn ring() -> Option<Ring> {
            match Ring::new(8) {
                Ok(r) => Some(r),
                // A host without io_uring is classified elsewhere (Task 02).
                Err(e) if matches!(e.raw_os_error(), Some(38 | 1 | 13)) => None,
                Err(e) => panic!("{e}"),
            }
        }

        fn all(r: &mut Ring, n: usize) -> Vec<Cqe> {
            let mut out = Vec::new();
            while out.len() < n {
                r.wait(Some(Duration::from_secs(5))).unwrap();
                r.reap(&mut out);
            }
            out
        }

        fn pipe() -> (Holder, std::io::PipeWriter) {
            let (r, w) = std::io::pipe().unwrap();
            (Arc::new(OwnedFd::from(r)), w)
        }

        #[test]
        fn a_file_write_then_read_returns_the_buffers_with_their_completions() {
            let Some(mut r) = ring() else { return };
            let file = tempfile();
            let fd: Holder = Arc::new(file.try_clone().unwrap());
            r.push(1, Op::Write { fd: fd.clone(), offset: 4, buf: b"xxhello".to_vec(), start: 2 }).unwrap();
            assert_eq!(r.submit().unwrap(), 1);
            let c = all(&mut r, 1);
            assert_eq!((c[0].user_data, c[0].result), (1, 5));
            assert_eq!(c[0].buf.as_deref(), Some(&b"xxhello"[..]), "the write's buffer is handed back");
            r.push(2, Op::Read { fd, offset: 4, buf: vec![0; 8], start: 0 }).unwrap();
            let c = all(&mut r, 1);
            assert_eq!(c[0].result, 5);
            assert_eq!(&c[0].buf.as_deref().unwrap()[..5], b"hello");
            assert_eq!(r.in_flight(), 0);
        }

        #[test]
        fn an_fsync_completes_with_zero_and_holds_no_buffer() {
            let Some(mut r) = ring() else { return };
            let file = tempfile();
            let fd: Holder = Arc::new(file.try_clone().unwrap());
            r.push(1, Op::Write { fd: fd.clone(), offset: 0, buf: b"data".to_vec(), start: 0 }).unwrap();
            assert_eq!(all(&mut r, 1)[0].result, 4);
            r.push(2, Op::Fsync { fd }).unwrap();
            let c = all(&mut r, 1);
            assert_eq!((c[0].user_data, c[0].result, c[0].buf.is_none()), (2, 0, true));
            assert_eq!(r.in_flight(), 0);
        }

        #[test]
        fn a_pipe_read_pends_until_written_and_a_cancel_has_its_own_completion() {
            let Some(mut r) = ring() else { return };
            let (rd, mut wr) = pipe();
            r.push(10, Op::Read { fd: rd.clone(), offset: 0, buf: vec![0; 16], start: 0 }).unwrap();
            r.submit().unwrap();
            r.wait(Some(Duration::from_millis(20))).unwrap();
            let mut early = Vec::new();
            r.reap(&mut early);
            assert!(early.is_empty());
            assert!(r.holds(10), "nothing to read yet: still in flight, its buffer held");
            wr.write_all(b"abc").unwrap();
            let c = all(&mut r, 1);
            assert_eq!((c[0].user_data, c[0].result), (10, 3));

            // A read nobody writes to, cancelled: two completions, the
            // original's with -ECANCELED and its buffer, the cancel's own.
            r.push(11, Op::Read { fd: rd, offset: 0, buf: vec![0; 16], start: 0 }).unwrap();
            r.submit().unwrap();
            r.push(12, Op::Cancel { target: 11 }).unwrap();
            let mut c = all(&mut r, 2);
            c.sort_by_key(|c| c.user_data);
            assert_eq!((c[0].user_data, c[0].result), (11, -libc::ECANCELED));
            assert!(c[0].buf.is_some());
            assert_eq!((c[1].user_data, c[1].result, c[1].buf.is_none()), (12, 0, true));
            // A cancel that finds nothing.
            r.push(13, Op::Cancel { target: 99 }).unwrap();
            assert_eq!(all(&mut r, 1)[0].result, -libc::ENOENT);
        }

        #[test]
        fn a_poll_reports_readiness_of_an_eventfd() {
            let Some(mut r) = ring() else { return };
            let efd = rustix::event::eventfd(0, rustix::event::EventfdFlags::CLOEXEC).unwrap();
            let efd: Arc<OwnedFd> = Arc::new(efd);
            r.push(20, Op::Poll { fd: efd.clone(), events: libc::POLLIN as u32 }).unwrap();
            r.submit().unwrap();
            rustix::io::write(&*efd, &1u64.to_ne_bytes()).unwrap();
            let c = all(&mut r, 1);
            assert_eq!(c[0].user_data, 20);
            assert!(c[0].result & libc::POLLIN as i32 != 0);
        }

        #[test]
        fn the_ring_refuses_past_its_capacity_and_a_duplicate_user_data() {
            let Some(mut r) = ring() else { return };
            let (rd, _wr) = pipe();
            let cap = r.capacity();
            assert!(cap >= 1);
            for i in 0..cap as u64 {
                r.push(i, Op::Poll { fd: rd.clone(), events: libc::POLLIN as u32 }).unwrap();
            }
            assert!(matches!(r.push(cap as u64, Op::Cancel { target: 0 }), Err(PushError::Full(_))));
            r.submit().unwrap();
            let mut r2 = ring().unwrap();
            r2.push(1, Op::Cancel { target: 5 }).unwrap();
            assert!(matches!(r2.push(1, Op::Cancel { target: 5 }), Err(PushError::Busy(_))));
            let _ = all(&mut r2, 1);
            drop(r);
        }

        #[test]
        fn more_operations_wait_than_the_queue_holds() {
            let Ok(mut r) = Ring::with_room(8, 64) else { return };
            let (rd, mut wr) = pipe();
            for i in 0..r.capacity() as u64 {
                r.push(i, Op::Poll { fd: rd.clone(), events: libc::POLLIN as u32 }).unwrap();
            }
            assert!(r.in_flight() >= 64);
            assert!(matches!(r.push(1000, Op::Cancel { target: 0 }), Err(PushError::Full(_))));
            wr.write_all(b"x").unwrap();
            let n = r.in_flight();
            assert_eq!(all(&mut r, n).len(), n);
        }

        #[test]
        fn a_ring_dropped_with_a_read_in_flight_leaks_its_buffer_instead_of_freeing_it() {
            let Some(mut r) = ring() else { return };
            let (rd, mut wr) = pipe();
            r.push(1, Op::Read { fd: rd, offset: 0, buf: vec![0; 4096], start: 0 }).unwrap();
            r.submit().unwrap();
            let before = leaked();
            drop(r);
            assert!(leaked() > before, "the in-flight read's buffer was not freed");
            // A late write finds no reader or a cancelled one; either way no
            // host memory is touched.
            let _ = wr.write(b"late");
        }

        #[test]
        fn a_futex_wait_completes_when_its_shared_word_is_woken_or_already_differs() {
            let Some(mut r) = ring() else { return };
            let (_fd, map) = crate::shm::SharedMap::create("minwine-ring-futex", 4096).unwrap();
            let map = Arc::new(map);
            r.push(30, Op::FutexWait { map: map.clone(), offset: 8, val: 0 }).unwrap();
            r.submit().unwrap();
            r.wait(Some(Duration::from_millis(20))).unwrap();
            let mut early = Vec::new();
            r.reap(&mut early);
            assert!(early.is_empty(), "the word holds 0: it waits");
            map.u32_at(8).store(1, Ordering::SeqCst);
            crate::shm::futex_wake(map.u32_at(8), u32::MAX);
            let c = all(&mut r, 1);
            assert_eq!((c[0].user_data, c[0].result), (30, 0));
            r.push(31, Op::FutexWait { map: map.clone(), offset: 8, val: 0 }).unwrap();
            assert_eq!(all(&mut r, 1)[0].result, -libc::EAGAIN, "the word already differs");
            // A cancel ends it like any operation.
            r.push(32, Op::FutexWait { map, offset: 8, val: 1 }).unwrap();
            r.submit().unwrap();
            r.push(33, Op::Cancel { target: 32 }).unwrap();
            let mut c = all(&mut r, 2);
            c.sort_by_key(|c| c.user_data);
            assert_eq!((c[0].user_data, c[0].result), (32, -libc::ECANCELED));
        }

        #[test]
        fn an_absolute_timeout_expires_with_etime_on_each_clock() {
            let Some(mut r) = ring() else { return };
            let mono = crate::timer::monotonic_ns();
            let real = crate::timer::realtime_ns();
            r.push(40, Op::Timeout { at: mono + 5_000_000, realtime: false }).unwrap();
            r.push(41, Op::Timeout { at: real + 5_000_000, realtime: true }).unwrap();
            // In the past: at once.
            r.push(42, Op::Timeout { at: 1, realtime: true }).unwrap();
            r.push(43, Op::Timeout { at: 0, realtime: false }).unwrap();
            let mut c = all(&mut r, 4);
            c.sort_by_key(|c| c.user_data);
            for c in &c {
                assert_eq!(c.result, -libc::ETIME, "{c:?}");
                assert!(c.buf.is_none());
            }
            assert!(crate::timer::monotonic_ns() >= mono + 5_000_000, "not before its time");
            assert_eq!(r.in_flight(), 0, "the timespecs were handed back");
        }

        #[test]
        fn a_cancelled_timeout_completes_with_ecanceled_and_its_cancel_with_zero() {
            let Some(mut r) = ring() else { return };
            let hour = 3_600_000_000_000;
            r.push(50, Op::Timeout { at: crate::timer::monotonic_ns() + hour, realtime: false }).unwrap();
            r.push(51, Op::Timeout { at: crate::timer::realtime_ns() + hour, realtime: true }).unwrap();
            r.submit().unwrap();
            r.wait(Some(Duration::from_millis(20))).unwrap();
            let mut early = Vec::new();
            r.reap(&mut early);
            assert!(early.is_empty(), "an hour ahead: still armed");
            r.push(52, Op::Cancel { target: 50 }).unwrap();
            r.push(53, Op::Cancel { target: 51 }).unwrap();
            let mut c = all(&mut r, 4);
            c.sort_by_key(|c| c.user_data);
            let got: Vec<(u64, i32)> = c.iter().map(|c| (c.user_data, c.result)).collect();
            assert_eq!(got, [(50, -libc::ECANCELED), (51, -libc::ECANCELED), (52, 0), (53, 0)]);
            assert_eq!(r.in_flight(), 0);
        }

        #[test]
        fn the_timeout_probe_passes_on_a_ring() {
            if ring().is_none() {
                return;
            }
            timeout_probe().expect("an absolute timeout on each clock completes with -ETIME");
        }

        #[test]
        fn a_connection_is_made_and_carries_data_in_the_ring() {
            use crate::ip;
            use nt_types::socket::{kind, proto};
            let Some(mut r) = ring() else { return };
            let open = || Arc::new(ip::open(family::V4, kind::STREAM, proto::TCP).unwrap());
            let l = open();
            ip::bind(l.as_fd(), &Addr::v4([127, 0, 0, 1], 0)).unwrap();
            ip::listen(l.as_fd(), 4).unwrap();
            let at = ip::local_name(l.as_fd()).unwrap();
            // An accept and a receive wait in the ring, on descriptors that do
            // not block.
            r.push(1, Op::Accept { fd: l.clone() }).unwrap();
            r.submit().unwrap();
            let c = open();
            r.push(2, Op::Connect { fd: c.clone(), to: at }).unwrap();
            let mut got = all(&mut r, 2);
            got.sort_by_key(|c| c.user_data);
            assert_eq!(got[1].result, 0, "connected");
            assert!(got[0].result >= 0, "{got:?}");
            let s = Arc::new(got[0].fd.take().unwrap());
            assert_eq!(ip::peer_name(s.as_fd()), ip::local_name(c.as_fd()));
            r.push(3, Op::Receive { fd: s.clone(), buf: vec![0; 8], start: 2, flags: 0, datagram: false }).unwrap();
            r.submit().unwrap();
            r.push(4, Op::Send { fd: c.clone(), buf: b"xhello".to_vec(), start: 1, flags: 0, to: None }).unwrap();
            let mut got = all(&mut r, 2);
            got.sort_by_key(|c| c.user_data);
            assert_eq!((got[0].result, got[1].result), (5, 5));
            assert_eq!(&got[0].buf.as_deref().unwrap()[2..7], b"hello");
            r.push(8, Op::Shutdown { fd: s.clone(), how: nt_types::socket::SHUT_SEND }).unwrap();
            r.push(9, Op::Receive { fd: c.clone(), buf: vec![0; 8], start: 0, flags: 0, datagram: false }).unwrap();
            assert!(all(&mut r, 2).iter().all(|c| c.result == 0), "the end of the stream");
            // Cancelled while it waits; and a refused connect.
            r.push(5, Op::Receive { fd: s, buf: vec![0; 8], start: 0, flags: 0, datagram: false }).unwrap();
            r.submit().unwrap();
            r.push(6, Op::Cancel { target: 5 }).unwrap();
            let mut got = all(&mut r, 2);
            got.sort_by_key(|c| c.user_data);
            assert_eq!(got[0].result, -libc::ECANCELED);
            drop(l);
            r.push(7, Op::Connect { fd: open(), to: at }).unwrap();
            assert_eq!(all(&mut r, 1)[0].result, -libc::ECONNREFUSED);
        }

        #[test]
        fn a_datagram_says_its_length_and_its_sender() {
            use crate::ip;
            use nt_types::socket::{kind, proto};
            let Some(mut r) = ring() else { return };
            let open = || {
                let s = Arc::new(ip::open(family::V4, kind::DGRAM, proto::UDP).unwrap());
                ip::bind(s.as_fd(), &Addr::v4([127, 0, 0, 1], 0)).unwrap();
                let at = ip::local_name(s.as_fd()).unwrap();
                (s, at)
            };
            let ((a, a_at), (b, b_at)) = (open(), open());
            r.push(1, Op::Receive { fd: a, buf: vec![0; 4], start: 0, flags: 0, datagram: true }).unwrap();
            r.submit().unwrap();
            let data = b"0123456789".to_vec();
            r.push(2, Op::Send { fd: b, buf: data, start: 0, flags: 0, to: Some(a_at) }).unwrap();
            let mut got = all(&mut r, 2);
            got.sort_by_key(|c| c.user_data);
            assert_eq!((got[0].result, got[1].result), (10, 10), "the whole length, with room for 4");
            assert_eq!((got[0].buf.as_deref().unwrap(), got[0].from), (&b"0123"[..], Some(b_at)));
            let v6 = Addr::v6([1; 16], 99, 3, 4);
            assert_eq!((from_raw(&raw_addr(&v6).0), from_raw(&raw_addr(&a_at).0)), (v6, a_at));
        }

        fn tempfile() -> std::fs::File {
            let dir = std::env::temp_dir();
            let path = dir.join(format!("minwine-ring-{}-{:?}", std::process::id(), std::thread::current().id()));
            let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            f
        }
    }
}
