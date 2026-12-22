//! Address text: `inet_addr`, `inet_ntoa`, `inet_pton` and `inet_ntop`
//! (D749), and `WSAAddressToString`'s and `WSAStringToAddress`'s forms with
//! a scope and a port (D1075). No allocation: answers are written into the
//! caller's buffers.

use nt_types::socket::{Addr, family};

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
/// included, is `INADDR_NONE`.
pub fn inet_addr(s: &[u8]) -> u32 {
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
/// as `::`; an IPv4-mapped address as `::ffff:a.b.c.d` and an
/// IPv4-compatible one (first 96 bits zero, the 7th group not) as
/// `::a.b.c.d` (inferred, D749).
pub fn ntop6(ip: [u8; 16], out: &mut [u8]) -> Option<usize> {
    let mut g = [0u16; 8];
    for (i, w) in g.iter_mut().enumerate() {
        *w = u16::from_be_bytes([ip[2 * i], ip[2 * i + 1]]);
    }
    let mut w = W { b: out, n: 0, ok: true };
    let v4 = [ip[12], ip[13], ip[14], ip[15]];
    let mapped = g[..5].iter().all(|&x| x == 0) && g[5] == 0xFFFF;
    let compat = g[..6].iter().all(|&x| x == 0) && g[6] != 0;
    if mapped || compat {
        for &c in if mapped { b"::ffff:".as_slice() } else { b"::".as_slice() } {
            w.byte(c);
        }
        for (i, &p) in v4.iter().enumerate() {
            if i > 0 {
                w.byte(b'.');
            }
            w.dec(p);
        }
    } else {
        // The longest zero run of length >= 2.
        let (mut best, mut best_len, mut i) = (8usize, 0usize, 0usize);
        while i < 8 {
            if g[i] == 0 {
                let start = i;
                while i < 8 && g[i] == 0 {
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
        while i < 8 {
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
    }
    let n = w.n;
    w.byte(0);
    w.ok.then_some(n)
}

/// `inet_pton(AF_INET)`: exactly four decimal parts of 0 to 255, no
/// leading zeros (inferred, as glibc), nothing after.
pub fn pton4(s: &[u8]) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut n = 0;
    for p in s.split(|&c| c == b'.') {
        if n == 4 || p.is_empty() || p.len() > 3 || (p.len() > 1 && p[0] == b'0') || !p.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let v: u32 = p.iter().fold(0, |a, &c| a * 10 + u32::from(c - b'0'));
        out[n] = u8::try_from(v).ok()?;
        n += 1;
    }
    (n == 4).then_some(out)
}

/// `inet_pton(AF_INET6)`: up to eight groups of one to four hex digits,
/// one `::`, and an IPv4 dotted quad as the last 32 bits. No scope.
pub fn pton6(s: &[u8]) -> Option<[u8; 16]> {
    let mut head = [0u16; 8];
    let mut tail = [0u16; 8];
    let (mut nh, mut nt) = (0usize, 0usize);
    let (left, right) = match find(s, b"::") {
        Some(i) => (&s[..i], Some(&s[i + 2..])),
        None => (s, None),
    };
    if right.is_some_and(|r| find(r, b"::").is_some()) {
        return None;
    }
    let groups = |part: &[u8], out: &mut [u16; 8], n: &mut usize, last: bool| -> Option<()> {
        if part.is_empty() {
            return Some(());
        }
        let count = part.split(|&c| c == b':').count();
        for (i, g) in part.split(|&c| c == b':').enumerate() {
            if last && i == count - 1 && g.contains(&b'.') {
                let v4 = pton4(g)?;
                if *n + 2 > 8 {
                    return None;
                }
                let [a, b, c, d] = v4;
                out[*n] = u16::from_be_bytes([a, b]);
                out[*n + 1] = u16::from_be_bytes([c, d]);
                *n += 2;
                continue;
            }
            if g.is_empty() || g.len() > 4 || *n == 8 {
                return None;
            }
            let mut v = 0u16;
            for &c in g {
                v = (v << 4) | (c as char).to_digit(16)? as u16;
            }
            out[*n] = v;
            *n += 1;
        }
        Some(())
    };
    groups(left, &mut head, &mut nh, right.is_none())?;
    if let Some(r) = right {
        groups(r, &mut tail, &mut nt, true)?;
        if nh + nt > 7 {
            return None;
        }
    } else if nh != 8 {
        return None;
    }
    let mut g = [0u16; 8];
    g[..nh].copy_from_slice(&head[..nh]);
    g[8 - nt..].copy_from_slice(&tail[..nt]);
    let mut out = [0u8; 16];
    for (i, w) in g.iter().enumerate() {
        out[2 * i..2 * i + 2].copy_from_slice(&w.to_be_bytes());
    }
    Some(out)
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

/// The port after an address: decimal, `0x` hex or leading-`0` octal.
fn port(s: &[u8]) -> Option<u16> {
    // `bsd_part` takes a bare `0x` as 0, as `inet_addr` does.
    if matches!(s, b"0x" | b"0X") {
        return None;
    }
    u16::try_from(bsd_part(s)?).ok()
}

/// `WSAStringToAddress`'s address of neutral family `fam` in `s`: the forms
/// of [`sockaddr_text`], and `[v6]` without a port. The address itself is
/// `inet_pton`'s strict text (inferred).
pub fn sockaddr_parse(s: &[u8], fam: u32) -> Option<Addr> {
    if fam == family::V4 {
        let (ip, p) = match s.iter().position(|&c| c == b':') {
            Some(i) => (&s[..i], port(&s[i + 1..])?),
            None => (s, 0),
        };
        return Some(Addr::v4(pton4(ip)?, p));
    }
    if fam != family::V6 {
        return None;
    }
    let (ip, p) = match s.strip_prefix(b"[") {
        Some(rest) => {
            let end = rest.iter().position(|&c| c == b']')?;
            let p = match &rest[end + 1..] {
                [] => 0,
                [b':', digits @ ..] => port(digits)?,
                _ => return None,
            };
            (&rest[..end], p)
        }
        None => (s, 0),
    };
    let (ip, scope) = match ip.iter().position(|&c| c == b'%') {
        Some(i) => {
            let digits = &ip[i + 1..];
            if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
                return None;
            }
            let v = digits.iter().try_fold(0u32, |v, &c| v.checked_mul(10)?.checked_add(u32::from(c - b'0')))?;
            (&ip[..i], v)
        }
        None => (ip, 0),
    };
    Some(Addr::v6(pton6(ip)?, p, 0, scope))
}

fn find(s: &[u8], pat: &[u8]) -> Option<usize> {
    s.windows(pat.len()).position(|w| w == pat)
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
    fn socket_address_text_is_strict() {
        let v4 = |s: &str| sockaddr_parse(s.as_bytes(), family::V4);
        assert_eq!(v4("1.2.3.4:0x50"), Some(Addr::v4([1, 2, 3, 4], 80)));
        assert_eq!(v4("1.2.3.4:0"), Some(Addr::v4([1, 2, 3, 4], 0)));
        for bad in ["", "1.2.3", "1.2.3.4:", "1.2.3.4:0x", "1.2.3.4:65536", "1.2.3.4:x", "1.2.3.4:1:2", "::1", "host"] {
            assert_eq!(v4(bad), None, "{bad}");
        }
        let v6 = |s: &str| sockaddr_parse(s.as_bytes(), family::V6);
        assert_eq!(v6("[::1]"), v6("::1"));
        assert!(v6("::1").is_some());
        for bad in ["", "[]", "[::1", "::1]", "[::1]80", "[::1]:", "::1%", "::1%eth0", "::1%4294967296", "1.2.3.4"] {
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
        assert_eq!(s6("1:2:3:4:5:6:7::"), "1:2:3:4:5:6:7:0");
        assert_eq!(pton6(b"1:2:3:4:5:6:7:8:9"), None);
        assert_eq!(pton6(b"1::2::3"), None);
        assert_eq!(pton6(b"12345::"), None);
        assert_eq!(pton6(b"fe80::1%3"), None);
        assert_eq!(pton6(b"1:2:3:4:5:6:7"), None);
    }
}
