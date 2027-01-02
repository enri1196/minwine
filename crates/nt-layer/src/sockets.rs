//! Winsock sockets (M9 Task 46, D749): `Object::Socket`, a handle to one
//! host IPv4 or IPv6 socket plus Winsock's own state, and the operations of
//! `MinwineSocket` (`nt_types::socket`).
//!
//! The host descriptor is always non-blocking. The calls that move data or
//! may wait (accept, connect, send, recv, select and `WSAPoll`) only find
//! their socket and check its state under the NT-layer lock; their host
//! calls run in a [`Wait`], which the gateway runs without the lock, as
//! D95 runs a file's reads and writes (D749 item 3). A [`Wait`] tries the
//! host call; on a socket in blocking mode a call that would block arms a
//! one-shot reactor poll (`Executor::poll_once`, D257) that notifies a
//! sync-engine `ReadySource`, waits on that source with the call's timeout
//! (not alertable), and tries again. The other operations (create, bind,
//! listen, shutdown, names, options, ioctls, event selection) are single
//! non-blocking host calls that move no data, and stay under the lock as a
//! file's metadata calls do. The last close of a socket's handles wakes
//! every wait on it with `WSAEINTR`; the engine's owner cancel ends them at
//! thread or process exit (D72). `WSAEventSelect` arms its own polls and
//! sets the event from the reactor's thread (item 7). The resolver runs as
//! a [`Wait`] too, so the lock is never held while glibc asks the network
//! (item 10). The overlapped calls are I/O requests: [`overlapped`].

pub mod overlapped;

use crate::handles::{Access, Entry, Object};
use crate::pending::Executor;
use crate::sync::{Engine, ReadySource, SyncBackend, SyncError, SyncObject, Timeout, WaitSpec};
use crate::{CallCtx, NtLayer, Unblocked};
use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::Handle;
use nt_types::abi::Plain;
use nt_types::socket::{self as ns, Addr, HOST_NAME, family, kind, op, opt, ready};
use nt_types::status::NtStatus;
use overlapped::{Lane, Turn};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use winsock::error as we;
use winsock::events::{Peek, Phase, Record};

/// The access a socket handle carries: a file's full access.
const SOCKET_ACCESS: u32 = 0x001F_01FF;

/// How often a wait looks again when no reactor can poll for it.
const FALLBACK_POLL: Duration = Duration::from_millis(10);

/// A Winsock error as the call's status.
pub(crate) fn wsa(e: u32) -> NtStatus {
    ns::wsa_status(e)
}

