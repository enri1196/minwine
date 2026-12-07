//! Windows' socket constants and `sockaddr` layouts, translated to
//! [`nt_types::socket`]'s neutral records by explicit table (D738 item 8).

use crate::error::*;
use nt_types::socket::{Addr, family, kind, msg, opt, proto};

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
pub const SO_OOBINLINE: i32 = 0x100;
pub const SO_DONTLINGER: i32 = !SO_LINGER;
pub const SO_EXCLUSIVEADDRUSE: i32 = !SO_REUSEADDR;
pub const SO_SNDBUF: i32 = 0x1001;
pub const SO_RCVBUF: i32 = 0x1002;
pub const SO_SNDTIMEO: i32 = 0x1005;
pub const SO_RCVTIMEO: i32 = 0x1006;
pub const SO_ERROR: i32 = 0x1007;
pub const SO_TYPE: i32 = 0x1008;
/// `TCP_NODELAY`.
pub const TCP_NODELAY: i32 = 1;
/// `IP_*` (`ws2ipdef.h`).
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

/// `ioctlsocket` and `WSAIoctl` commands.
pub const FIONBIO: u32 = 0x8004_667E;
pub const FIONREAD: u32 = 0x4004_667F;
pub const SIOCATMARK: u32 = 0x4004_7307;
pub const SIO_GET_INTERFACE_LIST: u32 = 0x4004_747F;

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
/// `(family, kind, protocol)`; protocol 0 is the type's default.
pub fn socket_triple(af: i32, ty: i32, protocol: i32) -> Result<(u32, u32, u32), u32> {
    let f = match af {
        AF_INET => family::V4,
        AF_INET6 => family::V6,
        _ => return Err(WSAEAFNOSUPPORT),
    };
    let (k, default) = match ty {
        SOCK_STREAM => (kind::STREAM, proto::TCP),
        SOCK_DGRAM => (kind::DGRAM, proto::UDP),
        _ => return Err(WSAESOCKTNOSUPPORT),
    };
    let p = match protocol {
        0 => default,
        IPPROTO_TCP if k == kind::STREAM => proto::TCP,
        IPPROTO_UDP if k == kind::DGRAM => proto::UDP,
        IPPROTO_TCP | IPPROTO_UDP => return Err(WSAEPROTOTYPE),
        _ => return Err(WSAEPROTONOSUPPORT),
    };
    Ok((f, k, p))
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
    if bytes.len() < 2 {
        return Err(WSAEFAULT);
    }
    let af = i32::from(u16::from_le_bytes([bytes[0], bytes[1]]));
    match af {
        AF_INET => {
            if bytes.len() < SOCKADDR_IN_SIZE {
                return Err(WSAEFAULT);
            }
            Ok(Addr::v4([bytes[4], bytes[5], bytes[6], bytes[7]], u16::from_be_bytes([bytes[2], bytes[3]])))
        }
        AF_INET6 => {
            if bytes.len() < SOCKADDR_IN6_SIZE {
                return Err(WSAEFAULT);
            }
            let mut ip = [0u8; 16];
            ip.copy_from_slice(&bytes[8..24]);
            Ok(Addr::v6(
                ip,
                u16::from_be_bytes([bytes[2], bytes[3]]),
                u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
                u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
            ))
        }
        _ => Err(WSAEAFNOSUPPORT),
    }
}

/// A neutral address as a Windows `sockaddr`: the bytes (28, of which the
/// first `len` count) and `len`, 16 or 28; 0 for none.
pub fn sockaddr_to(a: &Addr) -> ([u8; SOCKADDR_IN6_SIZE], usize) {
    let mut b = [0u8; SOCKADDR_IN6_SIZE];
    match a.family {
        family::V4 => {
            b[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
            b[2..4].copy_from_slice(&a.port.to_be_bytes());
            b[4..8].copy_from_slice(&a.v4_ip());
            (b, SOCKADDR_IN_SIZE)
        }
        family::V6 => {
            b[0..2].copy_from_slice(&(AF_INET6 as u16).to_le_bytes());
            b[2..4].copy_from_slice(&a.port.to_be_bytes());
            b[4..8].copy_from_slice(&a.flowinfo.to_be_bytes());
            b[8..24].copy_from_slice(&a.ip);
            b[24..28].copy_from_slice(&a.scope_id.to_le_bytes());
            (b, SOCKADDR_IN6_SIZE)
        }
        _ => (b, 0),
    }
}

/// How an option's value is read and written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    /// A `BOOL` (any `optlen` of at least 1; below 4, the first byte).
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

/// Which family an option's level needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Any,
    V4,
    V6,
    Stream,
}

