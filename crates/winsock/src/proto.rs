//! Windows' socket constants and `sockaddr` layouts, translated to
//! [`nt_types::socket`]'s neutral records by explicit table (D749 item 8).

use crate::error::*;
use nt_types::abi::{IpMreq, Ipv6Mreq, Linger, Plain, SockAddrIn, SockAddrIn6};
use nt_types::socket::{Addr, LingerValue, MembershipV4, MembershipV6, family, kind, msg, opt, proto};

/// `AF_*` (`ws2def.h`).
pub const AF_UNSPEC: i32 = 0;
pub const AF_INET: i32 = 2;
pub const AF_INET6: i32 = 23;
/// `SOCK_*`.
pub const SOCK_STREAM: i32 = 1;
pub const SOCK_DGRAM: i32 = 2;
pub const SOCK_RAW: i32 = 3;
/// `IPPROTO_*`.
pub const IPPROTO_IP: i32 = 0;
pub const IPPROTO_TCP: i32 = 6;
pub const IPPROTO_UDP: i32 = 17;
pub const IPPROTO_IPV6: i32 = 41;
/// `SOL_SOCKET`.
pub const SOL_SOCKET: i32 = 0xFFFF;

/// `SO_*`.
pub const SO_DEBUG: i32 = 1;
pub const SO_ACCEPTCONN: i32 = 2;
pub const SO_REUSEADDR: i32 = 4;
pub const SO_KEEPALIVE: i32 = 8;
pub const SO_DONTROUTE: i32 = 0x10;
pub const SO_BROADCAST: i32 = 0x20;
pub const SO_LINGER: i32 = 0x80;
pub const SO_USELOOPBACK: i32 = 0x40;
pub const SO_OOBINLINE: i32 = 0x100;
pub const SO_DONTLINGER: i32 = !SO_LINGER;
pub const SO_EXCLUSIVEADDRUSE: i32 = !SO_REUSEADDR;
pub const SO_SNDBUF: i32 = 0x1001;
pub const SO_RCVBUF: i32 = 0x1002;
pub const SO_SNDLOWAT: i32 = 0x1003;
pub const SO_RCVLOWAT: i32 = 0x1004;
pub const SO_SNDTIMEO: i32 = 0x1005;
pub const SO_RCVTIMEO: i32 = 0x1006;
pub const SO_ERROR: i32 = 0x1007;
pub const SO_TYPE: i32 = 0x1008;
/// Of the sockets of the extension functions (`mswsock.h`, D1657).
pub const SO_UPDATE_ACCEPT_CONTEXT: i32 = 0x700B;
pub const SO_CONNECT_TIME: i32 = 0x700C;
pub const SO_UPDATE_CONNECT_CONTEXT: i32 = 0x7010;
/// `TCP_NODELAY`.
pub const TCP_NODELAY: i32 = 1;
/// `IP_*` (`ws2ipdef.h`).
pub const IP_HDRINCL: i32 = 2;
pub const IP_TOS: i32 = 3;
pub const IP_TTL: i32 = 4;
pub const IP_MULTICAST_IF: i32 = 9;
pub const IP_MULTICAST_TTL: i32 = 10;
pub const IP_MULTICAST_LOOP: i32 = 11;
pub const IP_ADD_MEMBERSHIP: i32 = 12;
pub const IP_DROP_MEMBERSHIP: i32 = 13;
/// `IPV6_*`.
pub const IPV6_UNICAST_HOPS: i32 = 4;
pub const IPV6_MULTICAST_IF: i32 = 9;
pub const IPV6_MULTICAST_HOPS: i32 = 10;
pub const IPV6_MULTICAST_LOOP: i32 = 11;
pub const IPV6_ADD_MEMBERSHIP: i32 = 12;
pub const IPV6_DROP_MEMBERSHIP: i32 = 13;
pub const IPV6_V6ONLY: i32 = 27;

/// `MSG_*`.
pub const MSG_OOB: i32 = 1;
pub const MSG_PEEK: i32 = 2;
pub const MSG_DONTROUTE: i32 = 4;
pub const MSG_WAITALL: i32 = 8;
/// A receive need not fill its buffer.
pub const MSG_PUSH_IMMEDIATE: i32 = 0x20;
pub const MSG_PARTIAL: i32 = 0x8000;

/// `ioctlsocket` and `WSAIoctl` commands.
pub const FIONBIO: u32 = 0x8004_667E;
pub const FIONREAD: u32 = 0x4004_667F;
pub const SIOCATMARK: u32 = 0x4004_7307;
pub const SIO_GET_INTERFACE_LIST: u32 = 0x4004_747F;
pub const SIO_GET_EXTENSION_FUNCTION_POINTER: u32 = 0xC800_0006;

/// `WSA_FLAG_OVERLAPPED`, `WSA_FLAG_NO_HANDLE_INHERIT`.
pub const WSA_FLAG_OVERLAPPED: u32 = 1;
pub const WSA_FLAG_NO_HANDLE_INHERIT: u32 = 0x80;
/// `FROM_PROTOCOL_INFO`.
pub const FROM_PROTOCOL_INFO: i32 = -1;

/// `sizeof(SOCKADDR_IN)`, `sizeof(SOCKADDR_IN6)`.
pub const SOCKADDR_IN_SIZE: usize = 16;
pub const SOCKADDR_IN6_SIZE: usize = 28;

/// A Windows address family as a neutral one, `AF_UNSPEC` included.
pub fn family_from(af: i32) -> Result<u32, u32> {
    match af {
        AF_UNSPEC => Ok(family::UNSPEC),
        AF_INET => Ok(family::V4),
        AF_INET6 => Ok(family::V6),
        _ => Err(WSAEAFNOSUPPORT),
    }
}

/// A neutral family as Windows' `AF_*`.
pub fn family_to(f: u32) -> i32 {
    match f {
        family::V4 => AF_INET,
        family::V6 => AF_INET6,
        _ => AF_UNSPEC,
    }
}

