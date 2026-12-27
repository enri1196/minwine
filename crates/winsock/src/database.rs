//! The protocol and service databases behind `getprotobyname`,
//! `getprotobynumber`, `getservbyname` and `getservbyport` (D1074).
//!
//! Windows reads `drivers\etc\protocol` and `drivers\etc\services`;
//! minwine's prefix has neither file, so the entries are compiled in. The
//! numbers are IANA's. Which entries and aliases a Windows installation
//! lists, and in what order, is inferred until a native run lists them. The names
//! of the ports below 200 are those that native runs B15 and B16 met; that the
//! four they added are of TCP is inferred.

use crate::error::{WSAHOST_NOT_FOUND, WSATYPE_NOT_FOUND};
use crate::proto::{SOCK_DGRAM, SOCK_STREAM};

/// The bytes of a `protoent` or `servent`, its alias list and its strings.
pub const ENTRY_SIZE: usize = 256;

/// One `protocol` line.
#[derive(Debug, PartialEq, Eq)]
pub struct Protocol {
    pub name: &'static str,
    pub number: i16,
    pub aliases: &'static [&'static str],
}

/// One `services` line; `port` is in host order.
#[derive(Debug, PartialEq, Eq)]
pub struct Service {
    pub name: &'static str,
    pub port: u16,
    pub proto: &'static str,
    pub aliases: &'static [&'static str],
}

const fn p(name: &'static str, number: i16, aliases: &'static [&'static str]) -> Protocol {
    Protocol { name, number, aliases }
}

const fn s(name: &'static str, port: u16, proto: &'static str, aliases: &'static [&'static str]) -> Service {
    Service { name, port, proto, aliases }
}

/// Whether `name` is the entry's name or one of its aliases, in any ASCII
/// case (inferred).
fn named(name: &[u8], entry: &str, aliases: &[&str]) -> bool {
    core::iter::once(&entry).chain(aliases).any(|n| n.as_bytes().eq_ignore_ascii_case(name))
}

/// `getprotobyname`'s entry.
pub fn protocol_by_name(name: &[u8]) -> Option<&'static Protocol> {
    PROTOCOLS.iter().find(|e| named(name, e.name, e.aliases))
}

/// `getprotobynumber`'s entry.
pub fn protocol_by_number(number: i32) -> Option<&'static Protocol> {
    PROTOCOLS.iter().find(|e| i32::from(e.number) == number)
}

/// Whether `e` is a service of `proto`; any is when `proto` is `None`
/// (Learn).
fn over(e: &Service, proto: Option<&[u8]>) -> bool {
    proto.is_none_or(|p| e.proto.as_bytes().eq_ignore_ascii_case(p))
}

/// `getservbyname`'s entry: the first of that name over `proto`.
pub fn service_by_name(name: &[u8], proto: Option<&[u8]>) -> Option<&'static Service> {
    SERVICES.iter().find(|e| over(e, proto) && named(name, e.name, e.aliases))
}

/// `getservbyport`'s entry: the first at `port` (host order) over `proto`.
pub fn service_by_port(port: u16, proto: Option<&[u8]>) -> Option<&'static Service> {
    SERVICES.iter().find(|e| over(e, proto) && e.port == port)
}

/// The port `getaddrinfo` takes `text` for, and the type of socket that goes with
/// it, for the hint `ty` (0 for any; native runs B9 and B10). A number is one as
/// `strtoul` reads it, cut to 16 bits, and nothing is port 0; a name is looked up
/// over the type's protocol, and gives a hint of 0 its type if it is a service of
/// one alone. With `numeric` (`AI_NUMERICSERV`) no name is looked up.
pub fn service(text: &[u8], ty: i32, numeric: bool) -> Result<(u16, i32), u32> {
    if let Some(port) = port_number(text) {
        return Ok((port, ty));
    }
    if numeric {
        return Err(WSAHOST_NOT_FOUND);
    }
    let over = |proto: &[u8]| service_by_name(text, Some(proto)).map(|e| e.port);
    let (tcp, udp) = (over(b"tcp"), over(b"udp"));
    let found = match (ty, tcp, udp) {
        (0, Some(port), None) => Some((port, SOCK_STREAM)),
        (0, None, Some(port)) => Some((port, SOCK_DGRAM)),
        (SOCK_STREAM, port, _) | (SOCK_DGRAM, _, port) => port.map(|port| (port, ty)),
        _ => tcp.or(udp).map(|port| (port, ty)),
    };
    found.ok_or(WSATYPE_NOT_FOUND)
}