/// A host errno as the call's status.
fn host(errno: i32) -> NtStatus {
    wsa(we::from_errno(errno))
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// One socket. Its handles are `Object::Socket`; blocked calls hold it too.
#[derive(Debug)]
pub struct Socket {
    fd: Arc<OwnedFd>,
    pub family: u32,
    pub kind: u32,
    pub protocol: u32,
    engine: Engine,
    st: Mutex<State>,
    /// An overlapped call ended.
    idle: Condvar,
    /// Its completion port and notification modes, as a file object's (D267).
    pub(crate) completion: Mutex<Option<crate::ports::Association>>,
    pub(crate) completion_modes: std::sync::atomic::AtomicU32,
}

#[derive(Debug)]
struct State {
    nonblocking: bool,
    phase: Phase,
    /// A non-blocking connect failed (select's exceptfds until another
    /// connect).
    failed: bool,
    /// The failed connect's error, until `SO_ERROR` reads it.
    connect_error: Option<u32>,
    /// A connect failed while it was waited for: Linux answers the next one
    /// with `ECONNABORTED` for it, and only then takes a new one (D1325).
    stale: bool,
    bound: bool,
    /// The sending side was shut down here: a send is `WSAESHUTDOWN`
    /// (D1203), not the reset that the host's `EPIPE` means otherwise.
    shut_send: bool,
    /// Its connection was reset here (D1454): data calls are
    /// `WSAECONNABORTED`.
    aborted: bool,
    rcvtimeo: u32,
    sndtimeo: u32,
    exclusive: bool,
    linger_on: bool,
    linger_seconds: u16,
    /// Its last handle closed: waits end with `WSAEINTR`.
    closed: bool,
    waiters: Vec<Waiter>,
    select: Option<Selection>,
    /// Who waits for whom (D1657).
    lanes: overlapped::Lanes,
    /// Overlapped calls that use it and have not ended.
    live: u32,
    /// `ConnectEx` is at it: nobody else takes the connect's outcome.
    connecting: bool,
    /// `AcceptEx` is to give it a connection.
    taken: bool,
    /// `TF_REUSE_SOCKET` made it as new.
    reused: bool,
    /// When it was connected, for `SO_CONNECT_TIME`.
    since: Option<Instant>,
    /// The integer options set, which another host socket in its place gets.
    set: Vec<(u32, i32)>,
}

impl State {
    fn connected(&mut self) {
        self.phase = Phase::Connected;
        self.since = Some(Instant::now());
    }

    /// Another host socket is behind `fd`: it gets the options set, and polls
    /// of its own.
    fn renew(&mut self, fd: &OwnedFd) {
        for &(o, v) in &self.set {
            let _ = sys::ip::set_option_int(fd.as_fd(), o, v);
        }
        if self.linger_on {
            let linger = ns::Linger { on: true, seconds: self.linger_seconds };
            let _ = sys::ip::set_linger(fd.as_fd(), linger);
        }
        if let Some(sel) = self.select.as_mut() {
            sel.armed = 0;
            sel.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// A call that waits on a socket.
#[derive(Debug)]
struct Waiter {
    source: ReadySource,
    of: Waits,
    /// `CancelIoEx` ended it.
    cancelled: bool,
}

/// What a wait is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    /// `accept` or a receive, which `CancelIoEx` ends (D1454).
    Taking,
    /// `connect` or a send.
    Giving,
    /// `select`, which looks itself at what has happened to its sockets.
    Look,
}

/// `WSAEventSelect`'s state.
#[derive(Debug)]
struct Selection {
    event: SyncObject,
    record: Record,
    /// The interest a poll is armed for.
    armed: u32,
    /// The reactor that polls for it (none: nothing is posted).
    executor: Option<Arc<dyn Executor>>,
    /// Tells this selection's polls from a replaced one's.
    generation: u64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Socket {
    fn new(engine: &Engine, fd: OwnedFd, fam: u32, k: u32, protocol: u32) -> Socket {
        Socket {
            fd: Arc::new(fd),
            family: fam,
            kind: k,
            protocol,
            engine: engine.clone(),
            st: Mutex::new(State {
                nonblocking: false,
                phase: if k == kind::DGRAM { Phase::Datagram } else { Phase::Idle },
                failed: false,
                connect_error: None,
                stale: false,
                bound: false,
                shut_send: false,
                aborted: false,
                rcvtimeo: 0,
                sndtimeo: 0,
                exclusive: false,
                linger_on: false,
                linger_seconds: 0,
                closed: false,
                waiters: Vec::new(),
                select: None,
                lanes: Default::default(),
                live: 0,
                connecting: false,
                taken: false,
                reused: false,
                since: None,
                set: Vec::new(),
            }),
            idle: Condvar::new(),
            completion: Mutex::new(None),
            completion_modes: Default::default(),
        }
    }

    /// The host descriptor, for inheritance (D271).
    pub fn descriptor(&self) -> &Arc<OwnedFd> {
        &self.fd
    }

    /// A data call's host error as its status.
    fn error(&self, errno: i32) -> NtStatus {
        if lock(&self.st).aborted { wsa(we::WSAECONNABORTED) } else { host(errno) }
    }

    /// Whether it listens, for inheritance.
    pub fn listening(&self) -> bool {
        lock(&self.st).phase == Phase::Listening
    }

    /// Family, type, protocol and blocking mode, for inheritance.
    pub fn info(&self) -> (u32, u32, u32, bool) {
        (self.family, self.kind, self.protocol, lock(&self.st).nonblocking)
    }

    /// A socket inherited from a parent process (D271, D749 item 11).
    pub(crate) fn inherited(
        engine: &Engine,
        fd: OwnedFd,
        fam: u32,
        k: u32,
        protocol: u32,
        nonblocking: bool,
        listening: bool,
    ) -> Socket {
        let s = Socket::new(engine, fd, fam, k, protocol);
        {
            let mut st = lock(&s.st);
            st.nonblocking = nonblocking;
            st.bound = true;
            if k == kind::STREAM {
                // A stream socket crosses listening or connected; an
                // unconnected one's state is the host's either way.
                st.phase = if listening { Phase::Listening } else { Phase::Connected };
            }
        }
        s
    }
}

/// The last handle to `s` closed (`NtLayer::drop_handle`): every call
/// waiting on it wakes, and its event selection stops.
pub(crate) fn closing(s: &Arc<Socket>) {
    let mut st = lock(&s.st);
    st.closed = true;
    st.select = None;
    for w in st.waiters.drain(..) {
        w.source.notify();
    }
}

/// End the blocked `accept`s and receives of `s` with `WSAEINTR`, as
/// `CancelIoEx` for all calls does (D1454): whether there was one.
pub(crate) fn cancel(s: &Socket) -> bool {
    let mut st = lock(&s.st);
    let mut any = false;
    for w in st.waiters.iter_mut().filter(|w| w.of == Waits::Taking) {
        w.cancelled = true;
        w.source.notify();
        any = true;
    }
    any
}

/// What a request comes to under the lock.
pub(crate) enum Done {
    Reply(NtReply),
    Block(Wait),
}

fn ok() -> Result<Done, NtStatus> {
    Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)))
}

/// `bytes` at `output`, and `count` at `ret` if given.
fn out(
    output: GuestPtr<u8>,
    output_length: u32,
    bytes: Vec<u8>,
    ret: Option<(GuestPtr<u32>, u32)>,
) -> Result<NtReply, NtStatus> {
    if bytes.len() > output_length as usize {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let mut outputs = Vec::new();
    if !bytes.is_empty() {
        outputs.push(Output::new(output.addr(), bytes));
    }
    if let Some((p, v)) = ret {
        outputs.push(Output::u32(p, v));
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

fn socket_of(b: &NtLayer, h: Handle) -> Result<Arc<Socket>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match &b.handles.get(h)?.object {
        Object::Socket(s) => Ok(s.clone()),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// The record at the start of `input`.
fn record<T: Plain>(input: &[u8]) -> Result<T, NtStatus> {
    T::read_from(input).ok_or(NtStatus::INVALID_PARAMETER)
}

fn addr_in(input: &[u8], at: usize, s: &Socket) -> Result<Addr, NtStatus> {
    let a = Addr::decode(input.get(at..).unwrap_or(&[])).ok_or(NtStatus::INVALID_PARAMETER)?;
    if a.family != s.family {
        return Err(wsa(we::WSAEAFNOSUPPORT));
    }
    Ok(a)
}

fn deadline(ms: u32) -> Option<Instant> {
    (ms != 0).then(|| Instant::now() + Duration::from_millis(u64::from(ms)))
}

/// One `MinwineSocket` request, under the NT-layer lock. `input` is owned
/// so that a send's bytes move to its [`Wait`] without a copy.
#[allow(clippy::too_many_arguments)]
pub(crate) fn request(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    operation: u32,
    input: Vec<u8>,
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<Done, NtStatus> {
    let waits = |b: &NtLayer| WaitCtx { engine: b.engine.clone(), executor: b.executor.clone(), owner: ctx.tid };
    match operation {
        op::CREATE => {
            let c = ns::Create::decode(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let fd = sys::ip::open(c.family, c.kind, c.protocol).map_err(host)?;
            let s = Arc::new(Socket::new(&b.engine, fd, c.family, c.kind, c.protocol));
            let inherit = c.flags & ns::create_flags::INHERIT != 0;
            let handle = b.handles.insert_entry(Entry {
                object: Object::Socket(s),
                access: Access(SOCKET_ACCESS),
                inherit,
                protect: false,
            })?;
            return Ok(Done::Reply(out(output, output_length, handle.0.to_le_bytes().to_vec(), None)?));
        }
        op::RESOLVE | op::NAME_INFO | op::INTERFACES => {
            if h.0 != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            return Ok(Done::Block(Wait {
                ctx: waits(b),
                kind: WaitKind::Host { operation, input },
                output,
                output_length,
                return_length,
            }));
        }
        op::POLL => return poll(b, &input, output, output_length, waits(b)),
        _ => {}
    }
    let s = socket_of(b, h)?;
    match operation {
        op::CLOSE => {
            b.close(h)?;
            let st = lock(&s.st);
            if !st.closed || st.live == 0 {
                return ok();
            }
            drop(st);
            Ok(Done::Block(Wait { ctx: waits(b), kind: WaitKind::Close(s), output, output_length, return_length }))
        }
        op::BIND => {
            let a = addr_in(&input, 0, &s)?;
            sys::ip::bind(s.fd.as_fd(), &a).map_err(host)?;
            lock(&s.st).bound = true;
            ok()
        }
        op::LISTEN => {
            if s.kind != kind::STREAM {
                return Err(wsa(we::WSAEOPNOTSUPP));
            }
            let backlog = record::<i32>(&input)?;
            let mut st = lock(&s.st);
            if !st.bound {
                return Err(wsa(we::WSAEINVAL));
            }
            if matches!(st.phase, Phase::Connected | Phase::Connecting) {
                return Err(wsa(we::WSAEISCONN));
            }
            sys::ip::listen(s.fd.as_fd(), backlog.clamp(1, 4096)).map_err(host)?;
            st.phase = Phase::Listening;
            drop(st);
            arm(&s);
            ok()
        }
        op::ACCEPT => {
            let (nonblocking, timeout, selected) = {
                let st = lock(&s.st);
                if st.phase != Phase::Listening {
                    return Err(wsa(we::WSAEINVAL));
                }
                (st.nonblocking, st.rcvtimeo, st.select.is_some())
            };
            Ok(Done::Block(Wait {
                ctx: waits(b),
                kind: WaitKind::Accept(AcceptOp { sock: s, nonblocking, selected, deadline: deadline(timeout) }),
                output,
                output_length,
                return_length,
            }))
        }
        op::CONNECT => {
            let a = addr_in(&input, 0, &s)?;
            Ok(Done::Block(Wait {
                ctx: waits(b),
                kind: WaitKind::Connect(ConnectOp { sock: s, addr: a, deadline: None }),
                output,
                output_length,
                return_length,
            }))
        }
        op::SHUTDOWN => {
            let how: u32 = record(&input)?;
            if how == ns::SHUT_ABORT {
                let mut st = lock(&s.st);
                if st.phase != Phase::Connected {
                    return Err(wsa(we::WSAENOTCONN));
                }
                st.aborted = true;
                sys::ip::abort(s.fd.as_fd()).map_err(host)?;
                return ok();
            }
            let mut st = lock(&s.st);
            if how == ns::SHUT_RECV {
                sys::ip::shutdown(s.fd.as_fd(), how).map_err(host)?;
            } else if overlapped::shut_behind(&mut st, ns::SHUT_SEND) {
                st.shut_send = true;
                if how != ns::SHUT_SEND {
                    sys::ip::shutdown(s.fd.as_fd(), ns::SHUT_RECV).map_err(host)?;
                }
            } else {
                sys::ip::shutdown(s.fd.as_fd(), how).map_err(host)?;
                st.shut_send = true;
            }
            ok()
        }
        op::SEND => {
            let hdr = ns::SendHeader::decode(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            if let Some(a) = &hdr.to
                && a.family != s.family
            {
                return Err(wsa(we::WSAEAFNOSUPPORT));
            }
            let (nonblocking, timeout) = {
                let mut st = lock(&s.st);
                if st.shut_send && !st.aborted {
                    return Err(wsa(we::WSAESHUTDOWN));
                }
                if st.nonblocking && overlapped::busy(&st, Lane::Send) {
                    if let Some(sel) = st.select.as_mut() {
                        sel.record.send_blocked();
                    }
                    drop(st);
                    arm(&s);
                    return Err(wsa(we::WSAEWOULDBLOCK));
                }
                (st.nonblocking, st.sndtimeo)
            };
            // The bytes after the header, moved rather than copied.
            let w = SendOp {
                turn: Turn::behind(b, &s, Lane::Send),
                sock: s,
                flags: hdr.flags,
                to: hdr.to,
                data: input,
                at: ns::SendHeader::SIZE,
                sent: 0,
                nonblocking,
                deadline: deadline(timeout),
            };
            Ok(Done::Block(Wait { ctx: waits(b), kind: WaitKind::Send(w), output, output_length, return_length }))
        }
        op::RECV => {
            let hdr = ns::RecvHeader::decode(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let len = hdr.len.min(output_length);
            let lane = if hdr.flags & ns::msg::OOB != 0 { Lane::Urgent } else { Lane::Receive };
            let (nonblocking, timeout, selected) = {
                let st = lock(&s.st);
                if s.kind == kind::STREAM && st.phase != Phase::Connected {
                    return Err(wsa(we::WSAENOTCONN));
                }
                if st.nonblocking && overlapped::busy(&st, lane) {
                    return Err(wsa(we::WSAEWOULDBLOCK));
                }
                (st.nonblocking, st.rcvtimeo, st.select.is_some())
            };
            let w = RecvOp {
                turn: Turn::behind(b, &s, lane),
                sock: s,
                flags: hdr.flags,
                len,
                addr_out: hdr.addr_out,
                have: Vec::new(),
                nonblocking,
                selected,
                deadline: deadline(timeout),
            };
            Ok(Done::Block(Wait { ctx: waits(b), kind: WaitKind::Recv(w), output, output_length, return_length }))
        }
        op::NAME => {
            let a = match record::<u32>(&input)? {
                0 => {
                    if !lock(&s.st).bound {
                        return Err(wsa(we::WSAEINVAL));
                    }
                    sys::ip::local_name(s.fd.as_fd()).map_err(host)?
                }
                _ => sys::ip::peer_name(s.fd.as_fd()).map_err(host)?,
            };
            Ok(Done::Reply(out(output, output_length, a.encode().to_vec(), None)?))
        }
        op::SET_OPTION => {
            let h: ns::OptionHeader = record(&input)?;
            if h.option == opt::UPDATE_ACCEPT_CONTEXT {
                let l = socket_of(b, Handle(record(&input[<ns::OptionHeader as Plain>::SIZE..])?))?;
                if lock(&s.st).phase != Phase::Connected {
                    return Err(wsa(we::WSAENOTCONN));
                }
                if Arc::ptr_eq(&l, &s) {
                    return Err(wsa(we::WSAEINVAL));
                }
                inherit_from(&s, &l);
                arm(&s);
                return ok();
            }
            set_option(&s, h.option, &input[<ns::OptionHeader as Plain>::SIZE..])?;
            ok()
        }
        op::GET_OPTION => {
            let v = get_option(&s, record::<ns::OptionHeader>(&input)?.option)?;
            Ok(Done::Reply(out(output, output_length, v, None)?))
        }
        op::IOCTL => {
            let ns::IoctlRequest { command: cmd, argument: arg } = record(&input)?;
            let v = match cmd {
                ns::ioctl::NONBLOCK => {
                    let mut st = lock(&s.st);
                    if arg == 0 && st.select.as_ref().is_some_and(|sel| sel.record.mask() != 0) {
                        return Err(wsa(we::WSAEINVAL));
                    }
                    st.nonblocking = arg != 0;
                    0
                }
                ns::ioctl::NREAD => {
                    if lock(&s.st).phase == Phase::Listening {
                        0
                    } else {
                        u32::try_from(sys::ip::nread(s.fd.as_fd()).map_err(host)?).unwrap_or(u32::MAX)
                    }
                }
                ns::ioctl::ATMARK => u32::from(sys::ip::at_mark(s.fd.as_fd()).map_err(host)?),
                _ => return Err(wsa(we::WSAEINVAL)),
            };
            Ok(Done::Reply(out(output, output_length, v.to_le_bytes().to_vec(), None)?))
        }
        op::EVENT_SELECT => {
            let ns::EventSelect { event, mask } = record(&input)?;
            let event = if mask == 0 && event == 0 { None } else { Some(event_of(b, Handle(event))?) };
            let mut st = lock(&s.st);
            match event {
                None => st.select = None,
                Some(ev) => {
                    st.nonblocking = true;
                    let mut record = Record::default();
                    record.select(mask);
                    let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
                    st.select =
                        Some(Selection { event: ev, record, armed: 0, executor: b.executor.clone(), generation });
                }
            }
            drop(st);
            arm(&s);
            ok()
        }
        op::ENUM_EVENTS => {
            let event = u64::read_from(&input).unwrap_or(0);
            let event = if event == 0 { None } else { Some(event_of(b, Handle(event))?) };
            let (events, errors) = {
                let mut st = lock(&s.st);
                // A connect that settled since the last poll posts first.
                settle(&s, &mut st, None);
                st.select.as_mut().map(|sel| sel.record.take()).unwrap_or((0, [0; 10]))
            };
            if let Some(ev) = event {
                let _ = b.engine.reset_event(&ev);
            }
            let mut v = vec![0; ns::NETWORK_EVENTS_SIZE];
            ns::NetworkEvents { events, errors }.write_to(&mut v);
            Ok(Done::Reply(out(output, output_length, v, None)?))
        }
        op::INFO => {
            let st = lock(&s.st);
            let mut flags = 0;
            if st.nonblocking {
                flags |= ns::info_flags::NONBLOCKING;
            }
            if st.phase == Phase::Listening {
                flags |= ns::info_flags::LISTENING;
            }
            if b.handles.get(h)?.inherit {
                flags |= ns::info_flags::INHERIT;
            }
            let info = ns::Info { family: s.family, kind: s.kind, protocol: s.protocol, flags };
            Ok(Done::Reply(out(output, output_length, info.encode().to_vec(), None)?))
        }
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

fn libc_eagain() -> i32 {
    we::errno::EAGAIN
}

fn libc_einprogress() -> i32 {
    we::errno::EINPROGRESS
}

/// An event handle's engine object, for `WSAEventSelect` and
/// `WSAEnumNetworkEvents`: anything else is `WSAEINVAL`.
fn event_of(b: &NtLayer, h: Handle) -> Result<SyncObject, NtStatus> {
    match b.handles.get(h).map(|e| &e.object) {
        Ok(Object::Sync(sh)) if sh.kind == nt_abi::SyncKind::Event => Ok(sh.obj.clone()),
        _ => Err(wsa(we::WSAEINVAL)),
    }
}

/// An accepted connection's handle: the listening socket's properties,
/// its blocking mode and event selection included (Learn: "the same
/// properties as socket s").
fn insert_accepted(
    b: &mut NtLayer,
    l: &Arc<Socket>,
    fd: OwnedFd,
    peer: Addr,
    output: GuestPtr<u8>,
    output_length: u32,
) -> Result<NtReply, NtStatus> {
    let s = Arc::new(Socket::new(&b.engine, fd, l.family, l.kind, l.protocol));
    {
        let mut st = lock(&s.st);
        st.connected();
        st.bound = true;
    }
    inherit_from(&s, l);
    let inherit = true;
    let handle = b.handles.insert_entry(Entry {
        object: Object::Socket(s.clone()),
        access: Access(SOCKET_ACCESS),
        inherit,
        protect: false,
    })?;
    arm(&s);
    let mut v = handle.0.to_le_bytes().to_vec();
    v.extend_from_slice(&peer.encode());
    out(output, output_length, v, None)
}

/// Give the connection `s` the properties of `l`, the socket it came to.
fn inherit_from(s: &Arc<Socket>, l: &Arc<Socket>) {
    let (nonblocking, rcvtimeo, sndtimeo, sel) = {
        let st = lock(&l.st);
        (
            st.nonblocking,
            st.rcvtimeo,
            st.sndtimeo,
            st.select.as_ref().map(|x| (x.event.clone(), x.record.mask(), x.executor.clone())),
        )
    };
    {
        let mut st = lock(&s.st);
        st.nonblocking = nonblocking;
        st.rcvtimeo = rcvtimeo;
        st.sndtimeo = sndtimeo;
        if let Some((event, mask, executor)) = sel {
            let mut record = Record::default();
            record.select(mask);
            st.select = Some(Selection {
                event,
                record,
                armed: 0,
                executor,
                generation: GENERATION.fetch_add(1, Ordering::Relaxed),
            });
        }
    }
}

fn set_option(s: &Arc<Socket>, o: u32, v: &[u8]) -> Result<(), NtStatus> {
    let word = || record::<u32>(v);
    let fd = s.fd.as_fd();
    match o {
        opt::RCVTIMEO => lock(&s.st).rcvtimeo = word()?,
        opt::SNDTIMEO => lock(&s.st).sndtimeo = word()?,
        opt::EXCLUSIVEADDRUSE => lock(&s.st).exclusive = word()? != 0,
        opt::LINGER => {
            let mut st = lock(&s.st);
            let ns::LingerValue { on, seconds: secs } = record(v)?;
            let on = on != 0;
            let seconds = if secs == u32::MAX { st.linger_seconds } else { secs.min(u32::from(u16::MAX)) as u16 };
            sys::ip::set_linger(fd, ns::Linger { on, seconds }).map_err(host)?;
            st.linger_on = on;
            st.linger_seconds = seconds;
        }
        opt::IP_ADD_MEMBERSHIP
        | opt::IP_DROP_MEMBERSHIP
        | opt::IP_MULTICAST_IF
        | opt::IPV6_ADD_MEMBERSHIP
        | opt::IPV6_DROP_MEMBERSHIP => {
            sys::ip::set_option_bytes(fd, o, v).map_err(host)?;
        }
        opt::ERROR | opt::TYPE | opt::ACCEPTCONN | opt::CONNECT_TIME => return Err(wsa(we::WSAENOPROTOOPT)),
        _ => {
            let v = word()? as i32;
            sys::ip::set_option_int(fd, o, v).map_err(host)?;
            let mut st = lock(&s.st);
            st.set.retain(|x| x.0 != o);
            st.set.push((o, v));
        }
    }
    Ok(())
}

fn get_option(s: &Arc<Socket>, o: u32) -> Result<Vec<u8>, NtStatus> {
    let fd = s.fd.as_fd();
    let v: u32 = match o {
        opt::RCVTIMEO => lock(&s.st).rcvtimeo,
        opt::SNDTIMEO => lock(&s.st).sndtimeo,
        opt::EXCLUSIVEADDRUSE => u32::from(lock(&s.st).exclusive),
        opt::ACCEPTCONN => u32::from(lock(&s.st).phase == Phase::Listening),
        opt::TYPE => s.kind,
        opt::CONNECT_TIME => {
            lock(&s.st).since.map_or(u32::MAX, |t| u32::try_from(t.elapsed().as_secs()).unwrap_or(u32::MAX - 1))
        }
        opt::LINGER => {
            let st = lock(&s.st);
            let mut b = vec![0; <ns::LingerValue as Plain>::SIZE];
            ns::LingerValue { on: u32::from(st.linger_on), seconds: u32::from(st.linger_seconds) }.write_to(&mut b);
            return Ok(b);
        }
        opt::ERROR => {
            let mut st = lock(&s.st);
            settle(s, &mut st, None);
            match st.connect_error.take() {
                Some(e) => e,
                None => match sys::ip::take_error(fd).map_err(host)? {
                    0 => 0,
                    e => we::from_errno(e),
                },
            }
        }
        opt::IP_MULTICAST_IF => return Ok(sys::ip::get_in_addr(fd).map_err(host)?.to_vec()),
        opt::IP_ADD_MEMBERSHIP | opt::IP_DROP_MEMBERSHIP | opt::IPV6_ADD_MEMBERSHIP | opt::IPV6_DROP_MEMBERSHIP => {
            return Err(wsa(we::WSAENOPROTOOPT));
        }
        _ => sys::ip::get_option_int(fd, o).map_err(host)? as u32,
    };
    Ok(v.to_le_bytes().to_vec())
}

/// A connect in progress that the host has finished (`raw`, a poll's
/// [`ready`] bits; `None` to look now): the socket becomes connected, or
/// failed with its error kept for `SO_ERROR`, and an event selection posts
/// `FD_CONNECT`. Returns the failure's error.
fn settle(s: &Socket, st: &mut State, raw: Option<u32>) -> Option<u32> {
    if st.phase != Phase::Connecting || st.connecting {
        return None;
    }
    let raw = match raw {
        Some(r) => r,
        None => sys::ip::poll_now(&[(s.fd.as_fd(), ready::WRITE)]).ok()?.first().copied().unwrap_or(0),
    };
    if raw & ready::ERR != 0 {
        let e = match sys::ip::take_error(s.fd.as_fd()) {
            Ok(0) => we::WSAECONNREFUSED,
            Ok(e) => we::from_errno(e),
            Err(e) => we::from_errno(e),
        };
        st.phase = Phase::Idle;
        st.failed = true;
        st.connect_error = Some(e);
        st.stale = true;
        post_connected(s, st, e);
        return Some(e);
    }
    if raw & (ready::WRITE | ready::HUP) != 0 {
        st.connected();
        post_connected(s, st, 0);
    }
    None
}

/// `FD_CONNECT` with `err`, if selected.
fn post_connected(s: &Socket, st: &mut State, err: u32) {
    if let Some(sel) = st.select.as_mut()
        && sel.record.post(ns::fd::CONNECT, err)
    {
        let _ = s.engine.set_event(&sel.event);
    }
}

/// Arm the event selection's poll for the interest it lacks (D749 item
/// 7): the sink records what the host reports, sets the event, and arms
/// again.
fn arm(s: &Arc<Socket>) {
    let mut st = lock(&s.st);
    let phase = st.phase;
    if st.connecting {
        return;
    }
    let Some(sel) = st.select.as_mut() else { return };
    let Some(exec) = sel.executor.clone() else { return };
    let want = sel.record.interest(phase) & !sel.armed;
    if want == 0 {
        return;
    }
    let generation = sel.generation;
    let weak = Arc::downgrade(s);
    let sink: Box<dyn FnOnce(i32) + Send> = Box::new(move |r: i32| {
        if let Some(s) = weak.upgrade() {
            fired(&s, generation, want, r);
        }
    });
    let holder: sys::uring::Holder = s.fd.clone();
    if exec.poll_once(holder, sys::ip::host_events(want), sink).is_ok() {
        sel.armed |= want;
    }
}

/// An event selection's poll fired with `r` (`revents`, or `-errno`).
fn fired(s: &Arc<Socket>, generation: u64, want: u32, r: i32) {
    {
        let mut st = lock(&s.st);
        match st.select.as_mut() {
            Some(sel) if sel.generation == generation => sel.armed &= !want,
            _ => return,
        }
        if r < 0 {
            return;
        }
        let raw = sys::ip::ready_bits(r as u32);
        let phase = st.phase;
        if phase == Phase::Connecting {
            settle(s, &mut st, Some(raw));
        } else {
            let mut posted = false;
            let readable = raw & (ready::READ | ready::HUP | ready::ERR) != 0 && want & ready::READ != 0;
            if readable {
                let peek = match phase {
                    Phase::Listening | Phase::Datagram => Peek::Data,
                    _ => match sys::ip::peek(s.fd.as_fd()) {
                        Ok(0) => Peek::End,
                        Ok(_) => Peek::Data,
                        Err(e) if e == libc_eagain() => Peek::Nothing,
                        Err(e) => Peek::Failed(we::from_errno(e)),
                    },
                };
                if let Some(sel) = st.select.as_mut() {
                    posted |= sel.record.readable(phase, peek);
                }
            }
            if let Some(sel) = st.select.as_mut() {
                if raw & ready::OOB != 0 && want & ready::OOB != 0 {
                    posted |= sel.record.post(ns::fd::OOB, 0);
                }
                if raw & ready::WRITE != 0 && want & ready::WRITE != 0 {
                    posted |= sel.record.post(ns::fd::WRITE, 0);
                }
                if posted {
                    let _ = s.engine.set_event(&sel.event);
                }
            }
        }
    }
    arm(s);
}

/// The readiness `select` and `WSAPoll` report for `s` (`interest`
/// asked), from the host's `raw` bits and its state (D749 item 5).
fn readiness(s: &Socket, interest: u32, raw: u32) -> u32 {
    let mut st = lock(&s.st);
    if st.closed {
        return ready::CLOSED;
    }
    settle(s, &mut st, Some(raw));
    let mut r = raw & (ready::ERR | ready::HUP);
    match st.phase {
        Phase::Connecting => r &= !(ready::ERR | ready::HUP),
        Phase::Idle if s.kind == kind::STREAM => {
            r = if st.failed { ready::CONNECT_FAILED } else { 0 };
        }
        Phase::Listening => r |= raw & ready::READ & interest,
        _ => {
            if raw & (ready::READ | ready::HUP | ready::ERR) != 0 {
                r |= ready::READ & interest;
            }
            r |= raw & (ready::WRITE | ready::OOB) & interest;
        }
    }
    r
}

/// `select` and `WSAPoll` (D749 items 5 and 6): the sockets found under
/// the lock, their readiness checked and waited for off it.
fn poll(b: &NtLayer, input: &[u8], output: GuestPtr<u8>, output_length: u32, ctx: WaitCtx) -> Result<Done, NtStatus> {
    let hdr = ns::PollHeader::decode(input).ok_or(NtStatus::INVALID_PARAMETER)?;
    let n = hdr.count as usize;
    if n == 0 || input.len() < ns::PollHeader::SIZE + n * ns::PollEntry::SIZE || output_length < hdr.count * 4 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut entries = Vec::with_capacity(n);
    for i in 0..n {
        let e = ns::PollEntry::decode(&input[ns::PollHeader::SIZE + i * ns::PollEntry::SIZE..])
            .ok_or(NtStatus::INVALID_PARAMETER)?;
        let s = match b.handles.get(Handle(e.handle)).map(|x| &x.object) {
            Ok(Object::Socket(s)) if !Handle(e.handle).is_pseudo() => Some(s.clone()),
            _ => None,
        };
        entries.push((s, e.events));
    }
    let deadline = (hdr.timeout_us >= 0).then(|| Instant::now() + Duration::from_micros(hdr.timeout_us as u64));
    let w = PollWait { entries, deadline, immediate: hdr.timeout_us == 0 };
    Ok(Done::Block(Wait { ctx, kind: WaitKind::Poll(w), output, output_length, return_length: None }))
}

/// What a wait needs from the NT layer, taken under its lock.
#[derive(Debug)]
pub(crate) struct WaitCtx {
    engine: Engine,
    executor: Option<Arc<dyn Executor>>,
    owner: u32,
}

/// Why a wait for readiness ended without it.
enum Ended {
    Error(u32),
    Cancelled,
}

impl WaitCtx {
    /// Wait until any of `targets` (`(socket, interest)`) may be ready,
    /// the deadline passes (`Err(WSAETIMEDOUT)`), one of them is closed
    /// (`Ok` for a [`Waits::Look`]), the call is cancelled, or the owner is.
    /// With a `turn` it waits for that instead of readiness.
    fn wait(
        &self,
        targets: &[(&Arc<Socket>, u32)],
        deadline: Option<Instant>,
        of: Waits,
        turn: Option<&Turn>,
    ) -> Result<(), Ended> {
        let src = self.engine.ready_source();
        for (s, _) in targets {
            let mut st = lock(&s.st);
            if st.closed {
                return if of == Waits::Look { Ok(()) } else { Err(Ended::Error(we::WSAEINTR)) };
            }
            if turn.is_some_and(|t| t.has_come(&st)) {
                return Ok(());
            }
            st.waiters.push(Waiter { source: src.clone(), of, cancelled: false });
        }
        let mut keys = Vec::new();
        let mut fallback = self.executor.is_none();
        if let Some(exec) = self.executor.as_ref().filter(|_| turn.is_none()) {
            for (s, interest) in targets {
                let notify = src.clone();
                let sink: Box<dyn FnOnce(i32) + Send> = Box::new(move |_| {
                    notify.notify();
                });
                let holder: sys::uring::Holder = s.fd.clone();
                match exec.poll_once(holder, sys::ip::host_events(*interest), sink) {
                    Ok(k) => keys.push(k),
                    Err(_) => fallback = true,
                }
            }
        }
        let mut timeout = match deadline {
            Some(d) => Timeout::Relative(d.saturating_duration_since(Instant::now())),
            None => Timeout::Infinite,
        };
        if fallback {
            timeout = match timeout {
                Timeout::Relative(d) => Timeout::Relative(d.min(FALLBACK_POLL)),
                _ => Timeout::Relative(FALLBACK_POLL),
            };
        }
        let r = self.engine.wait_with(WaitSpec {
            objs: &[src.object()],
            all: false,
            owner: self.owner,
            timeout,
            alertable: false,
            signal: None,
        });
        if let Some(exec) = &self.executor {
            for k in keys {
                exec.remove_poll(k);
            }
        }
        let mut interrupted = false;
        for (s, _) in targets {
            let mut st = lock(&s.st);
            interrupted |= st.closed && of != Waits::Look;
            st.waiters.retain(|w| {
                let own = w.source.generation() == src.generation();
                interrupted |= own && w.cancelled;
                !own
            });
        }
        match r {
            Err(SyncError::Cancelled) => Err(Ended::Cancelled),
            _ if interrupted => Err(Ended::Error(we::WSAEINTR)),
            Err(SyncError::Timeout) if deadline.is_some_and(|d| Instant::now() >= d) => {
                Err(Ended::Error(we::WSAETIMEDOUT))
            }
            _ => Ok(()),
        }
    }

    /// Wait for the overlapped calls before this one.
    fn take_turn(&self, turn: Option<&Turn>, deadline: Option<Instant>, of: Waits) -> Result<(), Ended> {
        let Some(t) = turn else { return Ok(()) };
        while !t.has_come(&lock(&t.sock().st)) {
            self.wait(&[(t.sock(), 0)], deadline, of, turn)?;
        }
        Ok(())
    }
}

/// A blocking call's wait, run by the gateway without the NT-layer lock.
#[derive(Debug)]
pub struct Wait {
    ctx: WaitCtx,
    kind: WaitKind,
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
}

#[derive(Debug)]
enum WaitKind {
    Accept(AcceptOp),
    Connect(ConnectOp),
    Send(SendOp),
    Recv(RecvOp),
    Poll(PollWait),
    /// `closesocket`, for the overlapped calls it ends.
    Close(Arc<Socket>),
    /// The resolver or the interface list: host calls that may block.
    Host {
        operation: u32,
        input: Vec<u8>,
    },
}

/// A step of a blocking call.
enum Step<T> {
    Done(Result<T, NtStatus>),
    Wait,
}

/// Whether the socket's last handle closed while its call was on the way
/// here: the call ends with `WSAEINTR`, as a wait it was in would.
fn gone(s: &Socket) -> bool {
    lock(&s.st).closed
}

/// A `recv` or an `accept` ended: its event is enabled again and posted if
/// there is more. Only after the host call (D1203): what that call takes is
/// not news, and must not post.
fn again(s: &Arc<Socket>, enable: impl FnOnce(&mut Record)) {
    if let Some(sel) = lock(&s.st).select.as_mut() {
        enable(&mut sel.record);
    }
    arm(s);
}

#[derive(Debug)]
struct AcceptOp {
    sock: Arc<Socket>,
    nonblocking: bool,
    /// The socket has an event selection, to enable again (`again`).
    selected: bool,
    deadline: Option<Instant>,
}

impl AcceptOp {
    fn attempt(&self) -> Step<(OwnedFd, Addr)> {
        match sys::ip::accept(self.sock.fd.as_fd()) {
            Ok(a) => Step::Done(Ok(a)),
            Err(e) if e == libc_eagain() && !self.nonblocking => Step::Wait,
            Err(e) => Step::Done(Err(host(e))),
        }
    }
}

#[derive(Debug)]
struct ConnectOp {
    sock: Arc<Socket>,
    addr: Addr,
    /// From `SO_SNDTIMEO` when the connect starts.
    deadline: Option<Instant>,
}

impl ConnectOp {
    /// The state checks and the host connect, under the socket's own lock
    /// so that two connects cannot both start.
    fn start(&mut self) -> Step<()> {
        let s = &self.sock;
        let mut st = lock(&s.st);
        match st.phase {
            Phase::Connected => return Step::Done(Err(wsa(we::WSAEISCONN))),
            Phase::Connecting => {
                return Step::Done(Err(wsa(if st.nonblocking { we::WSAEALREADY } else { we::WSAEINVAL })));
            }
            Phase::Listening => return Step::Done(Err(wsa(we::WSAEINVAL))),
            Phase::Idle | Phase::Datagram => {}
        }
        st.failed = false;
        st.connect_error = None;
        if let Some(sel) = st.select.as_mut() {
            sel.record.connecting();
        }
        // Only the answer that is owed is passed over, once: another error,
        // or this one without a failed attempt before, is this connect's. The
        // host descriptor never blocks, so neither call waits.
        let owed = std::mem::take(&mut st.stale);
        let mut r = sys::ip::connect(s.fd.as_fd(), &self.addr);
        if owed && r.as_ref().is_err_and(|e| *e == we::errno::ECONNABORTED) {
            r = sys::ip::connect(s.fd.as_fd(), &self.addr);
        }
        match r {
            Ok(()) => {
                st.bound = true;
                if st.phase == Phase::Idle {
                    st.connected();
                    post_connected(s, &mut st, 0);
                }
                drop(st);
                arm(s);
                Step::Done(Ok(()))
            }
            Err(e) if e == libc_einprogress() => {
                st.bound = true;
                st.phase = Phase::Connecting;
                let (nonblocking, timeout) = (st.nonblocking, st.sndtimeo);
                drop(st);
                arm(s);
                if nonblocking {
                    return Step::Done(Err(wsa(we::WSAEWOULDBLOCK)));
                }
                self.deadline = deadline(timeout);
                Step::Wait
            }
            Err(e) => Step::Done(Err(host(e))),
        }
    }

    /// After a wait: connected, failed, or still in progress. A blocking
    /// connect reports its error itself. One that another thread's
    /// `select` settled first takes the error it kept (refused if
    /// `SO_ERROR` already read it, inferred) instead of polling a failed
    /// socket forever.
    fn settled(&self) -> Step<()> {
        let mut st = lock(&self.sock.st);
        if let Some(e) = settle(&self.sock, &mut st, None) {
            st.connect_error = None;
            st.failed = false;
            return Step::Done(Err(wsa(e)));
        }
        match st.phase {
            Phase::Connecting => Step::Wait,
            Phase::Connected => {
                drop(st);
                arm(&self.sock);
                Step::Done(Ok(()))
            }
            _ => {
                let e = st.connect_error.take().unwrap_or(we::WSAECONNREFUSED);
                st.failed = false;
                Step::Done(Err(wsa(e)))
            }
        }
    }
}

#[derive(Debug)]
struct SendOp {
    /// Its place behind overlapped sends.
    turn: Option<Turn>,
    sock: Arc<Socket>,
    flags: u32,
    to: Option<Addr>,
    /// The request's input: its bytes start at `at`.
    data: Vec<u8>,
    at: usize,
    sent: usize,
    nonblocking: bool,
    deadline: Option<Instant>,
}

impl SendOp {
    /// Send what the host takes. A blocking socket sends everything before
    /// it answers.
    fn attempt(&mut self) -> Step<u32> {
        let nonblocking = self.nonblocking;
        let total = self.data.len() - self.at;
        loop {
            let rest = &self.data[self.at + self.sent..];
            match sys::ip::send(self.sock.fd.as_fd(), rest, self.flags, self.to.as_ref()) {
                Ok(n) => {
                    self.sent += n;
                    if self.sent >= total || nonblocking || self.sock.kind == kind::DGRAM {
                        return Step::Done(Ok(self.sent as u32));
                    }
                }
                Err(e) if e == libc_eagain() => {
                    if let Some(sel) = lock(&self.sock.st).select.as_mut() {
                        sel.record.send_blocked();
                    }
                    arm(&self.sock);
                    if nonblocking {
                        return Step::Done(if self.sent > 0 {
                            Ok(self.sent as u32)
                        } else {
                            Err(wsa(we::WSAEWOULDBLOCK))
                        });
                    }
                    return Step::Wait;
                }
                Err(e) if e == we::errno::EDESTADDRREQ && self.to.is_none() => {
                    return Step::Done(Err(wsa(we::WSAENOTCONN)));
                }
                Err(e) => {
                    let st = lock(&self.sock.st);
                    let shut = e == we::errno::EPIPE && st.shut_send && !st.aborted;
                    drop(st);
                    return Step::Done(Err(if shut { wsa(we::WSAESHUTDOWN) } else { self.sock.error(e) }));
                }
            }
        }
    }
}

#[derive(Debug)]
struct RecvOp {
    /// Its place behind overlapped receives.
    turn: Option<Turn>,
    sock: Arc<Socket>,
    flags: u32,
    len: u32,
    addr_out: u64,
    have: Vec<u8>,
    nonblocking: bool,
    /// As [`AcceptOp::selected`].
    selected: bool,
    deadline: Option<Instant>,
}

/// A receive's result.
struct Got {
    data: Vec<u8>,
    from: Option<(u64, Addr)>,
    /// A datagram that did not fit (`WSAEMSGSIZE`, the buffer still filled).
    truncated: bool,
}

impl Got {
    fn reply(self, output: GuestPtr<u8>, output_length: u32, ret: Option<GuestPtr<u32>>) -> Result<NtReply, NtStatus> {
        let n = self.data.len() as u32;
        let mut r = out(output, output_length, self.data, ret.map(|p| (p, n)))?;
        if let NtReply::Out { status, outputs } = &mut r {
            if let Some((at, a)) = self.from {
                outputs.push(Output::new(at, a.encode().to_vec()));
            }
            if self.truncated {
                *status = wsa(we::WSAEMSGSIZE);
            }
        }
        Ok(r)
    }
}

impl RecvOp {
    fn attempt(&mut self) -> Step<Got> {
        let nonblocking = self.nonblocking;
        let datagram = self.sock.kind == kind::DGRAM;
        let waitall =
            self.flags & ns::msg::WAITALL != 0 && !datagram && !nonblocking && self.flags & ns::msg::PEEK == 0;
        loop {
            let want = self.len as usize - self.have.len();
            let mut buf = vec![0u8; want];
            let flags = self.flags & (ns::msg::OOB | ns::msg::PEEK);
            match sys::ip::recv(self.sock.fd.as_fd(), &mut buf, flags, self.addr_out != 0, datagram) {
                Ok((n, full, from)) => {
                    buf.truncate(n);
                    self.have.extend_from_slice(&buf);
                    let end = n == 0 || want == 0;
                    if !waitall || end || self.have.len() >= self.len as usize {
                        let from = (self.addr_out != 0).then_some((self.addr_out, from));
                        let truncated = datagram && full > n;
                        return Step::Done(Ok(Got { data: std::mem::take(&mut self.have), from, truncated }));
                    }
                }
                Err(e) if e == libc_eagain() => {
                    if nonblocking {
                        return Step::Done(Err(wsa(we::WSAEWOULDBLOCK)));
                    }
                    return Step::Wait;
                }
                Err(e) => return Step::Done(Err(self.sock.error(e))),
            }
        }
    }
}

#[derive(Debug)]
struct PollWait {
    entries: Vec<(Option<Arc<Socket>>, u32)>,
    deadline: Option<Instant>,
    /// A zero timeout: answer after one check.
    immediate: bool,
}

impl PollWait {
    /// The answer if any entry is ready.
    fn check(&mut self) -> Option<Vec<u8>> {
        let live: Vec<_> = self.entries.iter().filter_map(|(s, i)| s.as_ref().map(|s| (s.fd.as_fd(), *i))).collect();
        let raw = sys::ip::poll_now(&live).unwrap_or_else(|_| vec![ready::ERR; live.len()]);
        let mut raw = raw.into_iter();
        let mut any = false;
        let mut v = Vec::with_capacity(self.entries.len() * 4);
        for (s, interest) in &self.entries {
            let r = match s {
                None => ready::NVAL,
                Some(s) => readiness(s, *interest, raw.next().unwrap_or(0)),
            };
            any |= r != 0;
            v.extend_from_slice(&r.to_le_bytes());
        }
        any.then_some(v)
    }
}

impl Wait {
    /// Run without the NT-layer lock.
    pub fn run(self) -> Unblocked {
        let Wait { ctx, kind, output, output_length, return_length } = self;
        let fail = |e: Ended| match e {
            Ended::Error(e) => Unblocked::Reply(NtReply::Status(wsa(e))),
            Ended::Cancelled => Unblocked::Cancelled,
        };
        let reply = |r: Result<NtReply, NtStatus>| Unblocked::Reply(r.unwrap_or_else(NtReply::Status));
        let interrupted = || Unblocked::Reply(NtReply::Status(wsa(we::WSAEINTR)));
        // Each call tries first and waits only when its host call would
        // block, then tries again.
        match kind {
            WaitKind::Accept(w) => {
                if gone(&w.sock) {
                    return interrupted();
                }
                loop {
                    let step = w.attempt();
                    if w.selected && matches!(step, Step::Done(_)) {
                        again(&w.sock, Record::accepted);
                    }
                    match step {
                        Step::Done(Ok((fd, peer))) => {
                            return Unblocked::Finish(crate::Finish::Accept(Accepted {
                                listener: w.sock,
                                fd,
                                peer,
                                output,
                                output_length,
                            }));
                        }
                        Step::Done(Err(e)) => return Unblocked::Reply(NtReply::Status(e)),
                        Step::Wait => {}
                    }
                    if let Err(e) = ctx.wait(&[(&w.sock, ready::READ)], w.deadline, Waits::Taking, None) {
                        return fail(e);
                    }
                }
            }
            WaitKind::Connect(mut w) => {
                if gone(&w.sock) {
                    return interrupted();
                }
                let mut step = w.start();
                loop {
                    if let Step::Done(r) = step {
                        return reply(r.map(|()| NtReply::Status(NtStatus::SUCCESS)));
                    }
                    if let Err(e) = ctx.wait(&[(&w.sock, ready::WRITE)], w.deadline, Waits::Giving, None) {
                        return fail(e);
                    }
                    step = w.settled();
                }
            }
            WaitKind::Send(mut w) => {
                if gone(&w.sock) {
                    return interrupted();
                }
                if let Err(e) = ctx.take_turn(w.turn.as_ref(), w.deadline, Waits::Giving) {
                    return fail(e);
                }
                loop {
                    if let Step::Done(r) = w.attempt() {
                        return reply(
                            r.and_then(|n| out(output, output_length, Vec::new(), return_length.map(|p| (p, n)))),
                        );
                    }
                    if let Err(e) = ctx.wait(&[(&w.sock, ready::WRITE)], w.deadline, Waits::Giving, None) {
                        return fail(e);
                    }
                }
            }
            WaitKind::Recv(mut w) => {
                if gone(&w.sock) {
                    return interrupted();
                }
                if let Err(e) = ctx.take_turn(w.turn.as_ref(), w.deadline, Waits::Taking) {
                    return fail(e);
                }
                let interest = if w.flags & ns::msg::OOB != 0 { ready::OOB } else { ready::READ };
                loop {
                    if let Step::Done(r) = w.attempt() {
                        if w.selected {
                            again(&w.sock, |rec| rec.received(w.flags & ns::msg::OOB != 0));
                        }
                        return reply(r.and_then(|g| g.reply(output, output_length, return_length)));
                    }
                    if let Err(e) = ctx.wait(&[(&w.sock, interest)], w.deadline, Waits::Taking, None) {
                        return fail(e);
                    }
                }
            }
            WaitKind::Poll(mut w) => loop {
                if let Some(v) = w.check() {
                    return reply(out(output, output_length, v, None));
                }
                let zeros = || reply(out(output, output_length, vec![0; w.entries.len() * 4], None));
                if w.immediate {
                    return zeros();
                }
                let targets: Vec<_> = w.entries.iter().filter_map(|(s, i)| s.as_ref().map(|s| (s, *i))).collect();
                match ctx.wait(&targets, w.deadline, Waits::Look, None) {
                    Err(Ended::Cancelled) => return Unblocked::Cancelled,
                    Err(Ended::Error(_)) => return zeros(),
                    Ok(()) => {}
                }
            },
            WaitKind::Close(s) => {
                overlapped::wait_closed(&s);
                Unblocked::Reply(NtReply::Status(NtStatus::SUCCESS))
            }
            WaitKind::Host { operation, input } => {
                reply(host_call(operation, &input, output, output_length, return_length))
            }
        }
    }
}

/// An accepted connection, inserted under the NT-layer lock.
#[derive(Debug)]
pub struct Accepted {
    listener: Arc<Socket>,
    fd: OwnedFd,
    peer: Addr,
    output: GuestPtr<u8>,
    output_length: u32,
}

/// [`crate::Finish::Accept`] under the lock.
pub(crate) fn finish_accept(b: &mut NtLayer, a: Accepted) -> NtReply {
    if lock(&a.listener.st).closed {
        return NtReply::Status(wsa(we::WSAEINTR));
    }
    insert_accepted(b, &a.listener, a.fd, a.peer, a.output, a.output_length).unwrap_or_else(NtReply::Status)
}

/// A NUL-free string of `len` bytes at `at`, or `None` for [`ns::NO_STRING`].
fn string_in(input: &[u8], at: usize, len: u32) -> Result<(Option<String>, usize), NtStatus> {
    if len == ns::NO_STRING {
        return Ok((None, at));
    }
    let end = at.checked_add(len as usize).ok_or(NtStatus::INVALID_PARAMETER)?;
    let b = input.get(at..end).ok_or(NtStatus::INVALID_PARAMETER)?;
    let s = std::str::from_utf8(b).map_err(|_| wsa(we::WSAHOST_NOT_FOUND))?;
    Ok((Some(s.to_owned()), end))
}

/// The resolver and the interface list, off the lock.
fn host_call(
    operation: u32,
    input: &[u8],
    output: GuestPtr<u8>,
    output_length: u32,
    ret: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let v = match operation {
        op::RESOLVE => {
            let h = ns::ResolveHeader::decode(input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let (node, at) = string_in(input, ns::ResolveHeader::SIZE, h.node_len)?;
            let (service, _) = string_in(input, at, h.service_len)?;
            let ours = node.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(HOST_NAME));
            let resolved = if ours {
                // minwine's own name is the host's, then loopback.
                sys::resolver::node_name()
                    .and_then(|n| {
                        sys::resolver::getaddrinfo(Some(&n), service.as_deref(), h.flags, h.family, h.kind, h.protocol)
                            .ok()
                    })
                    .filter(|r| !r.entries.is_empty())
                    .map_or_else(|| loopback(service.as_deref(), &h), Ok)
                    .map(|mut r| {
                        if r.canonical.is_some() {
                            r.canonical = Some(HOST_NAME.to_owned());
                        }
                        r
                    })
            } else {
                sys::resolver::getaddrinfo(node.as_deref(), service.as_deref(), h.flags, h.family, h.kind, h.protocol)
            };
            let r = resolved.map_err(|e| wsa(we::from_eai(e)))?;
            let canon = r.canonical.unwrap_or_default();
            let mut v = vec![0; <ns::ResolvedHeader as Plain>::SIZE];
            ns::ResolvedHeader { count: r.entries.len() as u32, canon_len: canon.len() as u32 }.write_to(&mut v);
            v.extend_from_slice(canon.as_bytes());
            for (family, kind, protocol, addr) in r.entries {
                let mut e = [0; ns::RESOLVED_SIZE];
                ns::Resolved { family, kind, protocol, addr }.write_to(&mut e);
                v.extend_from_slice(&e);
            }
            v
        }
        op::NAME_INFO => {
            let r: ns::NameInfoRequest = record(input)?;
            let a = Addr::decode(&r.addr.encode()).ok_or(NtStatus::INVALID_PARAMETER)?;
            let (h, s) = sys::resolver::getnameinfo(&a, r.flags).map_err(|e| wsa(we::from_eai(e)))?;
            let mut v = vec![0; <ns::NameInfoLengths as Plain>::SIZE];
            ns::NameInfoLengths { host: h.len() as u32, service: s.len() as u32 }.write_to(&mut v);
            v.extend_from_slice(h.as_bytes());
            v.extend_from_slice(s.as_bytes());
            v
        }
        op::INTERFACES => {
            let list = sys::resolver::interfaces_v4().map_err(host)?;
            let mut v = (list.len() as u32).to_le_bytes().to_vec();
            for i in list {
                let mut r = [0; ns::INTERFACE_SIZE];
                ns::Interface { flags: i.flags, address: i.addr, broadcast: i.broadcast, netmask: i.netmask }
                    .write_to(&mut r);
                v.extend_from_slice(&r);
            }
            v
        }
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    if v.len() > output_length as usize {
        let n = v.len() as u32;
        return Ok(NtReply::Out {
            status: NtStatus::BUFFER_TOO_SMALL,
            outputs: ret.map(|p| vec![Output::u32(p, n)]).unwrap_or_default(),
        });
    }
    let n = v.len() as u32;
    out(output, output_length, v, ret.map(|p| (p, n)))
}

/// minwine's own name when the host's does not resolve: the loopback
/// addresses for the family asked.
fn loopback(service: Option<&str>, h: &ns::ResolveHeader) -> Result<sys::resolver::Resolved, i32> {
    let mut r = sys::resolver::Resolved::default();
    for (f, text) in [(family::V4, "127.0.0.1"), (family::V6, "::1")] {
        if h.family != family::UNSPEC && h.family != f {
            continue;
        }
        let flags = (h.flags & !ns::ai::CANONNAME) | ns::ai::NUMERICHOST;
        if let Ok(x) = sys::resolver::getaddrinfo(Some(text), service, flags, f, h.kind, h.protocol) {
            r.entries.extend(x.entries);
        }
    }
    if h.flags & ns::ai::CANONNAME != 0 {
        r.canonical = Some(HOST_NAME.to_owned());
    }
    if r.entries.is_empty() { Err(we::eai::NONAME) } else { Ok(r) }
}
