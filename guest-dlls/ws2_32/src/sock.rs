//! Sockets and their calls (D749 items 1 to 4, 8, 11 to 13): creation,
//! names, connections, data, options and the I/O controls. Each export
//! checks and translates its arguments with `crates/winsock`, makes one
//! `MinwineSocket` request (a few make two: an option checks the socket's
//! family first), and translates the answer back.

use core::mem::size_of;
use nt_types::{Ptr, SPtr};

use alloc::vec::Vec;

use guest_common::field;
use nt_types::abi::{InterfaceInfo, Plain, WsaProtocolInfoW};
use nt_types::socket::{self as ns, Addr, MAX_TRANSFER, family, op};
use winsock::catalog;
use winsock::error::*;
use winsock::proto::{self, *};

use crate::imports::{self as im, ProcessHeap};
use crate::{INVALID_SOCKET, R, check, fail, gate, int, ptr, started};

/// A SOCKET result: the handle, or `INVALID_SOCKET` with the error set.
fn socket_result(r: R<u64>) -> u64 {
    r.unwrap_or_else(|e| {
        fail(e);
        INVALID_SOCKET
    })
}

fn read_i32(at: u64) -> i32 {
    ptr::GuestPtr::<i32>::new(at).read()
}

fn write_i32(at: u64, v: i32) {
    ptr::GuestPtr::<i32>::new(at).write(v)
}

/// `shutdown`'s `SD_SEND`.
const SD_SEND: i32 = 1;

/// The socket's family, type, protocol and flags (`op::INFO`):
/// `WSAENOTSOCK` for anything else.
pub(crate) fn info(s: u64) -> R<ns::Info> {
    let mut out = [0u8; ns::Info::SIZE];
    check(gate(s, op::INFO, &[], ptr::buf_addr_mut(&mut out), out.len() as u32, 0))?;
    ns::Info::decode(&out).ok_or(WSAEINVAL)
}

fn create(f: u32, k: u32, p: u32, inherit: bool) -> R<u64> {
    let flags = if inherit { ns::create_flags::INHERIT } else { 0 };
    let c = ns::Create { family: f, kind: k, protocol: p, flags };
    let mut out = [0u8; 8];
    check(gate(0, op::CREATE, &c.encode(), ptr::buf_addr_mut(&mut out), 8, 0))?;
    Ok(u64::from_le_bytes(out))
}

/// `socket(af, type, protocol)`: inheritable (Learn).
pub extern "system" fn socket(af: i32, ty: i32, protocol: i32) -> u64 {
    socket_result(started().and_then(|()| {
        let (f, k, p) = proto::socket_triple(af, ty, protocol)?;
        create(f, k, p, true)
    }))
}

/// `dwCatalogEntryId` of a `WSAPROTOCOL_INFO` that [`WSADuplicateSocketW`]
/// filled: minwine's own mark, so `WSASocket` knows to take the handle in
/// `dwProviderReserved` (D749 item 11).
const DUPLICATE_MARK: u32 = 0x4D57_5344;

fn wsa_socket(af: i32, ty: i32, protocol: i32, info_at: u64, group: u32, flags: u32) -> R<u64> {
    started()?;
    if group != 0 || flags & !(WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT) != 0 {
        return Err(WSAEINVAL);
    }
    let (mut af, mut ty, mut protocol) = (af, ty, protocol);
    if info_at != 0 {
        // The fields up to the protocol name are the same in the A and W
        // forms, and only they are read.
        let pi = ptr::GuestPtr::<WsaProtocolInfoW>::new(info_at);
        if field!(pi, WsaProtocolInfoW.catalog_entry_id).read() == DUPLICATE_MARK {
            let reserved = field!(pi, WsaProtocolInfoW.provider_reserved);
            let h = u64::from(reserved.read());
            if h == 0 {
                return Err(WSAEINVAL);
            }
            info(h)?;
            reserved.write(0);
            return Ok(h);
        }
        if af == FROM_PROTOCOL_INFO {
            af = field!(pi, WsaProtocolInfoW.address_family).read();
        }
        if ty == FROM_PROTOCOL_INFO {
            ty = field!(pi, WsaProtocolInfoW.socket_type).read();
        }
        if protocol == FROM_PROTOCOL_INFO {
            protocol = field!(pi, WsaProtocolInfoW.protocol).read();
        }
    }
    let (f, k, p) = proto::socket_triple(af, ty, protocol)?;
    // A socket accepts WSA_FLAG_OVERLAPPED, as `socket`'s do on Windows;
    // only the overlapped calls themselves are absent.
    create(f, k, p, flags & WSA_FLAG_NO_HANDLE_INHERIT == 0)
}

