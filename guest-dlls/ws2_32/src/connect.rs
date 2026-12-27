//! Connections with a choice (P17, D1325): `WSAAccept` and its condition
//! function, `WSAConnectByList`, `WSAConnectByName` and `WSAJoinLeaf`.

use alloc::vec::Vec;

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{Overlapped, SocketAddress, SocketAddressList, TimeVal, WsaBuf};
use nt_types::socket::{Addr, family, info_flags, kind};
use winsock::connect::{self, Verdict};
use winsock::proto::{self, SO_LINGER, SOCKADDR_IN6_SIZE, SOL_SOCKET};

use crate::address::{self, AddressOut, Room, SockAddr};
use crate::error::*;
use crate::handle::Socket;
use crate::imports::{self as im, ProcessHeap, RwLock};
use crate::names::{self, Hints};
use crate::ptr::{self, FnPtr, GuestFn, GuestPtr};
use crate::sock::{self, Connection, End, NewSocket, Qos, socket_result};
use crate::started;
use crate::text::{Unit, touch};

type List<T> = Vec<T, ProcessHeap>;

struct Waiting {
    /// The connections a condition function deferred, with their listening
    /// sockets, the oldest first. The host has completed them already, so they
    /// wait here and not in the listening socket: the next `accept` or
    /// `WSAAccept` takes them, but `select` does not show them.
    deferred: List<(Socket, Connection)>,
    asking: List<Asking>,
}

/// A condition function that runs now, or that an exception left.
struct Asking {
    id: u32,
    listener: Socket,
    /// The listening socket was closed since. A new socket may have its number
    /// by the time the function returns.
    closed: bool,
    /// The connection it was asked about.
    connection: Socket,
    from: Frame,
}

/// Where a call of this DLL runs: the stack, by its end, and the place on it.
#[derive(Clone, Copy)]
struct Frame {
    stack: Ptr,
    at: Ptr,
}

impl Frame {
    /// The place of a caller's local.
    fn of(local: &mut u32) -> Frame {
        let (mut low, mut high): (Ptr, Ptr) = (0, 0);
        im::GetCurrentThreadStackLimits(GuestPtr::of(&mut low), GuestPtr::of(&mut high));
        Frame { stack: high, at: nt_types::narrow(ptr::addr_of(local)) }
    }

    /// Whether a call that was at `self` is gone when one is at `now`: a stack
    /// grows down, so what is under a running call has ended.
    fn is_under(self, now: Frame) -> bool {
        self.stack == now.stack && self.at <= now.at
    }
}

/// `None` before the first condition function.
static WAITING: RwLock<Option<Waiting>> = RwLock::new(None);

fn with<T>(f: impl FnOnce(&mut Waiting) -> T) -> T {
    let mut waiting = WAITING.write();
    f(waiting.get_or_insert_with(|| Waiting {
        deferred: Vec::new_in(ProcessHeap::new()),
        asking: Vec::new_in(ProcessHeap::new()),
    }))
}

/// The oldest connection deferred on `s`, taken off the list.
pub fn take_deferred(s: Socket) -> Option<Connection> {
    // No condition function ever ran: the common case.
    if WAITING.read().is_none() {
        return None;
    }
    with(|w| {
        let i = w.deferred.iter().position(|(listener, _)| *listener == s)?;
        Some(w.deferred.remove(i).1)
    })
}

/// `s` is about to be closed: its deferred connections are refused, and a
/// condition function that runs for it defers no more.
pub fn drop_deferred(s: Socket) {
    if WAITING.read().is_none() {
        return;
    }
    with(|w| w.asking.iter_mut().filter(|a| a.listener == s).for_each(|a| a.closed = true));
    while let Some(c) = take_deferred(s) {
        refuse(c.socket);
    }
}

