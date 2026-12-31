//! Sockets and their calls (D749 items 1 to 4, 8, 11 to 13): creation,
//! names, connections, data, options and the I/O controls. Each export
//! checks and translates its arguments with `crates/winsock`, makes one
//! `MinwineSocket` request (a few make two: an option checks the socket's
//! family first), and translates the answer back.

use alloc::vec::Vec;

use guest_common::field;
use nt_types::abi::{InterfaceInfo, Overlapped, Plain, WsaBuf, WsaProtocolInfoW};
use nt_types::socket::{self as ns, Addr, MAX_TRANSFER, family, kind, op, ready};
use winsock::catalog;
use winsock::overlapped::Ended;
use winsock::proto::{self, *};

use crate::address::{self, AddressOut, Room, SockAddr};
use crate::completion::{self, Completion};
use crate::error::*;
use crate::handle::{Handle, Socket};
use crate::imports::{self as im, ProcessHeap, RwLock};
use crate::kernel;
use crate::pending;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::request::{ask, ask_host, end_private, make_private, receive, tell, tell_private};
use crate::started;
use crate::state;
use crate::transfer::{Lane, readiness};

/// A `WSAPROTOCOL_INFOA`, as `winsock::catalog` lays it out.
#[derive(Clone, Copy)]
#[repr(C, align(4))]
pub struct WsaProtocolInfoA(pub [u8; catalog::INFO_A_SIZE]);

/// A `QOS`, which no call here looks into.
pub struct Qos;

/// A socket this DLL made and has not given to the program yet: closed when
/// dropped.
pub struct NewSocket(Socket);

impl Drop for NewSocket {
    fn drop(&mut self) {
        // Nobody else has the handle, so the close cannot fail.
        let _ = tell(self.0, op::CLOSE, &[]);
    }
}

impl NewSocket {
    /// The socket of an `accept`'s answer.
    fn of(answer: [u8; 8]) -> NewSocket {
        let s = Socket::from_wide(u64::from_le_bytes(answer));
        pending::born(s);
        NewSocket(s)
    }

    /// A socket that a call which never ended had made.
    pub fn again(s: Socket) -> NewSocket {
        NewSocket(s)
    }

    pub fn socket(&self) -> Socket {
        self.0
    }

    /// The socket, the program's from now on: [`close_all`] knows it.
    pub fn give(self) -> R<Socket> {
        {
            let mut open = OPEN.write();
            let open = open.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
            if let Err(i) = open.binary_search(&self.0) {
                open.try_reserve(1).map_err(|_| WSAENOBUFS)?;
                open.insert(i, self.0);
            }
        }
        Ok(core::mem::ManuallyDrop::new(self).0)
    }
}

/// The sockets that the program has, by number, from the calls of this DLL. One
/// that it closed with `CloseHandle` stays until its number is a socket's again.
static OPEN: RwLock<Option<Vec<Socket, ProcessHeap>>> = RwLock::new(None);

fn place(open: &Option<Vec<Socket, ProcessHeap>>, s: Socket) -> Option<usize> {
    open.as_ref()?.binary_search(&s).ok()
}

/// Whether the program has `s`, or closed it with `CloseHandle`.
pub fn is_given(s: Socket) -> bool {
    place(&OPEN.read(), s).is_some()
}

fn taken_back(s: Socket) {
    let mut open = OPEN.write();
    if let Some(i) = place(&open, s)
        && let Some(open) = open.as_mut()
    {
        open.remove(i);
    }
}

/// A SOCKET result: the socket, given to the program, or `INVALID_SOCKET` with
/// the error set.
pub fn socket_result(r: R<NewSocket>) -> Socket {
    r.and_then(NewSocket::give).unwrap_or_else(|e| {
        e.set();
        Socket::INVALID
    })
}

/// The socket's family, type, protocol and flags (`op::INFO`):
/// `WSAENOTSOCK` for anything else.
pub fn info(s: Socket) -> R<ns::Info> {
    let mut out = [0u8; ns::Info::SIZE];
    ask(s, op::INFO, &[], &mut out)?;
    ns::Info::decode(&out).ok_or(WSAEINVAL)
}

pub fn is_datagram(s: Socket) -> R<bool> {
    Ok(info(s)?.kind == kind::DGRAM)
}

/// A socket that nothing is sent through, for this DLL's own use: a poll that
/// waits for it to be readable ends once it is shut down.
pub struct Waker(NewSocket);

impl Waker {
    pub fn new() -> R<Waker> {
        let private = || make_private(|| make((family::V4, kind::DGRAM, ns::proto::UDP), false));
        pending::birth(private).map(|s| Waker(NewSocket(s)))
    }