pub extern "system" fn WSASocketW(af: i32, ty: i32, protocol: i32, info: Ptr, group: u32, flags: u32) -> u64 {
    let info = nt_types::wide(info);
    socket_result(wsa_socket(af, ty, protocol, info, group, flags))
}

pub extern "system" fn WSASocketA(af: i32, ty: i32, protocol: i32, info: Ptr, group: u32, flags: u32) -> u64 {
    let info = nt_types::wide(info);
    socket_result(wsa_socket(af, ty, protocol, info, group, flags))
}

pub extern "system" fn closesocket(s: SPtr) -> i32 {
    let s = nt_types::wide_s(s);
    int(started().and_then(|()| close(s)).map(|()| 0))
}

/// Close `s`, which gets no more window messages, and refuse the connection
/// a `WSAAccept` deferred on it: before the close, after which another socket
/// may have the number.
pub(crate) fn close(s: u64) -> R<()> {
    crate::asynch::forget(s);
    crate::connect::drop_deferred(s);
    check(gate(s, op::CLOSE, &[], 0, 0, 0)).map(|_| ())
}

/// The caller's `sockaddr` of `len` bytes.
pub(crate) fn sockaddr_in(name: u64, len: i32) -> R<Addr> {
    if name == 0 || len < 0 {
        return Err(WSAEFAULT);
    }
    let mut b = [0u8; SOCKADDR_IN6_SIZE];
    let n = (len as usize).min(b.len());
    ptr::read_in(name, &mut b[..n]);
    proto::sockaddr_from(&b[..n])
}

/// `a` as a `sockaddr` at `name`, whose `*namelen` must hold it
/// (`WSAEFAULT` otherwise); `*namelen` becomes its size.
pub(crate) fn sockaddr_out(a: &Addr, name: u64, namelen: u64) -> R<()> {
    let (b, n) = proto::sockaddr_to(a);
    if n == 0 {
        return Err(WSAEINVAL);
    }
    if read_i32(namelen) < n as i32 {
        return Err(WSAEFAULT);
    }
    ptr::write_out(name, &b[..n]);
    write_i32(namelen, n as i32);
    Ok(())
}

pub extern "system" fn bind(s: SPtr, name: Ptr, len: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let name = nt_types::wide(name);
    int(started().and_then(|()| {
        let a = sockaddr_in(name, len)?;
        check(gate(s, op::BIND, &a.encode(), 0, 0, 0)).map(|()| 0)
    }))
}

/// `connect`: a blocking socket waits (D749 item 3); a non-blocking one
/// fails with `WSAEWOULDBLOCK` while the connect is in progress (item 4).
pub extern "system" fn connect(s: SPtr, name: Ptr, len: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let name = nt_types::wide(name);
    int(started().and_then(|()| {
        let a = sockaddr_in(name, len)?;
        check(gate(s, op::CONNECT, &a.encode(), 0, 0, 0)).map(|()| 0)
    }))
}