/// One socket option: its neutral id, value form, the family or type it
/// needs, and whether it may be set and read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opt {
    pub id: u32,
    pub value: Value,
    pub needs: Needs,
    pub set: bool,
    pub get: bool,
}

const fn o(id: u32, value: Value, needs: Needs, set: bool, get: bool) -> Opt {
    Opt { id, value, needs, set, get }
}

/// `(level, optname)` as a neutral option; any other is `WSAENOPROTOOPT`.
pub fn option(level: i32, name: i32) -> Result<Opt, u32> {
    use Needs::*;
    use Value::*;
    Ok(match (level, name) {
        (SOL_SOCKET, SO_REUSEADDR) => o(opt::REUSEADDR, Bool, Any, true, true),
        (SOL_SOCKET, SO_EXCLUSIVEADDRUSE) => o(opt::EXCLUSIVEADDRUSE, Bool, Any, true, true),
        (SOL_SOCKET, SO_KEEPALIVE) => o(opt::KEEPALIVE, Bool, Any, true, true),
        (SOL_SOCKET, SO_BROADCAST) => o(opt::BROADCAST, Bool, Any, true, true),
        (SOL_SOCKET, SO_LINGER) => o(opt::LINGER, Linger, Any, true, true),
        (SOL_SOCKET, SO_DONTLINGER) => o(opt::LINGER, DontLinger, Any, true, true),
        (SOL_SOCKET, SO_OOBINLINE) => o(opt::OOBINLINE, Bool, Any, true, true),
        (SOL_SOCKET, SO_DONTROUTE) => o(opt::DONTROUTE, Bool, Any, true, true),
        (SOL_SOCKET, SO_SNDBUF) => o(opt::SNDBUF, Int, Any, true, true),
        (SOL_SOCKET, SO_RCVBUF) => o(opt::RCVBUF, Int, Any, true, true),
        (SOL_SOCKET, SO_SNDTIMEO) => o(opt::SNDTIMEO, Int, Any, true, true),
        (SOL_SOCKET, SO_RCVTIMEO) => o(opt::RCVTIMEO, Int, Any, true, true),
        (SOL_SOCKET, SO_ERROR) => o(opt::ERROR, Int, Any, false, true),
        (SOL_SOCKET, SO_TYPE) => o(opt::TYPE, Int, Any, false, true),
        (SOL_SOCKET, SO_ACCEPTCONN) => o(opt::ACCEPTCONN, Bool, Any, false, true),
        (IPPROTO_TCP, TCP_NODELAY) => o(opt::TCP_NODELAY, Bool, Stream, true, true),
        (IPPROTO_IP, IP_TTL) => o(opt::IP_TTL, Int, V4, true, true),
        (IPPROTO_IP, IP_MULTICAST_TTL) => o(opt::IP_MULTICAST_TTL, Int, V4, true, true),
        (IPPROTO_IP, IP_MULTICAST_LOOP) => o(opt::IP_MULTICAST_LOOP, Bool, V4, true, true),
        (IPPROTO_IP, IP_MULTICAST_IF) => o(opt::IP_MULTICAST_IF, InAddr, V4, true, true),
        (IPPROTO_IP, IP_ADD_MEMBERSHIP) => o(opt::IP_ADD_MEMBERSHIP, MreqV4, V4, true, false),
        (IPPROTO_IP, IP_DROP_MEMBERSHIP) => o(opt::IP_DROP_MEMBERSHIP, MreqV4, V4, true, false),
        (IPPROTO_IPV6, IPV6_V6ONLY) => o(opt::IPV6_V6ONLY, Bool, V6, true, true),
        (IPPROTO_IPV6, IPV6_UNICAST_HOPS) => o(opt::IPV6_UNICAST_HOPS, Int, V6, true, true),
        (IPPROTO_IPV6, IPV6_MULTICAST_HOPS) => o(opt::IPV6_MULTICAST_HOPS, Int, V6, true, true),
        (IPPROTO_IPV6, IPV6_MULTICAST_LOOP) => o(opt::IPV6_MULTICAST_LOOP, Bool, V6, true, true),
        (IPPROTO_IPV6, IPV6_MULTICAST_IF) => o(opt::IPV6_MULTICAST_IF, Int, V6, true, true),
        (IPPROTO_IPV6, IPV6_ADD_MEMBERSHIP) => o(opt::IPV6_ADD_MEMBERSHIP, MreqV6, V6, true, false),
        (IPPROTO_IPV6, IPV6_DROP_MEMBERSHIP) => o(opt::IPV6_DROP_MEMBERSHIP, MreqV6, V6, true, false),
        _ => return Err(WSAENOPROTOOPT),
    })
}

