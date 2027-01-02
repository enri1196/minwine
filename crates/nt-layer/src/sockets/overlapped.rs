//! The overlapped calls of a socket (D1657): I/O requests like a file's, which
//! end through the one path of `pending` (the `IO_STATUS_BLOCK`, the event, the
//! APC or the completion packet) and are cancelled through it.
//!
//! [`prepare`] checks a call under the NT-layer lock and records its request.
//! What moves data is a [`SocketJob`], a list of [`Stage`]s that the executor
//! runs in the ring. A receive or a send with nothing before it is tried at
//! once, so that one that need not wait ends in its call.
//!
//! Calls of one direction of a socket run one after another: each of a socket's
//! [`Lanes`] gives the executor its first call only. A `recv`, a `send` or a
//! `shutdown` that comes behind waiting calls takes its place there too.

use super::*;
use crate::files::{self, Prepared};
use crate::pending::{self, Completion, IoResult, Mode, Operation, RequestId};
use nt_types::socket::{Part, Transfer, msg, transfer};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use sys::uring::{Cqe, Holder, Op, codes};
use winsock::overlapped::{Ended as Over, WSA_OPERATION_ABORTED};

/// The most that a receive of a stream takes when it is tried, and when it
/// waits: what is there when the first byte comes is little.
const TRIED: usize = 1 << 20;
const WAITED: usize = 64 << 10;
/// The longest datagram.
const DATAGRAM: usize = 64 << 10;
/// The most that one `TransmitFile` sends (Learn).
const MOST_SENT: u64 = 0x7FFF_FFFE;
/// What is read of a file at once.
const FILE_ROUND: u64 = 256 << 10;
/// The first and the longest pause before a connection that its peer has ended
/// is looked at again, in milliseconds.
const PAUSE: u64 = 1;
const LONGEST_PAUSE: u64 = 100;
/// How long a close waits for the calls that it ends.
const CLOSE_WAIT: Duration = Duration::from_secs(1);

/// The calls of a socket that wait for each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lane {
    Receive,
    /// Out-of-band data, which waits for other readiness.
    Urgent,
    Send,
}

pub(super) type Lanes = [VecDeque<Place>; 3];

/// A place in a lane.
#[derive(Debug)]
pub(super) enum Place {
    /// An overlapped call, with its job until its turn comes.
    Request(RequestId, Option<SocketJob>),
    /// A call that waits on its own thread, by its [`Turn`]'s number.
    Call(u64),
    /// A shutdown of the sending side.
    Shut(u32),
}

/// What an overlapped call is: its request and its job share it.
#[derive(Debug)]
pub struct Call {
    t: Transfer,
    parts: Vec<Part>,
    stream: bool,
    /// `AcceptEx`'s other socket.
    accept: Option<Arc<Socket>>,
    /// The staging it may need.
    pub(crate) room: usize,
    /// The program cancelled it.
    asked: AtomicBool,
    /// Some of what it sends has gone out.
    partly: AtomicBool,
    told: Mutex<Told>,
}

/// What the job learns, for the program.
#[derive(Debug, Default)]
struct Told {
    sender: Addr,
    own: Addr,
    peer: Addr,
}

/// By identity, as `pending::SourceFile`.
impl PartialEq for Call {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Call {}

impl Call {
    fn lane(&self) -> Option<Lane> {
        match self.t.kind {
            transfer::RECEIVE if self.t.flags & msg::OOB != 0 => Some(Lane::Urgent),
            // A listening socket receives nothing: its `AcceptEx`s get the
            // connections in their order here, until they have them.
            transfer::RECEIVE | transfer::ACCEPT => Some(Lane::Receive),
            transfer::SEND | transfer::DISCONNECT | transfer::FILE => Some(Lane::Send),
            _ => None,
        }
    }

    /// Does it end its connection?
    fn disconnects(&self) -> bool {
        match self.t.kind {
            transfer::DISCONNECT => true,
            transfer::FILE => self.t.flags & transfer::THEN_DISCONNECT != 0,
            _ => false,
        }
    }

    fn reuses(&self) -> bool {
        self.disconnects() && self.t.flags & transfer::REUSE != 0
    }

    /// Does it write into `range`?
    pub(crate) fn writes_to(&self, range: &std::ops::Range<u64>) -> bool {
        let t = &self.t;
        [t.from, t.from_length, t.received].iter().any(|a| range.contains(a))
            || !t.sends() && self.parts.iter().any(|p| range.contains(&p.at))
    }

    /// May its thread's end leave it running: a send that is partly out (D914)?
    pub(crate) fn outlives_thread(&self) -> bool {
        self.partly.load(Ordering::Relaxed)
    }