/// `socket(af, type, protocol)`'s three values as a neutral
/// `(family, kind, protocol)`. A 0 is what the other two leave: the type's
/// protocol, the protocol's type (a stream for no protocol either), and with a
/// protocol IPv6 (that it is no IPv4 is what native runs B9 and B10 showed). The
/// type is judged first, then the family, then the protocol (native run B15).
/// minwine has no raw sockets, which Windows also opens for no type and a
/// protocol other than TCP and UDP.
pub fn socket_triple(af: i32, ty: i32, protocol: i32) -> Result<(u32, u32, u32), u32> {
    if af == AF_UNSPEC && protocol == 0 {
        return Err(WSAEINVAL);
    }
    if !matches!(ty, 0 | SOCK_STREAM | SOCK_DGRAM | SOCK_RAW) {
        return Err(WSAESOCKTNOSUPPORT);
    }
    let f = match af {
        AF_INET => family::V4,
        AF_INET6 | AF_UNSPEC => family::V6,
        _ => return Err(WSAEAFNOSUPPORT),
    };
    let k = match (ty, protocol) {
        (SOCK_STREAM, _) | (0, 0 | IPPROTO_TCP) => kind::STREAM,
        (SOCK_DGRAM, _) | (0, IPPROTO_UDP) => kind::DGRAM,
        (_, 0..=0xFF) => return Err(WSAESOCKTNOSUPPORT),
        _ => return Err(WSAEPROTONOSUPPORT),
    };
    let own = if k == kind::STREAM { (IPPROTO_TCP, proto::TCP) } else { (IPPROTO_UDP, proto::UDP) };
    if protocol == 0 || protocol == own.0 { Ok((f, k, own.1)) } else { Err(WSAEPROTONOSUPPORT) }
}

/// A neutral type as Windows' `SOCK_*`.
pub fn kind_to(k: u32) -> i32 {
    match k {
        kind::STREAM => SOCK_STREAM,
        kind::DGRAM => SOCK_DGRAM,
        _ => 0,
    }
}

/// A neutral protocol as Windows' `IPPROTO_*`.
pub fn protocol_to(p: u32) -> i32 {
    match p {
        proto::TCP => IPPROTO_TCP,
        proto::UDP => IPPROTO_UDP,
        _ => 0,
    }
}

/// A Windows `sockaddr` of `bytes` (the caller's `namelen` bytes): a
/// length below the family's structure is `WSAEFAULT`, another family
/// `WSAEAFNOSUPPORT`.
pub fn sockaddr_from(bytes: &[u8]) -> Result<Addr, u32> {
    let af = i32::from(u16::read_from(bytes).ok_or(WSAEFAULT)?);
    match af {
        AF_INET => {
            let s = SockAddrIn::read_from(bytes).ok_or(WSAEFAULT)?;
            Ok(Addr::v4(s.addr, u16::from_be_bytes(s.port)))
        }
        AF_INET6 => {
            let s = SockAddrIn6::read_from(bytes).ok_or(WSAEFAULT)?;
            Ok(Addr::v6(s.addr, u16::from_be_bytes(s.port), u32::from_be_bytes(s.flowinfo), s.scope_id))
        }
        _ => Err(WSAEAFNOSUPPORT),
    }
}

/// A neutral address as a Windows `sockaddr`: the bytes (28, of which the
/// first `len` count) and `len`, 16 or 28; 0 for none.
pub fn sockaddr_to(a: &Addr) -> ([u8; SOCKADDR_IN6_SIZE], usize) {
    let mut b = [0u8; SOCKADDR_IN6_SIZE];
    let port = a.port.to_be_bytes();
    let len = match a.family {
        family::V4 => {
            SockAddrIn { family: AF_INET as u16, port, addr: a.v4_ip(), zero: [0; 8] }.write_to(&mut b);
            SOCKADDR_IN_SIZE
        }
        family::V6 => {
            let flowinfo = a.flowinfo.to_be_bytes();
            SockAddrIn6 { family: AF_INET6 as u16, port, flowinfo, addr: a.ip, scope_id: a.scope_id }.write_to(&mut b);
            SOCKADDR_IN6_SIZE
        }
        _ => 0,
    };
    (b, len)
}

/// How an option's value is read and written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    /// A `BOOL`.
    Bool,
    /// `SO_DONTLINGER`: a `BOOL`, the inverse of `SO_LINGER`'s `l_onoff`.
    DontLinger,
    /// An `int` or `DWORD`.
    Int,
    /// `LINGER`: two `u_short`s.
    Linger,
    /// `ip_mreq`: group and interface, 4 bytes each.
    MreqV4,
    /// `ipv6_mreq`: group (16 bytes) and `ULONG` interface index.
    MreqV6,
    /// An `IN_ADDR`.
    InAddr,
}

/// Which sockets have an option, by their type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Any,
    Stream,
    Datagram,
}

/// How an option's value goes with the program's buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// Four bytes; in less room, and from fewer bytes, the first alone.
    Any,
    /// `getsockopt` always gives one byte; `setsockopt` takes one or more.
    Byte,
    /// Four bytes and no less.
    Whole,
}

/// One socket option, as Windows was seen to treat it on TCP and UDP sockets of
/// both families (native runs B4 to B6, D1441).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opt {
    pub id: u32,
    level: i32,
    value: Value,
    room: Room,
    needs: Needs,
    set: bool,
    get: bool,
    /// What a socket of the other family gives for an IP or IPv6 option.
    elsewhere: u32,
}

impl Opt {
    const fn new(id: u32, level: i32, value: Value, room: Room, needs: Needs) -> Opt {
        Opt { id, level, value, room, needs, set: true, get: true, elsewhere: 0 }
    }

    const fn read_only(self) -> Opt {
        Opt { set: false, ..self }
    }

    const fn write_only(self) -> Opt {
        Opt { get: false, ..self }
    }

    const fn elsewhere(self, v: u32) -> Opt {
        Opt { elsewhere: v, ..self }
    }
}

/// Why `getsockopt` gives no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoValue {
    pub error: u32,
    /// Whether `*optlen` becomes 0; it stays as it was otherwise.
    pub no_length: bool,
}