    pub fn socket(&self) -> Socket {
        self.0.0
    }
}

impl Drop for Waker {
    fn drop(&mut self) {
        // Before the close, after which the number may be the program's.
        end_private();
    }
}

/// End the poll that waits for `waker`.
pub fn wake(waker: Socket) {
    // The host says that it is not connected, and wakes who polls it all the same.
    let _ = tell_private(waker, op::SHUTDOWN, &ns::SHUT_BOTH.to_le_bytes());
}

fn create(triple: (u32, u32, u32), inherit: bool) -> R<NewSocket> {
    pending::birth(|| make(triple, inherit)).map(NewSocket)
}

/// `op::CREATE`.
fn make((family, kind, protocol): (u32, u32, u32), inherit: bool) -> R<Socket> {
    let flags = if inherit { ns::create_flags::INHERIT } else { 0 };
    let mut out = [0u8; 8];
    check(ask_host(op::CREATE, &ns::Create { family, kind, protocol, flags }.encode(), &mut out).0)?;
    Ok(Socket::from_wide(u64::from_le_bytes(out)))
}

/// `SOCKET socket(int af, int type, int protocol)`: inheritable (Learn).
pub extern "system" fn socket(af: i32, ty: i32, protocol: i32) -> Socket {
    socket_result(started().and_then(|()| create(proto::socket_triple(af, ty, protocol)?, true)))
}

/// `dwCatalogEntryId` of a `WSAPROTOCOL_INFO` that [`WSADuplicateSocketW`]
/// filled: minwine's own mark. `dwProviderReserved` is the duplicate's number
/// then, and every `WSASocket` with the structure has that one socket, closed
/// or not (D749 item 11, native run B5).
const DUPLICATE_MARK: u32 = 0x4D57_5344;

/// The highest number that `WSASocket` takes for a group. A group has no effect:
/// Learn has the two that there are only as constraints of a provider.
const SG_CONSTRAINED_GROUP: u32 = 2;
/// Needs a privilege that no program here has.
const WSA_FLAG_ACCESS_SYSTEM_SECURITY: u32 = 0x40;
/// The socket is as any other: the functions of registered I/O are not to be had.
const WSA_FLAG_REGISTERED_IO: u32 = 0x100;

/// A group or a flag that there is not is refused as in native run B9; the flags
/// of multipoint sockets are, for want of a provider with those.
fn wsa_socket(
    af: i32,
    ty: i32,
    protocol: i32,
    info: GuestPtr<WsaProtocolInfoW>,
    group: u32,
    flags: u32,
) -> R<NewSocket> {
    started()?;
    if group > SG_CONSTRAINED_GROUP || flags & WSA_FLAG_ACCESS_SYSTEM_SECURITY != 0 {
        return Err(WSAEINVAL);
    }
    if flags & !(WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT | WSA_FLAG_REGISTERED_IO) != 0 {
        return Err(WSAEPROTOTYPE);
    }
    let (mut af, mut ty, mut protocol) = (af, ty, protocol);
    if !info.is_null() {
        if field!(info, WsaProtocolInfoW.catalog_entry_id).read() == DUPLICATE_MARK {
            let s = Socket::from_wide(u64::from(field!(info, WsaProtocolInfoW.provider_reserved).read()));
            return Ok(NewSocket(s));
        }
        if af == FROM_PROTOCOL_INFO {
            af = field!(info, WsaProtocolInfoW.address_family).read();
        }
        if ty == FROM_PROTOCOL_INFO {
            ty = field!(info, WsaProtocolInfoW.socket_type).read();
        }
        if protocol == FROM_PROTOCOL_INFO {
            protocol = field!(info, WsaProtocolInfoW.protocol).read();
        }
    }
    // A socket accepts WSA_FLAG_OVERLAPPED, as `socket`'s do on Windows.
    create(proto::socket_triple(af, ty, protocol)?, flags & WSA_FLAG_NO_HANDLE_INHERIT == 0)
}

/// `SOCKET WSASocketW(int af, int type, int protocol, LPWSAPROTOCOL_INFOW
/// lpProtocolInfo, GROUP g, DWORD dwFlags)`.
pub extern "system" fn WSASocketW(
    af: i32,
    ty: i32,
    protocol: i32,
    info: GuestPtr<WsaProtocolInfoW>,
    group: u32,
    flags: u32,
) -> Socket {
    socket_result(wsa_socket(af, ty, protocol, info, group, flags))
}

/// `WSASocketA`: the fields up to the protocol's name are the same in both
/// forms of the structure, and only they are read.
pub extern "system" fn WSASocketA(
    af: i32,
    ty: i32,
    protocol: i32,
    info: GuestPtr<WsaProtocolInfoA>,
    group: u32,
    flags: u32,
) -> Socket {
    socket_result(wsa_socket(af, ty, protocol, info.cast(), group, flags))
}

