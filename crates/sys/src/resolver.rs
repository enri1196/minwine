//! The host's resolver for ws2_32 (M9 Task 46, D749 item 10): glibc's
//! `getaddrinfo` and `getnameinfo`, `getifaddrs` for
//! `SIO_GET_INTERFACE_LIST`, and the node name. These calls may block on
//! the network: the NT layer makes them on a broker thread without its
//! lock. Flags and families come in as [`nt_types::socket`]'s neutral
//! values and are mapped to glibc's here. Errors are glibc's `EAI_*`
//! values, for `winsock::error::from_eai`.

use nt_types::socket::{Addr, ai, family, iff, kind, ni, proto};
use std::ffi::{CStr, CString};

/// What `getaddrinfo` found: the canonical name (first entry's) and each
/// `(family, kind, protocol, address)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    pub canonical: Option<String>,
    pub entries: Vec<(u32, u32, u32, Addr)>,
}

/// A `sockaddr` the host gave, as a neutral address (none for another
/// family or a NULL pointer).
fn read_sockaddr(p: *const libc::sockaddr) -> Addr {
    if p.is_null() {
        return Addr::default();
    }
    // SAFETY: glibc gives a valid `sockaddr` with at least its family; the
    // read is unaligned-safe.
    let fam = unsafe { std::ptr::read_unaligned(p.cast::<libc::sa_family_t>()) };
    match i32::from(fam) {
        libc::AF_INET => {
            // SAFETY: the family says it is a `sockaddr_in`.
            let s = unsafe { std::ptr::read_unaligned(p.cast::<libc::sockaddr_in>()) };
            Addr::v4(s.sin_addr.s_addr.to_ne_bytes(), u16::from_be(s.sin_port))
        }
        libc::AF_INET6 => {
            // SAFETY: the family says it is a `sockaddr_in6`.
            let s = unsafe { std::ptr::read_unaligned(p.cast::<libc::sockaddr_in6>()) };
            Addr::v6(s.sin6_addr.s6_addr, u16::from_be(s.sin6_port), u32::from_be(s.sin6_flowinfo), s.sin6_scope_id)
        }
        _ => Addr::default(),
    }
}

/// The neutral `getaddrinfo` flags as glibc's.
fn ai_flags(f: u32) -> i32 {
    let mut g = 0;
    for (n, h) in [
        (ai::PASSIVE, libc::AI_PASSIVE),
        (ai::CANONNAME, libc::AI_CANONNAME),
        (ai::NUMERICHOST, libc::AI_NUMERICHOST),
        (ai::NUMERICSERV, libc::AI_NUMERICSERV),
        (ai::ALL, libc::AI_ALL),
        (ai::ADDRCONFIG, libc::AI_ADDRCONFIG),
        (ai::V4MAPPED, libc::AI_V4MAPPED),
    ] {
        if f & n != 0 {
            g |= h;
        }
    }
    g
}