    /// What goes to the program's memory with `result`, in order.
    pub(crate) fn writes<'a>(&self, result: &IoResult, staging: &'a [u8], pended: bool) -> Vec<(u64, Cow<'a, [u8]>)> {
        let t = &self.t;
        let Ok((status, information)) = *result else { return Vec::new() };
        let mut left = &staging[..staging.len().min(information as usize)];
        let mut v: Vec<(u64, Cow<'a, [u8]>)> = Vec::new();
        if !t.sends() {
            for p in &self.parts {
                let (now, rest) = left.split_at(left.len().min(p.len as usize));
                if !now.is_empty() {
                    v.push((p.at, now.into()));
                }
                left = rest;
            }
        }
        let told = lock(&self.told);
        let mut name = |at: u64, a: &Addr, room: usize| {
            let (b, n) = winsock::proto::sockaddr_to(a);
            v.push((at, b[..n.min(room)].to_vec().into()));
            n as u32
        };
        match t.kind {
            transfer::RECEIVE => {
                if t.from != 0 && told.sender.family != family::UNSPEC {
                    let n = name(t.from, &told.sender, t.from_room as usize);
                    if t.from_length != 0 {
                        v.push((t.from_length, n.to_le_bytes().to_vec().into()));
                    }
                }
                if t.received != 0 {
                    let flags = if status == CUT_SHORT { winsock::overlapped::MSG_TRUNC } else { 0 };
                    v.push((t.received, flags.to_le_bytes().to_vec().into()));
                }
            }
            transfer::ACCEPT => {
                let p = self.parts[0];
                let (own, peer) = (p.at + u64::from(t.length), p.at + u64::from(t.length) + u64::from(t.own));
                name(own, &told.own, t.own as usize);
                name(peer, &told.peer, (p.at + p.len).saturating_sub(peer) as usize);
            }
            _ => {}
        }
        if t.moved != 0 && !pended {
            v.push((t.moved, (information as u32).to_le_bytes().to_vec().into()));
        }
        v
    }
}

/// A datagram that did not fit, which fills its buffers.
const CUT_SHORT: NtStatus = NtStatus(Over::CUT_SHORT.status());

/// One thing after another that a call does.
enum Stage {
    Take {
        buf: Vec<u8>,
        have: usize,
        flags: u32,
        datagram: bool,
        all: bool,
    },
    Give {
        buf: Vec<u8>,
        sent: usize,
        flags: u32,
        to: Option<Addr>,
    },
    Accept,
    /// `owed`: an earlier attempt's `ECONNABORTED` may come first (D1325).
    Connect {
        to: Addr,
        owed: bool,
    },
    File {
        file: Holder,
        at: u64,
        left: u64,
    },
    Shut,
    /// Until the peer has ended its side too, and the program has received all
    /// that it sent (Learn on `TransmitFile`).
    Over(Look),
}

/// How a job sees that its connection is over: no host event tells when the
/// program has taken the last of the data.
enum Look {
    /// At the peer's end.
    Wait,
    /// Now, and if data is left again after a pause of so many milliseconds.
    Now(u64),
    Pause(u64),
}

/// A call's data transfer, which the executor runs: [`SocketJob::next`] says
/// what to do in the ring, and takes what came of it.
pub struct SocketJob {
    pub id: RequestId,
    call: Arc<Call>,
    /// The socket it moves data on: `AcceptEx`'s other one, once it is connected.
    sock: Arc<Socket>,
    plan: VecDeque<Stage>,
    moved: u64,
    got: Vec<u8>,
    cut: bool,
    /// The host events to wait for before the stage goes on.
    wait: Option<u32>,
    /// The last wait ended because the connection did.
    hung: bool,
    /// Cancelled before its turn came.
    stopped: bool,
    /// The next `AcceptEx` need not wait for this one's data.
    accepts: Option<Arc<dyn Executor>>,
}

impl std::fmt::Debug for SocketJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SocketJob({:?}, {:?})", self.id, self.call)
    }
}

/// What a job does next.
#[derive(Debug)]
pub enum Next {
    /// This, whose completion goes to [`SocketJob::next`].
    Ring(Op),
    Done(Completion),
}