pub extern "system" fn closesocket(s: Socket) -> i32 {
    done(started().and_then(|()| close(s)))
}

/// Close `s`, which gets no more window messages, refuse the connection a
/// `WSAAccept` deferred on it, and end its overlapped calls: before the close,
/// after which another socket may have the number.
fn close(s: Socket) -> R<()> {
    crate::asynch::forget(s);
    crate::connect::drop_deferred(s);
    taken_back(s);
    pending::close(s, || tell(s, op::CLOSE, &[]).map(|_| ()))
}

/// Close the sockets that the program still has: the last `WSACleanup` does
/// (Learn, native run B4).
pub fn close_all() {
    let all = OPEN.write().take();
    for s in all.into_iter().flatten() {
        // A number that is no socket's any more is not closed.
        let _ = close(s);
    }
}

pub extern "system" fn bind(s: Socket, name: GuestPtr<SockAddr>, len: i32) -> i32 {
    done(started().and_then(|()| {
        let bound = address::read(name, len).and_then(|a| tell(s, op::BIND, &a.encode()));
        bound.map(|_| ()).map_err(|e| state::binding(s, len, e))
    }))
}

/// `op::CONNECT` of `s` to `a`.
pub fn connect_to(s: Socket, a: &Addr) -> R<()> {
    tell(s, op::CONNECT, &a.encode()).map(|_| ())
}

/// [`connect_to`] the program's address.
fn connect_by(s: Socket, name: GuestPtr<SockAddr>, len: i32) -> R<()> {
    let connected = address::read(name, len).and_then(|a| connect_to(s, &a));
    connected.map_err(|e| state::addressing(s, len, e))
}

/// `connect`: a blocking socket waits (D749 item 3); a non-blocking one
/// fails with `WSAEWOULDBLOCK` while the connect is in progress (item 4).
pub extern "system" fn connect(s: Socket, name: GuestPtr<SockAddr>, len: i32) -> i32 {
    done(started().and_then(|()| connect_by(s, name, len)))
}

/// `WSAConnect(s, name, namelen, lpCallerData, lpCalleeData, lpSQOS,
/// lpGQOS)` (D979): `connect`. TCP/IP carries no connection data and no quality
/// of service: what the program gives of them is not looked at, and no data comes
/// back (native run B9).
pub extern "system" fn WSAConnect(
    s: Socket,
    name: GuestPtr<SockAddr>,
    len: i32,
    _caller: GuestPtr<WsaBuf>,
    callee: GuestPtr<WsaBuf>,
    _sqos: GuestPtr<Qos>,
    _gqos: GuestPtr<Qos>,
) -> i32 {
    done(started().and_then(|()| {
        connect_by(s, name, len)?;
        if !callee.is_null() {
            field!(callee, WsaBuf.len).write(0);
        }
        Ok(())
    }))
}

pub extern "system" fn listen(s: Socket, backlog: i32) -> i32 {
    done(started().and_then(|()| tell(s, op::LISTEN, &backlog.to_le_bytes()).map(|_| ())))
}

/// `accept`'s look at the peer's buffer, before a connection is taken, as
/// Windows does. Without a length the peer is not asked for (native run B12).
pub fn peer_room(s: Socket, addr: GuestPtr<SockAddr>, addrlen: GuestPtr<i32>) -> R<Option<Room>> {
    if addrlen.is_null() {
        return Ok(None);
    }
    let room = AddressOut::new(addr, addrlen).map(|out| out.room(|| Ok(info(s)?.family)));
    room.transpose().map_err(|e| state::accepting(s, e))
}

/// A connection that came in, and its peer.
pub struct Connection {
    pub socket: NewSocket,
    pub peer: Option<Addr>,
}

/// The next connection on `s`: one that a `WSAAccept` deferred, else the
/// host's.
pub fn take_connection(s: Socket) -> R<Connection> {
    if let Some(deferred) = crate::connect::take_deferred(s) {
        return Ok(deferred);
    }
    let _accepting = pending::Accepting::begin();
    let mut out = [0u8; 8 + Addr::SIZE];
    ask(s, op::ACCEPT, &[], &mut out)?;
    let (socket, peer) = out.split_first_chunk::<8>().ok_or(WSAEINVAL)?;
    Ok(Connection { socket: NewSocket::of(*socket), peer: Addr::decode(peer) })
}