/// A condition function starts, at `from`, for `connection` on `listener`: its
/// number. A function that an exception left (Learn has nothing on it) never
/// came back: its connection is refused as soon as a call of the same stack
/// shows that it is gone (D1441).
fn asking(listener: Socket, connection: Socket, from: Frame) -> R<u32> {
    while let Some(left) = with(|w| {
        let i = w.asking.iter().position(|a| a.from.is_under(from))?;
        Some(w.asking.swap_remove(i))
    }) {
        refuse(NewSocket::again(left.connection));
    }
    with(|w| {
        w.asking.try_reserve(1).map_err(|_| WSAENOBUFS)?;
        let id = w.asking.iter().map(|a| a.id).max().map_or(1, |id| id.wrapping_add(1));
        w.asking.push(Asking { id, listener, closed: false, connection, from });
        Ok(id)
    })
}

/// The condition function `id` has returned: whether its listening socket was
/// closed.
fn asked(id: u32) -> bool {
    with(|w| {
        let i = w.asking.iter().position(|a| a.id == id)?;
        Some(w.asking.swap_remove(i).closed)
    })
    .unwrap_or(true)
}

/// Put `c` off to the next `accept` on `s`.
fn defer(s: Socket, c: Connection) -> R<()> {
    with(|w| {
        w.deferred.try_reserve(1).map_err(|_| WSAENOBUFS)?;
        w.deferred.push((s, c));
        Ok(())
    })
}

/// Close a connection the program does not want so that its peer sees a
/// reset: no lingering.
fn refuse(s: NewSocket) {
    /// `struct linger { u_short l_onoff; u_short l_linger; }`, on, 0 seconds.
    const NO_LINGER: [u8; 4] = [1, 0, 0, 0];
    if let Ok(linger) = proto::option(SOL_SOCKET, SO_LINGER, kind::STREAM) {
        let _ = sock::set_option(s.socket(), &linger, &NO_LINGER);
    }
}

/// `int CALLBACK ConditionFunc(LPWSABUF lpCallerId, LPWSABUF lpCallerData,
/// LPQOS lpSQOS, LPQOS lpGQOS, LPWSABUF lpCalleeId, LPWSABUF lpCalleeData,
/// GROUP *g, DWORD_PTR dwCallbackData)`.
type Condition = extern "system" fn(
    GuestPtr<WsaBuf>,
    GuestPtr<WsaBuf>,
    GuestPtr<Qos>,
    GuestPtr<Qos>,
    GuestPtr<WsaBuf>,
    GuestPtr<WsaBuf>,
    GuestPtr<u32>,
    Ptr,
) -> i32;

/// The program's condition function and its argument.
#[derive(Clone, Copy)]
struct Asked {
    function: GuestFn<Condition>,
    data: Ptr,
}

impl Asked {
    /// Ask about `c`: both addresses, no caller data, no quality of service and
    /// no room for callee data, which TCP/IP does not carry (Learn). The group
    /// it may set is not looked at: minwine has no socket groups.
    fn about(self, c: &Connection) -> R<Verdict> {
        let text = |a: Option<Addr>| a.map_or(([0u8; SOCKADDR_IN6_SIZE], 0), |a| proto::sockaddr_to(&a));
        let (mut caller, caller_len) = text(c.peer);
        let (mut callee, callee_len) = text(Some(sock::end(c.socket.socket(), End::Own)?));
        let buffer = |b: &mut [u8], len: usize| WsaBuf {
            len: len as u32,
            buf: if len == 0 { 0 } else { ptr::start_of_mut(b).arg() },
            ..WsaBuf::default()
        };
        let mut caller_id = buffer(&mut caller, caller_len);
        let mut callee_id = buffer(&mut callee, callee_len);
        let mut callee_data = WsaBuf::default();
        let mut group = 0u32;
        Ok(connect::verdict(self.function.call((
            GuestPtr::of(&mut caller_id),
            GuestPtr::null(),
            GuestPtr::null(),
            GuestPtr::null(),
            GuestPtr::of(&mut callee_id),
            GuestPtr::of(&mut callee_data),
            GuestPtr::of(&mut group),
            self.data,
        ))))
    }
}