/// `WSAConnect(s, name, namelen, lpCallerData, lpCalleeData, lpSQOS,
/// lpGQOS)` (D979): `connect` for sockets that carry no connection data and
/// no quality of service, which is what TCP/IP and UDP carry. Inferred
/// from Learn's page, not observed: caller data of a nonzero length is
/// `WSAEPROTONOSUPPORT` ("not supported by the service provider"), a flow
/// specification `WSAEOPNOTSUPP` ("cannot be satisfied"), and the callee
/// data's `len` is 0 after the connect (no data came back).
pub extern "system" fn WSAConnect(s: SPtr, name: Ptr, len: i32, caller: Ptr, callee: Ptr, sqos: Ptr, gqos: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let name = nt_types::wide(name);
    let caller = nt_types::wide(caller);
    let callee = nt_types::wide(callee);
    let sqos = nt_types::wide(sqos);
    let gqos = nt_types::wide(gqos);
    int(started().and_then(|()| {
        // `WSABUF.len` is its first field.
        if caller != 0 && ptr::GuestPtr::<u32>::new(caller).read() != 0 {
            return Err(WSAEPROTONOSUPPORT);
        }
        if sqos != 0 || gqos != 0 {
            return Err(WSAEOPNOTSUPP);
        }
        let a = sockaddr_in(name, len)?;
        check(gate(s, op::CONNECT, &a.encode(), 0, 0, 0))?;
        if callee != 0 {
            ptr::GuestPtr::<u32>::new(callee).write(0);
        }
        Ok(0)
    }))
}

pub extern "system" fn listen(s: SPtr, backlog: i32) -> i32 {
    let s = nt_types::wide_s(s);
    int(started().and_then(|()| check(gate(s, op::LISTEN, &backlog.to_le_bytes(), 0, 0, 0)).map(|()| 0)))
}

/// `WSAEFAULT` unless `*len` holds a `sockaddr` of family `fam`.
pub(crate) fn room_for(fam: u32, len: u64) -> R<()> {
    let need = if fam == family::V6 { SOCKADDR_IN6_SIZE } else { SOCKADDR_IN_SIZE };
    if len == 0 || read_i32(len) < need as i32 { Err(WSAEFAULT) } else { Ok(()) }
}

/// `accept`'s look at its arguments, before a connection is taken, as
/// Windows does.
pub(crate) fn accept_room(s: u64, addr: u64, addrlen: u64) -> R<()> {
    if addr == 0 { Ok(()) } else { room_for(info(s)?.family, addrlen) }
}

/// The next connection on `s` with its peer: one that a `WSAAccept`
/// deferred, else the host's.
pub(crate) fn take_connection(s: u64) -> R<(u64, Option<Addr>)> {
    if let Some((h, a)) = crate::connect::take_deferred(s) {
        return Ok((h, a));
    }
    let mut out = [0u8; 8 + Addr::SIZE];
    check(gate(s, op::ACCEPT, &[], ptr::buf_addr_mut(&mut out), out.len() as u32, 0))?;
    let h = u64::from_le_bytes([out[0], out[1], out[2], out[3], out[4], out[5], out[6], out[7]]);
    Ok((h, Addr::decode(&out[8..])))
}

fn accept_(s: u64, addr: u64, addrlen: u64) -> R<u64> {
    started()?;
    accept_room(s, addr, addrlen)?;
    let (h, peer) = take_connection(s)?;
    crate::asynch::accepted(s, h);
    if addr != 0
        && let Some(a) = peer
    {
        sockaddr_out(&a, addr, addrlen)?;
    }
    Ok(h)
}

/// `accept`: the new socket has the listening socket's properties (Learn).
pub extern "system" fn accept(s: SPtr, addr: Ptr, addrlen: Ptr) -> u64 {
    let s = nt_types::wide_s(s);
    let addr = nt_types::wide(addr);
    let addrlen = nt_types::wide(addrlen);
    socket_result(accept_(s, addr, addrlen))
}

/// `s`'s own address (`which` 0) or its peer's (1).
pub(crate) fn address(s: u64, which: u32) -> R<Addr> {
    let mut out = [0u8; Addr::SIZE];
    check(gate(s, op::NAME, &which.to_le_bytes(), ptr::buf_addr_mut(&mut out), out.len() as u32, 0))?;
    Addr::decode(&out).ok_or(WSAEINVAL)
}

fn name(s: u64, which: u32, name: u64, namelen: u64) -> R<i32> {
    started()?;
    if name == 0 || namelen == 0 {
        return Err(WSAEFAULT);
    }
    sockaddr_out(&address(s, which)?, name, namelen)?;
    Ok(0)
}