impl SocketJob {
    /// Take what came of the last operation, and say what is next.
    pub fn next(&mut self, came: Option<Cqe>) -> Next {
        if let Some(Err(e)) = came.map(|c| self.came(c)) {
            return Next::Done(self.end(Err(e)));
        }
        if self.stopped {
            return Next::Done(self.stop());
        }
        let Some(stage) = self.plan.front_mut() else {
            let status = if self.cut { CUT_SHORT } else { NtStatus::SUCCESS };
            return Next::Done(self.end(Ok((status, self.moved))));
        };
        let fd: Holder = self.sock.fd.clone();
        if let Some(events) = self.wait {
            return Next::Ring(Op::Poll { fd, events });
        }
        Next::Ring(match stage {
            Stage::Take { buf, have, flags, datagram, .. } => {
                let flags = *flags & (msg::OOB | msg::PEEK);
                Op::Receive { fd, buf: std::mem::take(buf), start: *have, flags, datagram: *datagram }
            }
            Stage::Give { buf, sent, flags, to } => {
                Op::Send { fd, buf: std::mem::take(buf), start: *sent, flags: *flags, to: *to }
            }
            Stage::Accept => Op::Accept { fd },
            Stage::Connect { to, .. } => Op::Connect { fd, to: *to },
            Stage::File { file, at, left } => {
                let buf = vec![0; (*left).min(FILE_ROUND) as usize];
                Op::Read { fd: file.clone(), offset: *at, buf, start: 0 }
            }
            Stage::Shut => Op::Shutdown { fd, how: ns::SHUT_SEND },
            Stage::Over(Look::Wait) => Op::Poll { fd, events: codes::POLLRDHUP },
            Stage::Over(Look::Now(_)) => Op::Receive { fd, buf: vec![0], start: 0, flags: msg::PEEK, datagram: false },
            Stage::Over(Look::Pause(ms)) => {
                Op::Timeout { at: sys::timer::monotonic_ns() + *ms * 1_000_000, realtime: false }
            }
        })
    }

    /// The end of a cancelled call.
    pub fn stop(&mut self) -> Completion {
        self.end(Err(NtStatus::CANCELLED))
    }

    fn end(&mut self, result: IoResult) -> Completion {
        // The last use of the host socket here is over before the program knows.
        self.plan.clear();
        Completion { id: self.id, result, staging: std::mem::take(&mut self.got) }
    }

    fn came(&mut self, c: Cqe) -> Result<(), NtStatus> {
        let Some(stage) = self.plan.front_mut() else { return Ok(()) };
        if self.wait.take().is_some() {
            if c.result < 0 {
                return self.failed(-c.result);
            }
            self.hung = c.result as u32 & (codes::POLLERR | codes::POLLHUP) != 0;
            match stage {
                // All that a receive without room waits for.
                Stage::Take { buf, datagram: false, .. } if buf.is_empty() => {}
                Stage::Connect { .. } => match sys::ip::take_error(self.sock.fd.as_fd()) {
                    Ok(0) => {}
                    Ok(e) | Err(e) => return Err(host(e)),
                },
                _ => return Ok(()),
            }
            self.plan.pop_front();
            return Ok(());
        }
        if let Stage::Over(look) = stage
            && c.result != -codes::ECANCELED
        {
            *look = match *look {
                Look::Wait => Look::Now(PAUSE),
                Look::Pause(ms) => Look::Now((ms * 2).min(LONGEST_PAUSE)),
                // The receives that wait get the end first: they have the same
                // host socket, which is about to be another.
                Look::Now(ms) if c.result > 0 || c.result == -codes::EAGAIN || receives(&self.sock) => Look::Pause(ms),
                Look::Now(_) => {
                    self.plan.pop_front();
                    return Ok(());
                }
            };
            return Ok(());
        }
        let mut back = c.buf.unwrap_or_default();
        if let Stage::Take { buf, .. } | Stage::Give { buf, .. } = &mut *stage {
            *buf = std::mem::take(&mut back);
        }
        if c.result < 0 {
            return self.failed(-c.result);
        }
        let n = c.result as usize;
        match stage {
            // What was read goes out before the next round.
            Stage::File { at, left, .. } => {
                *at += n as u64;
                *left = left.saturating_sub(n as u64);
                if n == 0 || *left == 0 {
                    self.plan.pop_front();
                }
                if n > 0 {
                    back.truncate(n);
                    self.plan.push_front(Stage::Give { buf: back, sent: 0, flags: 0, to: None });
                }
                return Ok(());
            }
            Stage::Take { buf, have, datagram, all, .. } => {
                let taken = n.min(buf.len() - *have);
                *have += taken;
                self.moved += taken as u64;
                self.cut = *datagram && n > taken;
                if let Some(a) = c.from {
                    lock(&self.call.told).sender = a;
                }
                if *all && n > 0 && *have < buf.len() {
                    return Ok(());
                }
                buf.truncate(*have);
                self.got = std::mem::take(buf);
            }
            Stage::Give { buf, sent, .. } => {
                *sent += n;
                self.moved += n as u64;
                self.call.partly.store(true, Ordering::Relaxed);
                if *sent < buf.len() {
                    return Ok(());
                }
            }
            Stage::Accept => {
                let (Some(new), Some(s)) = (c.fd, &self.call.accept) else { return Err(NtStatus::INTERNAL_ERROR) };
                let (own, peer) = (sys::ip::local_name(new.as_fd()), sys::ip::peer_name(new.as_fd()));
                sys::ip::replace(s.fd.as_fd(), new).map_err(host)?;
                let mut told = lock(&self.call.told);
                (told.own, told.peer) = (own.unwrap_or_default(), peer.unwrap_or_default());
                // `SO_CONNECT_TIME` tells that the call waits for data (Learn).
                lock(&s.st).since = Some(Instant::now());
                let listener = std::mem::replace(&mut self.sock, s.clone());
                if let Some(executor) = self.accepts.take() {
                    let of = |p: &Place| matches!(p, Place::Request(i, _) if *i == self.id);
                    // As a dropped `Turn`'s.
                    drop(leave(&listener, &mut lock(&listener.st), Lane::Receive, of, Some(&executor)));
                }
            }
            Stage::Connect { .. } | Stage::Shut | Stage::Over(_) => {}
        }
        self.plan.pop_front();
        Ok(())
    }