/// `SOCKET WSAAccept(SOCKET s, struct sockaddr *addr, LPINT addrlen,
/// LPCONDITIONPROC lpfnCondition, DWORD_PTR dwCallbackData)`: `accept` with
/// a condition function (Learn). The host has completed the connection by
/// then, as Learn says of current Windows: a refused peer sees a reset.
pub extern "system" fn WSAAccept(
    s: Socket,
    addr: GuestPtr<SockAddr>,
    addrlen: GuestPtr<i32>,
    condition: FnPtr<Condition>,
    data: Ptr,
) -> Socket {
    let asked = condition.get().map(|function| Asked { function, data });
    socket_result(accept(s, addr, addrlen, asked))
}

fn accept(s: Socket, addr: GuestPtr<SockAddr>, addrlen: GuestPtr<i32>, condition: Option<Asked>) -> R<NewSocket> {
    started()?;
    if sock::info(s)?.kind != kind::STREAM {
        return Err(WSAEOPNOTSUPP);
    }
    let room = sock::peer_room(s, addr, addrlen)?;
    let c = sock::take_connection(s)?;
    let c = match condition {
        None => c,
        Some(condition) => choose(s, c, condition)?,
    };
    crate::asynch::accepted(s, c.socket.socket());
    if let (Some(room), Some(peer)) = (room, c.peer) {
        room.write(&peer);
    }
    Ok(c.socket)
}

/// The condition function's word on `c`: the connection if it is accepted.
fn choose(s: Socket, c: Connection, condition: Asked) -> R<Connection> {
    let mut place = 0u32;
    let id = match asking(s, c.socket.socket(), Frame::of(&mut place)) {
        Ok(id) => id,
        Err(e) => {
            refuse(c.socket);
            return Err(e);
        }
    };
    let verdict = condition.about(&c).unwrap_or(Verdict::Reject);
    if asked(id) {
        // Its listening socket was closed meanwhile: nothing comes of any verdict
        // (native runs B11 and B12).
        refuse(c.socket);
        let gone = matches!(verdict, Verdict::Reject | Verdict::Defer) && sock::info(s).is_err();
        return Err(if gone { WSAENOTSOCK } else { WSAEINVAL });
    }
    match verdict {
        Verdict::Accept => Ok(c),
        Verdict::Reject => {
            refuse(c.socket);
            Err(WSAECONNREFUSED)
        }
        Verdict::Defer => {
            defer(s, c)?;
            Err(WSATRY_AGAIN)
        }
        // Learn: a value that is not valid is WSAEINVAL. The connection does not
        // stay for the next call (native run B9). Its peer hears nothing of that
        // on Windows; here it is refused, not left to wait.
        Verdict::Invalid => {
            refuse(c.socket);
            Err(WSAEINVAL)
        }
    }
}

/// Where a connect call's two addresses go, and its time limit.
struct Wanted {
    own: Option<Room>,
    peer: Option<Room>,
    /// Milliseconds.
    limit: Option<u32>,
}

/// The program's two address buffers and its time limit.
struct Buffers {
    own: Option<AddressOut>,
    peer: Option<AddressOut>,
    timeout: GuestPtr<TimeVal>,
}

impl Buffers {
    fn new(
        (own, own_len): (GuestPtr<SockAddr>, GuestPtr<i32>),
        (peer, peer_len): (GuestPtr<SockAddr>, GuestPtr<i32>),
        timeout: GuestPtr<TimeVal>,
    ) -> Buffers {
        Buffers { own: AddressOut::new(own, own_len), peer: AddressOut::new(peer, peer_len), timeout }
    }