/// `accept`: the new socket has the listening socket's properties (Learn).
pub extern "system" fn accept(s: Socket, addr: GuestPtr<SockAddr>, addrlen: GuestPtr<i32>) -> Socket {
    socket_result(started().and_then(|()| {
        let room = peer_room(s, addr, addrlen)?;
        let Connection { socket, peer } = take_connection(s).map_err(|e| state::accepting(s, e))?;
        crate::asynch::accepted(s, socket.socket());
        if let (Some(room), Some(peer)) = (room, peer) {
            room.write(&peer);
        }
        Ok(socket)
    }))
}

/// Which end of a connection an address is of, as `op::NAME` numbers them.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum End {
    Own = 0,
    Peer = 1,
}

/// The address of `s`'s end `which`.
pub fn end(s: Socket, which: End) -> R<Addr> {
    let mut out = [0u8; Addr::SIZE];
    ask(s, op::NAME, &(which as u32).to_le_bytes(), &mut out)?;
    Addr::decode(&out).ok_or(WSAEINVAL)
}

fn name(s: Socket, which: End, name: GuestPtr<SockAddr>, len: GuestPtr<i32>) -> i32 {
    done(started().and_then(|()| {
        let out = AddressOut::new(name, len).ok_or(WSAEFAULT)?;
        if len.is_null() {
            return Err(WSAEFAULT);
        }
        let a = end(s, which)?;
        if a.family == family::UNSPEC {
            return Err(WSAEINVAL);
        }
        out.room(|| Ok(a.family))?.write(&a);
        Ok(())
    }))
}

pub extern "system" fn getsockname(s: Socket, addr: GuestPtr<SockAddr>, len: GuestPtr<i32>) -> i32 {
    name(s, End::Own, addr, len)
}

pub extern "system" fn getpeername(s: Socket, addr: GuestPtr<SockAddr>, len: GuestPtr<i32>) -> i32 {
    name(s, End::Peer, addr, len)
}

/// `op::SHUTDOWN` of `s`, `how` in neutral numbers. The end of the sending side
/// comes behind the overlapped sends that wait: Learn has the FIN sent "after
/// all data is sent".
fn shut(s: Socket, how: u32) -> R<()> {
    if how == ns::SHUT_RECV || !pending::shut_behind(s)? {
        return shut_now(s, how);
    }
    if how == ns::SHUT_SEND { Ok(()) } else { shut_now(s, ns::SHUT_RECV) }
}

/// Whether `s` is a listening socket.
pub fn listens(s: Socket) -> R<bool> {
    Ok(u32::read_from(&host_option(s, ns::opt::ACCEPTCONN)?).is_some_and(|on| on != 0))
}

/// The shutdown itself. A stream without a connection has none to end, and stays
/// as it is: the host would stop one that listens, and one that connects later
/// would read nothing.
pub fn shut_now(s: Socket, how: u32) -> R<()> {
    let datagram = is_datagram(s)?;
    if !datagram {
        end(s, End::Peer)?;
    }
    match tell(s, op::SHUTDOWN, &how.to_le_bytes()) {
        // The host has shut it down all the same, and Windows says no more than
        // that of a datagram socket (native run B10).
        Err(WSAENOTCONN) if datagram => Ok(()),
        r => r.map(|_| ()),
    }
}

/// Reset the connection of the stream `s`: its calls end with `WSAECONNABORTED`.
pub fn abort(s: Socket) {
    // Without a connection there is nothing to reset.
    let _ = tell_private(s, op::SHUTDOWN, &ns::SHUT_ABORT.to_le_bytes());
}

/// Whether `s` and `other` are handles of one socket.
pub fn is_same(s: Socket, other: Socket) -> bool {
    s == other || im::NtCompareObjects(s.object(), other.object()).is_success()
}

pub extern "system" fn shutdown(s: Socket, how: i32) -> i32 {
    done(started().and_then(|()| {
        let how = proto::shutdown_how(how).map_err(|e| state::shutting(s, e.into()))?;
        shut(s, how)
    }))
}

/// `int WSASendDisconnect(SOCKET s, LPWSABUF lpOutboundDisconnectData)`
/// (D1203): `shutdown` of the sending side. A stream socket does not look at the
/// data, a datagram socket refuses any (native run B10).
pub extern "system" fn WSASendDisconnect(s: Socket, data: GuestPtr<WsaBuf>) -> i32 {
    done(started().and_then(
        |()| {
            if !data.is_null() && is_datagram(s)? { Err(WSAEINVAL) } else { shut(s, ns::SHUT_SEND) }
        },
    ))
}

/// `int WSARecvDisconnect(SOCKET s, LPWSABUF lpInboundDisconnectData)`:
/// `shutdown` of the receiving side (Learn), and no data, whose length stays
/// (native run B10).
pub extern "system" fn WSARecvDisconnect(s: Socket, _data: GuestPtr<WsaBuf>) -> i32 {
    done(started().and_then(|()| shut(s, ns::SHUT_RECV)))
}

