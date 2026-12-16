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

// ------------------------------------------- the multibyte code page (D896)

/// `_mbctype`'s bits (the SDK's `mbctype.h`): `MS` a single-byte letter of
/// the page (code page 932's katakana), `MP` its single-byte punctuation,
/// `M1` a lead byte, `M2` a trail byte, `SBUP` and `SBLOW` a single-byte
/// uppercase and lowercase letter.
pub const MS: u8 = 0x01;
pub const MP: u8 = 0x02;
pub const M1: u8 = 0x04;
pub const M2: u8 = 0x08;
pub const SBUP: u8 = 0x10;
pub const SBLOW: u8 = 0x20;

/// `_mbbtype`'s answers (`mbctype.h`): `_MBC_SINGLE`, `_MBC_LEAD`,
/// `_MBC_TRAIL`, `_MBC_ILLEGAL`.
pub const MBC_SINGLE: i32 = 0;
pub const MBC_LEAD: i32 = 1;
pub const MBC_TRAIL: i32 = 2;
pub const MBC_ILLEGAL: i32 = -1;

/// A multibyte code page as the `_mbs*`, `_mbc*` and `_ismb*` functions
/// read it: `_setmbcp`'s page of a CRT state, or a `_locale_t`'s code page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page(pub u32);

impl Page {
    /// A lead byte: D210's observed ranges, none on another page.
    pub fn lead(self, b: u8) -> bool {
        crate::classification::mbb_lead(self.0, u32::from(b))
    }

    /// A trail byte. Code page 932's are Learn's (`_mbbtype`, `_mbsbtype`,
    /// `_ismbclegal`: 0x40 to 0x7E and 0x80 to 0xFC). The other double-byte
    /// pages' are their encodings' published trail ranges (inferred: no
    /// native run shows them, D896). A page without lead bytes has none.
    pub fn trail(self, b: u8) -> bool {
        match self.0 {
            932 => matches!(b, 0x40..=0x7e | 0x80..=0xfc),
            936 => matches!(b, 0x40..=0x7e | 0x80..=0xfe),
            949 => matches!(b, 0x41..=0x5a | 0x61..=0x7a | 0x81..=0xfe),
            950 => matches!(b, 0x40..=0x7e | 0xa1..=0xfe),
            1361 => matches!(b, 0x31..=0x7e | 0x81..=0xfe),
            _ => false,
        }
    }

    /// Code page 932, the page Learn's katakana, hiragana and JIS functions
    /// are specific to (`_KANJI_CP`).
    pub fn kanji(self) -> bool {
        self.0 == 932
    }

    /// A single-byte katakana (Learn `_ismbbkana`: 0xA1 to 0xDF, code page
    /// 932 only).
    pub fn kana(self, b: u8) -> bool {
        self.kanji() && matches!(b, 0xa1..=0xdf)
    }

    /// A single-byte katakana letter (Learn `_ismbcalpha`'s 932 example:
    /// 0xA6 to 0xDF), `_ismbbkalnum`'s "non-ASCII text symbol".
    pub fn kana_letter(self, b: u8) -> bool {
        self.kanji() && matches!(b, 0xa6..=0xdf)
    }

    /// Single-byte katakana punctuation, `_ismbbkpunct`: the katakana that
    /// are not letters, 0xA1 to 0xA5.
    pub fn kana_punct(self, b: u8) -> bool {
        self.kanji() && matches!(b, 0xa1..=0xa5)
    }

    /// The `MS`, `MP`, `M1` and `M2` bits of byte `b`.
    pub fn bits(self, b: u8) -> u8 {
        let mut m = 0;
        if self.kana_letter(b) {
            m |= MS;
        }
        if self.kana_punct(b) {
            m |= MP;
        }
        if self.lead(b) {
            m |= M1;
        }
        if self.trail(b) {
            m |= M2;
        }
        m
    }

    /// `_ismbclegal`: `c` is a lead byte then a trail byte (Learn).
    pub fn legal(self, c: u32) -> bool {
        c <= 0xffff && self.lead((c >> 8) as u8) && self.trail(c as u8)
    }

    /// A character of the page: a single byte that is no lead byte, or a
    /// legal double-byte character (`_mbsnbset`'s "valid multibyte
    /// character").
    pub fn valid(self, c: u32) -> bool {
        if c <= 0xff { !self.lead(c as u8) } else { self.legal(c) }
    }
}

