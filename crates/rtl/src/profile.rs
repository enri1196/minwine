//! Initialization files as the profile functions read them (D740 item 2):
//! `[section]` lines and `key=value` lines, over UTF-16 text.
//!
//! - A line is trimmed of spaces and tabs. A line starting with `[` names a
//!   section, up to the next `]` (or the end of the line), trimmed.
//! - A `key=value` line belongs to the section above it; the key and the
//!   value are trimmed. Lines before the first section and lines without
//!   `=` are not keys.
//! - Names compare without regard to ASCII case (doc); the first section and
//!   the first key of a name win (inferred).

/// The file's text as UTF-16 units from its bytes: UTF-16 LE after its
/// byte-order mark, UTF-8 after its mark (inferred), else the bytes as
/// the ANSI code page gives them (the caller's `ansi`).
pub fn decode<'b>(bytes: &'b [u8]) -> Encoding<'b> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        Encoding::Utf16(rest)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Encoding::Utf8(rest)
    } else {
        Encoding::Ansi(bytes)
    }
}

/// How a file's bytes are text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding<'b> {
    Utf16(&'b [u8]),
    Utf8(&'b [u8]),
    Ansi(&'b [u8]),
}

fn is_blank(c: u16) -> bool {
    c == u16::from(b' ') || c == u16::from(b'\t')
}

fn trim(mut s: &[u16]) -> &[u16] {
    while let [first, rest @ ..] = s
        && is_blank(*first)
    {
        s = rest;
    }
    while let [rest @ .., last] = s
        && is_blank(*last)
    {
        s = rest;
    }
    s
}

fn fold(c: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }
}

/// Whether `a` and `b` are the same name without regard to ASCII case.
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| fold(x) == fold(y))
}

/// One line of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'t> {
    Section(&'t [u16]),
    Key(&'t [u16], &'t [u16]),
    Other,
}

/// The lines of `text`.
pub fn lines(text: &[u16]) -> impl Iterator<Item = Line<'_>> {
    text.split(|&c| c == u16::from(b'\n')).map(|l| {
        let l = trim(l.strip_suffix(&[u16::from(b'\r')]).unwrap_or(l));
        if let Some(rest) = l.strip_prefix(&[u16::from(b'[')]) {
            let end = rest.iter().position(|&c| c == u16::from(b']')).unwrap_or(rest.len());
            Line::Section(trim(&rest[..end]))
        } else if let Some(eq) = l.iter().position(|&c| c == u16::from(b'=')) {
            Line::Key(trim(&l[..eq]), trim(&l[eq + 1..]))
        } else {
            Line::Other
        }
    })
}

/// The section names, in file order.
pub fn section_names(text: &[u16]) -> impl Iterator<Item = &[u16]> {
    lines(text).filter_map(|l| if let Line::Section(s) = l { Some(s) } else { None })
}

/// The value of `key` in `section`, if the file has it.
pub fn value<'t>(text: &'t [u16], section: &[u16], key: &[u16]) -> Option<&'t [u16]> {
    let mut inside = false;
    let mut seen = false;
    for l in lines(text) {
        match l {
            Line::Section(s) => {
                if inside {
                    // The first section of the name only.
                    return None;
                }
                inside = !seen && same(s, section);
                seen |= inside;
            }
            Line::Key(k, v) if inside && same(k, trim(key)) => return Some(v),
            _ => {}
        }
    }
    None
}

/// The value with one pair of matching outer quotes removed (doc:
/// `GetPrivateProfileString` discards them).
pub fn unquote(v: &[u16]) -> &[u16] {
    match v {
        [q, inner @ .., e] if q == e && (*q == u16::from(b'"') || *q == u16::from(b'\'')) => inner,
        _ => v,
    }
}