/// The byte-order calls that name a socket: every protocol here has the
/// network order of TCP/IP. The socket is looked at, as Learn's `WSAENOTSOCK`
/// says.
fn swapped<T: ptr::Pod>(s: Socket, v: T, out: GuestPtr<T>) -> i32 {
    done(started().and_then(|()| {
        info(s)?;
        if out.is_null() {
            return Err(WSAEFAULT);
        }
        out.write(v);
        Ok(())
    }))
}

/// `WSAHtonl` and `WSANtohl`.
pub extern "system" fn swap_u32_of(s: Socket, v: u32, out: GuestPtr<u32>) -> i32 {
    swapped(s, v.swap_bytes(), out)
}

/// `WSAHtons` and `WSANtohs`.
pub extern "system" fn swap_u16_of(s: Socket, v: u16, out: GuestPtr<u16>) -> i32 {
    swapped(s, v.swap_bytes(), out)
}

/// The `len` bytes of the program at `at`: `WSAEINVAL` for a negative length,
/// `WSAEFAULT` for no buffer.
fn bytes_of(at: GuestPtr<u8>, len: i32) -> R<GuestSlice<u8>> {
    let len = usize::try_from(len).map_err(|_| WSAEINVAL)?;
    if at.is_null() && len > 0 { Err(WSAEFAULT) } else { Ok(GuestSlice::new(at, len)) }
}

/// Read the first and the last byte, for a bad buffer to fault before this
/// DLL has memory of its own.
pub fn touch(bytes: GuestSlice<u8>) {
    if let Some(last) = bytes.len().checked_sub(1) {
        ptr::read_u8(bytes.ptr().addr());
        ptr::read_u8(bytes.ptr().add(last).addr());
    }
}

/// `send` and `sendto`: the data in pieces of at most `MAX_TRANSFER` with
/// the header. A blocking socket's request sends all of its piece; a
/// non-blocking one's may take less, which ends the call (D749 item 3).
fn transmit(s: Socket, bytes: GuestSlice<u8>, flags: i32, to: Option<Addr>) -> R<i32> {
    let is_sent_to = || if to.is_some() { is_datagram(s) } else { Ok(false) };
    let header = ns::SendHeader { flags: proto::send_flags(flags, is_sent_to)?, to }.encode();
    let chunk = MAX_TRANSFER as usize - header.len();
    let total = bytes.len();
    touch(bytes);
    pending::wait_turn(s, Lane::Send)?;
    let mut v: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(header.len() + total.min(chunk)).map_err(|_| WSAENOBUFS)?;
    let mut sent = 0usize;
    loop {
        let n = (total - sent).min(chunk);
        v.clear();
        v.extend_from_slice(&header);
        v.resize(header.len() + n, 0);
        ptr::read_bytes_into(bytes.ptr().add(sent), &mut v[header.len()..]);
        match tell(s, op::SEND, &v) {
            Ok(got) => {
                sent += got as usize;
                if got as usize != n || sent >= total {
                    break;
                }
            }
            Err(e) if sent == 0 => return Err(e),
            Err(_) => break,
        }
    }
    Ok(sent as i32)
}

pub extern "system" fn send(s: Socket, buf: GuestPtr<u8>, len: i32, flags: i32) -> i32 {
    int(started().and_then(|()| {
        let sent = bytes_of(buf, len).and_then(|bytes| transmit(s, bytes, flags, None));
        sent.map_err(|e| state::sending(s, false, e))
    }))
}

pub extern "system" fn sendto(
    s: Socket,
    buf: GuestPtr<u8>,
    len: i32,
    flags: i32,
    to: GuestPtr<SockAddr>,
    tolen: i32,
) -> i32 {
    int(started().and_then(|()| {
        let destination = if to.is_null() { Ok(None) } else { address::read(to, tolen).map(Some) };
        let sent = destination.and_then(|to| transmit(s, bytes_of(buf, len)?, flags, to));
        sent.map_err(|e| {
            let addressed = !to.is_null() && is_datagram(s) == Ok(true);
            state::sending(s, addressed, if addressed { state::addressing(s, tolen, e) } else { e })
        })
    }))
}

/// The room for a datagram's sender in `from`, looked at before a datagram is
/// taken (D1441). A stream socket ignores `from` (Learn): `None`.
pub fn sender_room(s: Socket, from: GuestPtr<SockAddr>, fromlen: GuestPtr<i32>) -> R<Option<Room>> {
    let Some(out) = AddressOut::new(from, fromlen) else { return Ok(None) };
    let mut stream = false;
    let room = out.room(|| {
        let i = info(s)?;
        stream = i.kind == kind::STREAM;
        Ok(i.family)
    });
    if stream { Ok(None) } else { room.map(Some) }
}

