//! Address text: `inet_addr`, `inet_ntoa`, `inet_pton` and `inet_ntop`
//! (D749), and `WSAAddressToString`'s and `WSAStringToAddress`'s forms with
//! a scope and a port (D1075). No allocation: answers are written into the
//! caller's buffers.

use nt_types::socket::{Addr, family};

use crate::prefix;

/// `INADDR_NONE`.
pub const INADDR_NONE: u32 = 0xFFFF_FFFF;

/// One part of a BSD address: decimal, `0x` hex or leading-`0` octal.
fn bsd_part(s: &[u8]) -> Option<u64> {
    let (digits, radix) = if s.len() > 1 && s[0] == b'0' && (s[1] == b'x' || s[1] == b'X') {
        (&s[2..], 16)
    } else if s.len() > 1 && s[0] == b'0' {
        (&s[1..], 8)
    } else {
        (s, 10)
    };
    if digits.is_empty() && radix != 16 {
        return None;
    }
    let mut v: u64 = 0;
    for &c in digits {
        let d = (c as char).to_digit(radix)?;
        v = v.checked_mul(u64::from(radix))?.checked_add(u64::from(d))?;
        if v > 0xFFFF_FFFF {
            return None;
        }
    }
    Some(v)
}

/// `inet_addr`: the BSD forms `a.b.c.d`, `a.b.c`, `a.b` and `a`, each part
/// decimal, hex or octal, as the `IN_ADDR` value (network order in memory,
/// so `u32::from_le_bytes([a, b, c, d])`). The text ends at its end or at
/// a space, tab or newline (inferred). Anything else, the empty string
/// included, is `INADDR_NONE`; a single space is 0 (native run B15).
pub fn inet_addr(s: &[u8]) -> u32 {
    if s == b" " {
        return 0;
    }
    let end = s.iter().position(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r')).unwrap_or(s.len());
    let s = &s[..end];
    if s.is_empty() {
        return INADDR_NONE;
    }
    let mut parts = [0u64; 4];
    let mut n = 0;
    for p in s.split(|&c| c == b'.') {
        if n == 4 {
            return INADDR_NONE;
        }
        let Some(v) = bsd_part(p) else { return INADDR_NONE };
        parts[n] = v;
        n += 1;
    }
    let host: u64 = match n {
        1 => parts[0],
        2 if parts[0] <= 0xFF && parts[1] <= 0xFF_FFFF => (parts[0] << 24) | parts[1],
        3 if parts[0] <= 0xFF && parts[1] <= 0xFF && parts[2] <= 0xFFFF => {
            (parts[0] << 24) | (parts[1] << 16) | parts[2]
        }
        4 if parts.iter().all(|&p| p <= 0xFF) => (parts[0] << 24) | (parts[1] << 16) | (parts[2] << 8) | parts[3],
        _ => return INADDR_NONE,
    };
    // The bytes in network order, read as the little-endian value in memory.
    u32::from_le_bytes((host as u32).to_be_bytes())
}

/// A small writer over a byte buffer.
struct W<'a> {
    b: &'a mut [u8],
    n: usize,
    ok: bool,
}

impl W<'_> {
    fn byte(&mut self, c: u8) {
        if self.n < self.b.len() {
            self.b[self.n] = c;
            self.n += 1;
        } else {
            self.ok = false;
        }
    }

    fn dec(&mut self, v: u8) {
        if v >= 100 {
            self.byte(b'0' + v / 100);
        }
        if v >= 10 {
            self.byte(b'0' + (v / 10) % 10);
        }
        self.byte(b'0' + v % 10);
    }

    fn dec32(&mut self, v: u32) {
        let mut div = 1_000_000_000;
        while div > 1 && v / div == 0 {
            div /= 10;
        }
        while div > 0 {
            self.byte(b'0' + (v / div % 10) as u8);
            div /= 10;
        }
    }

    fn hex(&mut self, v: u16) {
        let mut started = false;
        for shift in [12, 8, 4, 0] {
            let d = ((v >> shift) & 0xF) as u8;
            if d != 0 || started || shift == 0 {
                started = true;
                self.byte(if d < 10 { b'0' + d } else { b'a' + d - 10 });
            }
        }
    }
}