/// `getaddrinfo(node, service)` with neutral hints. Raw-socket entries
/// glibc lists for a hint of type 0 are left out: Windows' providers have
/// none (D749).
pub fn getaddrinfo(
    node: Option<&str>,
    service: Option<&str>,
    flags: u32,
    fam: u32,
    k: u32,
    protocol: u32,
) -> Result<Resolved, i32> {
    let node = node.map(CString::new).transpose().map_err(|_| libc::EAI_NONAME)?;
    let service = service.map(CString::new).transpose().map_err(|_| libc::EAI_SERVICE)?;
    let hints = libc::addrinfo {
        ai_flags: ai_flags(flags),
        ai_family: match fam {
            family::V4 => libc::AF_INET,
            family::V6 => libc::AF_INET6,
            _ => libc::AF_UNSPEC,
        },
        ai_socktype: match k {
            kind::STREAM => libc::SOCK_STREAM,
            kind::DGRAM => libc::SOCK_DGRAM,
            _ => 0,
        },
        ai_protocol: match protocol {
            proto::TCP => libc::IPPROTO_TCP,
            proto::UDP => libc::IPPROTO_UDP,
            _ => 0,
        },
        ai_addrlen: 0,
        ai_addr: std::ptr::null_mut(),
        ai_canonname: std::ptr::null_mut(),
        ai_next: std::ptr::null_mut(),
    };
    let mut res: *mut libc::addrinfo = std::ptr::null_mut();
    let np = node.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
    let sp = service.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
    // SAFETY: the strings are NUL-terminated and live for the call (or
    // NULL), `hints` is a valid `addrinfo`, and `res` receives a list that
    // is freed below.
    let r = unsafe { libc::getaddrinfo(np, sp, &hints, &mut res) };
    if r != 0 {
        return Err(r);
    }
    let mut out = Resolved::default();
    let mut p = res;
    while !p.is_null() {
        // SAFETY: `p` is a node of the list glibc returned, not yet freed.
        let a = unsafe { &*p };
        if out.canonical.is_none() && !a.ai_canonname.is_null() {
            // SAFETY: glibc's canonical name is a NUL-terminated string in
            // the list.
            let c = unsafe { CStr::from_ptr(a.ai_canonname) };
            out.canonical = Some(c.to_string_lossy().into_owned());
        }
        let k = match a.ai_socktype {
            libc::SOCK_STREAM => Some(kind::STREAM),
            libc::SOCK_DGRAM => Some(kind::DGRAM),
            _ => None,
        };
        let pr = match a.ai_protocol {
            libc::IPPROTO_TCP => proto::TCP,
            libc::IPPROTO_UDP => proto::UDP,
            _ => 0,
        };
        let addr = read_sockaddr(a.ai_addr);
        if let Some(k) = k
            && addr.family != family::UNSPEC
        {
            out.entries.push((addr.family, k, pr, addr));
        }
        p = a.ai_next;
    }
    // SAFETY: `res` is the list `getaddrinfo` returned, freed once.
    unsafe { libc::freeaddrinfo(res) };
    Ok(out)
}

/// `getnameinfo` for a neutral address and flags: the host and service
/// names.
pub fn getnameinfo(a: &Addr, flags: u32) -> Result<(String, String), i32> {
    let mut g = 0;
    for (n, h) in [
        (ni::NOFQDN, libc::NI_NOFQDN),
        (ni::NUMERICHOST, libc::NI_NUMERICHOST),
        (ni::NAMEREQD, libc::NI_NAMEREQD),
        (ni::NUMERICSERV, libc::NI_NUMERICSERV),
        (ni::DGRAM, libc::NI_DGRAM),
    ] {
        if flags & n != 0 {
            g |= h;
        }
    }
    let mut host = [0 as libc::c_char; 1025];
    let mut serv = [0 as libc::c_char; 32];
    let r = match a.family {
        family::V4 => {
            let s = libc::sockaddr_in {
                sin_family: libc::AF_INET as libc::sa_family_t,
                sin_port: a.port.to_be(),
                sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(a.v4_ip()) },
                sin_zero: [0; 8],
            };
            // SAFETY: `s` is a valid `sockaddr_in` of the length given, and
            // the buffers are writable for the lengths given.
            unsafe {
                libc::getnameinfo(
                    (&s as *const libc::sockaddr_in).cast(),
                    size_of::<libc::sockaddr_in>() as libc::socklen_t,
                    host.as_mut_ptr(),
                    host.len() as libc::socklen_t,
                    serv.as_mut_ptr(),
                    serv.len() as libc::socklen_t,
                    g,
                )
            }
        }
        family::V6 => {
            let s = libc::sockaddr_in6 {
                sin6_family: libc::AF_INET6 as libc::sa_family_t,
                sin6_port: a.port.to_be(),
                sin6_flowinfo: a.flowinfo.to_be(),
                sin6_addr: libc::in6_addr { s6_addr: a.ip },
                sin6_scope_id: a.scope_id,
            };
            // SAFETY: as above, for a `sockaddr_in6`.
            unsafe {
                libc::getnameinfo(
                    (&s as *const libc::sockaddr_in6).cast(),
                    size_of::<libc::sockaddr_in6>() as libc::socklen_t,
                    host.as_mut_ptr(),
                    host.len() as libc::socklen_t,
                    serv.as_mut_ptr(),
                    serv.len() as libc::socklen_t,
                    g,
                )
            }
        }
        _ => return Err(libc::EAI_FAMILY),
    };
    if r != 0 {
        return Err(r);
    }
    let text = |b: &[libc::c_char]| -> String {
        let bytes: Vec<u8> = b.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Ok((text(&host), text(&serv)))
}

