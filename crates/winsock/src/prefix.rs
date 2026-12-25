//! An address at the start of a text, and where it ends: ntdll's
//! `RtlIpv4StringToAddress`, `RtlIpv6StringToAddress`,
//! `RtlEthernetStringToAddress` and their `Ex` forms (D1167), and under them
//! `inet_pton` ([`crate::text`]).
//!
//! Learn (ip2string.h) gives the forms and that the terminator is the
//! character after the address. Which character that is in a text that is
//! only partly an address, Learn shows for `::::` alone; the rest are the
//! answers of Wine 12, marked *(Wine)* where the rule is not Learn's.
//!
//! A text is a function from an index to its unit, 0 at and after its end,
//! which is only ever asked for the units up to the first 0.

/// What a parse answers: the address and the index of its terminator, or
/// the index where the text stopped being one.
pub type Parsed<T> = Result<(T, usize), usize>;

/// The value of the digit `u` in base `radix`.
fn digit(u: u16, radix: u32) -> Option<u32> {
    char::from_u32(u32::from(u))?.to_digit(radix)
}

/// The number at `i` in `radix`, at most `max`: its value and the index
/// after its last digit. `Err` without a digit or past `max`.
fn number(at: &impl Fn(usize) -> u16, mut i: usize, radix: u32, max: u32) -> Parsed<u32> {
    let start = i;
    let mut v = 0u64;
    while let Some(d) = digit(at(i), radix) {
        v = v * u64::from(radix) + u64::from(d);
        if v > u64::from(max) {
            return Err(i);
        }
        i += 1;
    }
    if i == start { Err(i) } else { Ok((v as u32, i)) }
}

/// The number at `i` as C writes one: decimal, `0x` hexadecimal, or octal
/// after a `0`. With `decimal`, only a decimal number without a leading 0
/// (Wine). Of a hexadecimal number that may be any `u32` the low 32 bits
/// count, and an 8 or a 9 ends an octal one after its first digit: both are
/// inferred, from what Wine expects of Windows (Wine 12 itself refuses the
/// first).
fn c_number(at: &impl Fn(usize) -> u16, i: usize, decimal: bool, max: u32) -> Parsed<u32> {
    if at(i) != u16::from(b'0') {
        return number(at, i, 10, max);
    }
    let next = at(i + 1);
    let hex = next == u16::from(b'x') || next == u16::from(b'X');
    if decimal && (hex || digit(next, 10).is_some()) {
        return Err(i + 1 + usize::from(hex));
    }
    if hex {
        if max < u32::MAX {
            return number(at, i + 2, 16, max);
        }
        let digits = || (i + 2..).map_while(|k| digit(at(k), 16));
        return match digits().count() {
            0 => Err(i + 2),
            n => Ok((digits().fold(0, |v, d| v << 4 | d), i + 2 + n)),
        };
    }
    // `08` has no digit after its 0.
    let (v, end) = number(at, i, 8, max)?;
    if end == i + 1 && digit(next, 10).is_some() { Err(end) } else { Ok((v, end)) }
}

/// The IPv4 address at `start`: with `strict` four decimal parts, otherwise
/// one to four parts in C's three bases, the last one filling the bytes that
/// are left. A dot in a number's place is behind the terminator (Wine).
pub fn v4(at: &impl Fn(usize) -> u16, start: usize, strict: bool) -> Parsed<[u8; 4]> {
    let mut parts = [0u32; 4];
    let (mut n, mut i) = (0, start);
    loop {
        if at(i) == u16::from(b'.') {
            return Err(i + 1);
        }
        let (v, end) = c_number(at, i, strict, u32::MAX)?;
        parts[n] = v;
        n += 1;
        i = end;
        if at(i) != u16::from(b'.') {
            break;
        }
        if n == 4 {
            return Err(i);
        }
        i += 1;
    }
    if strict && n != 4 {
        return Err(i);
    }
    let last = parts[n - 1];
    let room = u32::MAX >> (8 * (n - 1));
    if last > room || parts[..n - 1].iter().any(|&p| p > 0xFF) {
        return Err(i);
    }
    let mut out = last.to_be_bytes();
    for (o, &p) in out.iter_mut().zip(&parts[..n - 1]) {
        *o = p as u8;
    }
    Ok((out, i))
}