pub extern "system" fn getsockname(s: SPtr, n: Ptr, namelen: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let n = nt_types::wide(n);
    let namelen = nt_types::wide(namelen);
    int(name(s, 0, n, namelen))
}

pub extern "system" fn getpeername(s: SPtr, n: Ptr, namelen: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let n = nt_types::wide(n);
    let namelen = nt_types::wide(namelen);
    int(name(s, 1, n, namelen))
}

pub extern "system" fn shutdown(s: SPtr, how: i32) -> i32 {
    let s = nt_types::wide_s(s);
    int(started().and_then(|()| {
        let h = proto::shutdown_how(how)?;
        check(gate(s, op::SHUTDOWN, &h.to_le_bytes(), 0, 0, 0)).map(|()| 0)
    }))
}

/// `int WSASendDisconnect(SOCKET s, LPWSABUF lpOutboundDisconnectData)`
/// (D1203): `shutdown` of the sending side. TCP carries no disconnect data
/// (Learn): any is `WSAENOPROTOOPT`, the code Learn gives for data the
/// protocol does not support.
pub extern "system" fn WSASendDisconnect(s: SPtr, data: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    int(started().and_then(|()| {
        info(s)?;
        if nt_types::wide(data) != 0 {
            return Err(WSAENOPROTOOPT);
        }
        let h = proto::shutdown_how(SD_SEND)?;
        check(gate(s, op::SHUTDOWN, &h.to_le_bytes(), 0, 0, 0)).map(|()| 0)
    }))
}

/// `WSARecvDisconnect(s, lpInboundDisconnectData)`: `shutdown` of the
/// receiving side (Learn). TCP carries no disconnect data (Learn), so a
/// buffer for it is `WSAENOPROTOOPT`, the code Learn gives for a protocol
/// without them.
pub extern "system" fn WSARecvDisconnect(s: SPtr, data: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    int(started().and_then(|()| {
        info(s)?;
        if nt_types::wide(data) != 0 {
            return Err(WSAENOPROTOOPT);
        }
        check(gate(s, op::SHUTDOWN, &ns::SHUT_RECV.to_le_bytes(), 0, 0, 0)).map(|()| 0)
    }))
}

/// `WSAHtonl` and `WSANtohl`: every protocol here has the network order of
/// TCP/IP. The socket is looked at, as Learn's `WSAENOTSOCK` says.
pub extern "system" fn swap_u32_of(s: SPtr, v: u32, out: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let out = nt_types::wide(out);
    int(started().and_then(|()| {
        info(s)?;
        if out == 0 {
            return Err(WSAEFAULT);
        }
        ptr::write_u32(out, v.swap_bytes());
        Ok(0)
    }))
}

/// `WSAHtons` and `WSANtohs`.
pub extern "system" fn swap_u16_of(s: SPtr, v: u16, out: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let out = nt_types::wide(out);
    int(started().and_then(|()| {
        info(s)?;
        if out == 0 {
            return Err(WSAEFAULT);
        }
        ptr::GuestPtr::<u16>::new(out).write(v.swap_bytes());
        Ok(0)
    }))
}

/// `send` and `sendto`: the data in pieces of at most `MAX_TRANSFER` with
/// the header. A blocking socket's request sends all of its piece; a
/// non-blocking one's may take less, which ends the call (D749 item 3).
fn transmit(s: u64, buf: u64, len: i32, flags: i32, to: Option<Addr>) -> R<i32> {
    if len < 0 {
        return Err(WSAEINVAL);
    }
    if buf == 0 && len > 0 {
        return Err(WSAEFAULT);
    }
    let f = proto::send_flags(flags)?;
    let header = ns::SendHeader { flags: f, to }.encode();
    let chunk = MAX_TRANSFER as usize - header.len();
    let total = len as usize;
    let mut v: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(header.len() + total.min(chunk)).map_err(|_| WSAENOBUFS)?;
    let mut sent = 0usize;
    loop {
        let n = (total - sent).min(chunk);
        v.clear();
        v.extend_from_slice(&header);
        v.resize(header.len() + n, 0);
        ptr::read_in(buf + sent as u64, &mut v[header.len()..]);
        let mut got = 0u32;
        if let Err(e) = check(gate(s, op::SEND, &v, 0, 0, ptr::addr_of(&mut got))) {
            if sent == 0 {
                return Err(e);
            }
            break;
        }
        sent += got as usize;
        if got as usize != n || sent >= total {
            break;
        }
    }
    Ok(sent as i32)
}