/// `_mbbtype` (Learn's table for code page 932): after a lead byte
/// (`prev` 1), `b` is a trail byte or illegal; otherwise a lead byte, a
/// single byte when `single` (`_ismbbprint`'s answer: Learn's single bytes
/// 0x20 to 0x7E and 0xA1 to 0xDF are exactly 932's printable ones), or
/// illegal.
pub fn byte_type(page: Page, b: u8, prev: i32, single: bool) -> i32 {
    if prev == MBC_LEAD {
        return if page.trail(b) { MBC_TRAIL } else { MBC_ILLEGAL };
    }
    if page.lead(b) {
        MBC_LEAD
    } else if single {
        MBC_SINGLE
    } else {
        MBC_ILLEGAL
    }
}

/// `_mbsbtype` (Learn): the type of byte `count` of the string `at` reads,
/// each byte typed after the one before it (invalid bytes before it
/// ignored); a terminator at or before `count` is `_MBC_ILLEGAL`.
pub fn string_byte_type(at: impl Fn(usize) -> u8, count: usize, page: Page, single: impl Fn(u8) -> bool) -> i32 {
    let mut t = MBC_ILLEGAL;
    for i in 0..=count {
        let b = at(i);
        if b == 0 {
            return MBC_ILLEGAL;
        }
        t = byte_type(page, b, t, single(b));
    }
    t
}

/// `_mbsnbcnt` (Learn): the bytes of the first `count` characters of `s`.
pub fn nbcnt(s: &[u8], count: usize, lead: impl Fn(u8) -> bool + Copy) -> usize {
    chars(s, lead).take(count).last().map_or(0, |(at, c)| at + if c > 0xff { 2 } else { 1 })
}

/// `_mbsnccnt` (Learn): the characters that start in the first `count`
/// bytes of `s` (a double-byte character whose lead byte is the last one
/// counted counts, inferred).
pub fn nccnt(s: &[u8], count: usize, lead: impl Fn(u8) -> bool + Copy) -> usize {
    chars(s, lead).take_while(|&(at, _)| at < count).count()
}

/// `_mbslen` and `_mbsnlen`: the characters of `s`; an incomplete last one
/// does not count.
pub fn char_count(s: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    chars(s, lead).count()
}

/// `_mbsdec`: the offset of the character that ends at the end of `s`
/// (the bytes from `start` to `current`), walking from `start`. A
/// character that straddles the end gives its own start (inferred).
pub fn dec(s: &[u8], lead: impl Fn(u8) -> bool) -> usize {
    let (mut i, mut prev) = (0, 0);
    while i < s.len() {
        prev = i;
        i += width(s[i], &lead);
    }
    prev
}

/// `_mbsnbset`'s fill (Learn): the first `n` bytes of `s` set to `c`, a
/// single byte or a double-byte character's lead and trail bytes; an odd
/// last byte a double-byte `c` cannot fill is a space.
pub fn fill<B: Bytes + ?Sized>(s: &mut B, n: usize, c: u32) {
    if c <= 0xff {
        for i in 0..n {
            s.set(i, c as u8);
        }
        return;
    }
    let mut i = 0;
    while i + 1 < n {
        s.set(i, (c >> 8) as u8);
        s.set(i + 1, c as u8);
        i += 2;
    }
    if i < n {
        s.set(i, b' ');
    }
}