    /// The host refused with `e`, or has nothing yet.
    fn failed(&mut self, e: i32) -> Result<(), NtStatus> {
        let Some(stage) = self.plan.front_mut() else { return Err(host(e)) };
        match (stage, e) {
            (_, codes::ECANCELED) => return Err(NtStatus::CANCELLED),
            (_, codes::EINTR) => {}
            // No urgent data yet.
            (Stage::Take { flags, .. }, we::errno::EINVAL) if *flags & msg::OOB != 0 && !self.hung => {
                self.wait = Some(codes::POLLPRI);
            }
            (Stage::Give { .. } | Stage::Connect { .. }, codes::EAGAIN | codes::EINPROGRESS) => {
                self.wait = Some(codes::POLLOUT);
            }
            (_, codes::EAGAIN) => self.wait = Some(codes::POLLIN),
            (Stage::Connect { owed, .. }, we::errno::ECONNABORTED) if *owed => *owed = false,
            (Stage::Give { .. }, we::errno::EDESTADDRREQ) => return Err(wsa(we::WSAENOTCONN)),
            _ => return Err(host(e)),
        }
        Ok(())
    }

    /// Go as far as the host lets without waiting: the end, if it comes to one.
    fn attempt(&mut self) -> Option<Completion> {
        let mut came = None;
        loop {
            let polls = self.wait.is_some();
            let op = match self.next(came.take()) {
                Next::Done(c) => return Some(c),
                Next::Ring(op) => op,
            };
            let c = op.now().ok()?;
            if c.result == -codes::EAGAIN {
                if !polls {
                    // The ring waits for this itself.
                    let _ = self.came(c);
                    self.wait = None;
                }
                return None;
            }
            came = Some(c);
        }
    }
}

/// A call on its own thread that has a place behind overlapped ones.
#[derive(Debug)]
pub(super) struct Turn {
    sock: Arc<Socket>,
    lane: Lane,
    number: u64,
    executor: Option<Arc<dyn Executor>>,
}

impl Turn {
    /// A place behind the calls that wait in `lane`, if any.
    pub(super) fn behind(b: &NtLayer, s: &Arc<Socket>, lane: Lane) -> Option<Turn> {
        let mut st = lock(&s.st);
        let q = &mut st.lanes[lane as usize];
        if q.is_empty() {
            return None;
        }
        let number = GENERATION.fetch_add(1, Ordering::Relaxed);
        q.push_back(Place::Call(number));
        Some(Turn { sock: s.clone(), lane, number, executor: b.executor.clone() })
    }

    pub(super) fn has_come(&self, st: &State) -> bool {
        matches!(st.lanes[self.lane as usize].front(), Some(Place::Call(n)) if *n == self.number)
    }

    pub(super) fn sock(&self) -> &Arc<Socket> {
        &self.sock
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut st = lock(&self.sock.st);
        let of = |p: &Place| matches!(p, Place::Call(n) if *n == self.number);
        // A job that a stopped executor refuses ends with its process.
        drop(leave(&self.sock, &mut st, self.lane, of, self.executor.as_ref()));
    }
}

/// Is there a call in `lane`?
pub(super) fn busy(st: &State, lane: Lane) -> bool {
    !st.lanes[lane as usize].is_empty()
}

/// Does a receive wait?
fn receives(s: &Socket) -> bool {
    let st = lock(&s.st);
    busy(&st, Lane::Receive) || busy(&st, Lane::Urgent)
}

/// Shut the sending side down when the calls that wait to send have ended:
/// whether any do.
pub(super) fn shut_behind(st: &mut State, how: u32) -> bool {
    let q = &mut st.lanes[Lane::Send as usize];
    if q.is_empty() {
        return false;
    }
    q.push_back(Place::Shut(how));
    true
}

/// Give `job` to `executor`, woken now or once the lock is released.
fn submit(executor: Option<&Arc<dyn Executor>>, job: SocketJob) -> Result<(), SocketJob> {
    let Some(e) = executor else { return Err(job) };
    e.submit_socket(job)?;
    pending::wake(e);
    Ok(())
}

