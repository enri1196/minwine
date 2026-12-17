//! ntdsapi.dll's service principal names (M11, D956), no_std and without
//! allocation so the guest DLL and the host tests share it.
//!
//! An SPN is `class/host[:port][/service]`. [`make`] is `DsMakeSpn`'s
//! choice of parts (Learn's remarks, and the answers Windows gave in the
//! cases Wine's ntdsapi tests record: an instance name is the host and the
//! service name the last part, the referrer then ignored; an IP address
//! service name takes the referrer as the last part; any other service
//! name is the host with no last part). [`get_spn`] is `DsGetSpn`'s, per
//! its Learn page. The rules no run observed are D956's, inferred.

#![no_std]

/// `ERROR_SUCCESS`, `ERROR_INVALID_PARAMETER`, `ERROR_BUFFER_OVERFLOW`.
pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_BUFFER_OVERFLOW: u32 = 111;

/// The parts of one SPN.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spn<'a> {
    pub class: &'a [u8],
    pub host: &'a [u8],
    /// 0: no port part.
    pub port: u16,
    pub service: Option<&'a [u8]>,
}

/// The decimal digits of `v`, most significant first, and their count.
fn digits(v: u16) -> ([u8; 5], usize) {
    let mut d = [0u8; 5];
    let mut n = 0;
    let mut v = v;
    loop {
        d[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    d[..n].reverse();
    (d, n)
}

impl Spn<'_> {
    /// Its length in characters, without the NUL.
    pub fn len(&self) -> usize {
        let port = if self.port != 0 { 1 + digits(self.port).1 } else { 0 };
        self.class.len() + 1 + self.host.len() + port + self.service.map_or(0, |s| 1 + s.len())
    }

    /// Never empty: it has at least its `/`.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Write it and a NUL at the start of `out`, which holds at least
    /// [`len`](Self::len) + 1 bytes; the bytes written.
    pub fn write(&self, out: &mut [u8]) -> usize {
        let mut n = 0;
        self.parts(|b| {
            out[n..n + b.len()].copy_from_slice(b);
            n += b.len();
        });
        n
    }

    /// Hand its pieces, the NUL last, to `put` in order (for a caller that
    /// writes them to memory a slice cannot reach).
    pub fn parts(&self, mut put: impl FnMut(&[u8])) {
        put(self.class);
        put(b"/");
        put(self.host);
        if self.port != 0 {
            let (d, k) = digits(self.port);
            put(b":");
            put(&d[..k]);
        }
        if let Some(s) = self.service {
            put(b"/");
            put(s);
        }
        put(&[0]);
    }
}

/// Is `s` an IP address as `DsMakeSpn` takes one: an IPv4 dotted quad,
/// optionally with `:port`, or an IPv6 address, optionally with a numeric
/// `%scope`, optionally in brackets with `:port`. Windows took
/// `127.0.0.1:22` and an IPv6 address with `%2` as addresses and
/// `127.0.0.1garbage` as a name (Wine's ntdsapi tests); the rest of the
/// grammar is inferred (D956).
pub fn is_ip_address(s: &[u8]) -> bool {
    let port_ok = |p: &[u8]| !p.is_empty() && p.len() <= 5 && p.iter().all(u8::is_ascii_digit);
    // IPv4, with an optional port.
    let (v4, v4_port) = match s.iter().position(|&c| c == b':') {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    if winsock::text::pton4(v4).is_some() && v4_port.is_none_or(port_ok) {
        return true;
    }
    // IPv6: `[addr%scope]:port` or `addr%scope`.
    let (inner, port) = match s.strip_prefix(b"[") {
        Some(rest) => match rest.iter().position(|&c| c == b']') {
            Some(i) => {
                let after = &rest[i + 1..];
                let port = match after {
                    [] => None,
                    [b':', p @ ..] => Some(p),
                    _ => return false,
                };
                (&rest[..i], port)
            }
            None => return false,
        },
        None => (s, None),
    };
    if port.is_some_and(|p| !port_ok(p)) {
        return false;
    }
    let addr = match inner.iter().position(|&c| c == b'%') {
        Some(i) => {
            let scope = &inner[i + 1..];
            if scope.is_empty() || !scope.iter().all(u8::is_ascii_digit) {
                return false;
            }
            &inner[..i]
        }
        None => inner,
    };
    winsock::text::pton6(addr).is_some()
}

/// `DsMakeSpn`'s parts. The caller has refused a NULL class or service
/// name (`ERROR_INVALID_PARAMETER`).
pub fn make<'a>(
    class: &'a [u8],
    service_name: &'a [u8],
    instance: Option<&'a [u8]>,
    port: u16,
    referrer: Option<&'a [u8]>,
) -> Spn<'a> {
    match instance {
        Some(host) => Spn { class, host, port, service: Some(service_name) },
        None => {
            let service = referrer.filter(|_| is_ip_address(service_name));
            Spn { class, host: service_name, port, service }
        }
    }
}