pub extern "system" fn send(s: SPtr, buf: Ptr, len: i32, flags: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let buf = nt_types::wide(buf);
    int(started().and_then(|()| transmit(s, buf, len, flags, None)))
}

pub extern "system" fn sendto(s: SPtr, buf: Ptr, len: i32, flags: i32, to: Ptr, tolen: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let buf = nt_types::wide(buf);
    let to = nt_types::wide(to);
    int(started().and_then(|()| {
        let to = if to == 0 { None } else { Some(sockaddr_in(to, tolen)?) };
        transmit(s, buf, len, flags, to)
    }))
}

/// `recv` and `recvfrom`: at most `MAX_TRANSFER` bytes, straight into the
/// caller's buffer. A datagram longer than the buffer fills it and fails
/// with `WSAEMSGSIZE` (Learn); the sender is still written.
fn receive(s: u64, buf: u64, len: i32, flags: i32, from: u64, fromlen: u64) -> R<i32> {
    started()?;
    if len < 0 {
        return Err(WSAEINVAL);
    }
    if (buf == 0 && len > 0) || (from != 0 && fromlen == 0) {
        return Err(WSAEFAULT);
    }
    let f = proto::recv_flags(flags)?;
    let n = (len as u32).min(MAX_TRANSFER);
    let mut sender = [0u8; Addr::SIZE];
    let addr_out = if from != 0 { ptr::buf_addr_mut(&mut sender) } else { 0 };
    let header = ns::RecvHeader { flags: f, len: n, addr_out };
    let mut got = 0u32;
    let r = check(gate(s, op::RECV, &header.encode(), buf, n, ptr::addr_of(&mut got)));
    if let Err(e) = r
        && e != WSAEMSGSIZE
    {
        return Err(e);
    }
    // A connected stream socket has no sender to report (Learn: from is
    // ignored); the host leaves the address unspecified.
    if from != 0
        && let Some(a) = Addr::decode(&sender)
        && a.family != family::UNSPEC
    {
        sockaddr_out(&a, from, fromlen)?;
    }
    r?;
    Ok(got as i32)
}

pub extern "system" fn recv(s: SPtr, buf: Ptr, len: i32, flags: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let buf = nt_types::wide(buf);
    int(receive(s, buf, len, flags, 0, 0))
}

pub extern "system" fn recvfrom(s: SPtr, buf: Ptr, len: i32, flags: i32, from: Ptr, fromlen: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let buf = nt_types::wide(buf);
    let from = nt_types::wide(from);
    let fromlen = nt_types::wide(fromlen);
    int(receive(s, buf, len, flags, from, fromlen))
}

/// An option `o` that the socket's family and type take.
fn option_for(s: u64, level: i32, name: i32) -> R<Opt> {
    let o = proto::option(level, name)?;
    let i = info(s)?;
    proto::option_fits(&o, i.family, i.kind)?;
    Ok(o)
}

pub extern "system" fn setsockopt(s: SPtr, level: i32, name: i32, val: Ptr, len: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let val = nt_types::wide(val);
    int(started().and_then(|()| {
        if val == 0 || len < 0 {
            return Err(WSAEFAULT);
        }
        let o = option_for(s, level, name)?;
        if !o.set {
            return Err(WSAENOPROTOOPT);
        }
        let mut raw = [0u8; 20];
        let n = (len as usize).min(raw.len());
        ptr::read_in(val, &mut raw[..n]);
        let (v, m) = proto::option_value_in(&o, &raw[..n])?;
        // The option's header, then its value.
        const AT: usize = <ns::OptionHeader as Plain>::SIZE;
        let mut input = [0u8; AT + 20];
        ns::OptionHeader { option: o.id }.write_to(&mut input);
        input[AT..AT + m].copy_from_slice(&v[..m]);
        check(gate(s, op::SET_OPTION, &input[..AT + m], 0, 0, 0)).map(|()| 0)
    }))
}