/// `gone`'s place in `lane` is free; the next call goes on. A job that the
/// executor refused comes back.
fn leave(
    s: &Socket,
    st: &mut State,
    lane: Lane,
    gone: impl Fn(&Place) -> bool,
    executor: Option<&Arc<dyn Executor>>,
) -> Option<SocketJob> {
    let q = &mut st.lanes[lane as usize];
    let first = q.front().is_some_and(&gone);
    q.retain(|p| !gone(p));
    if !first {
        return None;
    }
    loop {
        match q.front_mut()? {
            Place::Request(_, job) => return submit(executor, job.take()?).err(),
            Place::Call(_) => {
                for w in &st.waiters {
                    w.source.notify();
                }
                return None;
            }
            Place::Shut(how) => {
                let _ = sys::ip::shutdown(s.fd.as_fd(), *how);
                q.pop_front();
            }
        }
    }
}

/// An overlapped call, `NtDeviceIoControlFile` with [`ns::TRANSFER`]: `input`
/// its record, `data` what it sends.
pub(crate) fn prepare(
    b: &mut NtLayer,
    ctx: &CallCtx,
    file: Handle,
    notify: nt_abi::IoNotify,
    io_status: u64,
    input: &[u8],
    data: Vec<u8>,
) -> Result<Prepared, NtStatus> {
    let s = socket_of(b, file)?;
    let t = Transfer::decode(input).ok_or(NtStatus::INVALID_PARAMETER)?;
    let parts: Vec<Part> = t.parts(input).ok_or(NtStatus::INVALID_PARAMETER)?.collect();
    let event = files::event_of(b, notify)?;
    let object = Object::Socket(s.clone());
    let (apc, port) = files::apc_and_port(&object, notify, Mode::Asynchronous)?;
    let stream = s.kind == kind::STREAM;
    let address = (t.address.family != family::UNSPEC).then_some(t.address);
    if address.is_some_and(|a| a.family != s.family) {
        return Err(wsa(we::WSAEAFNOSUPPORT));
    }

    let mut plan = VecDeque::new();
    let mut accept = None;
    let mut room = data.len();
    let mut short = 0;
    {
        let mut st = lock(&s.st);
        settle(&s, &mut st, None);
        let connected = st.phase == Phase::Connected;
        if matches!(t.kind, transfer::RECEIVE | transfer::SEND) && st.aborted {
            return Err(wsa(we::WSAECONNABORTED));
        }
        // What sends, or ends the sending, on a stream.
        if stream && matches!(t.kind, transfer::SEND | transfer::DISCONNECT | transfer::FILE) {
            if !connected {
                return Err(wsa(we::WSAENOTCONN));
            }
            // After its own end a connection can only be made free for another.
            match t.kind {
                transfer::DISCONNECT if st.shut_send && t.flags & transfer::REUSE == 0 => {
                    return Err(wsa(we::WSAENOTCONN));
                }
                transfer::DISCONNECT => {}
                _ if st.shut_send => return Err(wsa(we::WSAESHUTDOWN)),
                _ => {}
            }
        }
        match t.kind {
            transfer::RECEIVE => {
                if stream && !connected {
                    return Err(wsa(we::WSAENOTCONN));
                }
                // A send without a bind gave it an address too.
                if !stream && !st.bound && sys::ip::local_name(s.fd.as_fd()).is_ok_and(|a| a.port == 0) {
                    return Err(wsa(we::WSAEINVAL));
                }
                let whole: u64 = parts.iter().fold(0, |n, p| n.saturating_add(p.len));
                let whole = usize::try_from(whole).unwrap_or(usize::MAX);
                let all = stream && t.flags & msg::WAITALL != 0 && t.flags & msg::PEEK == 0;
                let (tried, waited) = match (stream, all) {
                    (false, _) => (DATAGRAM, DATAGRAM),
                    (true, true) => (b.pending.round(), b.pending.round()),
                    (true, false) => (TRIED, WAITED),
                };
                room = whole.min(waited);
                short = room;
                let buf = vec![0; whole.min(tried)];
                plan.push_back(Stage::Take { buf, have: 0, flags: t.flags, datagram: !stream, all });
            }
            transfer::SEND => {
                let flags = t.flags & (msg::OOB | msg::DONTROUTE);
                plan.push_back(Stage::Give { buf: data, sent: 0, flags, to: address });
            }
            transfer::ACCEPT => {
                if st.phase != Phase::Listening {
                    return Err(wsa(we::WSAEINVAL));
                }
                drop(st);
                let [p] = parts[..] else { return Err(NtStatus::INVALID_PARAMETER) };
                if p.len < u64::from(t.length) + u64::from(t.own) {
                    return Err(wsa(we::WSAEFAULT));
                }
                let a = socket_of(b, Handle(t.other)).map_err(|_| wsa(we::WSAENOTSOCK))?;
                {
                    let st = lock(&a.st);
                    let free = st.phase == Phase::Idle && (!st.bound || st.reused) && !st.taken;
                    if !free || (a.family, a.kind) != (s.family, s.kind) {
                        return Err(wsa(we::WSAEINVAL));
                    }
                }
                plan.push_back(Stage::Accept);
                room = t.length as usize;
                if room != 0 {
                    plan.push_back(Stage::Take { buf: vec![0; room], have: 0, flags: 0, datagram: false, all: false });
                }
                accept = Some(a);
            }
            transfer::CONNECT => {
                if !stream || !st.bound || st.phase == Phase::Listening {
                    return Err(wsa(we::WSAEINVAL));
                }
                if st.phase == Phase::Connecting {
                    return Err(wsa(we::WSAEALREADY));
                }
                if connected {
                    return Err(wsa(we::WSAEISCONN));
                }
                let to = address.ok_or(wsa(we::WSAEAFNOSUPPORT))?;
                // Learn; the host would take it for this computer.
                if to.ip == [0; 16] || to.port == 0 {
                    return Err(wsa(we::WSAEADDRNOTAVAIL));
                }
                plan.push_back(Stage::Connect { to, owed: st.stale });
                if !data.is_empty() {
                    plan.push_back(Stage::Give { buf: data, sent: 0, flags: 0, to: None });
                }
            }
            transfer::DISCONNECT if stream => {}
            transfer::FILE if stream => {
                let mut head = data;
                let n: u64 = parts.iter().take(t.head as usize).map(|p| p.len).sum();
                let tail = head.split_off(head.len().min(usize::try_from(n).unwrap_or(usize::MAX)));
                let mut whole = (head.len() + tail.len()) as u64;
                let give = |buf: Vec<u8>| Stage::Give { buf, sent: 0, flags: 0, to: None };
                if !head.is_empty() {
                    plan.push_back(give(head));
                }
                if t.other != 0 {
                    let entry = b.handles.get(Handle(t.other))?;
                    let Object::File(f) = &entry.object else {
                        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
                    };
                    if !entry.access.contains(Access::READ) {
                        return Err(NtStatus::ACCESS_DENIED);
                    }
                    let size = f.file.metadata().ok().filter(|m| m.is_file()).ok_or(wsa(we::WSAEINVAL))?.len();
                    let at = if t.offset == transfer::AT_POSITION { f.position() } else { t.offset };
                    let left = size.checked_sub(at).ok_or(wsa(we::WSAEINVAL))?;
                    let left = if t.length == 0 { left } else { left.min(t.length.into()) };
                    whole = whole.saturating_add(left);
                    plan.push_back(Stage::File { file: f.clone(), at, left });
                }
                if !tail.is_empty() {
                    plan.push_back(give(tail));
                }
                if whole > MOST_SENT {
                    return Err(wsa(we::WSAEINVAL));
                }
            }
            transfer::DISCONNECT | transfer::FILE => return Err(wsa(we::WSAEINVAL)),
            transfer::NOTHING => {}
            _ => return Err(NtStatus::INVALID_PARAMETER),
        }
    }

    let call = Arc::new(Call {
        t,
        parts,
        stream,
        accept,
        room,
        asked: AtomicBool::new(false),
        partly: AtomicBool::new(false),
        told: Mutex::default(),
    });
    if call.disconnects() {
        // The host refuses it for a connection that both sides have ended.
        if !lock(&s.st).shut_send {
            plan.push_back(Stage::Shut);
        }
        if call.reuses() {
            plan.push_back(Stage::Over(Look::Wait));
        }
    }
    let access = Access(SOCKET_ACCESS);
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode: Mode::Asynchronous,
        operation: Operation::Socket(call.clone()),
        io_status,
        buffer: 0,
        event,
        apc,
        port,
        cancellable: true,
    })?;
    // A receive without room waits for data and takes none.
    let wait = matches!(plan.front(), Some(Stage::Take { buf, datagram: false, .. }) if buf.is_empty());
    let mut job = SocketJob {
        id,
        call: call.clone(),
        sock: s.clone(),
        plan,
        moved: 0,
        got: Vec::new(),
        cut: false,
        wait: wait.then_some(codes::POLLIN),
        hung: false,
        stopped: false,
        accepts: None,
    };

    let lane = call.lane();
    let first = lane.is_none_or(|l| !busy(&lock(&s.st), l));
    let tried = first && matches!(t.kind, transfer::RECEIVE | transfer::SEND | transfer::NOTHING);
    if tried {
        b.pending.hold(id).expect("a prepared asynchronous request");
    }
    let _ = b.submit_request(id);
    if tried {
        if let Some(c) = job.attempt() {
            return Ok(Prepared::Block(files::done_op(b, object, access, c)));
        }
        if let Some(Stage::Take { buf, .. }) = job.plan.front_mut() {
            buf.truncate(short);
            buf.shrink_to_fit();
        }
        if t.kind == transfer::SEND
            && let Some(sel) = lock(&s.st).select.as_mut()
        {
            sel.record.send_blocked();
        }
    }
    // What waits needs the executor (D257). Without it a send ends with what it
    // has sent, as a non-blocking one does.
    let executor = b.executor.clone().filter(|e| e.ready().is_ok());
    if executor.is_none() {
        let result = if job.moved > 0 { Ok((NtStatus::SUCCESS, job.moved)) } else { Err(wsa(we::WSAEOPNOTSUPP)) };
        return Ok(Prepared::Block(files::done_op(b, object, access, job.end(result))));
    }
    if t.kind == transfer::ACCEPT {
        job.accepts = executor.clone();
    }
    let mut st = lock(&s.st);
    let waiting = if first {
        if let Err(mut job) = submit(executor.as_ref(), job) {
            drop(st);
            let c = job.end(Err(wsa(we::WSAENOBUFS)));
            return Ok(Prepared::Block(files::done_op(b, object, access, c)));
        }
        None
    } else {
        Some(job)
    };
    if let Some(l) = lane {
        st.lanes[l as usize].push_back(Place::Request(id, waiting));
    }
    if tried {
        b.pending.release(id).expect("held above").expect("no cancel comes under this lock");
    }
    b.pending.pend(id).expect("a submitted request of an asynchronous object");
    st.live += 1;
    match t.kind {
        transfer::CONNECT => {
            st.phase = Phase::Connecting;
            st.connecting = true;
            (st.failed, st.stale, st.connect_error) = (false, false, None);
            if let Some(sel) = st.select.as_mut() {
                sel.record.connecting();
            }
        }
        _ if call.disconnects() => st.shut_send = true,
        _ => {}
    }
    if let Some(a) = &call.accept {
        let mut st = lock(&a.st);
        st.live += 1;
        st.taken = true;
    }
    drop(st);
    if t.kind == transfer::SEND {
        arm(&s);
    }
    Ok(Prepared::Pending)
}