/// `_mbstok`'s scan of `s` (Learn "strtok, ..., _mbstok"): the token's
/// start and end offsets and the offset the next scan starts at, or `None`
/// when only delimiters are left. Delimiters are characters of `set`; a
/// double-byte delimiter after the token is two bytes the caller clears.
pub fn token(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> Option<(usize, usize, usize)> {
    let start = spn(s, set, lead);
    if start >= whole(s, lead) {
        return None;
    }
    let rest = &s[start..];
    match pbrk(rest, set, lead) {
        Some(off) => {
            let end = start + off;
            let w = char_at(s, end, lead).map_or(1, |(_, w)| w);
            Some((start, end, end + w))
        }
        None => Some((start, s.len(), s.len())),
    }
}

/// `_mbcjistojms` (Learn): a JIS X 0208 character, both bytes 0x21 to
/// 0x7E, as Shift JIS (code page 932): the standard's row and cell
/// arithmetic. `None` outside that range (`EILSEQ`).
pub fn jis_to_jms(c: u32) -> Option<u32> {
    let (h, l) = (c >> 8, c & 0xff);
    if c > 0xffff || !(0x21..=0x7e).contains(&h) || !(0x21..=0x7e).contains(&l) {
        return None;
    }
    let s1 = ((h + 1) >> 1) + if h <= 0x5e { 0x70 } else { 0xb0 };
    let s2 = if h & 1 == 1 { l + if l >= 0x60 { 0x20 } else { 0x1f } } else { l + 0x7e };
    Some(s1 << 8 | s2)
}

/// `_mbcjmstojis` (Learn): a Shift JIS character (lead 0x81 to 0x9F or
/// 0xE0 to 0xFC, trail 0x40 to 0x7E or 0x80 to 0xFC) as JIS X 0208; `None`
/// outside those ranges and for lead bytes past row 94 (0xF0 to 0xFC, no
/// JIS character, inferred).
pub fn jms_to_jis(c: u32) -> Option<u32> {
    let page = Page(932);
    if !page.legal(c) {
        return None;
    }
    let (s1, s2) = (c >> 8, c & 0xff);
    let mut h = (s1 - if s1 <= 0x9f { 0x70 } else { 0xb0 }) << 1;
    let l = if s2 < 0x9f {
        h -= 1;
        s2 - if s2 >= 0x80 { 0x20 } else { 0x1f }
    } else {
        s2 - 0x7e
    };
    (0x21..=0x7e).contains(&h).then_some(h << 8 | l)
}

/// `_mbctohira` (Learn): a double-byte katakana of code page 932 (row 5 of
/// JIS X 0208) as the hiragana in the same cell of row 4; the three
/// katakana past cell 83 (0x8394 to 0x8396) have none and stay.
pub fn to_hiragana(c: u32) -> u32 {
    match c {
        0x8340..=0x837e => c - 0xa1,
        0x8380..=0x8393 => c - 0xa2,
        _ => c,
    }
}

/// `_mbctokata` (Learn): a double-byte hiragana of code page 932
/// (0x829F to 0x82F1) as the katakana in the same cell; Shift JIS skips
/// trail byte 0x7F.
pub fn to_katakana(c: u32) -> u32 {
    if !(0x829f..=0x82f1).contains(&c) {
        return c;
    }
    let k = c + 0xa1;
    if k >= 0x837f { k + 1 } else { k }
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

    #[test]
    fn page_bytes_follow_learn_for_932() {
        let p = Page(932);
        for (b, bits) in [
            (0x20u8, 0),
            (0x3f, 0),
            (0x40, M2),
            (0x41, M2),
            (0x81, M1 | M2),
            (0x9f, M1 | M2),
            (0xa0, M2),
            (0xa1, MP | M2),
            (0xa5, MP | M2),
            (0xa6, MS | M2),
            (0xdf, MS | M2),
            (0xe0, M1 | M2),
            (0xfc, M1 | M2),
            (0xfd, 0),
            (0x7f, 0),
            (0x80, M2),
        ] {
            assert_eq!(p.bits(b), bits, "{b:02x}");
        }
        assert!(p.legal(0x8140) && p.legal(0xfcfc) && p.legal(0xe07e));
        assert!(!p.legal(0x817f) && !p.legal(0x8130) && !p.legal(0xa040) && !p.legal(0x41) && !p.legal(0x18140));
        assert!(p.valid(0x41) && !p.valid(0x81) && p.valid(0x82a0) && !p.valid(0x827f));
        let none = Page(0);
        assert_eq!((0..=255u8).map(|b| none.bits(b)).max(), Some(0));
        assert!(none.valid(0x81) && !none.valid(0x8140));
        // The other double-byte pages: lead bytes from D210, trail ranges
        // inferred.
        assert_eq!(Page(936).bits(0x81), M1 | M2);
        assert_eq!(Page(949).bits(0x5b), 0);
        assert_eq!(Page(950).bits(0x80), 0);
    }

    #[test]
    fn byte_types_follow_learns_table() {
        let p = Page(932);
        let print = |b: u8| (0x20..=0x7e).contains(&b) || (0xa1..=0xdf).contains(&b);
        for b in [0x20u8, 0x7e, 0xa1, 0xdf] {
            assert_eq!(byte_type(p, b, 0, print(b)), MBC_SINGLE);
        }
        for b in [0x81u8, 0x9f, 0xe0, 0xfc] {
            assert_eq!(byte_type(p, b, MBC_ILLEGAL, print(b)), MBC_LEAD);
        }
        for b in [0x00u8, 0x1f, 0x7f, 0x80, 0xa0, 0xfd, 0xff] {
            assert_eq!(byte_type(p, b, MBC_TRAIL, print(b)), MBC_ILLEGAL);
        }
        for b in [0x40u8, 0x7e, 0x80, 0xfc] {
            assert_eq!(byte_type(p, b, MBC_LEAD, print(b)), MBC_TRAIL);
        }
        for b in [0x3fu8, 0x7f, 0xfd] {
            assert_eq!(byte_type(p, b, MBC_LEAD, print(b)), MBC_ILLEGAL);
        }
        let s = [b'a', 0x82, 0xa0, b'b'];
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        let types: [i32; 5] = core::array::from_fn(|i| string_byte_type(at, i, p, print));
        assert_eq!(types, [MBC_SINGLE, MBC_LEAD, MBC_TRAIL, MBC_SINGLE, MBC_ILLEGAL]);
        assert_eq!(string_byte_type(at, 2, Page(0), print), MBC_ILLEGAL, "0xA0 is no single byte in C");
    }

    #[test]
    fn counts_and_steps() {
        let s = [b'a', 0x82, 0xa0, b'b', 0x83];
        assert_eq!((nbcnt(&s, 0, sjis), nbcnt(&s, 1, sjis), nbcnt(&s, 2, sjis), nbcnt(&s, 9, sjis)), (0, 1, 3, 4));
        assert_eq!((nccnt(&s, 0, sjis), nccnt(&s, 1, sjis), nccnt(&s, 2, sjis), nccnt(&s, 3, sjis)), (0, 1, 2, 2));
        assert_eq!(nccnt(&s, 9, sjis), 3);
        assert_eq!((char_count(&s, sjis), char_count(&s, none)), (3, 5));
        assert_eq!((dec(&s[..3], sjis), dec(&s[..1], sjis), dec(&s[..3], none)), (1, 0, 2));
    }

    #[test]
    fn fills_pad_with_a_space() {
        let mut s = *b"abcde";
        fill(&mut s[..], 5, 0x82a0);
        assert_eq!(s, [0x82, 0xa0, 0x82, 0xa0, b' ']);
        let mut s = *b"abc";
        fill(&mut s[..], 2, u32::from(b'*'));
        assert_eq!(&s, b"**c");
    }

    #[test]
    fn tokens_skip_double_byte_delimiters() {
        let s = [b',', b'a', 0x81, 0x40, b'b', b','];
        assert_eq!(token(&s, &[0x81, 0x40, b','], sjis), Some((1, 2, 4)));
        assert_eq!(token(&s[4..], b",", sjis), Some((0, 1, 2)));
        assert_eq!(token(b",,", b",", none), None);
        assert_eq!(token(b"ab", b",", none), Some((0, 2, 2)));
        // A trail byte equal to a delimiter is not one.
        assert_eq!(token(&[0x81, b',', b'x'], b",", sjis), Some((0, 3, 3)));
    }

    #[test]
    fn jis_and_shift_jis() {
        for (jis, jms) in
            [(0x2121, 0x8140), (0x2160, 0x8180), (0x2421, 0x829f), (0x2473, 0x82f1), (0x5f21, 0xe040), (0x7e7e, 0xeffc)]
        {
            assert_eq!(jis_to_jms(jis), Some(jms), "{jis:04x}");
            assert_eq!(jms_to_jis(jms), Some(jis), "{jms:04x}");
        }
        for bad in [0x2020, 0x217f, 0x7f21, 0x12121, 0x41] {
            assert_eq!(jis_to_jms(bad), None);
        }
        for bad in [0x8130, 0x817f, 0xa040, 0xf040, 0x41] {
            assert_eq!(jms_to_jis(bad), None, "{bad:04x}");
        }
        // Every JIS character round-trips.
        for h in 0x21..=0x7e {
            for l in 0x21..=0x7e {
                let j = h << 8 | l;
                assert_eq!(jis_to_jms(j).and_then(jms_to_jis), Some(j));
            }
        }
    }

    #[test]
    fn hiragana_and_katakana() {
        assert_eq!(
            (to_hiragana(0x8340), to_hiragana(0x837e), to_hiragana(0x8380), to_hiragana(0x8393)),
            (0x829f, 0x82dd, 0x82de, 0x82f1)
        );
        assert_eq!((to_hiragana(0x8394), to_hiragana(0x8396), to_hiragana(0x41)), (0x8394, 0x8396, 0x41));
        for c in 0x829f..=0x82f1 {
            assert_eq!(to_hiragana(to_katakana(c)), c);
            assert_ne!(to_katakana(c) & 0xff, 0x7f);
        }
        assert_eq!((to_katakana(0x829e), to_katakana(0x8340)), (0x829e, 0x8340));
    }
}