/// `recv` and `recvfrom`: at most `MAX_TRANSFER` bytes, straight into the
/// caller's buffer. A datagram longer than the buffer fills it and fails
/// with `WSAEMSGSIZE` (Learn); the sender is still written.
fn take(s: Socket, into: GuestSlice<u8>, flags: u32, from: Option<Room>) -> R<i32> {
    let n = into.len().min(MAX_TRANSFER as usize);
    pending::wait_turn(s, Lane::of_receive(flags))?;
    let mut sender = [0u8; Addr::SIZE];
    let addr_out = if from.is_some() { ptr::start_of_mut(&mut sender).addr() } else { 0 };
    let header = ns::RecvHeader { flags, len: n as u32, addr_out };
    let (r, got) = receive(s, &header, GuestSlice::new(into.ptr(), n));
    if let Err(e) = r
        && e != WSAEMSGSIZE
    {
        // Nobody has the port that a datagram went to: Windows' error for it is
        // another than for a connection (native run B6).
        return Err(if e == WSAECONNREFUSED && is_datagram(s)? { WSAECONNRESET } else { e });
    }
    // The host leaves the address of a stream socket's peer unspecified.
    if let Some(room) = from
        && let Some(a) = Addr::decode(&sender)
    {
        room.write(&a);
    }
    r.map(|()| got as i32)
}

pub extern "system" fn recv(s: Socket, buf: GuestPtr<u8>, len: i32, flags: i32) -> i32 {
    int(started().and_then(|()| {
        let taken = bytes_of(buf, len)
            .and_then(|into| take(s, into, proto::recv_flags(flags, || state::is_datagram_for_all(s))?, None));
        taken.map_err(|e| state::receiving(s, false, e))
    }))
}

pub extern "system" fn recvfrom(
    s: Socket,
    buf: GuestPtr<u8>,
    len: i32,
    flags: i32,
    from: GuestPtr<SockAddr>,
    fromlen: GuestPtr<i32>,
) -> i32 {
    int(started().and_then(|()| {
        let taken = bytes_of(buf, len).and_then(|into| {
            if !from.is_null() && fromlen.is_null() {
                return Err(WSAEFAULT);
            }
            let flags = proto::recv_flags(flags, || state::is_datagram_for_all(s))?;
            take(s, into, flags, sender_room(s, from, fromlen)?)
        });
        taken.map_err(|e| state::receiving(s, true, e))
    }))
}

/// The host's bytes of the option `id` of `s`.
fn host_option(s: Socket, id: u32) -> R<[u8; 16]> {
    let input: [u8; <ns::OptionHeader as Plain>::SIZE] = ns::encoded(&ns::OptionHeader { option: id });
    let mut got = [0u8; 16];
    ask(s, op::GET_OPTION, &input, &mut got)?;
    Ok(got)
}

/// Set `s`'s option `o` to the value `raw`, in the program's layout.
pub fn set_option(s: Socket, o: &Opt, raw: &[u8]) -> R<()> {
    let i = info(s)?;
    let reach = o.for_set(i.family, i.kind)?;
    let (v, m) = proto::option_value_in(o, i.kind, raw)?;
    if reach != Reach::Socket {
        return Ok(());
    }
    // A socket has one of these two at most (native run B6).
    let other = match o.id {
        ns::opt::REUSEADDR => Some(ns::opt::EXCLUSIVEADDRUSE),
        ns::opt::EXCLUSIVEADDRUSE => Some(ns::opt::REUSEADDR),
        _ => None,
    };
    if let Some(other) = other
        && v[..m].iter().any(|b| *b != 0)
        && host_option(s, other)?.iter().any(|b| *b != 0)
    {
        return Err(WSAEINVAL);
    }
    // The option's header, then its value.
    const AT: usize = <ns::OptionHeader as Plain>::SIZE;
    let mut input = [0u8; AT + OPTION_SIZE];
    ns::OptionHeader { option: o.id }.write_to(&mut input);
    input[AT..AT + m].copy_from_slice(&v[..m]);
    tell(s, op::SET_OPTION, &input[..AT + m]).map(|_| ())
}

/// The option `name` of `level`. That `s` is a socket is looked at first.
fn option(s: Socket, level: i32, name: i32) -> R<Opt> {
    Ok(proto::option(level, name, info(s)?.kind)?)
}

/// The most bytes an option's value has.
const OPTION_SIZE: usize = 20;