pub extern "system" fn getsockopt(s: SPtr, level: i32, name: i32, val: Ptr, lenp: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let val = nt_types::wide(val);
    let lenp = nt_types::wide(lenp);
    int(started().and_then(|()| {
        if val == 0 || lenp == 0 {
            return Err(WSAEFAULT);
        }
        let o = option_for(s, level, name)?;
        if !o.get {
            return Err(WSAENOPROTOOPT);
        }
        let input: [u8; <ns::OptionHeader as Plain>::SIZE] = ns::encoded(&ns::OptionHeader { option: o.id });
        let mut got = [0u8; 16];
        check(gate(s, op::GET_OPTION, &input, ptr::buf_addr_mut(&mut got), got.len() as u32, 0))?;
        let (v, n) = proto::option_value_out(&o, &got, read_i32(lenp).max(0) as usize)?;
        ptr::write_out(val, &v[..n]);
        write_i32(lenp, n as i32);
        Ok(0)
    }))
}

/// One of `op::IOCTL`'s commands: its `u32` answer.
pub(crate) fn ioctl(s: u64, cmd: u32, arg: u32) -> R<u32> {
    let input: [u8; <ns::IoctlRequest as Plain>::SIZE] = ns::encoded(&ns::IoctlRequest { command: cmd, argument: arg });
    let mut out = [0u8; 4];
    check(gate(s, op::IOCTL, &input, ptr::buf_addr_mut(&mut out), 4, 0))?;
    Ok(u32::from_le_bytes(out))
}

/// `ioctlsocket(FIONBIO | FIONREAD | SIOCATMARK)`; any other command is
/// `WSAEINVAL` (D749 item 4).
pub extern "system" fn ioctlsocket(s: SPtr, cmd: i32, argp: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let argp = nt_types::wide(argp);
    int(started().and_then(|()| {
        if argp == 0 {
            return Err(WSAEFAULT);
        }
        match cmd as u32 {
            FIONBIO => {
                ioctl(s, ns::ioctl::NONBLOCK, ptr::read_u32(argp))?;
            }
            FIONREAD => ptr::write_u32(argp, ioctl(s, ns::ioctl::NREAD, 0)?),
            SIOCATMARK => ptr::write_u32(argp, ioctl(s, ns::ioctl::ATMARK, 0)?),
            _ => return Err(WSAEINVAL),
        }
        Ok(0)
    }))
}

/// The most host interfaces one `SIO_GET_INTERFACE_LIST` reads.
const MAX_INTERFACES: usize = 256;

/// `SIO_GET_INTERFACE_LIST` (D749 item 12): one `INTERFACE_INFO` per host
/// IPv4 interface address; a buffer too small for all is `WSAEFAULT`.
fn interface_list(s: u64, out: u64, outlen: u32, returned: u64) -> R<()> {
    info(s)?;
    // A `u32` count, then the records.
    const RECORDS: usize = <u32 as Plain>::SIZE;
    let mut list = [0u8; RECORDS + MAX_INTERFACES * ns::INTERFACE_SIZE];
    let mut n = 0u32;
    check(gate(0, op::INTERFACES, &[], ptr::buf_addr_mut(&mut list), list.len() as u32, ptr::addr_of(&mut n)))?;
    let count = (u32::read_from(&list).unwrap_or(0) as usize).min(MAX_INTERFACES);
    let need = count * size_of::<InterfaceInfo>();
    if out == 0 || (outlen as usize) < need {
        return Err(WSAEFAULT);
    }
    // A `sockaddr_gen` holding a `sockaddr_in`.
    let sockaddr_gen = |ip: [u8; 4]| {
        let mut g = [0u8; 24];
        let (b, len) = proto::sockaddr_to(&Addr::v4(ip, 0));
        g[..len].copy_from_slice(&b[..len]);
        g
    };
    let entries = ptr::GuestPtr::<InterfaceInfo>::new(out);
    for i in 0..count {
        let r = ns::Interface::read_from(&list[RECORDS + i * ns::INTERFACE_SIZE..]).ok_or(WSANO_RECOVERY)?;
        entries.add(i).write(InterfaceInfo {
            flags: proto::interface_flags(r.flags),
            address: sockaddr_gen(r.address),
            broadcast: sockaddr_gen(r.broadcast),
            netmask: sockaddr_gen(r.netmask),
        });
    }
    ptr::write_u32(returned, need as u32);
    Ok(())
}