fn port_number(text: &[u8]) -> Option<u16> {
    let start = text.iter().position(|c| !matches!(c, b' ' | 9..=13)).unwrap_or(0);
    let (minus, digits) = match &text[start..] {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        rest => (false, rest),
    };
    if digits.is_empty() && !text.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = digits.iter().try_fold(0u32, |n, c| n.checked_mul(10)?.checked_add(u32::from(c - b'0')));
    // `ULONG_MAX` for one too large, whatever its sign.
    Some(n.map_or(u32::MAX, |n| if minus { n.wrapping_neg() } else { n }) as u16)
}

pub static PROTOCOLS: &[Protocol] = &[
    p("ip", 0, &["IP"]),
    p("icmp", 1, &["ICMP"]),
    p("ggp", 3, &["GGP"]),
    p("tcp", 6, &["TCP"]),
    p("egp", 8, &["EGP"]),
    p("pup", 12, &["PUP"]),
    p("udp", 17, &["UDP"]),
    p("hmp", 20, &["HMP"]),
    p("xns-idp", 22, &["XNS-IDP"]),
    p("rdp", 27, &["RDP"]),
    p("ipv6", 41, &["IPv6"]),
    p("ipv6-route", 43, &["IPv6-Route"]),
    p("ipv6-frag", 44, &["IPv6-Frag"]),
    p("esp", 50, &["ESP"]),
    p("ah", 51, &["AH"]),
    p("ipv6-icmp", 58, &["IPv6-ICMP"]),
    p("ipv6-nonxt", 59, &["IPv6-NoNxt"]),
    p("ipv6-opts", 60, &["IPv6-Opts"]),
    p("rvd", 66, &["RVD"]),
];

