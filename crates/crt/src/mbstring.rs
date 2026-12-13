//! The `_mbs*` string functions' logic (D865): strings of the multibyte
//! code page, whose lead bytes `lead` names. A character is one byte, or a
//! lead byte and the byte after it, whose value is `lead << 8 | trail` (as
//! `_mbschr` takes it, D796). A lead byte with nothing after it (the
//! terminator) ends the string, as for `_mbschr` (inferred: Learn does not
//! say what an incomplete character does).
//!
//! The DLL reads the guest's bytes up to the terminator (`s`, without it)
//! and applies the answer; the functions that change a string in place take
//! a [`Bytes`] the DLL implements over guest memory.

/// The character at byte `i` of `s`: its value and width in bytes, or
/// `None` at the end (an incomplete character included).
pub fn char_at(s: &[u8], i: usize, lead: impl Fn(u8) -> bool) -> Option<(u32, usize)> {
    let b = *s.get(i)?;
    if lead(b) {
        let t = *s.get(i + 1)?;
        Some((u32::from(b) << 8 | u32::from(t), 2))
    } else {
        Some((u32::from(b), 1))
    }
}

/// The characters of `s`: `(offset, value)`.
fn chars(s: &[u8], lead: impl Fn(u8) -> bool + Copy) -> impl Iterator<Item = (usize, u32)> {
    let mut i = 0;
    core::iter::from_fn(move || {
        let (c, w) = char_at(s, i, lead)?;
        let at = i;
        i += w;
        Some((at, c))
    })
}

/// The bytes of `s` that are whole characters: up to an incomplete last
/// one.
pub fn whole(s: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    chars(s, lead).last().map_or(0, |(at, c)| at + if c > 0xff { 2 } else { 1 })
}