pub extern "system" fn setsockopt(s: Socket, level: i32, name: i32, val: GuestPtr<u8>, len: i32) -> i32 {
    done(started().and_then(|()| {
        let len = usize::try_from(len).map_err(|_| WSAEFAULT)?;
        if val.is_null() {
            return Err(WSAEFAULT);
        }
        let o = option(s, level, name)?;
        let mut raw = [0u8; OPTION_SIZE];
        let n = len.clamp(usize::from(o.takes_no_length()), raw.len());
        ptr::read_bytes_into(val, &mut raw[..n]);
        set_option(s, &o, &raw[..n])
    }))
}

pub extern "system" fn getsockopt(s: Socket, level: i32, name: i32, val: GuestPtr<u8>, len: GuestPtr<i32>) -> i32 {
    done(started().and_then(|()| {
        if val.is_null() || len.is_null() {
            return Err(WSAEFAULT);
        }
        let room = usize::try_from(len.read()).ok().filter(|n| *n != 0).ok_or(WSAEFAULT)?;
        let i = info(s)?;
        let refused = |no: NoValue| {
            if no.no_length {
                len.write(0);
            }
            WsaError::from(no.error)
        };
        let o = proto::option(level, name, i.kind).map_err(|error| refused(NoValue { error, no_length: true }))?;
        let reach = o.for_get(i.family, i.kind).map_err(refused)?;
        if o.clears() {
            GuestSlice::new(val, room).fill(0);
        }
        let got = match reach {
            Reach::Socket => host_option(s, o.id)?,
            Reach::Nothing(v) => ns::encoded(&u128::from(v)),
        };
        let (v, n) = proto::option_value_out(&o, i.kind, &got, room).map_err(refused)?;
        ptr::write_bytes(val, &v[..n]);
        len.write(n as i32);
        Ok(())
    }))
}

/// One of `op::IOCTL`'s commands: its `u32` answer.
fn ioctl(s: Socket, command: u32, argument: u32) -> R<u32> {
    let input: [u8; <ns::IoctlRequest as Plain>::SIZE] = ns::encoded(&ns::IoctlRequest { command, argument });
    let mut out = [0u8; 4];
    ask(s, op::IOCTL, &input, &mut out)?;
    Ok(u32::from_le_bytes(out))
}

/// How long a blocking call of `s` waits in `lane`, in milliseconds
/// (`SO_RCVTIMEO`, `SO_SNDTIMEO`); `None` for as long as it takes.
pub fn time_limit(s: Socket, lane: Lane) -> R<Option<u32>> {
    let option = if lane == Lane::Send { ns::opt::SNDTIMEO } else { ns::opt::RCVTIMEO };
    Ok(u32::read_from(&host_option(s, option)?).filter(|ms| *ms != 0))
}

/// `SIOCATMARK`: TRUE also when no out-of-band data waits (Learn; native run B15
/// of sockets without a connection), where the host says no.
fn at_mark(s: Socket) -> R<u32> {
    let at = ioctl(s, ns::ioctl::ATMARK, 0)? != 0;
    Ok(u32::from(at || readiness(s, ready::OOB)? & ready::OOB == 0))
}

/// Make `s` a non-blocking socket, or a blocking one.
pub fn set_nonblocking(s: Socket, on: bool) -> R<()> {
    ioctl(s, ns::ioctl::NONBLOCK, u32::from(on)).map(|_| ())
}

/// `ioctlsocket(FIONBIO | FIONREAD | SIOCATMARK)` (D749 item 4). A list of
/// interfaces does not fit the argument; any other command is `WSAEOPNOTSUPP`
/// (native run B9).
pub extern "system" fn ioctlsocket(s: Socket, cmd: i32, arg: GuestPtr<u32>) -> i32 {
    done(started().and_then(|()| {
        if arg.is_null() {
            return Err(WSAEFAULT);
        }
        match cmd as u32 {
            FIONBIO => set_nonblocking(s, arg.read() != 0)?,
            FIONREAD => arg.write(ioctl(s, ns::ioctl::NREAD, 0)?),
            SIOCATMARK => arg.write(at_mark(s)?),
            other => {
                info(s)?;
                return Err(if other == SIO_GET_INTERFACE_LIST { WSAEFAULT } else { WSAEOPNOTSUPP });
            }
        }
        Ok(())
    }))
}

/// The most host interfaces one `SIO_GET_INTERFACE_LIST` reads.
const MAX_INTERFACES: usize = 256;