/// The dotted quad that ends an IPv6 address: four decimal parts of at most
/// three digits, leading zeroes and all (Wine).
fn quad(at: &impl Fn(usize) -> u16, mut i: usize) -> Parsed<[u8; 4]> {
    let mut out = [0u8; 4];
    for (k, o) in out.iter_mut().enumerate() {
        if k > 0 {
            if at(i) != u16::from(b'.') {
                return Err(i);
            }
            i += 1;
        }
        // A number too large or too long is read to its end (Wine).
        let digits = || (i..).map_while(|k| digit(at(k), 10));
        let end = i + digits().count();
        let v = digits().fold(0u32, |v, d| v.saturating_mul(10).saturating_add(d));
        *o = u8::try_from(v).ok().filter(|_| (1..=3).contains(&(end - i))).ok_or(end)?;
        i = end;
    }
    Ok((out, i))
}

/// The IPv6 address at `start`: eight groups of one to four hexadecimal
/// digits, a run of zeroes once as `::`, the last two groups also as a
/// dotted quad. `::` stands for one group at least. No scope.
pub fn v6(at: &impl Fn(usize) -> u16, start: usize) -> Parsed<[u8; 16]> {
    let colon = |i: usize| at(i) == u16::from(b':');
    let mut groups = [0u16; 8];
    let (mut n, mut i, mut gap) = (0, start, None);
    if colon(i) {
        if !colon(i + 1) {
            return Err(i);
        }
        gap = Some(0);
        i += 2;
    }
    loop {
        let room = 8 - usize::from(gap.is_some());
        if n == room {
            break;
        }
        let (mut end, mut v, mut decimal) = (i, 0u32, true);
        while let Some(d) = digit(at(end), 16) {
            decimal &= d < 10;
            v = v << 4 | d;
            end += 1;
        }
        // A group too long is read to its end (Wine, for the last one).
        if end - i > 4 {
            return Err(end);
        }
        if end == i {
            // Nothing need follow `::`.
            if gap == Some(n) {
                break;
            }
            return Err(i);
        }
        if at(end) == u16::from(b'.') && decimal && n + 2 <= room {
            let ([a, b, c, d], end) = quad(at, i)?;
            groups[n] = u16::from_be_bytes([a, b]);
            groups[n + 1] = u16::from_be_bytes([c, d]);
            n += 2;
            i = end;
            break;
        }
        groups[n] = v as u16;
        n += 1;
        i = end;
        if n == 8 || !colon(i) {
            break;
        }
        if colon(i + 1) {
            if gap.is_some() {
                break;
            }
            gap = Some(n);
            i += 2;
        } else if n < room {
            i += 1;
        }
    }
    match gap {
        Some(g) => {
            groups.copy_within(g..n, 8 - (n - g));
            groups[g..8 - (n - g)].fill(0);
        }
        None if n < 8 => return Err(i),
        None => {}
    }
    let mut out = [0u8; 16];
    for (o, g) in out.as_chunks_mut::<2>().0.iter_mut().zip(groups) {
        *o = g.to_be_bytes();
    }
    Ok((out, i))
}

/// The port after the colon at `i - 1`, to the end of the text: a C number
/// from 1 to 65535. That 0 is refused is Wine's rule.
fn port(at: &impl Fn(usize) -> u16, i: usize) -> Option<u16> {
    let (v, end) = c_number(at, i, false, 0xFFFF).ok()?;
    (v != 0 && at(end) == 0).then_some(v as u16)
}

/// A whole text that is an IPv4 address and an optional `:port`, 0 without
/// one.
pub fn v4_port(at: &impl Fn(usize) -> u16, strict: bool) -> Option<([u8; 4], u16)> {
    let (ip, end) = v4(at, 0, strict).ok()?;
    match at(end) {
        0 => Some((ip, 0)),
        u if u == u16::from(b':') => Some((ip, port(at, end + 1)?)),
        _ => None,
    }
}

/// A whole text that is an IPv6 address with an optional `%scope`, a decimal
/// number without leading zeroes (Wine); in brackets, with an optional
/// `:port` after them. The address, the scope and the port, 0 without them.
pub fn v6_scope_port(at: &impl Fn(usize) -> u16) -> Option<([u8; 16], u32, u16)> {
    let is = |i: usize, c: u8| at(i) == u16::from(c);
    let bracket = is(0, b'[');
    let (ip, mut i) = v6(at, usize::from(bracket)).ok()?;
    let mut scope = 0;
    if is(i, b'%') {
        (scope, i) = c_number(at, i + 1, true, u32::MAX).ok()?;
    }
    if bracket {
        if !is(i, b']') {
            return None;
        }
        i += 1;
        if is(i, b':') {
            return Some((ip, scope, port(at, i + 1)?));
        }
    }
    (at(i) == 0).then_some((ip, scope, 0))
}