/// `DsMakeSpn`'s answer for a buffer of `given` characters (`pszSpn`
/// NULL when `has_buffer` is false): `Ok` to write [`Spn::len`] + 1
/// characters, or `ERROR_BUFFER_OVERFLOW`; in both cases `*pcSpnLength`
/// receives `len + 1`. A NULL buffer is a size request whatever `given`
/// says (Learn: "may be NULL to request the final buffer size", inferred
/// for a nonzero length).
pub fn make_answer(spn: &Spn<'_>, has_buffer: bool, given: u32) -> (u32, u32) {
    let need = (spn.len() + 1) as u32;
    if !has_buffer || given < need { (ERROR_BUFFER_OVERFLOW, need) } else { (ERROR_SUCCESS, need) }
}

/// `DS_SPN_NAME_TYPE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceType {
    DnsHost,
    DnHost,
    NbHost,
    Domain,
    NbDomain,
    Service,
}

impl ServiceType {
    pub fn from_raw(v: u32) -> Option<Self> {
        Some(match v {
            0 => ServiceType::DnsHost,
            1 => ServiceType::DnHost,
            2 => ServiceType::NbHost,
            3 => ServiceType::Domain,
            4 => ServiceType::NbDomain,
            5 => ServiceType::Service,
            _ => return None,
        })
    }

    /// A host-based service: `class/host[:port]`, no service name.
    pub fn is_host(self) -> bool {
        matches!(self, ServiceType::DnsHost | ServiceType::DnHost | ServiceType::NbHost)
    }

    /// The default instance is the computer's NetBIOS name, not its fully
    /// qualified DNS name (Learn, `pInstanceNames`).
    pub fn wants_netbios(self) -> bool {
        matches!(self, ServiceType::NbHost | ServiceType::NbDomain)
    }
}

/// `DsGetSpn`'s argument checks: the type, and a service name exactly
/// when the type needs one (Learn: NULL for the host types, a domain or
/// service name for the others). `ERROR_INVALID_PARAMETER` otherwise,
/// and for a NULL class, count or array pointer, or instance array with a
/// nonzero count (inferred, D956).
pub fn get_spn_check(
    service_type: u32,
    has_class: bool,
    has_service_name: bool,
    instances: u16,
    has_instance_names: bool,
    has_outputs: bool,
) -> Result<ServiceType, u32> {
    let t = ServiceType::from_raw(service_type).ok_or(ERROR_INVALID_PARAMETER)?;
    if !has_class || !has_outputs || (instances != 0 && !has_instance_names) || t.is_host() == has_service_name {
        return Err(ERROR_INVALID_PARAMETER);
    }
    Ok(t)
}