/// `a.b.c.d` into `out` with its NUL; returns the length without the NUL,
/// or `None` when `out` is too small. 16 bytes always suffice.
pub fn ntop4(ip: [u8; 4], out: &mut [u8]) -> Option<usize> {
    let mut w = W { b: out, n: 0, ok: true };
    for (i, &p) in ip.iter().enumerate() {
        if i > 0 {
            w.byte(b'.');
        }
        w.dec(p);
    }
    let n = w.n;
    w.byte(0);
    w.ok.then_some(n)
}

/// IPv6 text into `out` with its NUL; returns the length without the NUL,
/// or `None` when `out` is too small (46 bytes always suffice). Lowercase
/// hex, the longest run of two or more zero groups (the first, on a tie)
/// as `::`. The last 32 bits are a dotted quad in an IPv4-compatible, an
/// IPv4-mapped and an ISATAP address (Learn, `RtlIpv6AddressToString`), the
/// first two only when group 7 is not zero (Wine), and in an IPv4-translated
/// one (RFC 2765's `::ffff:0:a.b.c.d`; Wine).
pub fn ntop6(ip: [u8; 16], out: &mut [u8]) -> Option<usize> {
    let mut g = [0u16; 8];
    for (i, w) in g.iter_mut().enumerate() {
        *w = u16::from_be_bytes([ip[2 * i], ip[2 * i + 1]]);
    }
    let mut w = W { b: out, n: 0, ok: true };
    let embedded = matches!(g[..6], [0, 0, 0, 0, 0, 0 | 0xFFFF] | [0, 0, 0, 0, 0xFFFF, 0]) && g[6] != 0;
    let isatap = g[4] & !0x200 == 0 && g[5] == 0x5EFE;
    // The groups written as groups.
    let n = if embedded || isatap { 6 } else { 8 };
    // The longest zero run of length >= 2.
    let (mut best, mut best_len, mut i) = (8usize, 0usize, 0usize);
    while i < n {
        if g[i] == 0 {
            let start = i;
            while i < n && g[i] == 0 {
                i += 1;
            }
            if i - start > best_len && i - start >= 2 {
                best = start;
                best_len = i - start;
            }
        } else {
            i += 1;
        }
    }
    let mut i = 0;
    while i < n {
        if i == best {
            w.byte(b':');
            w.byte(b':');
            i += best_len;
            continue;
        }
        if i > 0 && i != best + best_len {
            w.byte(b':');
        }
        w.hex(g[i]);
        i += 1;
    }
    if n == 6 {
        for (i, &p) in ip[12..].iter().enumerate() {
            if i > 0 || best + best_len != 6 {
                w.byte(if i > 0 { b'.' } else { b':' });
            }
            w.dec(p);
        }
    }
    let n = w.n;
    w.byte(0);
    w.ok.then_some(n)
}

/// `inet_pton(AF_INET)`: exactly four decimal parts of 0 to 255, no
/// leading zeros, nothing after ([`prefix::v4`]'s strict form).
pub fn pton4(s: &[u8]) -> Option<[u8; 4]> {
    whole(s, prefix::v4(&prefix::text(s), 0, true))
}

/// `inet_pton(AF_INET6)`: up to eight groups of one to four hex digits,
/// one `::`, and an IPv4 dotted quad as the last 32 bits. No scope.
pub fn pton6(s: &[u8]) -> Option<[u8; 16]> {
    whole(s, prefix::v6(&prefix::text(s), 0))
}

/// An address that is all of `s`.
fn whole<T>(s: &[u8], parsed: prefix::Parsed<T>) -> Option<T> {
    parsed.ok().filter(|&(_, end)| end == s.len()).map(|(ip, _)| ip)
}

/// What the calls that read an address store of it, also when the text turns out
/// to be none (native run B15; D1400 for ntdll's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stored {
    ip: [u8; 16],
    len: usize,
    /// All of the text was the address.
    pub whole: bool,
}

impl Stored {
    pub fn bytes(&self) -> &[u8] {
        &self.ip[..self.len]
    }