/// The socket and the call of request `id`, and whether it pended.
pub(crate) fn of(b: &NtLayer, id: RequestId) -> Option<(Arc<Socket>, Arc<Call>, bool)> {
    let r = b.pending.get(id)?;
    match (r.file(), r.call()) {
        (Object::Socket(s), Some(c)) => Some((s.clone(), c.clone(), r.pended())),
        _ => None,
    }
}

/// The job of a call ended with `result`: what becomes of its socket, and the
/// status that the program sees.
pub(crate) fn ended(s: &Arc<Socket>, call: &Call, pended: bool, result: &mut IoResult) {
    let done = result.is_ok();
    match call.t.kind {
        transfer::RECEIVE => again(s, |r| r.received(call.t.flags & msg::OOB != 0)),
        transfer::ACCEPT => {
            again(s, Record::accepted);
            if let Some(a) = &call.accept {
                let mut st = lock(&a.st);
                st.taken = false;
                st.since = None;
                if done {
                    st.renew(&a.fd);
                    st.bound = true;
                    st.reused = false;
                    st.connected();
                }
                drop(st);
                arm(a);
            }
        }
        transfer::CONNECT => {
            let mut st = lock(&s.st);
            st.connecting = false;
            if done {
                st.reused = false;
                st.connected();
                post_connected(s, &mut st, 0);
            } else {
                st.phase = Phase::Idle;
                st.failed = true;
                // Linux may still owe the error of the attempt (D1325).
                st.stale = true;
                let e = result.err().and_then(|e| ns::wsa_of(e.0)).unwrap_or(WSA_OPERATION_ABORTED);
                post_connected(s, &mut st, e);
            }
            drop(st);
            arm(s);
        }
        _ if done && call.reuses() => {
            if let Ok(new) = sys::ip::open(s.family, s.kind, s.protocol)
                && sys::ip::replace(s.fd.as_fd(), new).is_ok()
            {
                let mut st = lock(&s.st);
                st.renew(&s.fd);
                st.phase = Phase::Idle;
                (st.shut_send, st.aborted, st.reused, st.since) = (false, false, true, None);
            }
        }
        _ => {}
    }

    let (asked, closed, aborted) = {
        let st = lock(&s.st);
        let closed = st.closed || call.accept.as_ref().is_some_and(|a| lock(&a.st).closed);
        (call.asked.load(Ordering::Relaxed), closed, st.aborted)
    };
    let sends = matches!(call.lane(), Some(Lane::Send));
    let taken = call.stream && call.t.kind == transfer::RECEIVE;
    let over = match *result {
        // The end that a reset here makes of a connection.
        Ok((_, 0)) if aborted && taken => Err(None),
        Ok(_) => return,
        Err(e) => Err::<(), _>(ns::wsa_of(e.0)),
    };
    let Err(e) = over else { return };
    if !pended {
        // The call itself answers with it.
        if aborted {
            *result = Err(wsa(we::WSAECONNABORTED));
        }
        return;
    }
    let over = if asked {
        Over::CANCELLED
    } else if closed && call.stream && (taken || sends) {
        // What closesocket makes of them (D914).
        if sends { Over::DISCONNECTED } else { Over::ABORTED }
    } else if closed {
        Over::CANCELLED
    } else if aborted {
        Over::ABORTED
    } else {
        match e {
            None => match *result {
                // Not the host's error: the cancel, or the executor's end.
                Err(s) if s != NtStatus::CANCELLED => return,
                _ => Over::CANCELLED,
            },
            Some(we::WSAECONNRESET | we::WSAECONNREFUSED) if !call.stream => Over::PORT_UNREACHABLE,
            Some(we::WSAECONNRESET) if sends => Over::REMOTE_DISCONNECT,
            Some(we::WSAECONNRESET) => Over::RESET,
            Some(e) => Over::of(Err(e)),
        }
    };
    *result = Err(NtStatus(over.status()));
}