/// `WSAIoctl`: `FIONBIO`, `FIONREAD`, `SIOCATMARK` and
/// `SIO_GET_INTERFACE_LIST`; overlapped calls and every other code are
/// `WSAEOPNOTSUPP` (D749 item 12).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAIoctl(
    s: SPtr,
    code: u32,
    inbuf: Ptr,
    inlen: u32,
    outbuf: Ptr,
    outlen: u32,
    returned: Ptr,
    overlapped: Ptr,
    completion: Ptr,
) -> i32 {
    let s = nt_types::wide_s(s);
    let inbuf = nt_types::wide(inbuf);
    let outbuf = nt_types::wide(outbuf);
    let returned = nt_types::wide(returned);
    let overlapped = nt_types::wide(overlapped);
    let completion = nt_types::wide(completion);
    int(started().and_then(|()| {
        if overlapped != 0 || completion != 0 {
            return Err(WSAEOPNOTSUPP);
        }
        if returned == 0 {
            return Err(WSAEFAULT);
        }
        match code {
            FIONBIO => {
                if inbuf == 0 || inlen < 4 {
                    return Err(WSAEFAULT);
                }
                ioctl(s, ns::ioctl::NONBLOCK, ptr::read_u32(inbuf))?;
                ptr::write_u32(returned, 0);
            }
            FIONREAD | SIOCATMARK => {
                if outbuf == 0 || outlen < 4 {
                    return Err(WSAEFAULT);
                }
                let cmd = if code == FIONREAD { ns::ioctl::NREAD } else { ns::ioctl::ATMARK };
                ptr::write_u32(outbuf, ioctl(s, cmd, 0)?);
                ptr::write_u32(returned, 4);
            }
            SIO_GET_INTERFACE_LIST => interface_list(s, outbuf, outlen, returned)?,
            _ => return Err(WSAEOPNOTSUPP),
        }
        Ok(0)
    }))
}

/// `DUPLICATE_SAME_ACCESS`; the current process's pseudo-handle.
const DUPLICATE_SAME_ACCESS: u32 = 2;
const CURRENT_PROCESS: u64 = !0;

/// `WSADuplicateSocket` for the calling process only (D749 item 11): a
/// duplicate handle in `dwProviderReserved` that `WSASocket` returns once.
/// Another process is `WSAEINVAL`, a recorded limit.
fn duplicate(s: u64, pid: u32, out: u64) -> R<WsaProtocolInfoW> {
    started()?;
    if out == 0 {
        return Err(WSAEFAULT);
    }
    let i = info(s)?;
    if pid != im::GetCurrentProcessId() {
        return Err(WSAEINVAL);
    }
    let mut dup = 0u64;
    check(im::NtDuplicateObject(
        CURRENT_PROCESS,
        s,
        CURRENT_PROCESS,
        ptr::addr_of(&mut dup),
        0,
        0,
        DUPLICATE_SAME_ACCESS,
    ))?;
    Ok(catalog::info((i.family, i.kind, i.protocol), DUPLICATE_MARK, dup as u32))
}

pub extern "system" fn WSADuplicateSocketW(s: SPtr, pid: u32, out: Ptr) -> i32 {
    let out = nt_types::wide(out);
    int(duplicate(nt_types::wide_s(s), pid, out).map(|w| {
        ptr::GuestPtr::<WsaProtocolInfoW>::new(out).write(w);
        0
    }))
}

pub extern "system" fn WSADuplicateSocketA(s: SPtr, pid: u32, out: Ptr) -> i32 {
    let out = nt_types::wide(out);
    int(duplicate(nt_types::wide_s(s), pid, out).map(|w| {
        ptr::write_out(out, &catalog::narrow(&w));
        0
    }))
}
