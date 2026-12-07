//! Sockets and their calls (D738 items 1 to 4, 8, 11 to 13): creation,
//! names, connections, data, options and the I/O controls. Each export
//! checks and translates its arguments with `crates/winsock`, makes one
//! `MinwineSocket` request (a few make two: an option checks the socket's
//! family first), and translates the answer back.

use alloc::vec::Vec;

use nt_types::abi::{WSAPROTOCOL_INFOW_SIZE, protocol_info as pi};
use nt_types::socket::{self as ns, Addr, MAX_TRANSFER, family, kind, op};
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
    ptr::read_u32(at) as i32
}

fn write_i32(at: u64, v: i32) {
    ptr::write_u32(at, v as u32)
}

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
/// `dwProviderReserved` (D738 item 11).
const DUPLICATE_MARK: u32 = 0x4D57_5344;

fn wsa_socket(af: i32, ty: i32, protocol: i32, info_at: u64, group: u32, flags: u32) -> R<u64> {
    started()?;
    if group != 0 || flags & !(WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT) != 0 {
        return Err(WSAEINVAL);
    }
    let (mut af, mut ty, mut protocol) = (af, ty, protocol);
    if info_at != 0 {
        // The fields up to the protocol name are the same in the A and W
        // forms.
        if ptr::read_u32(info_at + pi::CATALOG_ENTRY_ID as u64) == DUPLICATE_MARK {
            let at = info_at + pi::PROVIDER_RESERVED as u64;
            let h = u64::from(ptr::read_u32(at));
            if h == 0 {
                return Err(WSAEINVAL);
            }
            info(h)?;
            ptr::write_u32(at, 0);
            return Ok(h);
        }
        if af == FROM_PROTOCOL_INFO {
            af = read_i32(info_at + pi::ADDRESS_FAMILY as u64);
        }
        if ty == FROM_PROTOCOL_INFO {
            ty = read_i32(info_at + pi::SOCKET_TYPE as u64);
        }
        if protocol == FROM_PROTOCOL_INFO {
            protocol = read_i32(info_at + pi::PROTOCOL as u64);
        }
    }
    let (f, k, p) = proto::socket_triple(af, ty, protocol)?;
    // A socket accepts WSA_FLAG_OVERLAPPED, as `socket`'s do on Windows;
    // only the overlapped calls themselves are absent.
    create(f, k, p, flags & WSA_FLAG_NO_HANDLE_INHERIT == 0)
}

pub extern "system" fn WSASocketW(af: i32, ty: i32, protocol: i32, info: u64, group: u32, flags: u32) -> u64 {
    socket_result(wsa_socket(af, ty, protocol, info, group, flags))
}

pub extern "system" fn WSASocketA(af: i32, ty: i32, protocol: i32, info: u64, group: u32, flags: u32) -> u64 {
    socket_result(wsa_socket(af, ty, protocol, info, group, flags))
}