    /// The arguments, checked for a socket of family `fam` before anything
    /// is connected: a buffer too small for it is `WSAEFAULT` (inferred).
    fn check(&self, fam: u32) -> R<Wanted> {
        let room = |out: Option<AddressOut>| out.map(|o| o.room(|| Ok(fam))).transpose();
        let (own, peer) = (room(self.own)?, room(self.peer)?);
        // Any limit is taken; a negative one has passed already (native run B14).
        let limit = (!self.timeout.is_null()).then(|| connect::millis(self.timeout.read()).unwrap_or(0));
        Ok(Wanted { own, peer, limit })
    }
}

/// Connect `s` to the first of `to` that takes it, one after the other. Both
/// callers block even on a non-blocking socket, the time limit is looked at
/// between two attempts, not in one, and the error is the last attempt's
/// (all Learn).
fn connect_any(s: Socket, to: &[Addr], wanted: &Wanted) -> R<()> {
    let begin = im::GetTickCount64();
    let nonblocking = sock::info(s)?.flags & info_flags::NONBLOCKING != 0;
    if nonblocking {
        sock::set_nonblocking(s, false)?;
    }
    let mut r = Err(WSAEHOSTUNREACH);
    for (i, a) in to.iter().enumerate() {
        // The first address is always tried (native run B14).
        if i > 0 && wanted.limit.is_some_and(|ms| im::GetTickCount64().wrapping_sub(begin) >= u64::from(ms)) {
            r = Err(WSAETIMEDOUT);
            break;
        }
        r = sock::connect_to(s, a);
        if r.is_ok() {
            break;
        }
    }
    if nonblocking {
        let back = sock::set_nonblocking(s, true);
        if r.is_ok() {
            back?;
        }
    }
    r?;
    for (room, which) in [(wanted.own, End::Own), (wanted.peer, End::Peer)] {
        if let Some(room) = room {
            room.write(&sock::end(s, which)?);
        }
    }
    Ok(())
}

/// The family of the stream socket `s`; Learn: the calls work "only for
/// connection-oriented sockets", another is `WSAEINVAL` (inferred).
fn stream_family(s: Socket) -> R<u32> {
    let i = sock::info(s)?;
    if i.kind == kind::STREAM { Ok(i.family) } else { Err(WSAEINVAL) }
}

/// `BOOL WSAConnectByList(SOCKET s, PSOCKET_ADDRESS_LIST SocketAddress,
/// LPDWORD LocalAddressLength, LPSOCKADDR LocalAddress, LPDWORD
/// RemoteAddressLength, LPSOCKADDR RemoteAddress, const struct timeval
/// *timeout, LPWSAOVERLAPPED Reserved)`. The host picks the source address of
/// each destination.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAConnectByList(
    s: Socket,
    list: GuestPtr<SocketAddressList>,
    local_len: GuestPtr<i32>,
    local: GuestPtr<SockAddr>,
    remote_len: GuestPtr<i32>,
    remote: GuestPtr<SockAddr>,
    timeout: GuestPtr<TimeVal>,
    reserved: GuestPtr<Overlapped>,
) -> i32 {
    let buffers = Buffers::new((local, local_len), (remote, remote_len), timeout);
    boolean(started().and_then(|()| {
        let fam = stream_family(s)?;
        if list.is_null() || !reserved.is_null() {
            return Err(WSAEINVAL);
        }
        let count = usize::try_from(field!(list, SocketAddressList.count).read()).map_err(|_| WSAEINVAL)?;
        if count == 0 {
            return Err(WSAEINVAL);
        }
        let wanted = buffers.check(fam)?;
        let first = field!(list, SocketAddressList.first).cast::<SocketAddress>();
        let entry = |i: usize| {
            let a = first.add(i).read();
            address::read(GuestPtr::new(nt_types::wide(a.sockaddr)), a.length)
        };
        // Every entry is looked at before this call has memory of its own: a
        // bad one faults here.
        for i in 0..count {
            entry(i)?;
        }
        let mut to = addresses(count)?;
        for i in 0..count {
            to.push(entry(i)?);
        }
        connect_any(s, &to, &wanted)
    }))
}