/// `(level, optname)` as a neutral option, or the error that a socket of neutral
/// type `k` gives for one that there is not (native run B8).
pub fn option(level: i32, name: i32, k: u32) -> Result<Opt, u32> {
    use Needs::*;
    use Value::*;
    let sol = |id, value, room, needs| Opt::new(id, SOL_SOCKET, value, room, needs);
    let ip = |id, value, room, needs| Opt::new(id, IPPROTO_IP, value, room, needs);
    let ipv6 = |id, value, room, needs| Opt::new(id, IPPROTO_IPV6, value, room, needs);
    Ok(match (level, name) {
        (SOL_SOCKET, SO_REUSEADDR) => sol(opt::REUSEADDR, Bool, Room::Any, Any),
        (SOL_SOCKET, SO_EXCLUSIVEADDRUSE) => sol(opt::EXCLUSIVEADDRUSE, Bool, Room::Any, Any),
        (SOL_SOCKET, SO_KEEPALIVE) => sol(opt::KEEPALIVE, Bool, Room::Byte, Stream),
        (SOL_SOCKET, SO_BROADCAST) => sol(opt::BROADCAST, Bool, Room::Any, Datagram),
        (SOL_SOCKET, SO_LINGER) => sol(opt::LINGER, Linger, Room::Whole, Stream),
        (SOL_SOCKET, SO_DONTLINGER) => sol(opt::LINGER, DontLinger, Room::Any, Stream),
        (SOL_SOCKET, SO_OOBINLINE) => sol(opt::OOBINLINE, Bool, Room::Any, Stream),
        (SOL_SOCKET, SO_DONTROUTE) => sol(opt::DONTROUTE, Bool, Room::Byte, Any),
        (SOL_SOCKET, SO_SNDBUF) => sol(opt::SNDBUF, Int, Room::Whole, Any),
        (SOL_SOCKET, SO_RCVBUF) => sol(opt::RCVBUF, Int, Room::Whole, Any),
        (SOL_SOCKET, SO_SNDTIMEO) => sol(opt::SNDTIMEO, Int, Room::Whole, Any),
        (SOL_SOCKET, SO_RCVTIMEO) => sol(opt::RCVTIMEO, Int, Room::Whole, Any),
        (SOL_SOCKET, SO_ERROR) => sol(opt::ERROR, Int, Room::Whole, Any).read_only(),
        (SOL_SOCKET, SO_TYPE) => sol(opt::TYPE, Int, Room::Whole, Any).read_only(),
        (SOL_SOCKET, SO_CONNECT_TIME) => sol(opt::CONNECT_TIME, Int, Room::Whole, Stream).read_only(),
        (SOL_SOCKET, SO_ACCEPTCONN) => sol(opt::ACCEPTCONN, Bool, Room::Any, Stream).read_only(),
        (IPPROTO_TCP, TCP_NODELAY) => Opt::new(opt::TCP_NODELAY, IPPROTO_TCP, Bool, Room::Byte, Stream),
        // Set and read back on Windows (native run 48735496584, D806).
        (IPPROTO_IP, IP_TOS) => ip(opt::IP_TOS, Int, Room::Any, Any),
        (IPPROTO_IP, IP_TTL) => ip(opt::IP_TTL, Int, Room::Any, Any).elsewhere(128),
        (IPPROTO_IP, IP_MULTICAST_TTL) => ip(opt::IP_MULTICAST_TTL, Int, Room::Any, Datagram).elsewhere(1),
        (IPPROTO_IP, IP_MULTICAST_LOOP) => ip(opt::IP_MULTICAST_LOOP, Bool, Room::Any, Datagram).elsewhere(1),
        (IPPROTO_IP, IP_MULTICAST_IF) => ip(opt::IP_MULTICAST_IF, InAddr, Room::Whole, Datagram),
        (IPPROTO_IP, IP_ADD_MEMBERSHIP) => ip(opt::IP_ADD_MEMBERSHIP, MreqV4, Room::Whole, Datagram).write_only(),
        (IPPROTO_IP, IP_DROP_MEMBERSHIP) => ip(opt::IP_DROP_MEMBERSHIP, MreqV4, Room::Whole, Datagram).write_only(),
        // Whole on a stream socket, a byte on a datagram one.
        (IPPROTO_IPV6, IPV6_V6ONLY) => ipv6(opt::IPV6_V6ONLY, Bool, Room::Byte, Any).elsewhere(1),
        (IPPROTO_IPV6, IPV6_UNICAST_HOPS) => ipv6(opt::IPV6_UNICAST_HOPS, Int, Room::Any, Any).elsewhere(1),
        (IPPROTO_IPV6, IPV6_MULTICAST_HOPS) => ipv6(opt::IPV6_MULTICAST_HOPS, Int, Room::Any, Datagram).elsewhere(1),
        (IPPROTO_IPV6, IPV6_MULTICAST_LOOP) => ipv6(opt::IPV6_MULTICAST_LOOP, Bool, Room::Any, Datagram).elsewhere(1),
        (IPPROTO_IPV6, IPV6_MULTICAST_IF) => ipv6(opt::IPV6_MULTICAST_IF, Int, Room::Whole, Datagram),
        (IPPROTO_IPV6, IPV6_ADD_MEMBERSHIP) => {
            ipv6(opt::IPV6_ADD_MEMBERSHIP, MreqV6, Room::Whole, Datagram).write_only()
        }
        (IPPROTO_IPV6, IPV6_DROP_MEMBERSHIP) => {
            ipv6(opt::IPV6_DROP_MEMBERSHIP, MreqV6, Room::Whole, Datagram).write_only()
        }
        // Names that Winsock has and its TCP/IP provider does not, SO_DEBUG
        // apart, which Windows keeps and minwine does not have.
        (SOL_SOCKET, SO_DEBUG | SO_USELOOPBACK | SO_SNDLOWAT | SO_RCVLOWAT) => return Err(WSAENOPROTOOPT),
        (IPPROTO_IP, IP_HDRINCL) => return Err(WSAEINVAL),
        (IPPROTO_IP | IPPROTO_IPV6, _) => return Err(WSAENOPROTOOPT),
        (SOL_SOCKET | IPPROTO_TCP, _) if k == kind::STREAM => return Err(WSAENOPROTOOPT),
        _ => return Err(WSAEINVAL),
    })
}

/// Whether an option reaches the host's socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Socket,
    /// The option is the other family's: it has no effect, and this is its value.
    Nothing(u32),
}

impl Opt {
    /// The error on a socket of the wrong type.
    fn misfit(&self, k: u32) -> Option<u32> {
        let fits = match self.needs {
            Needs::Any => true,
            Needs::Stream => k == kind::STREAM,
            Needs::Datagram => k == kind::DGRAM,
        };
        let error = if self.level == SOL_SOCKET { WSAENOPROTOOPT } else { WSAEINVAL };
        (!fits).then_some(error)
    }