pub extern "system" fn closesocket(s: u64) -> i32 {
    int(started().and_then(|()| check(gate(s, op::CLOSE, &[], 0, 0, 0))).map(|()| 0))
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
fn sockaddr_out(a: &Addr, name: u64, namelen: u64) -> R<()> {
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

pub extern "system" fn bind(s: u64, name: u64, len: i32) -> i32 {
    int(started().and_then(|()| {
        let a = sockaddr_in(name, len)?;
        check(gate(s, op::BIND, &a.encode(), 0, 0, 0)).map(|()| 0)
    }))
}

/// `connect`: a blocking socket waits (D738 item 3); a non-blocking one
/// fails with `WSAEWOULDBLOCK` while the connect is in progress (item 4).
pub extern "system" fn connect(s: u64, name: u64, len: i32) -> i32 {
    int(started().and_then(|()| {
        let a = sockaddr_in(name, len)?;
        check(gate(s, op::CONNECT, &a.encode(), 0, 0, 0)).map(|()| 0)
    }))
}

pub extern "system" fn listen(s: u64, backlog: i32) -> i32 {
    int(started().and_then(|()| check(gate(s, op::LISTEN, &backlog.to_le_bytes(), 0, 0, 0)).map(|()| 0)))
}

fn accept_(s: u64, addr: u64, addrlen: u64) -> R<u64> {
    started()?;
    if addr != 0 {
        // Checked before a connection is taken, as Windows does.
        if addrlen == 0 {
            return Err(WSAEFAULT);
        }
        let need = if info(s)?.family == family::V6 { SOCKADDR_IN6_SIZE } else { SOCKADDR_IN_SIZE };
        if read_i32(addrlen) < need as i32 {
            return Err(WSAEFAULT);
        }
    }
    let mut out = [0u8; 8 + Addr::SIZE];
    check(gate(s, op::ACCEPT, &[], ptr::buf_addr_mut(&mut out), out.len() as u32, 0))?;
    let h = u64::from_le_bytes([out[0], out[1], out[2], out[3], out[4], out[5], out[6], out[7]]);
    if addr != 0
        && let Some(a) = Addr::decode(&out[8..])
    {
        sockaddr_out(&a, addr, addrlen)?;
    }
    Ok(h)
}

/// `accept`: the new socket has the listening socket's properties (Learn).
pub extern "system" fn accept(s: u64, addr: u64, addrlen: u64) -> u64 {
    socket_result(accept_(s, addr, addrlen))
}

fn name(s: u64, which: u32, name: u64, namelen: u64) -> R<i32> {
    started()?;
    if name == 0 || namelen == 0 {
        return Err(WSAEFAULT);
    }
    let mut out = [0u8; Addr::SIZE];
    check(gate(s, op::NAME, &which.to_le_bytes(), ptr::buf_addr_mut(&mut out), out.len() as u32, 0))?;
    let a = Addr::decode(&out).ok_or(WSAEINVAL)?;
    sockaddr_out(&a, name, namelen)?;
    Ok(0)
}

pub extern "system" fn getsockname(s: u64, n: u64, namelen: u64) -> i32 {
    int(name(s, 0, n, namelen))
}

pub extern "system" fn getpeername(s: u64, n: u64, namelen: u64) -> i32 {
    int(name(s, 1, n, namelen))
}

pub extern "system" fn shutdown(s: u64, how: i32) -> i32 {
    int(started().and_then(|()| {
        let h = proto::shutdown_how(how)?;
        check(gate(s, op::SHUTDOWN, &h.to_le_bytes(), 0, 0, 0)).map(|()| 0)
    }))
}

/// `send` and `sendto`: the data in pieces of at most `MAX_TRANSFER` with
/// the header. A blocking socket's request sends all of its piece; a
/// non-blocking one's may take less, which ends the call (D738 item 3).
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

pub extern "system" fn send(s: u64, buf: u64, len: i32, flags: i32) -> i32 {
    int(started().and_then(|()| transmit(s, buf, len, flags, None)))
}

pub extern "system" fn sendto(s: u64, buf: u64, len: i32, flags: i32, to: u64, tolen: i32) -> i32 {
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

pub extern "system" fn recv(s: u64, buf: u64, len: i32, flags: i32) -> i32 {
    int(receive(s, buf, len, flags, 0, 0))
}

pub extern "system" fn recvfrom(s: u64, buf: u64, len: i32, flags: i32, from: u64, fromlen: u64) -> i32 {
    int(receive(s, buf, len, flags, from, fromlen))
}

/// An option `o` that the socket's family and type take.
fn option_for(s: u64, level: i32, name: i32) -> R<Opt> {
    let o = proto::option(level, name)?;
    let i = info(s)?;
    proto::option_fits(&o, i.family, i.kind)?;
    Ok(o)
}

pub extern "system" fn setsockopt(s: u64, level: i32, name: i32, val: u64, len: i32) -> i32 {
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
        let mut input = [0u8; 24];
        input[..4].copy_from_slice(&o.id.to_le_bytes());
        input[4..4 + m].copy_from_slice(&v[..m]);
        check(gate(s, op::SET_OPTION, &input[..4 + m], 0, 0, 0)).map(|()| 0)
    }))
}