/// Whether a socket of neutral `family` and `kind` may take `o`:
/// `WSAEINVAL` when the level is another family's (inferred, D738 item 8).
pub fn option_fits(o: &Opt, fam: u32, k: u32) -> Result<(), u32> {
    let ok = match o.needs {
        Needs::Any => true,
        Needs::V4 => fam == family::V4,
        Needs::V6 => fam == family::V6,
        Needs::Stream => k == kind::STREAM,
    };
    if ok { Ok(()) } else { Err(WSAEINVAL) }
}

/// The bytes [`nt_types::socket::op::SET_OPTION`] takes after the option
/// id, for `value` (the caller's `optlen` bytes); too short is
/// `WSAEFAULT`. Returned as a fixed buffer and its length.
pub fn option_value_in(o: &Opt, value: &[u8]) -> Result<([u8; 20], usize), u32> {
    let mut b = [0u8; 20];
    let int = |v: &[u8]| -> Result<i32, u32> {
        match v.len() {
            0 => Err(WSAEFAULT),
            1..=3 => Ok(i32::from(v[0])),
            _ => Ok(i32::from_le_bytes([v[0], v[1], v[2], v[3]])),
        }
    };
    let n = match o.value {
        Value::Bool => {
            b[..4].copy_from_slice(&i32::from(int(value)? != 0).to_le_bytes());
            4
        }
        Value::DontLinger => {
            // `l_onoff` is the inverse; `l_linger` is kept by the NT layer.
            b[..4].copy_from_slice(&u32::from(int(value)? == 0).to_le_bytes());
            b[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
            8
        }
        Value::Int => {
            if value.len() < 4 {
                return Err(WSAEFAULT);
            }
            b[..4].copy_from_slice(&value[..4]);
            4
        }
        Value::Linger => {
            if value.len() < 4 {
                return Err(WSAEFAULT);
            }
            let on = u16::from_le_bytes([value[0], value[1]]);
            let secs = u16::from_le_bytes([value[2], value[3]]);
            b[..4].copy_from_slice(&u32::from(on != 0).to_le_bytes());
            b[4..8].copy_from_slice(&u32::from(secs).to_le_bytes());
            8
        }
        Value::MreqV4 => {
            if value.len() < 8 {
                return Err(WSAEFAULT);
            }
            b[..8].copy_from_slice(&value[..8]);
            8
        }
        Value::MreqV6 => {
            if value.len() < 20 {
                return Err(WSAEFAULT);
            }
            b[..20].copy_from_slice(&value[..20]);
            20
        }
        Value::InAddr => {
            if value.len() < 4 {
                return Err(WSAEFAULT);
            }
            b[..4].copy_from_slice(&value[..4]);
            4
        }
    };
    Ok((b, n))
}

/// `getsockopt`'s answer for `o` from [`nt_types::socket::op::GET_OPTION`]'s
/// bytes: the Windows value and its length (4, or 4 for a `LINGER`).
/// `optlen` below that is `WSAEFAULT`.
pub fn option_value_out(o: &Opt, got: &[u8], optlen: usize) -> Result<([u8; 4], usize), u32> {
    let word = |at: usize| got.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or(WSAEINVAL);
    let out = match o.value {
        Value::Bool => u32::from(word(0)? != 0).to_le_bytes(),
        Value::Int | Value::InAddr => word(0)?.to_le_bytes(),
        Value::DontLinger => u32::from(word(0)? == 0).to_le_bytes(),
        Value::Linger => {
            let mut b = [0u8; 4];
            b[..2].copy_from_slice(&(u16::from(word(0)? != 0)).to_le_bytes());
            b[2..].copy_from_slice(&(word(4)?.min(u32::from(u16::MAX)) as u16).to_le_bytes());
            b
        }
        Value::MreqV4 | Value::MreqV6 => return Err(WSAENOPROTOOPT),
    };
    if optlen < 4 {
        return Err(WSAEFAULT);
    }
    Ok((out, 4))
}

/// `send`/`sendto` flags as neutral ones; others are `WSAEOPNOTSUPP`.
pub fn send_flags(f: i32) -> Result<u32, u32> {
    let mut n = 0;
    if f & !(MSG_OOB | MSG_DONTROUTE) != 0 {
        return Err(WSAEOPNOTSUPP);
    }
    if f & MSG_OOB != 0 {
        n |= msg::OOB;
    }
    if f & MSG_DONTROUTE != 0 {
        n |= msg::DONTROUTE;
    }
    Ok(n)
}

/// `recv`/`recvfrom` flags as neutral ones; others are `WSAEOPNOTSUPP`.
pub fn recv_flags(f: i32) -> Result<u32, u32> {
    let mut n = 0;
    if f & !(MSG_OOB | MSG_PEEK | MSG_WAITALL) != 0 {
        return Err(WSAEOPNOTSUPP);
    }
    if f & MSG_OOB != 0 {
        n |= msg::OOB;
    }
    if f & MSG_PEEK != 0 {
        n |= msg::PEEK;
    }
    if f & MSG_WAITALL != 0 {
        n |= msg::WAITALL;
    }
    Ok(n)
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

/// `getnameinfo`'s flags (`ws2def.h`).
pub const NI_NOFQDN: i32 = 1;
pub const NI_NUMERICHOST: i32 = 2;
pub const NI_NAMEREQD: i32 = 4;
pub const NI_NUMERICSERV: i32 = 8;
pub const NI_DGRAM: i32 = 0x10;

/// `getaddrinfo`'s hints as a neutral [`nt_types::socket::ResolveHeader`]'s
/// flags, family, kind and protocol (each 0 for "any"). A flag outside the
/// seven above is `WSAEINVAL` (`EAI_BADFLAGS`), a family other than
/// `AF_UNSPEC`, `AF_INET` and `AF_INET6` `WSAEAFNOSUPPORT`, a type other
/// than 0, `SOCK_STREAM` and `SOCK_DGRAM` `WSAESOCKTNOSUPPORT`, and a
/// protocol other than 0, TCP and UDP `WSAEPROTONOSUPPORT` (inferred).
pub fn hints(flags: i32, af: i32, ty: i32, protocol: i32) -> Result<(u32, u32, u32, u32), u32> {
    use nt_types::socket::ai;
    const FLAGS: [(i32, u32); 7] = [
        (AI_PASSIVE, ai::PASSIVE),
        (AI_CANONNAME, ai::CANONNAME),
        (AI_NUMERICHOST, ai::NUMERICHOST),
        (AI_NUMERICSERV, ai::NUMERICSERV),
        (AI_ALL, ai::ALL),
        (AI_ADDRCONFIG, ai::ADDRCONFIG),
        (AI_V4MAPPED, ai::V4MAPPED),
    ];
    if flags & !FLAGS.iter().fold(0, |m, (w, _)| m | w) != 0 {
        return Err(WSAEINVAL);
    }
    let f = FLAGS.iter().filter(|(w, _)| flags & w != 0).fold(0, |m, (_, n)| m | n);
    let k = match ty {
        0 => 0,
        SOCK_STREAM => kind::STREAM,
        SOCK_DGRAM => kind::DGRAM,
        _ => return Err(WSAESOCKTNOSUPPORT),
    };
    let p = match protocol {
        0 => 0,
        IPPROTO_TCP => proto::TCP,
        IPPROTO_UDP => proto::UDP,
        _ => return Err(WSAEPROTONOSUPPORT),
    };
    Ok((f, family_from(af)?, k, p))
}

/// `getnameinfo`'s flags as neutral ones; others are `WSAEINVAL`.
pub fn name_flags(flags: i32) -> Result<u32, u32> {
    use nt_types::socket::ni;
    const FLAGS: [(i32, u32); 5] = [
        (NI_NOFQDN, ni::NOFQDN),
        (NI_NUMERICHOST, ni::NUMERICHOST),
        (NI_NAMEREQD, ni::NAMEREQD),
        (NI_NUMERICSERV, ni::NUMERICSERV),
        (NI_DGRAM, ni::DGRAM),
    ];
    if flags & !FLAGS.iter().fold(0, |m, (w, _)| m | w) != 0 {
        return Err(WSAEINVAL);
    }
    Ok(FLAGS.iter().filter(|(w, _)| flags & w != 0).fold(0, |m, (_, n)| m | n))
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
    #[test]
    fn interface_flag_table() {
        use nt_types::socket::iff;
        assert_eq!(interface_flags(iff::UP | iff::LOOPBACK), IFF_UP | IFF_LOOPBACK);
        assert_eq!(interface_flags(iff::BROADCAST | iff::MULTICAST), 0x12);
    }

    #[test]
    fn addrinfo_hints() {
        use nt_types::socket::{ai, ni};
        assert_eq!(hints(0, AF_UNSPEC, 0, 0), Ok((0, family::UNSPEC, 0, 0)));
        assert_eq!(
            hints(AI_PASSIVE | AI_CANONNAME, AF_INET6, SOCK_DGRAM, IPPROTO_UDP),
            Ok((ai::PASSIVE | ai::CANONNAME, family::V6, kind::DGRAM, proto::UDP))
        );
        assert_eq!(hints(0x10, AF_INET, 0, 0), Err(WSAEINVAL));
        assert_eq!(hints(0, 17, 0, 0), Err(WSAEAFNOSUPPORT));
        assert_eq!(hints(0, AF_INET, SOCK_RAW, 0), Err(WSAESOCKTNOSUPPORT));
        assert_eq!(hints(0, AF_INET, 0, 1), Err(WSAEPROTONOSUPPORT));
        assert_eq!(name_flags(NI_NUMERICHOST | NI_NUMERICSERV), Ok(ni::NUMERICHOST | ni::NUMERICSERV));
        assert_eq!(name_flags(0x20), Err(WSAEINVAL));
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
        assert_eq!(socket_triple(AF_INET, SOCK_STREAM, 0), Ok((family::V4, kind::STREAM, proto::TCP)));
        assert_eq!(socket_triple(AF_INET6, SOCK_DGRAM, IPPROTO_UDP), Ok((family::V6, kind::DGRAM, proto::UDP)));
        assert_eq!(socket_triple(AF_INET, SOCK_STREAM, IPPROTO_UDP), Err(WSAEPROTOTYPE));
        assert_eq!(socket_triple(AF_INET, SOCK_RAW, 0), Err(WSAESOCKTNOSUPPORT));
        assert_eq!(socket_triple(AF_INET, SOCK_STREAM, 99), Err(WSAEPROTONOSUPPORT));
        assert_eq!(socket_triple(10, SOCK_STREAM, 0), Err(WSAEAFNOSUPPORT), "Linux's AF_INET6 is not Windows'");
        assert_eq!(socket_triple(AF_UNSPEC, SOCK_STREAM, 0), Err(WSAEAFNOSUPPORT));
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
        let o = option(SOL_SOCKET, SO_LINGER).unwrap();
        let (b, n) = option_value_in(&o, &[1, 0, 7, 0]).unwrap();
        assert_eq!(&b[..n], &[1, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(option_value_out(&o, &b[..n], 4), Ok(([1, 0, 7, 0], 4)));
        let o = option(SOL_SOCKET, SO_DONTLINGER).unwrap();
        assert_eq!(option_value_out(&o, &[1, 0, 0, 0, 7, 0, 0, 0], 4), Ok(([0, 0, 0, 0], 4)));
        let o = option(SOL_SOCKET, SO_REUSEADDR).unwrap();
        assert_eq!(option_value_in(&o, &[1]).unwrap().0[..4], [1, 0, 0, 0]);
        assert_eq!(option_value_in(&o, &[]), Err(WSAEFAULT));
        assert_eq!(option_value_out(&o, &[1, 0, 0, 0], 3), Err(WSAEFAULT));
        assert_eq!(option(IPPROTO_TCP, 2), Err(WSAENOPROTOOPT));
        let v6only = option(IPPROTO_IPV6, IPV6_V6ONLY).unwrap();
        assert_eq!(option_fits(&v6only, family::V4, kind::STREAM), Err(WSAEINVAL));
        assert_eq!(option_fits(&v6only, family::V6, kind::DGRAM), Ok(()));
        let nodelay = option(IPPROTO_TCP, TCP_NODELAY).unwrap();
        assert_eq!(option_fits(&nodelay, family::V4, kind::DGRAM), Err(WSAEINVAL));
        assert!(!option(SOL_SOCKET, SO_ERROR).unwrap().set);
    }

    #[test]
    fn flags() {
        assert_eq!(recv_flags(MSG_PEEK | MSG_WAITALL), Ok(msg::PEEK | msg::WAITALL));
        assert_eq!(recv_flags(0x20), Err(WSAEOPNOTSUPP));
        assert_eq!(send_flags(MSG_PEEK), Err(WSAEOPNOTSUPP));
        assert_eq!(shutdown_how(3), Err(WSAEINVAL));
    }
}