    fn is_elsewhere(&self, fam: u32) -> bool {
        self.level == IPPROTO_IP && fam != family::V4 || self.level == IPPROTO_IPV6 && fam != family::V6
    }

    fn room(&self, k: u32) -> Room {
        if self.id == opt::IPV6_V6ONLY && k == kind::STREAM { Room::Whole } else { self.room }
    }

    /// Whether a socket of neutral `family` and `kind` gives its value.
    pub fn for_get(&self, fam: u32, k: u32) -> Result<Reach, NoValue> {
        if !self.get {
            return Err(NoValue { error: WSAENOPROTOOPT, no_length: true });
        }
        if let Some(error) = self.misfit(k) {
            return Err(NoValue { error, no_length: self.level != SOL_SOCKET });
        }
        Ok(if self.is_elsewhere(fam) { Reach::Nothing(self.elsewhere) } else { Reach::Socket })
    }

    /// Whether such a socket takes a value.
    pub fn for_set(&self, fam: u32, k: u32) -> Result<Reach, u32> {
        if let Some(error) = self.misfit(k) {
            return Err(error);
        }
        // Taken, and nothing changes (native run B8).
        if self.id == opt::ERROR {
            return Ok(Reach::Nothing(0));
        }
        if !self.set {
            // Seen for SO_TYPE; a stream socket's error is the other one.
            return Err(if self.id == opt::TYPE && k == kind::DGRAM { WSAEINVAL } else { WSAENOPROTOOPT });
        }
        if !self.is_elsewhere(fam) {
            return Ok(Reach::Socket);
        }
        // An IPv6 socket takes no IP option. What an IPv4 one says to an
        // interface or a group of IPv6 is inferred.
        let harmless = self.level == IPPROTO_IPV6 && self.get && self.room != Room::Whole;
        if harmless { Ok(Reach::Nothing(self.elsewhere)) } else { Err(WSAEINVAL) }
    }

    /// Whether `setsockopt` reads a byte though the program's length is 0.
    pub fn takes_no_length(&self) -> bool {
        self.level == SOL_SOCKET && self.room == Room::Any
    }

    /// Whether `getsockopt` fills the program's whole buffer with 0 first, even
    /// for an answer that does not fit.
    pub fn clears(&self) -> bool {
        self.level == SOL_SOCKET && self.room != Room::Byte && !matches!(self.id, opt::SNDTIMEO | opt::RCVTIMEO)
    }
}

/// `v`'s bytes at the start of `b`, and their count.
fn put<T: Plain>(b: &mut [u8; 20], v: T) -> usize {
    v.write_to(b);
    T::SIZE
}

/// The bytes [`nt_types::socket::op::SET_OPTION`] takes after the option
/// id, for `value` (the caller's `optlen` bytes) and a socket of neutral `kind`;
/// too short is `WSAEFAULT`. Returned as a fixed buffer and its length.
pub fn option_value_in(o: &Opt, k: u32, value: &[u8]) -> Result<([u8; 20], usize), u32> {
    let mut b = [0u8; 20];
    // An `int` or a `BOOL`; a shorter value is its first byte.
    let int = |v: &[u8]| -> Result<i32, u32> {
        let byte = if o.room(k) == Room::Whole { None } else { v.first().map(|&c| i32::from(c)) };
        i32::read_from(v).or(byte).ok_or(WSAEFAULT)
    };
    let n = match o.value {
        Value::Bool => put(&mut b, i32::from(int(value)? != 0)),
        // `l_onoff` is the inverse; `l_linger` is kept by the NT layer.
        Value::DontLinger => put(&mut b, LingerValue { on: u32::from(int(value)? == 0), seconds: u32::MAX }),
        Value::Int => put(&mut b, int(value)?),
        Value::Linger => {
            let l = Linger::read_from(value).ok_or(WSAEFAULT)?;
            put(&mut b, LingerValue { on: u32::from(l.onoff != 0), seconds: u32::from(l.linger) })
        }
        Value::MreqV4 => {
            let m = IpMreq::read_from(value).ok_or(WSAEFAULT)?;
            put(&mut b, MembershipV4 { group: m.multiaddr, interface: m.interface })
        }
        Value::MreqV6 => {
            let m = Ipv6Mreq::read_from(value).ok_or(WSAEFAULT)?;
            put(&mut b, MembershipV6 { group: m.multiaddr, interface: m.interface })
        }
        Value::InAddr => put(&mut b, <[u8; 4]>::read_from(value).ok_or(WSAEFAULT)?),
    };
    Ok((b, n))
}

/// `getsockopt`'s answer for `o` from [`nt_types::socket::op::GET_OPTION`]'s
/// bytes, for a socket of neutral `kind` and `optlen` bytes of room: the
/// Windows value and its length.
pub fn option_value_out(o: &Opt, k: u32, got: &[u8], optlen: usize) -> Result<([u8; 4], usize), NoValue> {
    let refused = |error| NoValue { error, no_length: o.level != SOL_SOCKET };
    let word = || u32::read_from(got).ok_or(refused(WSAEINVAL));
    let out = match o.value {
        Value::Bool => u32::from(word()? != 0).to_le_bytes(),
        Value::Int | Value::InAddr => word()?.to_le_bytes(),
        Value::DontLinger => u32::from(word()? == 0).to_le_bytes(),
        Value::Linger => {
            let l = LingerValue::read_from(got).ok_or(refused(WSAEINVAL))?;
            let mut b = [0u8; 4];
            Linger { onoff: u16::from(l.on != 0), linger: u16::try_from(l.seconds).unwrap_or(u16::MAX) }
                .write_to(&mut b);
            b
        }
        Value::MreqV4 | Value::MreqV6 => return Err(refused(WSAENOPROTOOPT)),
    };
    match o.room(k) {
        Room::Byte => Ok((out, 1)),
        _ if optlen >= 4 => Ok((out, 4)),
        Room::Any => Ok((out, 1)),
        Room::Whole => Err(refused(WSAEFAULT)),
    }
}