/// The Ethernet address at the start of the text: six pairs of hexadecimal
/// digits with a `-` between them. That a single digit is not a pair, and
/// that the text may go on with anything after the sixth, is inferred.
pub fn ethernet(at: &impl Fn(usize) -> u16) -> Parsed<[u8; 6]> {
    let mut out = [0u8; 6];
    let mut i = 0;
    for (k, o) in out.iter_mut().enumerate() {
        if k > 0 {
            if at(i) != u16::from(b'-') {
                return Err(i);
            }
            i += 1;
        }
        for _ in 0..2 {
            *o = *o << 4 | digit(at(i), 16).ok_or(i)? as u8;
            i += 1;
        }
    }
    Ok((out, i))
}

/// `F4-CE-46-2D-90-8C`, Learn's example of the text.
pub fn ethernet_text(mac: [u8; 6]) -> [u8; 17] {
    let mut out = [b'-'; 17];
    for (k, b) in mac.iter().enumerate() {
        for (o, d) in out[3 * k..].iter_mut().zip([b >> 4, b & 0xF]) {
            *o = b"0123456789ABCDEF"[usize::from(d)];
        }
    }
    out
}

/// The text `s`, as the functions above read one.
pub fn text(s: &[u8]) -> impl Fn(usize) -> u16 {
    move |i| s.get(i).map_or(0, |&b| u16::from(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;
    use std::string::String;

    fn four(s: &str, strict: bool) -> Option<([u8; 4], &str)> {
        v4(&text(s.as_bytes()), 0, strict).ok().map(|(ip, end)| (ip, &s[end..]))
    }

    fn six(s: &str) -> Option<([u16; 8], &str)> {
        let (ip, end) = v6(&text(s.as_bytes()), 0).ok()?;
        let mut g = [0; 8];
        for (g, b) in g.iter_mut().zip(ip.as_chunks::<2>().0) {
            *g = u16::from_be_bytes(*b);
        }
        Some((g, &s[end..]))
    }

    /// Every last part at its limit and one above, for each number of parts
    /// Learn allows without `Strict`.
    #[test]
    fn the_last_part_fills_the_bytes_that_are_left() {
        for (parts, max) in [(1u32, u32::MAX), (2, 0xFF_FFFF), (3, 0xFFFF), (4, 0xFF)] {
            let head = "7.".repeat(parts as usize - 1);
            for (n, radix) in [(format!("{max}"), 10), (format!("0x{max:X}"), 16), (format!("0{max:o}"), 8)] {
                let mut want = max.to_be_bytes();
                want[..parts as usize - 1].fill(7);
                assert_eq!(four(&format!("{head}{n}"), false), Some((want, "")), "{parts} {radix}");
            }
            let above = u64::from(max) + 1;
            assert_eq!(four(&format!("{head}{above}"), false), None);
        }
        assert_eq!(four("256.1", false), None, "a part before the last is a byte");
    }

    #[test]
    fn strict_is_four_decimal_parts() {
        assert_eq!(four("203.0.113.9 and more", true), Some(([203, 0, 113, 9], " and more")));
        for s in ["203.0.29", "203.7", "203", "0xCB.0.113.9", "0313.0.113.9", "203.0.113.09"] {
            assert_eq!(four(s, true), None, "{s}");
        }
        for s in ["", ".", "203.", "203..9", "a", "0x", "0xz", "203.0.113.9.1", "203.0.113.9.", "08"] {
            assert_eq!((four(s, true), four(s, false)), (None, None), "{s}");
        }
    }

    /// `::` in every place it can have, with every number of groups around it.
    #[test]
    fn a_double_colon_stands_for_the_zeroes() {
        for before in 0..8usize {
            for after in 0..8 - before {
                let left: String =
                    (0..before).map(|i| format!("{}{:x}", if i > 0 { ":" } else { "" }, 0x1A0 + i)).collect();
                let right: String =
                    (0..after).map(|i| format!("{}{:x}", if i > 0 { ":" } else { "" }, 0xF00 + i)).collect();
                let mut want = [0u16; 8];
                for (i, w) in want[..before].iter_mut().enumerate() {
                    *w = 0x1A0 + i as u16;
                }
                for (i, w) in want[8 - after..].iter_mut().enumerate() {
                    *w = 0xF00 + i as u16;
                }
                let s = format!("{left}::{right}");
                assert_eq!(six(&s), Some((want, "")), "{s}");
                assert_eq!(six(&format!("{s}/64")), Some((want, "/64")), "{s}/64");
            }
        }
    }

    #[test]
    fn an_address_ends_where_the_text_stops_being_one() {
        assert_eq!(six("::::"), Some(([0; 8], "::")), "Learn's malformed example");
        assert_eq!(six("9::9::9"), Some(([9, 0, 0, 0, 0, 0, 0, 9], "::9")));
        assert_eq!(six("9:8:7:6:5:4:3:2:1"), Some(([9, 8, 7, 6, 5, 4, 3, 2], ":1")));
        for s in
            ["", ":", ":9", "9:", "9:8:7:6:5:4:3", "9::8:", "9::12345", "h", "::9.9", "::9.9.9.256", "::9.9.9.0009"]
        {
            assert_eq!(six(s), None, "{s}");
        }
    }

    #[test]
    fn a_dotted_quad_takes_the_last_two_groups() {
        assert_eq!(six("a:b:c:d:e:f:1.2.3.4"), Some(([0xA, 0xB, 0xC, 0xD, 0xE, 0xF, 0x102, 0x304], "")));
        assert_eq!(six("a::1.2.3.4"), Some(([0xA, 0, 0, 0, 0, 0, 0x102, 0x304], "")));
        assert_eq!(
            six("a:b:c:d:e:f:1:2.3.4.5"),
            Some(([0xA, 0xB, 0xC, 0xD, 0xE, 0xF, 1, 2], ".3.4.5")),
            "no room for it"
        );
    }

    #[test]
    fn scope_and_port() {
        let v4p = |s: &str| v4_port(&text(s.as_bytes()), true);
        assert_eq!(v4p("9.8.7.6"), Some(([9, 8, 7, 6], 0)));
        assert_eq!(v4p("9.8.7.6:0xFFFF"), Some(([9, 8, 7, 6], 65535)));
        for s in ["9.8.7.6:", "9.8.7.6:0", "9.8.7.6:65536", "9.8.7.6:1 ", "9.8.7.6;1", ":1"] {
            assert_eq!(v4p(s), None, "{s}");
        }
        let v6p = |s: &str| v6_scope_port(&text(s.as_bytes())).map(|(ip, scope, port)| (ip[15], scope, port));
        assert_eq!(v6p("::9"), Some((9, 0, 0)));
        assert_eq!(v6p("::9%4294967295"), Some((9, u32::MAX, 0)));
        assert_eq!(v6p("[::9%8]:7"), Some((9, 8, 7)));
        assert_eq!(v6p("[::9]"), Some((9, 0, 0)));
        for s in ["::9%", "::9%4294967296", "::9%a", "[::9", "::9]", "[::9]7", "[::9]:0", "[::9%8:7]", "::9]:7"] {
            assert_eq!(v6p(s), None, "{s}");
        }
    }

    #[test]
    fn ethernet_is_six_pairs() {
        let mac = |s: &str| ethernet(&text(s.as_bytes()));
        assert_eq!(mac("F4-CE-46-2D-90-8C"), Ok(([0xF4, 0xCE, 0x46, 0x2D, 0x90, 0x8C], 17)));
        assert_eq!(&ethernet_text([0xF4, 0xCE, 0x46, 0x2D, 0x90, 0x8C]), b"F4-CE-46-2D-90-8C");
        assert_eq!(mac("0a-0b-0c-0d-0e-0f:1"), Ok(([10, 11, 12, 13, 14, 15], 17)));
        for (s, stop) in
            [("", 0), ("0a-0b-0c-0d-0e", 14), ("0a-0b-0c-0d-0e-", 15), ("0a-b", 4), ("0a:0b", 2), ("0a-0g", 4)]
        {
            assert_eq!(mac(s), Err(stop), "{s}");
        }
    }
}