/// One of `DsGetSpn`'s SPNs: on `host` (an instance name, or the local
/// computer's name for a count of 0), with `port`.
pub fn get_spn<'a>(
    t: ServiceType,
    class: &'a [u8],
    service_name: Option<&'a [u8]>,
    host: &'a [u8],
    port: u16,
) -> Spn<'a> {
    Spn { class, host, port, service: if t.is_host() { None } else { service_name } }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    fn text(s: &Spn<'_>) -> std::string::String {
        let mut b = vec![0xAAu8; s.len() + 1];
        let n = s.write(&mut b);
        assert_eq!(n, s.len() + 1);
        assert_eq!(b[n - 1], 0, "NUL-terminated");
        std::string::String::from_utf8(b[..n - 1].to_vec()).unwrap()
    }

    /// The cases Windows answered in Wine's ntdsapi tests: the SPN and the
    /// length with its NUL.
    #[test]
    fn dsmakespn_matches_the_recorded_windows_answers() {
        let v6 = b"fe80:0000:0000:0000:0000:0000:0000:0001%2";
        /// Service name, instance, port, referrer, the SPN.
        type Case<'a> = (&'a [u8], Option<&'a [u8]>, u16, Option<&'a [u8]>, &'a str);
        let cases: [Case<'_>; 9] = [
            (b"host", None, 0, None, "class/host"),
            (b"host", Some(b"instance"), 0, None, "class/instance/host"),
            (b"host", Some(b"instance"), 555, None, "class/instance:555/host"),
            (b"host", Some(b"instance"), 555, Some(b"referrer"), "class/instance:555/host"),
            (b"host", None, 555, Some(b"referrer"), "class/host:555"),
            (b"127.0.0.1", None, 555, Some(b"referrer"), "class/127.0.0.1:555/referrer"),
            (b"127.0.0.1:22", None, 555, Some(b"referrer"), "class/127.0.0.1:22:555/referrer"),
            (b"127.0.0.1garbage", None, 555, Some(b"referrer"), "class/127.0.0.1garbage:555"),
            (v6, None, 555, Some(b"referrer"), ""),
        ];
        for (name, instance, port, referrer, want) in cases {
            let s = make(b"class", name, instance, port, referrer);
            if want.is_empty() {
                let t = text(&s);
                assert!(t.ends_with(":555/referrer"), "{t}");
                assert_eq!(s.len() + 1, 61, "the IPv6 case's recorded length");
                continue;
            }
            assert_eq!(text(&s), want);
            assert_eq!(s.len() + 1, want.len() + 1);
        }
        assert_eq!(make(b"class", b"host", None, 0, None).len() + 1, 11);
        assert_eq!(make(b"class", b"host", Some(b"instance"), 555, None).len() + 1, 24);
    }

    #[test]
    fn the_size_protocol_reports_the_length_with_its_nul() {
        let s = make(b"class", b"host", None, 0, None);
        assert_eq!(make_answer(&s, false, 0), (ERROR_BUFFER_OVERFLOW, 11));
        assert_eq!(make_answer(&s, true, 10), (ERROR_BUFFER_OVERFLOW, 11));
        assert_eq!(make_answer(&s, true, 11), (ERROR_SUCCESS, 11));
        assert_eq!(make_answer(&s, true, 260), (ERROR_SUCCESS, 11));
        assert_eq!(make_answer(&s, false, 260), (ERROR_BUFFER_OVERFLOW, 11), "NULL is a size request");
    }

    #[test]
    fn ports_print_in_decimal() {
        for (p, t) in [(1u16, "c/h:1"), (65535, "c/h:65535"), (80, "c/h:80"), (10000, "c/h:10000")] {
            assert_eq!(text(&Spn { class: b"c", host: b"h", port: p, service: None }), t);
        }
    }

    #[test]
    fn ip_addresses() {
        for a in [&b"10.0.0.1"[..], b"10.0.0.1:80", b"::1", b"fe80::1%12", b"[::1]", b"[::1]:443", b"::ffff:1.2.3.4"] {
            assert!(is_ip_address(a), "{:?}", std::str::from_utf8(a));
        }
        for a in [
            &b"host"[..],
            b"10.0.0",
            b"10.0.0.1garbage",
            b"10.0.0.1:",
            b"[::1",
            b"[::1]x",
            b"fe80::1%",
            b"::1%a",
            b"1.2.3.4:99999x",
            b"",
        ] {
            assert!(!is_ip_address(a), "{:?}", std::str::from_utf8(a));
        }
    }

    #[test]
    fn dsgetspn_checks_and_parts() {
        // PsPcSdk.dll's call: DS_SPN_NB_HOST, "Host", no service name, no instances.
        let t = get_spn_check(2, true, false, 0, false, true).unwrap();
        assert!(t.wants_netbios());
        assert_eq!(text(&get_spn(t, b"Host", None, b"MINWINE", 0)), "Host/MINWINE");
        assert_eq!(
            get_spn_check(0, true, true, 0, false, true),
            Err(ERROR_INVALID_PARAMETER),
            "a host type takes no name"
        );
        assert_eq!(
            get_spn_check(3, true, false, 0, false, true),
            Err(ERROR_INVALID_PARAMETER),
            "a domain type needs one"
        );
        assert_eq!(get_spn_check(6, true, false, 0, false, true), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(get_spn_check(0, false, false, 0, false, true), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(get_spn_check(0, true, false, 0, false, false), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(get_spn_check(0, true, false, 2, false, true), Err(ERROR_INVALID_PARAMETER));
        let d = get_spn_check(3, true, true, 2, true, true).unwrap();
        assert!(!d.wants_netbios());
        assert_eq!(
            text(&get_spn(d, b"ldap", Some(b"example.com"), b"dc1.example.com", 389)),
            "ldap/dc1.example.com:389/example.com"
        );
        let s = get_spn_check(5, true, true, 0, false, true).unwrap();
        assert_eq!(text(&get_spn(s, b"svc", Some(b"CN=x"), b"host.example.com", 0)), "svc/host.example.com/CN=x");
    }
}