pub extern "system" fn getsockopt(s: u64, level: i32, name: i32, val: u64, lenp: u64) -> i32 {
    int(started().and_then(|()| {
        if val == 0 || lenp == 0 {
            return Err(WSAEFAULT);
        }
        let o = option_for(s, level, name)?;
        if !o.get {
            return Err(WSAENOPROTOOPT);
        }
        let mut got = [0u8; 16];
        check(gate(s, op::GET_OPTION, &o.id.to_le_bytes(), ptr::buf_addr_mut(&mut got), got.len() as u32, 0))?;
        let (v, n) = proto::option_value_out(&o, &got, read_i32(lenp).max(0) as usize)?;
        ptr::write_out(val, &v[..n]);
        write_i32(lenp, n as i32);
        Ok(0)
    }))
}

/// One of `op::IOCTL`'s commands: its `u32` answer.
fn ioctl(s: u64, cmd: u32, arg: u32) -> R<u32> {
    let mut input = [0u8; 8];
    input[..4].copy_from_slice(&cmd.to_le_bytes());
    input[4..].copy_from_slice(&arg.to_le_bytes());
    let mut out = [0u8; 4];
    check(gate(s, op::IOCTL, &input, ptr::buf_addr_mut(&mut out), 4, 0))?;
    Ok(u32::from_le_bytes(out))
}