/// The program knows of the end of a call that pended: the next of its lane
/// goes on. The end of one that the executor then refused.
pub(crate) fn left(b: &NtLayer, id: RequestId, s: &Arc<Socket>, call: &Call) -> Option<Completion> {
    let mut st = lock(&s.st);
    st.live -= 1;
    s.idle.notify_all();
    let of = |p: &Place| matches!(p, Place::Request(i, _) if *i == id);
    let refused = call.lane().and_then(|l| leave(s, &mut st, l, of, b.executor.as_ref()));
    drop(st);
    if let Some(a) = &call.accept {
        lock(&a.st).live -= 1;
        a.idle.notify_all();
    }
    refused.map(|mut j| j.end(Err(NtStatus::IO_DEVICE_ERROR)))
}

/// A cancel of request `id`, which waits for its turn: the executor ends it at
/// once. `false` if the executor has it already.
pub(crate) fn cancel_waiting(b: &NtLayer, id: RequestId) -> bool {
    let Some((s, call, _)) = of(b, id) else { return false };
    let Some(lane) = call.lane() else { return false };
    let mut st = lock(&s.st);
    let q = &mut st.lanes[lane as usize];
    let waiting = |p: &Place| matches!(p, Place::Request(i, Some(_)) if *i == id);
    let Some(Place::Request(_, Some(mut job))) = q.iter().position(waiting).and_then(|i| q.remove(i)) else {
        return false;
    };
    job.stopped = true;
    submit(b.executor.as_ref(), job).is_ok()
}

