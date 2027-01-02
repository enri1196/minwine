//! Host IPv4 and IPv6 sockets for ws2_32 (M9 Task 46, D749). Every
//! descriptor is non-blocking and close-on-exec; the NT layer builds
//! Windows' blocking calls on the reactor. The values come in as
//! [`nt_types::socket`]'s neutral ones and are mapped to the host's here,
//! by explicit table. Errors are the host errno, for
//! `winsock::error::from_errno`. AF_UNIX sockets (named pipes) are
//! `crate::socket`'s.

use nt_types::socket::{Addr, Linger, family, kind, msg, opt, proto, ready};
use rustix::event::{PollFd, PollFlags};
use rustix::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use rustix::net::{
    AddressFamily, Protocol, RecvFlags, SendFlags, Shutdown, SocketAddrAny, SocketFlags, SocketType, ipproto,
};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};

/// A host errno.
pub type Res<T> = Result<T, i32>;

fn e(err: rustix::io::Errno) -> i32 {
    err.raw_os_error()
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

/// A neutral address as the host's; `EAFNOSUPPORT` for none.
enum HostAddr {
    V4(SocketAddrV4),
    V6(SocketAddrV6),
}

fn host_addr(a: &Addr) -> Res<HostAddr> {
    match a.family {
        family::V4 => Ok(HostAddr::V4(SocketAddrV4::new(Ipv4Addr::from(a.v4_ip()), a.port))),
        family::V6 => Ok(HostAddr::V6(SocketAddrV6::new(Ipv6Addr::from(a.ip), a.port, a.flowinfo, a.scope_id))),
        _ => Err(libc::EAFNOSUPPORT),
    }
}

/// A host address as a neutral one (none for another family).
pub fn neutral_addr(a: &SocketAddrAny) -> Addr {
    if let Ok(v4) = SocketAddrV4::try_from(a.clone()) {
        return Addr::v4(v4.ip().octets(), v4.port());
    }
    if let Ok(v6) = SocketAddrV6::try_from(a.clone()) {
        return Addr::v6(v6.ip().octets(), v6.port(), v6.flowinfo(), v6.scope_id());
    }
    Addr::default()
}

/// A new non-blocking, close-on-exec socket. An IPv6 socket gets
/// `IPV6_V6ONLY` set, Windows' default (D749 item 8).
pub fn open(fam: u32, k: u32, protocol: u32) -> Res<OwnedFd> {
    let af = match fam {
        family::V4 => AddressFamily::INET,
        family::V6 => AddressFamily::INET6,
        _ => return Err(libc::EAFNOSUPPORT),
    };
    let ty = match k {
        kind::STREAM => SocketType::STREAM,
        kind::DGRAM => SocketType::DGRAM,
        _ => return Err(libc::ESOCKTNOSUPPORT),
    };
    let p: Protocol = match protocol {
        proto::TCP => ipproto::TCP,
        proto::UDP => ipproto::UDP,
        _ => return Err(libc::EPROTONOSUPPORT),
    };
    let fd = rustix::net::socket_with(af, ty, SocketFlags::NONBLOCK | SocketFlags::CLOEXEC, Some(p)).map_err(e)?;
    if fam == family::V6 {
        set_int(fd.as_fd(), libc::IPPROTO_IPV6, libc::IPV6_V6ONLY, 1)?;
    }
    Ok(fd)
}

pub fn bind(fd: BorrowedFd<'_>, a: &Addr) -> Res<()> {
    match host_addr(a)? {
        HostAddr::V4(s) => rustix::net::bind(fd, &s),
        HostAddr::V6(s) => rustix::net::bind(fd, &s),
    }
    .map_err(e)
}

/// Start a connect: `Err(EINPROGRESS)` while it goes on.
pub fn connect(fd: BorrowedFd<'_>, a: &Addr) -> Res<()> {
    match host_addr(a)? {
        HostAddr::V4(s) => rustix::net::connect(fd, &s),
        HostAddr::V6(s) => rustix::net::connect(fd, &s),
    }
    .map_err(e)
}

pub fn listen(fd: BorrowedFd<'_>, backlog: i32) -> Res<()> {
    rustix::net::listen(fd, backlog).map_err(e)
}

/// One pending connection, non-blocking and close-on-exec, and its peer.
pub fn accept(fd: BorrowedFd<'_>) -> Res<(OwnedFd, Addr)> {
    let (s, peer) = rustix::net::acceptfrom_with(fd, SocketFlags::NONBLOCK | SocketFlags::CLOEXEC).map_err(e)?;
    Ok((s, peer.as_ref().map(neutral_addr).unwrap_or_default()))
}

/// Send what the host takes now. Never raises `SIGPIPE`.
pub fn send(fd: BorrowedFd<'_>, data: &[u8], flags: u32, to: Option<&Addr>) -> Res<usize> {
    let mut f = SendFlags::NOSIGNAL | SendFlags::DONTWAIT;
    if flags & msg::OOB != 0 {
        f |= SendFlags::OOB;
    }
    if flags & msg::DONTROUTE != 0 {
        f |= SendFlags::DONTROUTE;
    }
    match to {
        None => rustix::net::send(fd, data, f),
        Some(a) => match host_addr(a)? {
            HostAddr::V4(s) => rustix::net::sendto(fd, data, f, &s),
            HostAddr::V6(s) => rustix::net::sendto(fd, data, f, &s),
        },
    }
    .map_err(e)
}

/// Receive what is there now: the count taken, a datagram's full length
/// (above the count when it did not fit; the count for a stream), and the
/// sender when `from`. `MSG_TRUNC` is asked for datagrams only: on a TCP
/// socket Linux reads it as "discard the data".
pub fn recv(fd: BorrowedFd<'_>, buf: &mut [u8], flags: u32, from: bool, datagram: bool) -> Res<(usize, usize, Addr)> {
    let mut f = RecvFlags::DONTWAIT;
    if datagram {
        f |= RecvFlags::TRUNC;
    }
    if flags & msg::OOB != 0 {
        f |= RecvFlags::OOB;
    }
    if flags & msg::PEEK != 0 {
        f |= RecvFlags::PEEK;
    }
    if from {
        let (n, full, a) = rustix::net::recvfrom(fd, &mut *buf, f).map_err(e)?;
        Ok((n, full, a.as_ref().map(neutral_addr).unwrap_or_default()))
    } else {
        let (n, full) = rustix::net::recv(fd, &mut *buf, f).map_err(e)?;
        Ok((n, full, Addr::default()))
    }
}

/// A zero-wait peek of one byte: `Ok(0)` at the end of a stream.
pub fn peek(fd: BorrowedFd<'_>) -> Res<usize> {
    let mut b = [0u8; 1];
    rustix::net::recv(fd, &mut b[..], RecvFlags::PEEK | RecvFlags::DONTWAIT).map(|(n, _)| n).map_err(e)
}

pub fn shutdown(fd: BorrowedFd<'_>, how: u32) -> Res<()> {
    let h = match how {
        nt_types::socket::SHUT_RECV => Shutdown::Read,
        nt_types::socket::SHUT_SEND => Shutdown::Write,
        _ => Shutdown::Both,
    };
    rustix::net::shutdown(fd, h).map_err(e)
}

/// Reset a stream's connection: the peer gets a reset, and what was still to be
/// sent is lost. The descriptor stays, without a connection.
pub fn abort(fd: BorrowedFd<'_>) -> Res<()> {
    let nowhere = libc::sockaddr { sa_family: libc::AF_UNSPEC as libc::sa_family_t, sa_data: [0; 14] };
    let len = size_of::<libc::sockaddr>() as libc::socklen_t;
    // SAFETY: `nowhere` is a live local of `len` bytes that the host only
    // reads; `fd` is an open descriptor for the call.
    let r = unsafe { libc::connect(fd.as_raw_fd(), &nowhere, len) };
    if r == 0 { Ok(()) } else { Err(last_errno()) }
}

/// Make descriptor `at` refer to the socket `new` from now on, in one step: who
/// uses `at` meanwhile has the one or the other (D1657).
pub fn replace(at: BorrowedFd<'_>, new: OwnedFd) -> Res<()> {
    // SAFETY: both are open descriptors for the call, and `at` stays one: its
    // owner keeps it, and closes what it then refers to.
    let r = unsafe { libc::dup3(new.as_raw_fd(), at.as_raw_fd(), libc::O_CLOEXEC) };
    if r >= 0 { Ok(()) } else { Err(last_errno()) }
}

pub fn local_name(fd: BorrowedFd<'_>) -> Res<Addr> {
    rustix::net::getsockname(fd).map(|a| neutral_addr(&a)).map_err(e)
}

pub fn peer_name(fd: BorrowedFd<'_>) -> Res<Addr> {
    match rustix::net::getpeername(fd).map_err(e)? {
        Some(a) => Ok(neutral_addr(&a)),
        None => Err(libc::ENOTCONN),
    }
}

/// The bytes waiting to be read (`FIONREAD`).
pub fn nread(fd: BorrowedFd<'_>) -> Res<u64> {
    rustix::io::ioctl_fionread(fd).map_err(e)
}

/// Linux's `SIOCATMARK` (`asm-generic/sockios.h`); the libc crate does
/// not name it.
const SIOCATMARK: libc::Ioctl = 0x8905;

/// `SIOCATMARK`: no out-of-band data is waiting.
pub fn at_mark(fd: BorrowedFd<'_>) -> Res<bool> {
    let mut v: libc::c_int = 0;
    // SAFETY: SIOCATMARK writes one `int` through the pointer, which is a
    // live local; `fd` is an open descriptor for the call.
    let r = unsafe { libc::ioctl(fd.as_raw_fd(), SIOCATMARK, &mut v as *mut libc::c_int) };
    if r == 0 { Ok(v != 0) } else { Err(last_errno()) }
}

/// The pending error (`SO_ERROR`), cleared by the read; 0 for none.
pub fn take_error(fd: BorrowedFd<'_>) -> Res<i32> {
    get_int(fd, libc::SOL_SOCKET, libc::SO_ERROR)
}

fn set_raw(fd: BorrowedFd<'_>, level: i32, name: i32, val: &[u8]) -> Res<()> {
    let len = libc::socklen_t::try_from(val.len()).map_err(|_| libc::EINVAL)?;
    // SAFETY: `val` is a live slice of `len` bytes for the call; the host
    // only reads it. `fd` is an open descriptor.
    let r = unsafe { libc::setsockopt(fd.as_raw_fd(), level, name, val.as_ptr().cast(), len) };
    if r == 0 { Ok(()) } else { Err(last_errno()) }
}

fn get_raw(fd: BorrowedFd<'_>, level: i32, name: i32, out: &mut [u8]) -> Res<usize> {
    let mut len = libc::socklen_t::try_from(out.len()).map_err(|_| libc::EINVAL)?;
    // SAFETY: `out` is a live, writable slice of `len` bytes and `len` a
    // live local; the host writes at most `len` bytes and updates `len`.
    let r = unsafe { libc::getsockopt(fd.as_raw_fd(), level, name, out.as_mut_ptr().cast(), &mut len) };
    if r == 0 { Ok(len as usize) } else { Err(last_errno()) }
}

fn set_int(fd: BorrowedFd<'_>, level: i32, name: i32, v: i32) -> Res<()> {
    set_raw(fd, level, name, &v.to_ne_bytes())
}

fn get_int(fd: BorrowedFd<'_>, level: i32, name: i32) -> Res<i32> {
    let mut b = [0u8; 4];
    get_raw(fd, level, name, &mut b)?;
    Ok(i32::from_ne_bytes(b))
}

/// An `i32` option's host `(level, name)`.
fn int_option(o: u32) -> Option<(i32, i32)> {
    Some(match o {
        opt::REUSEADDR => (libc::SOL_SOCKET, libc::SO_REUSEADDR),
        opt::KEEPALIVE => (libc::SOL_SOCKET, libc::SO_KEEPALIVE),
        opt::BROADCAST => (libc::SOL_SOCKET, libc::SO_BROADCAST),
        opt::SNDBUF => (libc::SOL_SOCKET, libc::SO_SNDBUF),
        opt::RCVBUF => (libc::SOL_SOCKET, libc::SO_RCVBUF),
        opt::ACCEPTCONN => (libc::SOL_SOCKET, libc::SO_ACCEPTCONN),
        opt::OOBINLINE => (libc::SOL_SOCKET, libc::SO_OOBINLINE),
        opt::DONTROUTE => (libc::SOL_SOCKET, libc::SO_DONTROUTE),
        opt::TCP_NODELAY => (libc::IPPROTO_TCP, libc::TCP_NODELAY),
        opt::IP_TOS => (libc::IPPROTO_IP, libc::IP_TOS),
        opt::IP_TTL => (libc::IPPROTO_IP, libc::IP_TTL),
        opt::IP_MULTICAST_TTL => (libc::IPPROTO_IP, libc::IP_MULTICAST_TTL),
        opt::IP_MULTICAST_LOOP => (libc::IPPROTO_IP, libc::IP_MULTICAST_LOOP),
        opt::IPV6_V6ONLY => (libc::IPPROTO_IPV6, libc::IPV6_V6ONLY),
        opt::IPV6_UNICAST_HOPS => (libc::IPPROTO_IPV6, libc::IPV6_UNICAST_HOPS),
        opt::IPV6_MULTICAST_HOPS => (libc::IPPROTO_IPV6, libc::IPV6_MULTICAST_HOPS),
        opt::IPV6_MULTICAST_LOOP => (libc::IPPROTO_IPV6, libc::IPV6_MULTICAST_LOOP),
        opt::IPV6_MULTICAST_IF => (libc::IPPROTO_IPV6, libc::IPV6_MULTICAST_IF),
        _ => return None,
    })
}

/// Set an `i32` option. Linux doubles a buffer size it is given; Windows
/// does not, and [`get_option_int`] halves what Linux reports.
pub fn set_option_int(fd: BorrowedFd<'_>, o: u32, v: i32) -> Res<()> {
    let (level, name) = int_option(o).ok_or(libc::ENOPROTOOPT)?;
    set_int(fd, level, name, v)
}

/// Read an `i32` option ([`opt::TYPE`] as a neutral [`kind`]).
pub fn get_option_int(fd: BorrowedFd<'_>, o: u32) -> Res<i32> {
    if o == opt::TYPE {
        return Ok(match get_int(fd, libc::SOL_SOCKET, libc::SO_TYPE)? {
            libc::SOCK_STREAM => kind::STREAM as i32,
            libc::SOCK_DGRAM => kind::DGRAM as i32,
            _ => 0,
        });
    }
    let (level, name) = int_option(o).ok_or(libc::ENOPROTOOPT)?;
    let v = get_int(fd, level, name)?;
    Ok(if o == opt::SNDBUF || o == opt::RCVBUF { v / 2 } else { v })
}

pub fn set_linger(fd: BorrowedFd<'_>, l: Linger) -> Res<()> {
    let linger = l.on.then(|| std::time::Duration::from_secs(u64::from(l.seconds)));
    rustix::net::sockopt::set_socket_linger(fd, linger).map_err(e)
}

/// A multicast membership or interface option with its record bytes:
/// `ip_mreq` (group, interface: 8 bytes), `ipv6_mreq` (group, `u32`
/// index: 20 bytes) or an `in_addr` (4 bytes). The layouts are the same on
/// both systems except the index's byte order, which is host order on
/// both.
pub fn set_option_bytes(fd: BorrowedFd<'_>, o: u32, v: &[u8]) -> Res<()> {
    let (level, name, len) = match o {
        opt::IP_ADD_MEMBERSHIP => (libc::IPPROTO_IP, libc::IP_ADD_MEMBERSHIP, 8),
        opt::IP_DROP_MEMBERSHIP => (libc::IPPROTO_IP, libc::IP_DROP_MEMBERSHIP, 8),
        opt::IP_MULTICAST_IF => (libc::IPPROTO_IP, libc::IP_MULTICAST_IF, 4),
        opt::IPV6_ADD_MEMBERSHIP => (libc::IPPROTO_IPV6, libc::IPV6_ADD_MEMBERSHIP, 20),
        opt::IPV6_DROP_MEMBERSHIP => (libc::IPPROTO_IPV6, libc::IPV6_DROP_MEMBERSHIP, 20),
        _ => return Err(libc::ENOPROTOOPT),
    };
    set_raw(fd, level, name, v.get(..len).ok_or(libc::EINVAL)?)
}

pub fn get_in_addr(fd: BorrowedFd<'_>) -> Res<[u8; 4]> {
    let mut b = [0u8; 4];
    get_raw(fd, libc::IPPROTO_IP, libc::IP_MULTICAST_IF, &mut b)?;
    Ok(b)
}

/// The host poll events for neutral interest ([`ready`] bits).
pub fn host_events(interest: u32) -> u32 {
    let mut ev = 0;
    if interest & ready::READ != 0 {
        ev |= libc::POLLIN as u32;
    }
    if interest & ready::WRITE != 0 {
        ev |= libc::POLLOUT as u32;
    }
    if interest & ready::OOB != 0 {
        ev |= libc::POLLPRI as u32;
    }
    ev
}

/// Host `revents` as neutral [`ready`] bits, before the socket's state is
/// considered.
pub fn ready_bits(revents: u32) -> u32 {
    let mut r = 0;
    for (host, bit) in [
        (libc::POLLIN, ready::READ),
        (libc::POLLOUT, ready::WRITE),
        (libc::POLLPRI, ready::OOB),
        (libc::POLLERR, ready::ERR),
        (libc::POLLHUP, ready::HUP),
        (libc::POLLNVAL, ready::NVAL),
    ] {
        if revents & host as u32 != 0 {
            r |= bit;
        }
    }
    r
}

/// The sockets' readiness now, without waiting: [`ready_bits`] for each
/// `(descriptor, interest)`.
pub fn poll_now(fds: &[(BorrowedFd<'_>, u32)]) -> Res<Vec<u32>> {
    let mut pfds: Vec<PollFd<'_>> = fds
        .iter()
        .map(|(fd, i)| PollFd::from_borrowed_fd(*fd, PollFlags::from_bits_retain(host_events(*i) as u16)))
        .collect();
    let zero = rustix::time::Timespec { tv_sec: 0, tv_nsec: 0 };
    rustix::event::poll(&mut pfds, Some(&zero)).map_err(e)?;
    Ok(pfds.iter().map(|p| ready_bits(u32::from(p.revents().bits()))).collect())
}

/// Wait up to `timeout_ms` (negative: forever) for one socket: for tests
/// and test executors only, never on a broker thread.
pub fn poll_wait(fd: BorrowedFd<'_>, interest: u32, timeout_ms: i32) -> Res<u32> {
    let mut p = [PollFd::from_borrowed_fd(fd, PollFlags::from_bits_retain(host_events(interest) as u16))];
    let t = (timeout_ms >= 0).then(|| rustix::time::Timespec {
        tv_sec: i64::from(timeout_ms / 1000),
        tv_nsec: i64::from(timeout_ms % 1000) * 1_000_000,
    });
    rustix::event::poll(&mut p, t.as_ref()).map_err(e)?;
    Ok(ready_bits(u32::from(p[0].revents().bits())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tcp_loopback_and_v6only() {
        let l = open(family::V4, kind::STREAM, proto::TCP).unwrap();
        bind(l.as_fd(), &Addr::v4([127, 0, 0, 1], 0)).unwrap();
        listen(l.as_fd(), 4).unwrap();
        let at = local_name(l.as_fd()).unwrap();
        assert_eq!(at.family, family::V4);
        assert_ne!(at.port, 0);
        assert_eq!(accept(l.as_fd()).err(), Some(libc::EAGAIN));
        let c = open(family::V4, kind::STREAM, proto::TCP).unwrap();
        match connect(c.as_fd(), &at) {
            Ok(()) | Err(libc::EINPROGRESS) => {}
            Err(x) => panic!("connect: {x}"),
        }
        assert_ne!(poll_wait(c.as_fd(), ready::WRITE, 5000).unwrap() & ready::WRITE, 0);
        assert_eq!(take_error(c.as_fd()), Ok(0));
        assert_ne!(poll_wait(l.as_fd(), ready::READ, 5000).unwrap() & ready::READ, 0);
        let (s, peer) = accept(l.as_fd()).unwrap();
        assert_eq!(peer.v4_ip(), [127, 0, 0, 1]);
        assert_eq!(send(c.as_fd(), b"hello", 0, None), Ok(5));
        assert_ne!(poll_wait(s.as_fd(), ready::READ, 5000).unwrap() & ready::READ, 0);
        assert_eq!(nread(s.as_fd()), Ok(5));
        let mut b = [0u8; 16];
        assert_eq!(recv(s.as_fd(), &mut b, 0, false, false).unwrap().0, 5);
        assert_eq!(&b[..5], b"hello");
        assert_eq!(recv(s.as_fd(), &mut b, 0, false, false).err(), Some(libc::EAGAIN));
        drop(c);
        assert_ne!(poll_wait(s.as_fd(), ready::READ, 5000).unwrap() & ready::READ, 0);
        assert_eq!(peek(s.as_fd()), Ok(0));
        // An aborted connection: the peer sees a reset, and no end.
        let c = open(family::V4, kind::STREAM, proto::TCP).unwrap();
        let _ = connect(c.as_fd(), &at);
        assert_ne!(poll_wait(l.as_fd(), ready::READ, 5000).unwrap() & ready::READ, 0);
        let (peer, _) = accept(l.as_fd()).unwrap();
        assert_eq!(abort(c.as_fd()), Ok(()));
        assert_ne!(poll_wait(peer.as_fd(), ready::READ, 5000).unwrap() & ready::ERR, 0);
        assert_eq!(recv(peer.as_fd(), &mut b, 0, false, false).err(), Some(libc::ECONNRESET));
        assert_eq!(peer_name(c.as_fd()).err(), Some(libc::ENOTCONN));
        // A descriptor takes another socket's place.
        let other = open(family::V4, kind::STREAM, proto::TCP).unwrap();
        bind(other.as_fd(), &Addr::v4([127, 0, 0, 1], 0)).unwrap();
        let name = local_name(other.as_fd());
        replace(c.as_fd(), other).unwrap();
        assert_eq!(local_name(c.as_fd()), name);
        set_option_int(s.as_fd(), opt::RCVBUF, 65536).unwrap();
        assert_eq!(get_option_int(s.as_fd(), opt::RCVBUF), Ok(65536));
        assert_eq!(get_option_int(s.as_fd(), opt::TYPE), Ok(kind::STREAM as i32));
        // A host without IPv6 (some containers) refuses the family.
        match open(family::V6, kind::DGRAM, proto::UDP) {
            Ok(v6) => assert_eq!(get_option_int(v6.as_fd(), opt::IPV6_V6ONLY), Ok(1)),
            Err(x) => assert_eq!(x, libc::EAFNOSUPPORT, "no IPv6 on this host"),
        }
    }

    #[test]
    fn refused_connect_reports_the_error() {
        // A port bound but not listening refuses at once.
        let held = open(family::V4, kind::STREAM, proto::TCP).unwrap();
        bind(held.as_fd(), &Addr::v4([127, 0, 0, 1], 0)).unwrap();
        let at = local_name(held.as_fd()).unwrap();
        let c = open(family::V4, kind::STREAM, proto::TCP).unwrap();
        match connect(c.as_fd(), &at) {
            Err(libc::EINPROGRESS) => {
                let r = poll_wait(c.as_fd(), ready::WRITE, 5000).unwrap();
                assert_ne!(r & ready::ERR, 0);
                assert_eq!(take_error(c.as_fd()), Ok(libc::ECONNREFUSED));
            }
            other => assert_eq!(other, Err(libc::ECONNREFUSED)),
        }
    }

    #[test]
    fn udp_truncation_is_reported() {
        let a = open(family::V4, kind::DGRAM, proto::UDP).unwrap();
        bind(a.as_fd(), &Addr::v4([127, 0, 0, 1], 0)).unwrap();
        let at = local_name(a.as_fd()).unwrap();
        let b = open(family::V4, kind::DGRAM, proto::UDP).unwrap();
        assert_eq!(send(b.as_fd(), b"0123456789", 0, Some(&at)), Ok(10));
        poll_wait(a.as_fd(), ready::READ, 5000).unwrap();
        let mut buf = [0u8; 4];
        let (n, full, from) = recv(a.as_fd(), &mut buf, 0, true, true).unwrap();
        assert_eq!((n, full, from.v4_ip()), (4, 10, [127, 0, 0, 1]));
    }
}
