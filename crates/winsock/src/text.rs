//! Address text: `inet_addr`, `inet_ntoa`, `inet_pton` and `inet_ntop`
//! (D749). No allocation: answers are written into the caller's buffers.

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