    /// `inet_pton`'s address of neutral family `fam` in `s`.
    pub fn of(s: &[u8], fam: u32) -> Stored {
        let at = prefix::text(s);
        let mut ip = [0; 16];
        match fam {
            family::V4 => prefix::v4(&at, 0, true).map_or_else(
                |_| Stored::default(),
                |(four, end)| {
                    ip[..4].copy_from_slice(&four);
                    Stored { ip, len: 4, whole: end == s.len() }
                },
            ),
            _ => {
                let six = prefix::v6_stored(&at, 0);
                Stored { ip: six.ip, len: six.stored, whole: six.end == Ok(s.len()) }
            }
        }
    }
}

/// The bytes of the longest [`sockaddr_text`]: `[`, 45 of IPv6 text, `%`
/// and a scope of 10 digits, `]:`, a port of 5 digits, and the NUL.
pub const SOCKADDR_TEXT: usize = 65;

/// `WSAAddressToString`'s text of `a` with its NUL, and its length without
/// it: `a.b.c.d` or `a.b.c.d:port`; `v6%scope` or `[v6%scope]:port`. A port
/// or scope of 0 is left out. `None` for another family.
pub fn sockaddr_text(a: &Addr) -> Option<([u8; SOCKADDR_TEXT], usize)> {
    let mut out = [0u8; SOCKADDR_TEXT];
    let bracket = a.family == family::V6 && a.port != 0;
    let at = usize::from(bracket);
    let n = match a.family {
        family::V4 => ntop4(a.v4_ip(), &mut out)?,
        family::V6 => ntop6(a.ip, &mut out[at..])?,
        _ => return None,
    };
    let mut w = W { b: &mut out, n: at + n, ok: true };
    if a.family == family::V6 && a.scope_id != 0 {
        w.byte(b'%');
        w.dec32(a.scope_id);
    }
    if bracket {
        w.b[0] = b'[';
        w.byte(b']');
    }
    if a.port != 0 {
        w.byte(b':');
        w.dec32(a.port.into());
    }
    let n = w.n;
    w.byte(0);
    w.ok.then_some((out, n))
}

/// A host that is given as a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumericHost<'a> {
    /// The text, without the brackets that an IPv6 address may have.
    pub text: &'a [u8],
    pub addr: Addr,
    /// An IPv4 address in one of the forms that only [`inet_addr`] knows, `127.1`
    /// or `0x7f000001`: a number for `AI_NUMERICHOST`, and no host at all
    /// without it (native runs B10 and B15).
    pub loose: bool,
}

/// `s` as `getaddrinfo` takes a numeric address; `None` for a name (native run
/// B10).
pub fn numeric_host(s: &[u8]) -> Option<NumericHost<'_>> {
    if let Some(ip) = pton4(s) {
        return Some(NumericHost { text: s, addr: Addr::v4(ip, 0), loose: false });
    }
    if let Some((ip, _)) = prefix::v4(&prefix::text(s), 0, false).ok().filter(|&(_, end)| end == s.len()) {
        return Some(NumericHost { text: s, addr: Addr::v4(ip, 0), loose: true });
    }
    let bare = s.strip_prefix(b"[").and_then(|s| s.strip_suffix(b"]")).unwrap_or(s);
    if bare.starts_with(b"[") {
        return None;
    }
    Some(NumericHost { text: bare, addr: sockaddr_parse(bare, family::V6)?, loose: false })
}