pub static SERVICES: &[Service] = &[
    s("echo", 7, "tcp", &[]),
    s("echo", 7, "udp", &[]),
    s("discard", 9, "tcp", &["sink", "null"]),
    s("discard", 9, "udp", &["sink", "null"]),
    s("systat", 11, "tcp", &["users"]),
    s("systat", 11, "udp", &["users"]),
    s("daytime", 13, "tcp", &[]),
    s("daytime", 13, "udp", &[]),
    s("qotd", 17, "tcp", &["quote"]),
    s("qotd", 17, "udp", &["quote"]),
    s("chargen", 19, "tcp", &["ttytst", "source"]),
    s("chargen", 19, "udp", &["ttytst", "source"]),
    s("ftp-data", 20, "tcp", &[]),
    s("ftp", 21, "tcp", &[]),
    s("ssh", 22, "tcp", &[]),
    s("telnet", 23, "tcp", &[]),
    s("smtp", 25, "tcp", &["mail"]),
    s("time", 37, "tcp", &["timserver"]),
    s("time", 37, "udp", &["timserver"]),
    s("rlp", 39, "udp", &["resource"]),
    s("nameserver", 42, "tcp", &["name"]),
    s("nameserver", 42, "udp", &["name"]),
    s("nicname", 43, "tcp", &["whois"]),
    s("domain", 53, "tcp", &[]),
    s("domain", 53, "udp", &[]),
    s("bootps", 67, "udp", &["dhcps"]),
    s("bootpc", 68, "udp", &["dhcpc"]),
    s("tftp", 69, "udp", &[]),
    s("gopher", 70, "tcp", &[]),
    s("finger", 79, "tcp", &[]),
    s("http", 80, "tcp", &["www", "www-http"]),
    s("kerberos", 88, "tcp", &["krb5", "kerberos-sec"]),
    s("kerberos", 88, "udp", &["krb5", "kerberos-sec"]),
    s("hostname", 101, "tcp", &["hostnames"]),
    s("iso-tsap", 102, "tcp", &[]),
    s("rtelnet", 107, "tcp", &[]),
    s("pop2", 109, "tcp", &["postoffice"]),
    s("pop3", 110, "tcp", &[]),
    s("sunrpc", 111, "tcp", &["rpcbind", "portmap"]),
    s("sunrpc", 111, "udp", &["rpcbind", "portmap"]),
    s("auth", 113, "tcp", &["ident", "tap"]),
    s("uucp-path", 117, "tcp", &[]),
    s("sqlserv", 118, "tcp", &[]),
    s("nntp", 119, "tcp", &["usenet"]),
    s("ntp", 123, "udp", &[]),
    s("epmap", 135, "tcp", &["loc-srv"]),
    s("epmap", 135, "udp", &["loc-srv"]),
    s("netbios-ns", 137, "tcp", &["nbname"]),
    s("netbios-ns", 137, "udp", &["nbname"]),
    s("netbios-dgm", 138, "udp", &["nbdatagram"]),
    s("netbios-ssn", 139, "tcp", &["nbsession"]),
    s("imap", 143, "tcp", &["imap4"]),
    s("sql-net", 150, "tcp", &[]),
    s("sqlsrv", 156, "tcp", &[]),
    s("pcmail-srv", 158, "tcp", &[]),
    s("snmp", 161, "udp", &[]),
    s("snmptrap", 162, "udp", &["snmp-trap"]),
    s("print-srv", 170, "tcp", &[]),
    s("bgp", 179, "tcp", &[]),
    s("irc", 194, "tcp", &[]),
    s("ipx", 213, "udp", &[]),
    s("ldap", 389, "tcp", &[]),
    s("https", 443, "tcp", &["MCom"]),
    s("https", 443, "udp", &["MCom"]),
    s("microsoft-ds", 445, "tcp", &[]),
    s("microsoft-ds", 445, "udp", &[]),
    s("kpasswd", 464, "tcp", &[]),
    s("kpasswd", 464, "udp", &[]),
    s("isakmp", 500, "udp", &["ike"]),
    s("exec", 512, "tcp", &[]),
    s("biff", 512, "udp", &["comsat"]),
    s("login", 513, "tcp", &[]),
    s("who", 513, "udp", &["whod"]),
    s("cmd", 514, "tcp", &["shell"]),
    s("syslog", 514, "udp", &[]),
    s("printer", 515, "tcp", &["spooler"]),
    s("talk", 517, "udp", &[]),
    s("ntalk", 518, "udp", &[]),
    s("efs", 520, "tcp", &[]),
    s("router", 520, "udp", &["route", "routed"]),
    s("timed", 525, "udp", &["timeserver"]),
    s("tempo", 526, "tcp", &["newdate"]),
    s("courier", 530, "tcp", &["rpc"]),
    s("conference", 531, "tcp", &["chat"]),
    s("netnews", 532, "tcp", &["readnews"]),
    s("netwall", 533, "udp", &[]),
    s("uucp", 540, "tcp", &["uucpd"]),
    s("klogin", 543, "tcp", &[]),
    s("kshell", 544, "tcp", &["krcmd"]),
    s("new-rwho", 550, "udp", &["new-who"]),
    s("rtsp", 554, "tcp", &[]),
    s("rtsp", 554, "udp", &[]),
    s("remotefs", 556, "tcp", &["rfs", "rfs_server"]),
    s("nntps", 563, "tcp", &["snntp"]),
    s("nntps", 563, "udp", &["snntp"]),
    s("ldaps", 636, "tcp", &["sldap"]),
    s("kerberos-adm", 749, "tcp", &[]),
    s("kerberos-adm", 749, "udp", &[]),
    s("ftps-data", 989, "tcp", &[]),
    s("ftps", 990, "tcp", &[]),
    s("telnets", 992, "tcp", &[]),
    s("imaps", 993, "tcp", &[]),
    s("pop3s", 995, "tcp", &["spop3"]),
    s("ms-sql-s", 1433, "tcp", &[]),
    s("ms-sql-s", 1433, "udp", &[]),
    s("ms-sql-m", 1434, "tcp", &[]),
    s("ms-sql-m", 1434, "udp", &[]),
    s("wins", 1512, "tcp", &[]),
    s("wins", 1512, "udp", &[]),
    s("l2tp", 1701, "udp", &[]),
    s("pptp", 1723, "tcp", &[]),
    s("radius", 1812, "udp", &[]),
    s("radacct", 1813, "udp", &[]),
    s("ssdp", 1900, "udp", &[]),
    s("nfsd", 2049, "udp", &["nfs"]),
    s("ms-wbt-server", 3389, "tcp", &[]),
    s("ms-wbt-server", 3389, "udp", &[]),
    s("teredo", 3544, "udp", &[]),
    s("ws-discovery", 3702, "udp", &[]),
    s("ipsec-msft", 4500, "udp", &[]),
    s("llmnr", 5355, "udp", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Native runs B9 and B10.
    #[test]
    fn a_service_is_a_port_and_a_type() {
        const NONE: Result<(u16, i32), u32> = Err(WSATYPE_NOT_FOUND);
        let any = |text: &str| service(text.as_bytes(), 0, false);
        for (text, port) in
            [("", 0), ("80", 80), (" 80", 80), ("080", 80), ("+80", 80), ("0", 0), ("70000", 4464), ("-1", 65535)]
        {
            assert_eq!(any(text), Ok((port, 0)), "{text:?}");
            assert_eq!(service(text.as_bytes(), SOCK_STREAM, true), Ok((port, SOCK_STREAM)), "{text:?}");
        }
        for text in ["nosuchservice", "80 ", "0x50", "80x", " ", "+", "-", "8 0"] {
            assert_eq!(any(text), NONE, "{text:?}");
        }
        assert_eq!(any("99999999999"), Ok((65535, 0)));
        assert_eq!(service(b"http", SOCK_STREAM, true), Err(WSAHOST_NOT_FOUND));
        // A service of TCP, of UDP and of both, for each hint; 3 is `SOCK_RAW`.
        let each = |text: &str| [0, 1, 2, 3].map(|ty| service(text.as_bytes(), ty, false));
        assert_eq!(each("HTTP"), [Ok((80, 1)), Ok((80, 1)), NONE, Ok((80, 3))]);
        assert_eq!(each("tftp"), [Ok((69, 2)), NONE, Ok((69, 2)), Ok((69, 3))]);
        assert_eq!(each("domain"), [Ok((53, 0)), Ok((53, 1)), Ok((53, 2)), Ok((53, 3))]);
    }

    #[test]
    fn protocols_are_found_by_name_alias_and_number() {
        let tcp = protocol_by_name(b"tcp").unwrap();
        assert_eq!((tcp.name, tcp.number, tcp.aliases), ("tcp", 6, &["TCP"][..]));
        assert_eq!(protocol_by_name(b"TCP"), Some(tcp));
        assert_eq!(protocol_by_number(6), Some(tcp));
        assert_eq!(protocol_by_number(0).unwrap().name, "ip");
        for bad in [-1, 2, 256, 65542, i32::MAX] {
            assert_eq!(protocol_by_number(bad), None, "{bad}");
        }
        for bad in [&b""[..], b"tc", b"tcp ", b"6", b"\xff"] {
            assert_eq!(protocol_by_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn services_are_found_by_name_alias_and_port_over_a_protocol() {
        let http = service_by_name(b"http", Some(b"tcp")).unwrap();
        assert_eq!((http.name, http.port, http.proto), ("http", 80, "tcp"));
        assert_eq!(service_by_name(b"WWW", Some(b"TCP")), Some(http));
        assert_eq!(service_by_port(80, None), Some(http));
        assert_eq!(service_by_name(b"domain", Some(b"udp")).unwrap().proto, "udp");
        // No protocol: the first entry of the name.
        assert_eq!(service_by_name(b"domain", None).unwrap().proto, "tcp");
        assert_eq!(service_by_name(b"ntp", Some(b"tcp")), None);
        assert_eq!(service_by_name(b"http", Some(b"")), None);
        assert_eq!(service_by_name(b"", None), None);
        assert_eq!(service_by_port(0, None), None);
        // One port, two services.
        assert_eq!(service_by_port(514, Some(b"tcp")).unwrap().name, "cmd");
        assert_eq!(service_by_port(514, Some(b"udp")).unwrap().name, "syslog");
    }

    /// ws2_32 writes an entry, its pointers and its strings into
    /// [`ENTRY_SIZE`] bytes without a check of its own.
    #[test]
    fn every_entry_fits_its_buffer_and_is_reachable() {
        let size = |strings: &[&str], aliases: &[&str]| {
            32 + 8 * (aliases.len() + 1) + strings.iter().chain(aliases).map(|s| s.len() + 1).sum::<usize>()
        };
        for e in PROTOCOLS {
            assert!(size(&[e.name], e.aliases) <= ENTRY_SIZE, "{e:?}");
            assert_eq!(protocol_by_name(e.name.as_bytes()), Some(e));
            assert_eq!(protocol_by_number(e.number.into()), Some(e));
        }
        for e in SERVICES {
            assert!(size(&[e.name, e.proto], e.aliases) <= ENTRY_SIZE, "{e:?}");
            assert!(protocol_by_name(e.proto.as_bytes()).is_some());
            assert_eq!(service_by_name(e.name.as_bytes(), Some(e.proto.as_bytes())), Some(e));
            assert_eq!(service_by_port(e.port, Some(e.proto.as_bytes())), Some(e));
        }
    }
}