/// The neutral flags of `table` that `f` asks for; any other is `WSAEOPNOTSUPP`.
fn neutral(f: i32, table: &[(i32, u32)]) -> Result<u32, u32> {
    if f & !table.iter().fold(0, |m, (w, _)| m | w) != 0 {
        return Err(WSAEOPNOTSUPP);
    }
    Ok(table.iter().filter(|(w, _)| f & w != 0).fold(0, |m, (_, n)| m | n))
}

/// The flags of `send`, `WSASend` and their like as neutral ones; others are
/// `WSAEOPNOTSUPP` (native run B4). `MSG_PARTIAL` changes nothing, but a datagram
/// whose address `is_sent_to` comes with the call does not take it (B8).
pub fn send_flags<E: From<u32>>(f: i32, is_sent_to: impl FnOnce() -> Result<bool, E>) -> Result<u32, E> {
    let n = neutral(f, &[(MSG_OOB, msg::OOB), (MSG_DONTROUTE, msg::DONTROUTE), (MSG_PARTIAL, 0)])?;
    if f & MSG_PARTIAL != 0 && is_sent_to()? { Err(WSAEOPNOTSUPP.into()) } else { Ok(n) }
}

/// The same of `recv`, `WSARecv` and their like. `MSG_PARTIAL` and
/// `MSG_PUSH_IMMEDIATE` change nothing, and only a stream waits for all.
pub fn recv_flags<E: From<u32>>(f: i32, is_datagram: impl FnOnce() -> Result<bool, E>) -> Result<u32, E> {
    let table = [
        (MSG_OOB, msg::OOB),
        (MSG_PEEK, msg::PEEK),
        (MSG_WAITALL, msg::WAITALL),
        (MSG_PARTIAL, 0),
        (MSG_PUSH_IMMEDIATE, 0),
    ];
    let n = neutral(f, &table)?;
    if f & MSG_WAITALL != 0 && is_datagram()? { Err(WSAEOPNOTSUPP.into()) } else { Ok(n) }
}

/// `shutdown`'s `how` (`SD_RECEIVE` 0, `SD_SEND` 1, `SD_BOTH` 2).
pub fn shutdown_how(how: i32) -> Result<u32, u32> {
    match how {
        0 => Ok(nt_types::socket::SHUT_RECV),
        1 => Ok(nt_types::socket::SHUT_SEND),
        2 => Ok(nt_types::socket::SHUT_BOTH),
        _ => Err(WSAEINVAL),
    }
}

/// `getaddrinfo`'s `ai_flags` (`ws2def.h`).
pub const AI_PASSIVE: i32 = 1;
pub const AI_CANONNAME: i32 = 2;
pub const AI_NUMERICHOST: i32 = 4;
pub const AI_NUMERICSERV: i32 = 8;
pub const AI_ALL: i32 = 0x100;
pub const AI_ADDRCONFIG: i32 = 0x400;
pub const AI_V4MAPPED: i32 = 0x800;
pub const AI_FQDN: i32 = 0x20000;

/// `getnameinfo`'s flags (`ws2def.h`).
pub const NI_NOFQDN: i32 = 1;
pub const NI_NUMERICHOST: i32 = 2;
pub const NI_NAMEREQD: i32 = 4;
pub const NI_NUMERICSERV: i32 = 8;
pub const NI_DGRAM: i32 = 0x10;

/// `getaddrinfo`'s hints as a neutral [`nt_types::socket::ResolveHeader`]'s
/// flags and family. A flag outside the eight above changes nothing (native run
/// B9); a family other than `AF_UNSPEC`, `AF_INET` and `AF_INET6` is
/// `WSAEAFNOSUPPORT`.
pub fn hints(flags: i32, af: i32) -> Result<(u32, u32), u32> {
    use nt_types::socket::ai;
    const FLAGS: [(i32, u32); 8] = [
        (AI_PASSIVE, ai::PASSIVE),
        (AI_CANONNAME, ai::CANONNAME),
        (AI_NUMERICHOST, ai::NUMERICHOST),
        (AI_NUMERICSERV, ai::NUMERICSERV),
        (AI_ALL, ai::ALL),
        (AI_ADDRCONFIG, ai::ADDRCONFIG),
        (AI_V4MAPPED, ai::V4MAPPED),
        (AI_FQDN, ai::CANONNAME),
    ];
    let f = FLAGS.iter().filter(|(w, _)| flags & w != 0).fold(0, |m, (_, n)| m | n);
    Ok((f, family_from(af)?))
}

/// The types `getaddrinfo` takes as a hint; others are `WSAESOCKTNOSUPPORT`
/// (native runs B9 and B10).
pub fn hinted_type(ty: i32) -> Result<i32, u32> {
    if matches!(ty, 0 | SOCK_STREAM | SOCK_DGRAM | SOCK_RAW) { Ok(ty) } else { Err(WSAESOCKTNOSUPPORT) }
}

/// `getnameinfo`'s flags as neutral ones; others change nothing, and a number
/// asked for is no missing name (native run B9).
pub fn name_flags(flags: i32) -> u32 {
    use nt_types::socket::ni;
    const FLAGS: [(i32, u32); 5] = [
        (NI_NOFQDN, ni::NOFQDN),
        (NI_NUMERICHOST, ni::NUMERICHOST),
        (NI_NAMEREQD, ni::NAMEREQD),
        (NI_NUMERICSERV, ni::NUMERICSERV),
        (NI_DGRAM, ni::DGRAM),
    ];
    let flags = if flags & NI_NUMERICHOST != 0 { flags & !NI_NAMEREQD } else { flags };
    FLAGS.iter().filter(|(w, _)| flags & w != 0).fold(0, |m, (_, n)| m | n)
}

/// `INTERFACE_INFO.iiFlags` (`ws2ipdef.h`).
pub const IFF_UP: u32 = 1;
pub const IFF_BROADCAST: u32 = 2;
pub const IFF_LOOPBACK: u32 = 4;
pub const IFF_POINTTOPOINT: u32 = 8;
pub const IFF_MULTICAST: u32 = 0x10;

/// [`nt_types::socket::op::INTERFACES`]' neutral flags as `iiFlags`.
pub fn interface_flags(n: u32) -> u32 {
    use nt_types::socket::iff;
    const FLAGS: [(u32, u32); 5] = [
        (iff::UP, IFF_UP),
        (iff::BROADCAST, IFF_BROADCAST),
        (iff::LOOPBACK, IFF_LOOPBACK),
        (iff::POINTTOPOINT, IFF_POINTTOPOINT),
        (iff::MULTICAST, IFF_MULTICAST),
    ];
    FLAGS.iter().filter(|(x, _)| n & x != 0).fold(0, |m, (_, w)| m | w)
}