/// `WSAStringToAddress`'s address of neutral family `fam` in `s`: the forms
/// of [`sockaddr_text`], and `[v6]` without a port. An IPv4 address may have any
/// of [`inet_addr`]'s forms (native run B15).
pub fn sockaddr_parse(s: &[u8], fam: u32) -> Option<Addr> {
    let at = prefix::text(s);
    match fam {
        family::V4 => {
            let (ip, port) = prefix::v4_port(&at, false)?;
            Some(Addr::v4(ip, port?))
        }
        family::V6 => {
            let (six, rest) = prefix::v6_scope_port(&at);
            let (scope, port) = rest?;
            Some(Addr::v6(six.ip, port, 0, scope))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::String;

    fn addr(s: &str) -> [u8; 4] {
        inet_addr(s.as_bytes()).to_le_bytes()
    }

    #[test]
    fn inet_addr_bsd_forms() {
        assert_eq!(addr("127.0.0.1"), [127, 0, 0, 1]);
        assert_eq!(addr("10.1"), [10, 0, 0, 1]);
        assert_eq!(addr("10.1.2"), [10, 1, 0, 2]);
        assert_eq!(addr("0x7f.1"), [127, 0, 0, 1]);
        assert_eq!(addr("0177.0.0.01"), [127, 0, 0, 1]);
        assert_eq!(addr("3232235777"), [192, 168, 1, 1]);
        assert_eq!(addr("1.2.3.4 trailing"), [1, 2, 3, 4]);
        assert_eq!(inet_addr(b""), INADDR_NONE);
        assert_eq!(inet_addr(b" "), 0);
        assert_eq!(inet_addr(b"1.2.3.256"), INADDR_NONE);
        assert_eq!(inet_addr(b"1.2.3.4.5"), INADDR_NONE);
        assert_eq!(inet_addr(b"1..3.4"), INADDR_NONE);
        assert_eq!(inet_addr(b"08.1.1.1"), INADDR_NONE, "8 is not an octal digit");
        assert_eq!(inet_addr(b"localhost"), INADDR_NONE);
    }

    fn s4(ip: [u8; 4]) -> String {
        let mut b = [0u8; 16];
        let n = ntop4(ip, &mut b).unwrap();
        assert_eq!(b[n], 0);
        String::from_utf8(b[..n].to_vec()).unwrap()
    }

    fn s6(t: &str) -> String {
        let ip = pton6(t.as_bytes()).unwrap_or_else(|| panic!("{t} parses"));
        let mut b = [0u8; 46];
        let n = ntop6(ip, &mut b).unwrap();
        String::from_utf8(b[..n].to_vec()).unwrap()
    }

    fn full(a: &Addr) -> String {
        let (b, n) = sockaddr_text(a).unwrap();
        assert_eq!(b[n], 0);
        String::from_utf8(b[..n].to_vec()).unwrap()
    }

    #[test]
    fn numbers_and_names_of_hosts() {
        let here = Addr::v4([127, 0, 0, 1], 0);
        for (s, addr, loose) in [
            ("127.0.0.1", here, false),
            ("127.1", here, true),
            ("0x7f000001", here, true),
            ("2130706433", here, true),
            ("0177.0.0.1", here, true),
            ("255.255.255.255", Addr::v4([255; 4], 0), false),
            ("::1", sockaddr_parse(b"::1", family::V6).unwrap(), false),
            ("::1%1", sockaddr_parse(b"::1%1", family::V6).unwrap(), false),
        ] {
            assert_eq!(numeric_host(s.as_bytes()), Some(NumericHost { text: s.as_bytes(), addr, loose }), "{s}");
        }
        assert_eq!(numeric_host(b"[::1]"), numeric_host(b"::1"));
        for s in [
            "",
            "localhost",
            "127.0.0.1 ",
            " 127.0.0.1",
            "[127.0.0.1]",
            "[::1]:80",
            "[[::1]]",
            "[::1",
            "::1]",
            "beef",
            "1.2.3.4.5",
        ] {
            assert_eq!(numeric_host(s.as_bytes()), None, "{s}");
        }
    }

    #[test]
    fn socket_addresses_round_trip_with_scope_and_port() {
        let six = |t: &str, port, scope| Addr::v6(pton6(t.as_bytes()).unwrap(), port, 0, scope);
        let longest = "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff";
        for (a, text) in [
            (Addr::v4([10, 0, 100, 7], 0), "10.0.100.7"),
            (Addr::v4([255, 255, 255, 255], 65535), "255.255.255.255:65535"),
            (six("::1", 0, 0), "::1"),
            (six("::1", 80, 0), "[::1]:80"),
            (six("fe80::1", 0, 12), "fe80::1%12"),
            (six("fe80::1", 443, 10), "[fe80::1%10]:443"),
            (six(longest, 65535, u32::MAX), "[ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff%4294967295]:65535"),
            (six("::ffff:255.255.255.255", 65535, u32::MAX), "[::ffff:255.255.255.255%4294967295]:65535"),
        ] {
            assert_eq!(full(&a), text);
            assert_eq!(sockaddr_parse(text.as_bytes(), a.family), Some(a), "{text}");
        }
        assert_eq!(sockaddr_text(&Addr { family: family::UNSPEC, ..Addr::v4([0; 4], 0) }), None);
    }

    #[test]
    fn socket_address_text() {
        // Native run B15.
        let v4 = |s: &str| sockaddr_parse(s.as_bytes(), family::V4);
        assert_eq!(v4("1.2.3.4:0x50"), Some(Addr::v4([1, 2, 3, 4], 80)));
        assert_eq!(v4("1.2.3"), Some(Addr::v4([1, 2, 0, 3], 0)));
        assert_eq!(v4("0x7f.1:82"), Some(Addr::v4([127, 0, 0, 1], 82)));
        assert_eq!(v4("010.1.1.1"), Some(Addr::v4([8, 1, 1, 1], 0)));
        for bad in ["", "1.2.3.4:", "1.2.3.4:0x", "1.2.3.4:65536", "1.2.3.4:x", "1.2.3.4:1:2", "::1", "host"] {
            assert_eq!(v4(bad), None, "{bad}");
        }
        let v6 = |s: &str| sockaddr_parse(s.as_bytes(), family::V6);
        assert_eq!(v6("[::1]"), v6("::1"));
        assert!(v6("::1").is_some());
        for bad in ["", "[]", "[::1", "::1]", "[::1]80", "::1%", "::1%eth0", "::1%4294967296", "1.2.3.4"] {
            assert_eq!(v6(bad), None, "{bad}");
        }
        assert_eq!(sockaddr_parse(b"1.2.3.4", family::UNSPEC), None);
    }

    #[test]
    fn text_round_trips() {
        assert_eq!(s4([255, 255, 255, 255]), "255.255.255.255");
        assert_eq!(s4([10, 0, 100, 7]), "10.0.100.7");
        let mut small = [0u8; 8];
        assert_eq!(ntop4([127, 0, 0, 1], &mut small), None);
        assert_eq!(pton4(b"127.0.0.1"), Some([127, 0, 0, 1]));
        assert_eq!(pton4(b"127.0.0.01"), None);
        assert_eq!(pton4(b"127.1"), None);
        assert_eq!(pton4(b"1.2.3.4 "), None);
        assert_eq!(s6("::1"), "::1");
        assert_eq!(s6("::"), "::");
        assert_eq!(s6("2001:DB8:0:0:1:0:0:1"), "2001:db8::1:0:0:1");
        assert_eq!(s6("2001:db8:0:1:1:1:1:1"), "2001:db8:0:1:1:1:1:1");
        assert_eq!(s6("fe80::1:2"), "fe80::1:2");
        assert_eq!(s6("::ffff:192.0.2.1"), "::ffff:192.0.2.1");
        assert_eq!(s6("::192.0.2.1"), "::192.0.2.1");
        assert_eq!(s6("::ffff:0:c000:201"), "::ffff:0:192.0.2.1");
        assert_eq!(s6("::ffff:0:9"), "::ffff:0:9");
        assert_eq!(s6("::9"), "::9");
        assert_eq!(s6("fe80::5efe:0:9"), "fe80::5efe:0.0.0.9");
        assert_eq!(s6("fd00:1:2:3:200:5efe:c000:201"), "fd00:1:2:3:200:5efe:192.0.2.1");
        assert_eq!(s6("fd00:1:2:3:400:5efe:c000:201"), "fd00:1:2:3:400:5efe:c000:201");
        assert_eq!(s6("1:2:3:4:5:6:7::"), "1:2:3:4:5:6:7:0");
        assert_eq!(pton6(b"1:2:3:4:5:6:7:8:9"), None);
        assert_eq!(pton6(b"1::2::3"), None);
        assert_eq!(pton6(b"12345::"), None);
        assert_eq!(pton6(b"fe80::1%3"), None);
        assert_eq!(pton6(b"1:2:3:4:5:6:7"), None);
    }
}