/// `SIO_GET_INTERFACE_LIST` (D749 item 12): one `INTERFACE_INFO` per host
/// IPv4 interface address, their bytes; a buffer of `room` bytes too small
/// for all is `WSAEFAULT`.
fn interface_list(out: GuestPtr<InterfaceInfo>, room: u32) -> R<u32> {
    // A `u32` count, then the records.
    const RECORDS: usize = <u32 as Plain>::SIZE;
    let mut list = [0u8; RECORDS + MAX_INTERFACES * ns::INTERFACE_SIZE];
    check(ask_host(op::INTERFACES, &[], &mut list).0)?;
    let count = (u32::read_from(&list).unwrap_or(0) as usize).min(MAX_INTERFACES);
    let need = count * size_of::<InterfaceInfo>();
    if out.is_null() || (room as usize) < need {
        return Err(WSAEFAULT);
    }
    // A `sockaddr_gen` holding a `sockaddr_in`.
    let sockaddr_gen = |ip: [u8; 4]| {
        let mut g = [0u8; 24];
        let (b, len) = proto::sockaddr_to(&Addr::v4(ip, 0));
        g[..len].copy_from_slice(&b[..len]);
        g
    };
    for i in 0..count {
        let r = ns::Interface::read_from(&list[RECORDS + i * ns::INTERFACE_SIZE..]).ok_or(WSANO_RECOVERY)?;
        out.add(i).write(InterfaceInfo {
            flags: proto::interface_flags(r.flags),
            address: sockaddr_gen(r.address),
            broadcast: sockaddr_gen(r.broadcast),
            netmask: sockaddr_gen(r.netmask),
        });
    }
    Ok(need as u32)
}

/// `WSAIoctl`: `FIONBIO`, `FIONREAD`, `SIOCATMARK` and
/// `SIO_GET_INTERFACE_LIST`; every other code is `WSAEOPNOTSUPP` (D749 item 12).
/// None of them waits: an overlapped call has ended when it returns, with 0 bytes
/// whatever its answer (native run B10), and a routine without a block is not
/// looked at.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAIoctl(
    s: Socket,
    code: u32,
    input: GuestPtr<u8>,
    input_len: u32,
    output: GuestPtr<u8>,
    output_len: u32,
    returned: GuestPtr<u32>,
    overlapped: GuestPtr<Overlapped>,
    completion: FnPtr<completion::Routine>,
) -> i32 {
    /// The bytes of the three commands' one argument or answer.
    const WORD: u32 = 4;
    done(started().and_then(|()| {
        info(s)?;
        if returned.is_null() {
            return Err(WSAEFAULT);
        }
        let completion = if overlapped.is_null() { None } else { Some(Completion::new(overlapped, completion)?) };
        let answer = match code {
            FIONBIO => {
                if input.is_null() || input_len < WORD {
                    return Err(WSAEFAULT);
                }
                set_nonblocking(s, input.cast::<u32>().read() != 0)?;
                0
            }
            FIONREAD | SIOCATMARK => {
                if output.is_null() || output_len < WORD {
                    return Err(WSAEFAULT);
                }
                let answer = if code == FIONREAD { ioctl(s, ns::ioctl::NREAD, 0)? } else { at_mark(s)? };
                output.cast::<u32>().write(answer);
                WORD
            }
            SIO_GET_INTERFACE_LIST => interface_list(output.cast(), output_len)?,
            _ => return Err(WSAEOPNOTSUPP),
        };
        returned.write(answer);
        if let Some(completion) = completion {
            completion.now(0, Ended::WELL);
        }
        Ok(())
    }))
}

/// `WSADuplicateSocket` for the calling process only (D749 item 11): a
/// duplicate handle that `WSASocket` returns, for the structure that `of` makes
/// at `out`. Another process is `WSAEINVAL`, a recorded limit.
fn duplicate<T: ptr::Pod>(s: Socket, process: u32, out: GuestPtr<T>, of: impl Fn(WsaProtocolInfoW) -> T) -> i32 {
    done(started().and_then(|()| {
        if out.is_null() {
            return Err(WSAEFAULT);
        }
        let i = info(s)?;
        if process != im::GetCurrentProcessId() {
            return Err(WSAEINVAL);
        }
        out.probe_write();
        let copy = kernel::duplicate(Handle::from_wide(s.wide())).map_err(WsaError::of)?.into_handle();
        out.write(of(catalog::info((i.family, i.kind, i.protocol), DUPLICATE_MARK, copy.wide() as u32)));
        Ok(())
    }))
}

pub extern "system" fn WSADuplicateSocketW(s: Socket, process: u32, out: GuestPtr<WsaProtocolInfoW>) -> i32 {
    duplicate(s, process, out, |w| w)
}

pub extern "system" fn WSADuplicateSocketA(s: Socket, process: u32, out: GuestPtr<WsaProtocolInfoA>) -> i32 {
    duplicate(s, process, out, |w| WsaProtocolInfoA(catalog::narrow(&w)))
}