#[cfg(test)]
mod tests {
    use std::format;
    use std::string::{String, ToString};

    #[test]
    fn interface_flag_table() {
        use nt_types::socket::iff;
        assert_eq!(interface_flags(iff::UP | iff::LOOPBACK), IFF_UP | IFF_LOOPBACK);
        assert_eq!(interface_flags(iff::BROADCAST | iff::MULTICAST), 0x12);
    }

    #[test]
    fn addrinfo_hints() {
        use nt_types::socket::{ai, ni};
        assert_eq!(hints(0, AF_UNSPEC), Ok((0, family::UNSPEC)));
        assert_eq!(hints(AI_PASSIVE | AI_CANONNAME, AF_INET6), Ok((ai::PASSIVE | ai::CANONNAME, family::V6)));
        assert_eq!(hints(AI_FQDN | 0x10, AF_INET), Ok((ai::CANONNAME, family::V4)));
        assert_eq!(hints(0, 17), Err(WSAEAFNOSUPPORT));
        assert_eq!([0, 1, 2, 3].map(hinted_type), [Ok(0), Ok(1), Ok(2), Ok(3)]);
        assert_eq!([4, 5, 99, -1].map(hinted_type), [Err(WSAESOCKTNOSUPPORT); 4]);
        assert_eq!(name_flags(NI_NUMERICHOST | NI_NUMERICSERV | 0x20), ni::NUMERICHOST | ni::NUMERICSERV);
        assert_eq!(name_flags(NI_NUMERICHOST | NI_NAMEREQD), ni::NUMERICHOST);
        assert_eq!(name_flags(NI_NAMEREQD), ni::NAMEREQD);
    }

    use super::*;

    #[test]
    fn constants_are_the_sdk_values() {
        assert_eq!(AF_INET6, 23);
        assert_eq!(SOL_SOCKET, 0xFFFF);
        assert_eq!(SO_EXCLUSIVEADDRUSE as u32, 0xFFFF_FFFB);
        assert_eq!(SO_DONTLINGER as u32, 0xFFFF_FF7F);
        assert_eq!((SO_REUSEADDR, SO_KEEPALIVE, SO_BROADCAST, SO_LINGER), (4, 8, 0x20, 0x80));
        assert_eq!((SO_SNDBUF, SO_RCVBUF, SO_ERROR, SO_TYPE), (0x1001, 0x1002, 0x1007, 0x1008));
        assert_eq!((IP_TTL, IP_MULTICAST_TTL, IP_ADD_MEMBERSHIP, IPV6_V6ONLY), (4, 10, 12, 27));
        assert_eq!(MSG_WAITALL, 8);
        assert_eq!((FIONBIO, FIONREAD), (0x8004_667E, 0x4004_667F));
    }

    #[test]
    fn triples() {
        // Native runs B9, B10 and B15, apart from the raw sockets.
        const TCP: (u32, u32) = (kind::STREAM, proto::TCP);
        const UDP: (u32, u32) = (kind::DGRAM, proto::UDP);
        for (triple, is) in [
            ([AF_INET, SOCK_STREAM, 0], Ok((family::V4, TCP))),
            ([AF_INET6, SOCK_DGRAM, IPPROTO_UDP], Ok((family::V6, UDP))),
            ([AF_INET, 0, 0], Ok((family::V4, TCP))),
            ([AF_INET, 0, IPPROTO_UDP], Ok((family::V4, UDP))),
            ([AF_INET6, 0, 0], Ok((family::V6, TCP))),
            ([0, SOCK_STREAM, IPPROTO_TCP], Ok((family::V6, TCP))),
            ([0, 0, IPPROTO_UDP], Ok((family::V6, UDP))),
            ([AF_INET, SOCK_STREAM, IPPROTO_UDP], Err(WSAEPROTONOSUPPORT)),
            ([0, SOCK_DGRAM, IPPROTO_TCP], Err(WSAEPROTONOSUPPORT)),
            ([AF_INET, SOCK_STREAM, 99], Err(WSAEPROTONOSUPPORT)),
            ([AF_INET, SOCK_STREAM, -1], Err(WSAEPROTONOSUPPORT)),
            ([AF_INET, SOCK_RAW, 0], Err(WSAESOCKTNOSUPPORT)),
            ([AF_INET, 99, IPPROTO_TCP], Err(WSAESOCKTNOSUPPORT)),
            ([99, 99, 99], Err(WSAESOCKTNOSUPPORT)),
            ([0, 99, 0], Err(WSAEINVAL)),
            ([0, SOCK_STREAM, 0], Err(WSAEINVAL)),
            ([99, 0, 0], Err(WSAEAFNOSUPPORT)),
            ([8, 0, 226], Err(WSAEAFNOSUPPORT)),
            ([99, SOCK_RAW, 300], Err(WSAEAFNOSUPPORT)),
            ([99, 4, 0], Err(WSAESOCKTNOSUPPORT)),
            ([AF_INET, 0, 99], Err(WSAESOCKTNOSUPPORT)),
            ([AF_INET, 0, 256], Err(WSAEPROTONOSUPPORT)),
            // Linux's AF_INET6 is not Windows'.
            ([10, SOCK_STREAM, 0], Err(WSAEAFNOSUPPORT)),
        ] {
            let [af, ty, protocol] = triple;
            assert_eq!(socket_triple(af, ty, protocol), is.map(|(f, (k, p))| (f, k, p)), "{triple:?}");
        }
    }