fn addresses(count: usize) -> R<List<Addr>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(count).map_err(|_| WSAENOBUFS)?;
    Ok(v)
}

/// `WSAConnectByName`'s work. Neither name may be NULL (Learn).
fn by_name<T: Unit>(
    s: Socket,
    (node, service): (GuestPtr<T>, GuestPtr<T>),
    buffers: Buffers,
    reserved: GuestPtr<Overlapped>,
) -> i32 {
    boolean(started().and_then(|()| {
        let fam = stream_family(s)?;
        if !reserved.is_null() || node.is_null() || service.is_null() {
            return Err(WSAEINVAL);
        }
        let wanted = buffers.check(fam)?;
        touch([node, service]);
        let (node, service) = (T::read(node)?, T::read(service)?);
        let hints =
            Hints { flags: 0, family: family::UNSPEC, socket_type: proto::SOCK_STREAM, protocol: proto::IPPROTO_TCP };
        let r = names::resolve(Some(&node), Some(&service), hints)?;
        let mut to = addresses(r.count)?;
        to.extend(r.entries().filter_map(|e| connect::reachable(fam, e.addr)));
        if to.is_empty() {
            // Learn has WSAEHOSTUNREACH; Windows says this (native run B12).
            return Err(WSAHOST_NOT_FOUND);
        }
        connect_any(s, &to, &wanted)
    }))
}

/// `BOOL WSAConnectByNameW(SOCKET s, LPWSTR nodename, LPWSTR servicename,
/// LPDWORD LocalAddressLength, LPSOCKADDR LocalAddress, LPDWORD
/// RemoteAddressLength, LPSOCKADDR RemoteAddress, const struct timeval
/// *timeout, LPWSAOVERLAPPED Reserved)`: connect to the addresses of a name.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAConnectByNameW(
    s: Socket,
    node: GuestPtr<u16>,
    service: GuestPtr<u16>,
    local_len: GuestPtr<i32>,
    local: GuestPtr<SockAddr>,
    remote_len: GuestPtr<i32>,
    remote: GuestPtr<SockAddr>,
    timeout: GuestPtr<TimeVal>,
    reserved: GuestPtr<Overlapped>,
) -> i32 {
    let buffers = Buffers::new((local, local_len), (remote, remote_len), timeout);
    by_name(s, (node, service), buffers, reserved)
}

#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAConnectByNameA(
    s: Socket,
    node: GuestPtr<u8>,
    service: GuestPtr<u8>,
    local_len: GuestPtr<i32>,
    local: GuestPtr<SockAddr>,
    remote_len: GuestPtr<i32>,
    remote: GuestPtr<SockAddr>,
    timeout: GuestPtr<TimeVal>,
    reserved: GuestPtr<Overlapped>,
) -> i32 {
    let buffers = Buffers::new((local, local_len), (remote, remote_len), timeout);
    by_name(s, (node, service), buffers, reserved)
}

/// `WSAJoinLeaf(s, name, namelen, lpCallerData, lpCalleeData, lpSQOS, lpGQOS,
/// dwFlags)`: `WSASocket` makes no multipoint sockets here (their flags are
/// `WSAEINVAL`), and Learn's answer for a socket made without them is
/// `WSAEINVAL`. Programs join a group with `IP_ADD_MEMBERSHIP` too.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAJoinLeaf(
    s: Socket,
    _name: GuestPtr<SockAddr>,
    _namelen: i32,
    _caller: GuestPtr<WsaBuf>,
    _callee: GuestPtr<WsaBuf>,
    _sqos: GuestPtr<Qos>,
    _gqos: GuestPtr<Qos>,
    _flags: u32,
) -> Socket {
    socket_result(started().and_then(|()| sock::info(s)).and(Err(WSAEINVAL)))
}