/// `GetPrivateProfileInt`'s integer (inferred: an optional sign, then
/// decimal digits, or hexadecimal ones after `0x`, up to the first other
/// character; none gives 0; the result wraps to 32 bits).
pub fn int(v: &[u16]) -> u32 {
    let v = unquote(v);
    let (neg, digits) = match v {
        [s, rest @ ..] if *s == u16::from(b'-') => (true, rest),
        [s, rest @ ..] if *s == u16::from(b'+') => (false, rest),
        _ => (false, v),
    };
    let (base, digits) = match digits {
        [z, x, rest @ ..] if *z == u16::from(b'0') && (*x == u16::from(b'x') || *x == u16::from(b'X')) => (16, rest),
        _ => (10, digits),
    };
    let mut n: u32 = 0;
    for &c in digits {
        let Some(d) = char::from_u32(u32::from(c)).and_then(|c| c.to_digit(base)) else { break };
        n = n.wrapping_mul(base).wrapping_add(d);
    }
    if neg { n.wrapping_neg() } else { n }
}

/// Copy `names` into a buffer of `size` units as the double-NUL list
/// `GetPrivateProfileSectionNames` writes (doc): each name and a NUL, then
/// a NUL. The units go to `put(index, unit)`; the return value is the count
/// without the final NUL, or `size - 2` when they do not fit, the list then
/// cut and still ending in two NULs (inferred for the cut).
pub fn double_nul_list<'n>(
    names: impl Iterator<Item = &'n [u16]>,
    size: usize,
    mut put: impl FnMut(usize, u16),
) -> u32 {
    if size == 0 {
        return 0;
    }
    if size == 1 {
        put(0, 0);
        return 0;
    }
    let mut at = 0usize;
    for n in names {
        if at + n.len() + 1 > size - 1 {
            // What fits of this name, its NUL, and the final NUL.
            let room = size - 2 - at.min(size - 2);
            for (i, &c) in n.iter().take(room).enumerate() {
                put(at + i, c);
            }
            put(size - 2, 0);
            put(size - 1, 0);
            return (size - 2) as u32;
        }
        for (i, &c) in n.iter().enumerate() {
            put(at + i, c);
        }
        put(at + n.len(), 0);
        at += n.len() + 1;
    }
    put(at, 0);
    if at == 0 && size > 1 {
        put(1, 0);
    }
    at as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn sections_keys_and_values() {
        let t = w("x=1\r\n[ Main ]\r\n Font = Consolas \r\nsize=0x10\n;c=2\n[Other\n[main]\nfont=late\n[Empty]\n");
        let names: Vec<Vec<u16>> = section_names(&t).map(|s| s.to_vec()).collect();
        assert_eq!(names, [w("Main"), w("Other"), w("main"), w("Empty")]);
        assert_eq!(value(&t, &w("MAIN"), &w("font")), Some(&w("Consolas")[..]));
        assert_eq!(value(&t, &w("main"), &w(";c")), Some(&w("2")[..]));
        assert_eq!(value(&t, &w("main"), &w("x")), None);
        assert_eq!(int(value(&t, &w("main"), &w("size")).unwrap()), 16);
        assert_eq!(int(&w("-42abc")), (-42i32) as u32);
        assert_eq!(int(&w("\"7\"")), 7);
        assert_eq!(int(&w("x")), 0);
        assert_eq!(unquote(&w("'a b'")), &w("a b")[..]);
    }

    #[test]
    fn the_double_nul_list() {
        let names = [w("ab"), w("cde")];
        let run = |size: usize| {
            let mut b = std::vec![0xFFFFu16; size];
            let n = double_nul_list(names.iter().map(|v| &v[..]), size, |i, c| b[i] = c);
            (n, b)
        };
        assert_eq!(run(10), (7, w("ab\0cde\0\0\u{FFFF}\u{FFFF}")));
        assert_eq!(run(8), (7, w("ab\0cde\0\0")));
        assert_eq!(run(6).0, 4);
        assert_eq!(&run(6).1[4..], &[0, 0]);
        let mut b = [9u16; 2];
        assert_eq!(double_nul_list(core::iter::empty(), 2, |i, c| b[i] = c), 0);
        assert_eq!(b, [0, 0]);
    }

    #[test]
    fn encodings() {
        assert_eq!(decode(&[0xFF, 0xFE, b'a', 0]), Encoding::Utf16(&[b'a', 0]));
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'a']), Encoding::Utf8(b"a"));
        assert_eq!(decode(b"a"), Encoding::Ansi(b"a"));
    }
}