/// Whether character `c` is one of the characters of `set`.
fn in_set(c: u32, set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> bool {
    chars(set, lead).any(|(_, x)| x == c)
}

/// `_mbsspn` (Learn "strspn, wcsspn, _mbsspn"): the bytes of the leading
/// characters of `s` that are all in `set`.
pub fn spn(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    chars(s, lead).find(|&(_, c)| !in_set(c, set, lead)).map_or_else(|| whole(s, lead), |(at, _)| at)
}

/// `_mbscspn` (Learn "strcspn, wcscspn, _mbscspn"): the bytes of the
/// leading characters of `s` none of which is in `set`.
pub fn cspn(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    pbrk(s, set, lead).unwrap_or_else(|| whole(s, lead))
}

/// `_mbspbrk` (Learn "strpbrk, wcspbrk, _mbspbrk"): the offset of the first
/// character of `s` that is in `set`.
pub fn pbrk(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> Option<usize> {
    chars(s, lead).find(|&(_, c)| in_set(c, set, lead)).map(|(at, _)| at)
}

/// `_mbsrchr` (Learn "strrchr, wcsrchr, _mbsrchr"): the offset of the last
/// character equal to `c`; 0 finds the terminator, at `s.len()`.
pub fn rchr(s: &[u8], c: u32, lead: impl Fn(u8) -> bool + Copy) -> Option<usize> {
    if c == 0 {
        return Some(s.len());
    }
    chars(s, lead).filter(|&(_, x)| x == c).last().map(|(at, _)| at)
}

/// `_mbsstr` (Learn "strstr, wcsstr, _mbsstr"): the offset of the first
/// occurrence of `sub` that starts on a character of `s`; an empty `sub`
/// is found at 0.
pub fn find(s: &[u8], sub: &[u8], lead: impl Fn(u8) -> bool + Copy) -> Option<usize> {
    if sub.is_empty() {
        return Some(0);
    }
    let end = whole(s, lead);
    chars(s, lead).map(|(at, _)| at).find(|&at| s[at..end].starts_with(sub))
}

/// `_mbscmp` and, with `fold` mapping single bytes to lowercase,
/// `_mbsicmp` (Learn "strcmp, wcscmp, _mbscmp", "_stricmp, ..., _mbsicmp"):
/// character by character, by value; -1, 0 or 1. A double-byte character
/// is compared as it is (inferred).
pub fn cmp(a: &[u8], b: &[u8], lead: impl Fn(u8) -> bool + Copy, fold: impl Fn(u8) -> u8) -> i32 {
    let f = |c: u32| if c <= 0xff { u32::from(fold(c as u8)) } else { c };
    let (mut x, mut y) = (chars(a, lead), chars(b, lead));
    loop {
        match (x.next().map(|(_, c)| f(c)), y.next().map(|(_, c)| f(c))) {
            (None, None) => return 0,
            (None, Some(_)) => return -1,
            (Some(_), None) => return 1,
            (Some(p), Some(q)) if p != q => return if p < q { -1 } else { 1 },
            _ => {}
        }
    }
}

/// `_mbsinc`'s step from a character whose first byte is `b`: 2 for a lead
/// byte, else 1.
pub fn width(b: u8, lead: impl Fn(u8) -> bool) -> usize {
    if lead(b) { 2 } else { 1 }
}

/// A string changed in place, byte by byte.
pub trait Bytes {
    fn get(&self, i: usize) -> u8;
    fn set(&mut self, i: usize, b: u8);
}

impl Bytes for [u8] {
    fn get(&self, i: usize) -> u8 {
        self[i]
    }
    fn set(&mut self, i: usize, b: u8) {
        self[i] = b;
    }
}

/// `_mbsrev` (Learn "_strrev, _wcsrev, _mbsrev"): the characters of the
/// `n`-byte string reversed in place, each double-byte character's bytes in
/// their order. An incomplete last character is cut: its lead byte becomes
/// the terminator (inferred).
pub fn rev<B: Bytes + ?Sized>(s: &mut B, n: usize, lead: impl Fn(u8) -> bool) {
    // Swap each pair first, so that reversing the whole puts them back.
    let mut n = n;
    let mut i = 0;
    while i < n {
        let b = s.get(i);
        if lead(b) {
            if i + 1 >= n {
                s.set(i, 0);
                n = i;
                break;
            }
            let t = s.get(i + 1);
            s.set(i, t);
            s.set(i + 1, b);
            i += 2;
        } else {
            i += 1;
        }
    }
    let (mut a, mut z) = (0, n);
    while a + 1 < z {
        z -= 1;
        let (x, y) = (s.get(a), s.get(z));
        s.set(a, y);
        s.set(z, x);
        a += 1;
    }
}

/// `_mbslwr_s` and `_mbsupr_s` (Learn): each single-byte character of the
/// `n`-byte string through `map`, in place; double-byte characters keep
/// their bytes (partial: Windows maps the letters of code pages whose
/// double-byte characters have case, which minwine's multibyte code pages
/// do not have, D435).
pub fn map_case<B: Bytes + ?Sized>(s: &mut B, n: usize, lead: impl Fn(u8) -> bool, map: impl Fn(u8) -> u8) {
    let mut i = 0;
    while i < n {
        let b = s.get(i);
        if lead(b) && i + 1 < n {
            i += 2;
            continue;
        }
        let m = map(b);
        if m != b {
            s.set(i, m);
        }
        i += 1;
    }
}

/// `_ismbcspace` (Learn "_ismbc routines"): `c` is 0x20 or 0x09 to 0x0D;
/// Learn's table names no double-byte white space.
pub fn mbc_space(c: u32) -> bool {
    c == 0x20 || (0x09..=0x0d).contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Code page 932's lead bytes (D210).
    fn sjis(b: u8) -> bool {
        matches!(b, 0x81..=0x9f | 0xe0..=0xfc)
    }

    fn none(_: u8) -> bool {
        false
    }

    #[test]
    fn characters_and_incomplete_ends() {
        let s = [b'a', 0x82, 0xa0, b'b'];
        assert_eq!(char_at(&s, 0, sjis), Some((0x61, 1)));
        assert_eq!(char_at(&s, 1, sjis), Some((0x82a0, 2)));
        assert_eq!(char_at(&s, 4, sjis), None);
        assert_eq!(whole(&s, sjis), 4);
        let cut = [b'a', 0x82];
        assert_eq!(char_at(&cut, 1, sjis), None);
        assert_eq!(whole(&cut, sjis), 1);
        assert_eq!(whole(&cut, none), 2);
        assert_eq!(whole(b"", sjis), 0);
        assert_eq!((width(0x82, sjis), width(b'a', sjis), width(0x82, none)), (2, 1, 1));
    }

    #[test]
    fn spans_and_breaks() {
        assert_eq!(spn(b"cabbage", b"abc", none), 5);
        assert_eq!(spn(b"abc", b"abc", none), 3);
        assert_eq!(spn(b"xyz", b"abc", none), 0);
        assert_eq!(spn(b"abc", b"", none), 0);
        assert_eq!(cspn(b"xyzbxz", b"abc", none), 3);
        assert_eq!(cspn(b"xyz", b"abc", none), 3);
        assert_eq!(cspn(b"", b"abc", none), 0);
        assert_eq!(pbrk(b"This is a test", b"tia", none), Some(2));
        assert_eq!(pbrk(b"xyz", b"abc", none), None);
        // A trail byte equal to a set byte is not a match: 0x82 0x61 is
        // one character.
        let s = [0x82, b'a', b'a'];
        assert_eq!(pbrk(&s, b"a", sjis), Some(2));
        assert_eq!(pbrk(&s, b"a", none), Some(1));
        assert_eq!(spn(&s, &[0x82, b'a'], sjis), 2);
        assert_eq!(cspn(&s, b"a", sjis), 2);
        // An incomplete last character is not a character of the string.
        assert_eq!(spn(&[b'a', 0x82], b"a", sjis), 1);
        assert_eq!(cspn(&[b'a', 0x82], b"b", sjis), 1);
    }

    #[test]
    fn last_character_and_substrings() {
        assert_eq!(rchr(b"abcabc", u32::from(b'b'), none), Some(4));
        assert_eq!(rchr(b"abc", 0, none), Some(3));
        assert_eq!(rchr(b"abc", u32::from(b'z'), none), None);
        let s = [b'a', 0x82, b'a', b'x'];
        assert_eq!(rchr(&s, u32::from(b'a'), sjis), Some(0));
        assert_eq!(rchr(&s, 0x8261, sjis), Some(1));
        assert_eq!(find(b"hello world", b"o w", none), Some(4));
        assert_eq!(find(b"hello", b"", none), Some(0));
        assert_eq!(find(b"hello", b"z", none), None);
        assert_eq!(find(b"ab", b"abc", none), None);
        // "a" inside a double-byte character does not start a match.
        assert_eq!(find(&s, b"ax", sjis), None);
        assert_eq!(find(&s, b"ax", none), Some(2));
    }

    #[test]
    fn comparisons() {
        let id = |b: u8| b;
        let low = |b: u8| b.to_ascii_lowercase();
        assert_eq!(cmp(b"abc", b"abc", none, id), 0);
        assert_eq!(cmp(b"abc", b"abd", none, id), -1);
        assert_eq!(cmp(b"abd", b"abc", none, id), 1);
        assert_eq!(cmp(b"ab", b"abc", none, id), -1);
        assert_eq!(cmp(b"abc", b"ab", none, id), 1);
        assert_eq!(cmp(b"ABC", b"abc", none, id), -1);
        assert_eq!(cmp(b"ABC", b"abc", none, low), 0);
        // Learn: lowercase folding puts '_' (0x5F) below the letters.
        assert_eq!(cmp(b"ABCDE", b"ABCD^", none, low), 1);
        assert_eq!(cmp(b"\xff", b"a", none, id), 1, "bytes compare unsigned");
        // A double-byte character is above every single byte.
        assert_eq!(cmp(&[0x82, 0x41], b"\xff", sjis, id), 1);
        assert_eq!(cmp(&[0x82, 0x41], &[0x82, 0x61], sjis, low), -1, "double-byte characters do not fold");
    }

    #[test]
    fn reversal_keeps_double_byte_characters() {
        let mut s = *b"abc";
        rev(&mut s[..], 3, none);
        assert_eq!(&s, b"cba");
        let mut s = [b'a', 0x82, 0xa0, b'b', 0x83, 0x40];
        rev(&mut s[..], 6, sjis);
        assert_eq!(s, [0x83, 0x40, b'b', 0x82, 0xa0, b'a']);
        // An incomplete last character is cut.
        let mut s = [b'a', b'b', 0x82, 0];
        rev(&mut s[..], 3, sjis);
        assert_eq!(s, [b'b', b'a', 0, 0]);
        let mut s: [u8; 0] = [];
        rev(&mut s[..], 0, sjis);
    }

    #[test]
    fn case_maps_single_bytes_only() {
        let up = |b: u8| b.to_ascii_uppercase();
        let mut s = [b'a', 0x82, b'a', b'z', b'!'];
        map_case(&mut s[..], 5, sjis, up);
        assert_eq!(s, [b'A', 0x82, b'a', b'Z', b'!']);
        let mut s = [b'a', 0x82, b'a'];
        map_case(&mut s[..], 3, none, up);
        assert_eq!(s, [b'A', 0x82, b'A']);
        // A lead byte at the end is mapped as a byte.
        let mut s = [b'q', 0x82];
        map_case(&mut s[..], 2, sjis, up);
        assert_eq!(s, [b'Q', 0x82]);
    }

    #[test]
    fn white_space() {
        for c in [0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x20] {
            assert!(mbc_space(c));
        }
        for c in [0x08, 0x0e, 0x1f, 0x21, 0xa0, 0x8140, 0] {
            assert!(!mbc_space(c));
        }
    }
}