/// `ioctlsocket(FIONBIO | FIONREAD | SIOCATMARK)`; any other command is
/// `WSAEINVAL` (D738 item 4).
pub extern "system" fn ioctlsocket(s: u64, cmd: i32, argp: u64) -> i32 {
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

/// `INTERFACE_INFO`'s size and its three `sockaddr_gen`s' offsets.
const INTERFACE_INFO_SIZE: usize = 76;
const II_ADDRESS: usize = 4;
const II_BROADCAST: usize = 28;
const II_NETMASK: usize = 52;
/// The most host interfaces one `SIO_GET_INTERFACE_LIST` reads.
const MAX_INTERFACES: usize = 256;

/// `SIO_GET_INTERFACE_LIST` (D738 item 12): one `INTERFACE_INFO` per host
/// IPv4 interface address; a buffer too small for all is `WSAEFAULT`.
fn interface_list(s: u64, out: u64, outlen: u32, returned: u64) -> R<()> {
    info(s)?;
    let mut list = [0u8; 4 + MAX_INTERFACES * ns::INTERFACE_SIZE];
    let mut n = 0u32;
    check(gate(0, op::INTERFACES, &[], ptr::buf_addr_mut(&mut list), list.len() as u32, ptr::addr_of(&mut n)))?;
    let count = (u32::from_le_bytes([list[0], list[1], list[2], list[3]]) as usize).min(MAX_INTERFACES);
    let need = count * INTERFACE_INFO_SIZE;
    if out == 0 || (outlen as usize) < need {
        return Err(WSAEFAULT);
    }
    for i in 0..count {
        let r = &list[4 + i * ns::INTERFACE_SIZE..4 + (i + 1) * ns::INTERFACE_SIZE];
        let mut e = [0u8; INTERFACE_INFO_SIZE];
        let flags = proto::interface_flags(u32::from_le_bytes([r[0], r[1], r[2], r[3]]));
        e[..4].copy_from_slice(&flags.to_le_bytes());
        for (at, ip) in [(II_ADDRESS, &r[4..8]), (II_BROADCAST, &r[8..12]), (II_NETMASK, &r[12..16])] {
            let (b, len) = proto::sockaddr_to(&Addr::v4([ip[0], ip[1], ip[2], ip[3]], 0));
            e[at..at + len].copy_from_slice(&b[..len]);
        }
        ptr::write_out(out + (i * INTERFACE_INFO_SIZE) as u64, &e);
    }
    ptr::write_u32(returned, need as u32);
    Ok(())
}

/// `WSAIoctl`: `FIONBIO`, `FIONREAD`, `SIOCATMARK` and
/// `SIO_GET_INTERFACE_LIST`; overlapped calls and every other code are
/// `WSAEOPNOTSUPP` (D738 item 12).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAIoctl(
    s: u64,
    code: u32,
    inbuf: u64,
    inlen: u32,
    outbuf: u64,
    outlen: u32,
    returned: u64,
    overlapped: u64,
    completion: u64,
) -> i32 {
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

/// `XP1_*` service flags of `WSAPROTOCOL_INFO` (`winsock2.h`) for TCP and
/// UDP (the combinations are inferred).
const XP1_TCP: u32 = 0x2 | 0x4 | 0x20 | 0x40 | 0x2_0000;
const XP1_UDP: u32 = 0x1 | 0x8 | 0x200 | 0x400 | 0x2_0000;
/// `PFL_MATCHES_PROTOCOL_ZERO`.
const PFL_MATCHES_PROTOCOL_ZERO: u32 = 8;
/// `DUPLICATE_SAME_ACCESS`; the current process's pseudo-handle.
const DUPLICATE_SAME_ACCESS: u32 = 2;
const CURRENT_PROCESS: u64 = !0;

/// `WSADuplicateSocketW` for the calling process only (D738 item 11): a
/// duplicate handle in `dwProviderReserved` that `WSASocket` returns once.
/// Another process is `WSAEINVAL`, a recorded limit.
pub extern "system" fn WSADuplicateSocketW(s: u64, pid: u32, out: u64) -> i32 {
    int(started().and_then(|()| {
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
        let v6 = i.family == family::V6;
        let tcp = i.kind == kind::STREAM;
        let at = |o: usize| out + o as u64;
        ptr::fill(out, WSAPROTOCOL_INFOW_SIZE as u64, 0);
        ptr::write_u32(at(pi::SERVICE_FLAGS1), if tcp { XP1_TCP } else { XP1_UDP });
        ptr::write_u32(at(pi::PROVIDER_FLAGS), PFL_MATCHES_PROTOCOL_ZERO);
        ptr::write_u32(at(pi::CATALOG_ENTRY_ID), DUPLICATE_MARK);
        ptr::write_u32(at(pi::CHAIN_LEN), 1);
        ptr::write_u32(at(pi::VERSION), 2);
        write_i32(at(pi::ADDRESS_FAMILY), proto::family_to(i.family));
        let size = if v6 { SOCKADDR_IN6_SIZE } else { SOCKADDR_IN_SIZE } as i32;
        write_i32(at(pi::MAX_SOCKADDR), size);
        write_i32(at(pi::MIN_SOCKADDR), size);
        write_i32(at(pi::SOCKET_TYPE), proto::kind_to(i.kind));
        write_i32(at(pi::PROTOCOL), proto::protocol_to(i.protocol));
        ptr::write_u32(at(pi::MESSAGE_SIZE), if tcp { 0 } else { 0xFFF7 });
        ptr::write_u32(at(pi::PROVIDER_RESERVED), dup as u32);
        let name = match (tcp, v6) {
            (true, false) => "MSAFD Tcpip [TCP/IP]",
            (false, false) => "MSAFD Tcpip [UDP/IP]",
            (true, true) => "MSAFD Tcpip [TCP/IPv6]",
            (false, true) => "MSAFD Tcpip [UDP/IPv6]",
        };
        for (n, u) in name.encode_utf16().enumerate() {
            ptr::write_u16(at(pi::PROTOCOL_NAME + 2 * n), u);
        }
        Ok(0)
    }))
}