/// The host's node name (`/proc/sys/kernel/hostname`), if it has one.
pub fn node_name() -> Option<String> {
    let s = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

/// One IPv4 interface address: [`iff`] flags, address, broadcast address
/// (0 when none) and netmask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interface {
    pub flags: u32,
    pub addr: [u8; 4],
    pub broadcast: [u8; 4],
    pub netmask: [u8; 4],
}

/// The host's IPv4 interface addresses (`getifaddrs`), in its order.
pub fn interfaces_v4() -> Result<Vec<Interface>, i32> {
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `ifap` receives a list that is freed below.
    let r = unsafe { libc::getifaddrs(&mut ifap) };
    if r != 0 {
        return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO));
    }
    let mut out = Vec::new();
    let mut p = ifap;
    while !p.is_null() {
        // SAFETY: `p` is a node of the list `getifaddrs` returned, not yet
        // freed.
        let i = unsafe { &*p };
        let a = read_sockaddr(i.ifa_addr);
        if a.family == family::V4 {
            let f = i.ifa_flags;
            let mut flags = 0;
            for (h, n) in [
                (libc::IFF_UP, iff::UP),
                (libc::IFF_BROADCAST, iff::BROADCAST),
                (libc::IFF_LOOPBACK, iff::LOOPBACK),
                (libc::IFF_POINTOPOINT, iff::POINTTOPOINT),
                (libc::IFF_MULTICAST, iff::MULTICAST),
            ] {
                if f & h as u32 != 0 {
                    flags |= n;
                }
            }
            let bcast = if f & libc::IFF_BROADCAST as u32 != 0 { read_sockaddr(i.ifa_ifu).v4_ip() } else { [0; 4] };
            out.push(Interface {
                flags,
                addr: a.v4_ip(),
                broadcast: bcast,
                netmask: read_sockaddr(i.ifa_netmask).v4_ip(),
            });
        }
        p = i.ifa_next;
    }
    // SAFETY: `ifap` is the list `getifaddrs` returned, freed once.
    unsafe { libc::freeifaddrs(ifap) };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_and_localhost() {
        let r = getaddrinfo(Some("127.0.0.1"), Some("80"), ai::NUMERICHOST, family::V4, kind::STREAM, 0).unwrap();
        assert_eq!(r.entries, vec![(family::V4, kind::STREAM, proto::TCP, Addr::v4([127, 0, 0, 1], 80))]);
        let r = getaddrinfo(Some("::1"), None, ai::NUMERICHOST, family::V6, kind::DGRAM, 0).unwrap();
        assert_eq!(r.entries[0].3.ip[15], 1);
        let r = getaddrinfo(Some("localhost"), None, 0, family::V4, kind::STREAM, 0).unwrap();
        assert!(r.entries.iter().any(|e| e.3.v4_ip() == [127, 0, 0, 1]));
        assert_eq!(getaddrinfo(Some("not an address"), None, ai::NUMERICHOST, 0, 0, 0).err(), Some(libc::EAI_NONAME));
        let (h, s) = getnameinfo(&Addr::v4([127, 0, 0, 1], 80), ni::NUMERICHOST | ni::NUMERICSERV).unwrap();
        assert_eq!((h.as_str(), s.as_str()), ("127.0.0.1", "80"));
        let list = interfaces_v4().unwrap();
        assert!(list.iter().any(|i| i.flags & iff::LOOPBACK != 0 && i.addr == [127, 0, 0, 1]));
    }
}