    #[test]
    fn sockaddrs_round_trip_with_family_23() {
        let v4 = [2, 0, 0x1f, 0x90, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        let a = sockaddr_from(&v4).unwrap();
        assert_eq!((a.family, a.port, a.v4_ip()), (family::V4, 8080, [127, 0, 0, 1]));
        let (b, n) = sockaddr_to(&a);
        assert_eq!(&b[..n], &v4);
        let mut v6 = [0u8; 28];
        v6[0] = 23;
        v6[2..4].copy_from_slice(&443u16.to_be_bytes());
        v6[4..8].copy_from_slice(&5u32.to_be_bytes());
        v6[23] = 1;
        v6[24] = 2;
        let a = sockaddr_from(&v6).unwrap();
        assert_eq!((a.family, a.port, a.flowinfo, a.scope_id, a.ip[15]), (family::V6, 443, 5, 2, 1));
        let (b, n) = sockaddr_to(&a);
        assert_eq!((n, &b[..n]), (28, &v6[..]));
        assert_eq!(sockaddr_from(&v4[..15]), Err(WSAEFAULT));
        assert_eq!(sockaddr_from(&v6[..27]), Err(WSAEFAULT));
        assert_eq!(sockaddr_from(&[10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), Err(WSAEAFNOSUPPORT));
    }

    #[test]
    fn options() {
        let o = option(SOL_SOCKET, SO_LINGER, kind::STREAM).unwrap();
        let (b, n) = option_value_in(&o, kind::STREAM, &[1, 0, 7, 0]).unwrap();
        assert_eq!(&b[..n], &[1, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(option_value_out(&o, kind::STREAM, &b[..n], 4), Ok(([1, 0, 7, 0], 4)));
        let o = option(SOL_SOCKET, SO_DONTLINGER, kind::STREAM).unwrap();
        assert_eq!(option_value_out(&o, kind::STREAM, &[1, 0, 0, 0, 7, 0, 0, 0], 4), Ok(([0, 0, 0, 0], 4)));
        let o = option(SOL_SOCKET, SO_REUSEADDR, kind::STREAM).unwrap();
        assert_eq!(option_value_in(&o, kind::STREAM, &[1]).unwrap().0[..4], [1, 0, 0, 0]);
        // The time that a stream socket is connected (D1657), to read only.
        let o = option(SOL_SOCKET, SO_CONNECT_TIME, kind::STREAM).unwrap();
        assert!(o.get && !o.set && o.id == opt::CONNECT_TIME);
        assert_eq!(option_value_out(&o, kind::STREAM, &[255; 4], 4), Ok(([255; 4], 4)));
        let ttl = option(IPPROTO_IP, IP_TTL, kind::DGRAM).unwrap();
        assert_eq!(option_value_in(&ttl, kind::DGRAM, &[9]).unwrap().0[..4], [9, 0, 0, 0]);
        assert_eq!(option_value_in(&ttl, kind::DGRAM, &[]), Err(WSAEFAULT));
        for (level, name, stream, datagram) in [
            (SOL_SOCKET, 0x7777, WSAENOPROTOOPT, WSAEINVAL),
            (SOL_SOCKET, SO_RCVLOWAT, WSAENOPROTOOPT, WSAENOPROTOOPT),
            (IPPROTO_IP, 77, WSAENOPROTOOPT, WSAENOPROTOOPT),
            (IPPROTO_IP, IP_HDRINCL, WSAEINVAL, WSAEINVAL),
            (IPPROTO_TCP, 99, WSAENOPROTOOPT, WSAEINVAL),
            (IPPROTO_UDP, 99, WSAEINVAL, WSAEINVAL),
            (IPPROTO_IPV6, 77, WSAENOPROTOOPT, WSAENOPROTOOPT),
            (99, 1, WSAEINVAL, WSAEINVAL),
        ] {
            assert_eq!(option(level, name, kind::STREAM), Err(stream), "{level} {name:#x} of a stream");
            assert_eq!(option(level, name, kind::DGRAM), Err(datagram), "{level} {name:#x} of a datagram");
        }
        let error = option(SOL_SOCKET, SO_ERROR, kind::DGRAM).unwrap();
        assert_eq!(error.for_set(family::V4, kind::DGRAM), Ok(Reach::Nothing(0)));
    }

    /// `getsockopt` with 1 and 4 bytes of room and `setsockopt` with 0, 1 and 4
    /// bytes, on TCP, UDP, TCP over IPv6 and UDP over IPv6 sockets, as native run
    /// B5 has them: the length for a value, else the error, with `*` where
    /// `*optlen` stayed.
    #[test]
    fn options_as_on_windows() {
        const SOCKETS: [(u32, u32); 4] = [
            (family::V4, kind::STREAM),
            (family::V4, kind::DGRAM),
            (family::V6, kind::STREAM),
            (family::V6, kind::DGRAM),
        ];
        let sol = |name, got, set| (SOL_SOCKET, name, got, set);
        const OK: u32 = 0;
        const FAULT: u32 = WSAEFAULT;
        const INVALID: u32 = WSAEINVAL;
        const NO: u32 = WSAENOPROTOOPT;
        /// The option, then per socket the answers to `getsockopt`, and those to
        /// `setsockopt`.
        type Row = (i32, i32, [[&'static str; 2]; 4], [[u32; 3]; 4]);
        let all = |got: [&'static str; 2]| [got; 4];
        let streams = |got: [&'static str; 2]| [got, ["10042*"; 2], got, ["10042*"; 2]];
        let streams_set = |set: [u32; 3]| [set, [NO; 3], set, [NO; 3]];
        let datagrams = |got: [&'static str; 2]| [["10022"; 2], got, ["10022"; 2], got];
        let rows: [Row; 23] = [
            sol(SO_REUSEADDR, all(["1", "4"]), [[OK; 3]; 4]),
            sol(SO_KEEPALIVE, streams(["1", "1"]), streams_set([FAULT, OK, OK])),
            sol(
                SO_BROADCAST,
                [["10042*"; 2], ["1", "4"], ["10042*"; 2], ["1", "4"]],
                [[NO; 3], [OK; 3], [NO; 3], [OK; 3]],
            ),
            sol(SO_LINGER, streams(["10014*", "4"]), streams_set([FAULT, FAULT, OK])),
            sol(SO_DONTLINGER, streams(["1", "4"]), streams_set([OK; 3])),
            sol(SO_OOBINLINE, streams(["1", "4"]), streams_set([OK; 3])),
            sol(SO_DONTROUTE, all(["1", "1"]), [[FAULT, OK, OK]; 4]),
            sol(SO_SNDTIMEO, all(["10014*", "4"]), [[FAULT, FAULT, OK]; 4]),
            sol(SO_RCVTIMEO, all(["10014*", "4"]), [[FAULT, FAULT, OK]; 4]),
            sol(SO_TYPE, all(["10014*", "4"]), [[NO; 3], [INVALID; 3], [NO; 3], [INVALID; 3]]),
            sol(SO_ACCEPTCONN, streams(["1", "4"]), [[NO; 3]; 4]),
            (
                IPPROTO_TCP,
                TCP_NODELAY,
                [["1", "1"], ["10022"; 2], ["1", "1"], ["10022"; 2]],
                [[FAULT, OK, OK], [INVALID; 3], [FAULT, OK, OK], [INVALID; 3]],
            ),
            (IPPROTO_IP, IP_TOS, all(["1", "4"]), [[FAULT, OK, OK], [FAULT, OK, OK], [INVALID; 3], [INVALID; 3]]),
            (IPPROTO_IP, IP_TTL, all(["1", "4"]), [[FAULT, OK, OK], [FAULT, OK, OK], [INVALID; 3], [INVALID; 3]]),
            (
                IPPROTO_IP,
                IP_MULTICAST_TTL,
                datagrams(["1", "4"]),
                [[INVALID; 3], [FAULT, OK, OK], [INVALID; 3], [INVALID; 3]],
            ),
            (
                IPPROTO_IP,
                IP_MULTICAST_LOOP,
                datagrams(["1", "4"]),
                [[INVALID; 3], [FAULT, OK, OK], [INVALID; 3], [INVALID; 3]],
            ),
            // The value 1 is no interface: that is the host's to say.
            (
                IPPROTO_IP,
                IP_MULTICAST_IF,
                datagrams(["10014", "4"]),
                [[INVALID; 3], [FAULT, FAULT, OK], [INVALID; 3], [INVALID; 3]],
            ),
            (
                IPPROTO_IPV6,
                IPV6_V6ONLY,
                [["10014", "4"], ["1", "1"], ["10014", "4"], ["1", "1"]],
                [[FAULT, FAULT, OK], [FAULT, OK, OK], [FAULT, FAULT, OK], [FAULT, OK, OK]],
            ),
            (IPPROTO_IPV6, IPV6_UNICAST_HOPS, all(["1", "4"]), [[FAULT, OK, OK]; 4]),
            (
                IPPROTO_IPV6,
                IPV6_MULTICAST_HOPS,
                datagrams(["1", "4"]),
                [[INVALID; 3], [FAULT, OK, OK], [INVALID; 3], [FAULT, OK, OK]],
            ),
            (
                IPPROTO_IPV6,
                IPV6_MULTICAST_LOOP,
                datagrams(["1", "4"]),
                [[INVALID; 3], [FAULT, OK, OK], [INVALID; 3], [FAULT, OK, OK]],
            ),
            (IPPROTO_IPV6, 77, all(["10042"; 2]), [[NO; 3]; 4]),
            // Windows has 10014 for one of IPv6 on an IPv4 datagram socket too.
            (
                IPPROTO_IPV6,
                IPV6_ADD_MEMBERSHIP,
                all(["10042"; 2]),
                [[INVALID; 3], [INVALID; 3], [INVALID; 3], [FAULT; 3]],
            ),
        ];
        let get = |level, name, (fam, k), room| -> String {
            let refused = |n: NoValue| format!("{}{}", n.error, if n.no_length { "" } else { "*" });
            let o = match option(level, name, k) {
                Ok(o) => o,
                Err(e) => return refused(NoValue { error: e, no_length: true }),
            };
            let value = o.for_get(fam, k).and_then(|_| option_value_out(&o, k, &[0; 8], room));
            value.map_or_else(refused, |(_, n)| n.to_string())
        };
        let set = |level, name, (fam, k), size| {
            let r = option(level, name, k).and_then(|o| {
                o.for_set(fam, k)?;
                let size = if size == 0 && o.takes_no_length() { 1 } else { size };
                option_value_in(&o, k, &[1, 0, 0, 0][..size])
            });
            r.err().unwrap_or(OK)
        };
        for (level, name, got, taken) in rows {
            for (i, s) in SOCKETS.into_iter().enumerate() {
                let what = format!("level {level}, option {name}, socket {i}");
                assert_eq!([1, 4].map(|room| get(level, name, s, room)), got[i], "get, {what}");
                assert_eq!([0, 1, 4].map(|size| set(level, name, s, size)), taken[i], "set, {what}");
            }
        }
    }

    #[test]
    fn flags() {
        let recv = |f, datagram| recv_flags(f, || Ok::<_, u32>(datagram));
        let send = |f, to| send_flags(f, || Ok::<_, u32>(to));
        // Native run B4: each of these on a stream and on a datagram socket.
        let no = Err(WSAEOPNOTSUPP);
        for (f, streams, datagrams) in [
            (MSG_PARTIAL, Ok(0), Ok(0)),
            (MSG_PUSH_IMMEDIATE, Ok(0), Ok(0)),
            (MSG_PEEK, Ok(msg::PEEK), Ok(msg::PEEK)),
            (MSG_WAITALL, Ok(msg::WAITALL), no),
            (0x10000, no, no),
            (0x400, no, no),
        ] {
            assert_eq!((recv(f, false), recv(f, true)), (streams, datagrams), "recv {f:#x}");
        }
        // Native run B8: with an address and without one.
        assert_eq!((send(MSG_PARTIAL, false), send(MSG_PARTIAL, true)), (Ok(0), no));
        for f in [MSG_PUSH_IMMEDIATE, MSG_PEEK, MSG_WAITALL, 0x10000, 0x400] {
            assert_eq!((send(f, false), send(f, true)), (no, no), "send {f:#x}");
        }
        assert_eq!(recv(MSG_PEEK | MSG_WAITALL, false), Ok(msg::PEEK | msg::WAITALL));
        assert_eq!(send(MSG_OOB | MSG_DONTROUTE, false), Ok(msg::OOB | msg::DONTROUTE));
        // The socket is looked at only for a flag that needs it, and its own
        // error is the answer then.
        assert_eq!(recv_flags(MSG_PEEK, || Err(WSAENOTSOCK)), Ok(msg::PEEK));
        assert_eq!(send_flags(MSG_PARTIAL, || Err(WSAENOTSOCK)), Err(WSAENOTSOCK));
        assert_eq!(shutdown_how(3), Err(WSAEINVAL));
    }
}