/// `CancelIoEx` (`tid` none) and `CancelIo`: whether a call was there to end. A
/// send that is cancelled resets its connection, which ends every other call
/// (D1454).
pub(crate) fn cancel_calls(b: &mut NtLayer, s: &Arc<Socket>, tid: Option<u32>, io_status: Option<u64>) -> bool {
    let same = |o: &Object| matches!(o, Object::Socket(x) if Arc::ptr_eq(x, s));
    let outcomes = b.pending.cancel_object(same, tid, io_status);
    let mut reset = false;
    for (id, o) in &outcomes {
        if !matches!(o, pending::CancelOutcome::Requested(_)) {
            continue;
        }
        if let Some((_, call, _)) = of(b, *id) {
            call.asked.store(true, Ordering::Relaxed);
            reset |= call.stream && call.lane() == Some(Lane::Send);
        }
    }
    if reset {
        lock(&s.st).aborted = true;
        let _ = sys::ip::abort(s.fd.as_fd());
    }
    b.send_cancels(&outcomes);
    if reset {
        let rest = b.pending.cancel_object(same, None, None);
        b.send_cancels(&rest);
    }
    outcomes.iter().any(|(_, o)| o.found())
}

/// The last handle of `s` closed: its calls end, and those that were to give it
/// a connection.
pub(crate) fn end_calls(b: &mut NtLayer, s: &Arc<Socket>) {
    if lock(&s.st).live == 0 {
        return;
    }
    let outcomes = b.pending.cancel_sockets(|o, call, _| {
        matches!(o, Object::Socket(x) if Arc::ptr_eq(x, s)) || call.accept.as_ref().is_some_and(|a| Arc::ptr_eq(a, s))
    });
    b.send_cancels(&outcomes);
}

/// Thread `tid` ends, and so do its calls, except a send that is partly out
/// (D914) and the calls of a socket with a completion port.
pub(crate) fn thread_ends(b: &mut NtLayer, tid: u32) {
    let outcomes = b.pending.cancel_sockets(|o, call, by| {
        let ported = matches!(o, Object::Socket(s) if lock(&s.completion).is_some());
        by == tid && !ported && !call.outlives_thread()
    });
    b.send_cancels(&outcomes);
}

/// `closesocket`, after the calls of `s` were told to end: once it returns, the
/// host socket is closed, whoever still holds `s`.
pub(super) fn wait_closed(s: &Arc<Socket>) {
    let st = lock(&s.st);
    drop(s.idle.wait_timeout_while(st, CLOSE_WAIT, |st| st.live > 0));
    if let Ok(other) = sys::ip::open(s.family, s.kind, s.protocol) {
        let _ = sys::ip::replace(s.fd.as_fd(), other);
    }
}
