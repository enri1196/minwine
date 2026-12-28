//! The `_mbs*` string functions' logic (D865): strings of the multibyte
//! code page, whose lead bytes `lead` names. A character is one byte, or a
//! lead byte and the byte after it, whose value is `lead << 8 | trail` (as
//! `_mbschr` takes it, D796). A lead byte with nothing after it (the
//! terminator) is a half character, which most functions leave out; what the
//! others do with it is native runs C24 and C26 (D1463).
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

/// Whether a character begins at byte `at` of `s`.
pub fn begins_at(s: &[u8], at: usize, lead: impl Fn(u8) -> bool + Copy) -> bool {
    let mut i = 0;
    while i < at.min(s.len()) {
        i += width(s[i], lead);
    }
    i == at
}

/// Whether `s` ends in half a character.
pub fn cut(s: &[u8], lead: impl Fn(u8) -> bool + Copy) -> bool {
    whole(s, lead) < s.len()
}

/// Whether character `c` is one of the characters of `set`.
fn in_set(c: u32, set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> bool {
    chars(set, lead).any(|(_, x)| x == c)
}

/// `_mbsspn` (Learn "strspn, wcsspn, _mbsspn"): the bytes of the leading
/// characters of `s` that are all in `set`. Half a character in the set of this
/// function and the next two stands for every one.
pub fn spn(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    if cut(set, lead) {
        return s.len();
    }
    chars(s, lead).find(|&(_, c)| !in_set(c, set, lead)).map_or_else(|| whole(s, lead), |(at, _)| at)
}

/// `_mbscspn` (Learn "strcspn, wcscspn, _mbscspn"): the bytes of the
/// leading characters of `s` none of which is in `set`, half a one at the end
/// among them.
pub fn cspn(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    if cut(set, lead) { 0 } else { pbrk(s, set, lead).unwrap_or(s.len()) }
}

/// `_mbspbrk` (Learn "strpbrk, wcspbrk, _mbspbrk"): the offset of the first
/// character of `s` that is in `set`.
pub fn pbrk(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> Option<usize> {
    if cut(set, lead) {
        return (!s.is_empty()).then_some(0);
    }
    chars(s, lead).find(|&(_, c)| in_set(c, set, lead)).map(|(at, _)| at)
}

/// `_mbsrchr` (Learn "strrchr, wcsrchr, _mbsrchr"): the offset of the last
/// character equal to `c`; 0 finds the terminator, at `s.len()`, and so does
/// any that is not there when half a character ends `s`.
pub fn rchr(s: &[u8], c: u32, lead: impl Fn(u8) -> bool + Copy) -> Option<usize> {
    if c == 0 {
        return Some(s.len());
    }
    chars(s, lead).filter(|&(_, x)| x == c).last().map(|(at, _)| at).or_else(|| cut(s, lead).then_some(s.len()))
}

/// `_mbsstr` (Learn "strstr, wcsstr, _mbsstr"): the offset of the first
/// occurrence of `sub` that starts on a character of `s`; an empty `sub`
/// is found at 0. Half a character that ends `sub` is found as the first byte of a whole one
/// too (native run C26).
pub fn find(s: &[u8], sub: &[u8], lead: impl Fn(u8) -> bool + Copy) -> Option<usize> {
    if sub.is_empty() {
        return Some(0);
    }
    chars(s, lead).map(|(at, _)| at).chain([whole(s, lead)]).find(|&at| s[at..].starts_with(sub))
}

/// `_mbscmp` and the functions that compare without case (Learn "strcmp,
/// wcscmp, _mbscmp", "_stricmp, ..., _mbsicmp"): character by character, by
/// what `fold` makes of each; -1, 0 or 1. `None` when they come to one of
/// which it makes nothing.
pub fn cmp(a: &[u8], b: &[u8], lead: impl Fn(u8) -> bool + Copy, fold: impl Fn(u32) -> Option<u32>) -> Option<i32> {
    let (mut x, mut y) = (chars(a, lead), chars(b, lead));
    let next = |c: Option<(usize, u32)>| c.map_or(Some(None), |(_, c)| fold(c).map(Some));
    loop {
        // The end is before every character.
        let (p, q) = (next(x.next())?, next(y.next())?);
        if p != q {
            return Some(if p < q { -1 } else { 1 });
        }
        if p.is_none() {
            return Some(0);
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
/// the terminator.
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

/// `_mbslwr`, `_mbsupr` and their `_s` forms (Learn): each character of the
/// `n`-byte string through `map`, in place, a double-byte one to a double-byte
/// one. At one that `page` has not, half a one among them, the string is
/// emptied and the answer is false; those before it are mapped by then.
pub fn map_case<B: Bytes + ?Sized>(s: &mut B, n: usize, page: Page, map: impl Fn(u32) -> u32) -> bool {
    let mut i = 0;
    while i < n {
        let b = s.get(i);
        if !page.lead(b) {
            let m = map(b.into()) as u8;
            if m != b {
                s.set(i, m);
            }
            i += 1;
            continue;
        }
        let c = u32::from(b) << 8 | if i + 1 < n { u32::from(s.get(i + 1)) } else { 0 };
        if !page.assigned(c) {
            s.set(0, 0);
            return false;
        }
        let m = map(c);
        if m != c {
            s.set(i, (m >> 8) as u8);
            s.set(i + 1, m as u8);
        }
        i += 2;
    }
    true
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

/// The byte of `_mbcasemap` for `unit`, the other case of one of single-byte
/// page `cp`'s letters, where the page lacks it: a letter near it, else `?`.
/// The table gives run 51923981536's checksums of the maps of 437 and 28591,
/// which no other choice among the likely bytes does.
pub fn best_fit(cp: u32, unit: u16) -> u8 {
    match (cp, unit) {
        // A capital without its accent.
        (437 | 28591, 0x178) => b'Y',
        (437, 0xc0..=0xc2) => b'A',
        (437, 0xc8 | 0xca | 0xcb) => b'E',
        (437, 0xcc..=0xcf) => b'I',
        (437, 0xd2..=0xd4) => b'O',
        (437, 0xd9..=0xdb) => b'U',
        // A capital that only has its small letter in the page: U+0191 and
        // Alpha, Delta, Epsilon, Pi, Tau. The small gamma, theta and omega
        // have no byte near them.
        (437, 0x191) => 0x9f,
        (1252, 0x191) => 0x83,
        (437, 0x391) => 0xe0,
        (437, 0x394) => 0xeb,
        (437, 0x395) => 0xee,
        (437, 0x3a0) => 0xe3,
        (437, 0x3a4) => 0xe7,
        _ => b'?',
    }
}

/// A lowercase letter of the single-byte pages without an uppercase one: it
/// is its own other case in `_mbcasemap`.
pub fn caseless_lower(unit: u16) -> bool {
    matches!(unit, 0xaa | 0xb5 | 0xba | 0xdf | 0x207f)
}

/// A multibyte code page as the `_mbs*`, `_mbc*` and `_ismb*` functions
/// read it: `_setmbcp`'s page of a CRT state, or a `_locale_t`'s code page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page(pub u32);

impl Page {
    /// A lead byte: D210's observed ranges, none on another page.
    pub fn lead(self, b: u8) -> bool {
        crate::classification::mbb_lead(self.0, u32::from(b))
    }

    /// A trail byte, as `_ismbbtrail` answers on Windows (D897, r3
    /// `mbcs-<page>-trail`): 932 0x40 to 0x7E and 0x80 to 0xFC (Learn's
    /// too); 936 0x40 to 0xFE; 949 0x41 to 0xFE; 950 0x40 to 0x7E and 0xA1
    /// to 0xFE; 1361 0x31 to 0x7E and 0x81 to 0xFE. A page without lead
    /// bytes has none.
    pub fn trail(self, b: u8) -> bool {
        match self.0 {
            932 => matches!(b, 0x40..=0x7e | 0x80..=0xfc),
            936 => matches!(b, 0x40..=0xfe),
            949 => matches!(b, 0x41..=0xfe),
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

    /// Whether the page has the double-byte character `c`. Of 932 by Microsoft's
    /// published table: the JIS rows, NEC's row 13 and its selection of IBM's
    /// characters, IBM's, and the private ones; of the other pages every
    /// [`legal`](Page::legal) one (inferred).
    pub fn assigned(self, c: u32) -> bool {
        self.legal(c)
            && (!self.kanji()
                || class_932(c) != 0
                || matches!(c,
                    0x8740..=0x875d | 0x875f..=0x8775 | 0x877e | 0x8780..=0x879c
                    | 0xed40..=0xeeec | 0xeeef..=0xeefc | 0xf040..=0xf9fc | 0xfa40..=0xfc4b))
    }

    /// The other case, as `upper` says, of double-byte letter `c`: 932's wide Latin,
    /// Greek and Cyrillic ones (native run C26). Windows' `_mbctolower` also gives one of
    /// two equal characters of NEC and IBM for the other, and this does not.
    pub fn double_case(self, c: u32, upper: bool) -> u32 {
        if !self.kanji() {
            return c;
        }
        match (c, upper) {
            (0x8260..=0x8279, false) => c + 0x21,
            (0x8281..=0x829a, true) => c - 0x21,
            (0x839f..=0x83b6, false) => c + 0x20,
            (0x83bf..=0x83d6, true) => c - 0x20,
            // The small ones leave out 0x7F.
            (0x8440..=0x844e, false) => c + 0x30,
            (0x844f..=0x8460, false) => c + 0x31,
            (0x8470..=0x847e, true) => c - 0x30,
            (0x8480..=0x8491, true) => c - 0x31,
            _ => c,
        }
    }

    /// Whether `c` is a character by itself: a byte that is no lead byte, or a lead byte
    /// and any other but 0, as the `_mbsset_s` forms want it (native runs C16 and C17).
    pub fn valid(self, c: u32) -> bool {
        if c <= 0xff { !self.lead(c as u8) } else { self.lead((c >> 8) as u8) && c & 0xff != 0 }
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
/// ignored); the terminator at `count` is `_MBC_ILLEGAL`, and one before it
/// `None`, for the caller to report. On a page without lead bytes every byte is
/// `_MBC_SINGLE`, the terminator too (D897, r3 `mbcs-0-mbsbtype-*-at-nul
/// result=0`).
pub fn string_byte_type(
    at: impl Fn(usize) -> u8,
    count: usize,
    page: Page,
    single: impl Fn(u8) -> bool,
) -> Option<i32> {
    if !(0..=255u8).any(|b| page.lead(b)) {
        return Some(MBC_SINGLE);
    }
    let mut t = MBC_ILLEGAL;
    for i in 0..=count {
        let b = at(i);
        if b == 0 {
            return (i == count).then_some(MBC_ILLEGAL);
        }
        t = byte_type(page, b, t, single(b));
    }
    Some(t)
}

/// `_mbsnbcnt` (Learn): the bytes of the first `count` characters of `s`.
pub fn nbcnt(s: &[u8], count: usize, lead: impl Fn(u8) -> bool + Copy) -> usize {
    chars(s, lead).take(count).last().map_or(0, |(at, c)| at + if c > 0xff { 2 } else { 1 })
}

/// `_mbsnccnt` (Learn): the characters wholly in the first `count` bytes
/// of `s`; a double-byte character whose lead byte is the last one counted
/// does not count (D897, r3 `mbcs-932-mbsnccnt-lead-last result=1`).
pub fn nccnt(s: &[u8], count: usize, lead: impl Fn(u8) -> bool + Copy) -> usize {
    chars(s, lead).take_while(|&(at, c)| at + if c > 0xff { 2 } else { 1 } <= count).count()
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
/// double-byte delimiter after the token is two bytes the caller clears. Half
/// a character in `set` is none.
pub fn token(s: &[u8], set: &[u8], lead: impl Fn(u8) -> bool + Copy) -> Option<(usize, usize, usize)> {
    let set = &set[..whole(set, lead)];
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
/// arithmetic, the upper half of `c` left out (native run C24). `None` outside
/// that range (`EILSEQ`).
pub fn jis_to_jms(c: u32) -> Option<u32> {
    let (h, l) = (c >> 8 & 0xff, c & 0xff);
    if !(0x21..=0x7e).contains(&h) || !(0x21..=0x7e).contains(&l) {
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

// ------------------------------------- `_mbbtombc` and `_mbctombb` (D897)

/// `_mbbtombc` on code page 932 of 0x20 to 0x7E (r3 `mbctombb-932-bbtombc-20` to `-70`).
const BBTOMBC_20: [u16; 95] = [
    0x8140, 0x8149, 0x8168, 0x8194, 0x8190, 0x8193, 0x8195, 0x8166, 0x8169, 0x816a, 0x8196, 0x817b, 0x8143, 0x817c,
    0x8144, 0x815e, 0x824f, 0x8250, 0x8251, 0x8252, 0x8253, 0x8254, 0x8255, 0x8256, 0x8257, 0x8258, 0x8146, 0x8147,
    0x8183, 0x8181, 0x8184, 0x8148, 0x8197, 0x8260, 0x8261, 0x8262, 0x8263, 0x8264, 0x8265, 0x8266, 0x8267, 0x8268,
    0x8269, 0x826a, 0x826b, 0x826c, 0x826d, 0x826e, 0x826f, 0x8270, 0x8271, 0x8272, 0x8273, 0x8274, 0x8275, 0x8276,
    0x8277, 0x8278, 0x8279, 0x816d, 0x818f, 0x816e, 0x814f, 0x8151, 0x8165, 0x8281, 0x8282, 0x8283, 0x8284, 0x8285,
    0x8286, 0x8287, 0x8288, 0x8289, 0x828a, 0x828b, 0x828c, 0x828d, 0x828e, 0x828f, 0x8290, 0x8291, 0x8292, 0x8293,
    0x8294, 0x8295, 0x8296, 0x8297, 0x8298, 0x8299, 0x829a, 0x816f, 0x8162, 0x8170, 0x8150,
];

/// `_mbbtombc` on code page 932 of 0xA1 to 0xDF (r3 `mbctombb-932-bbtombc-a1` to `-d1`).
const BBTOMBC_A1: [u16; 63] = [
    0x8142, 0x8175, 0x8176, 0x8141, 0x8145, 0x8392, 0x8340, 0x8342, 0x8344, 0x8346, 0x8348, 0x8383, 0x8385, 0x8387,
    0x8362, 0x815b, 0x8341, 0x8343, 0x8345, 0x8347, 0x8349, 0x834a, 0x834c, 0x834e, 0x8350, 0x8352, 0x8354, 0x8356,
    0x8358, 0x835a, 0x835c, 0x835e, 0x8360, 0x8363, 0x8365, 0x8367, 0x8369, 0x836a, 0x836b, 0x836c, 0x836d, 0x836e,
    0x8371, 0x8374, 0x8377, 0x837a, 0x837d, 0x837e, 0x8380, 0x8381, 0x8382, 0x8384, 0x8386, 0x8388, 0x8389, 0x838a,
    0x838b, 0x838c, 0x838d, 0x838f, 0x8393, 0x814a, 0x814b,
];

/// `_mbctombb` on code page 932 of 0x8140 to 0x8197 (r3 `mbctombb-932-ctombb-8140` to `-8190`).
const CTOMBB_8140: [u16; 88] = [
    0x0020, 0x00a4, 0x00a1, 0x002c, 0x002e, 0x00a5, 0x003a, 0x003b, 0x003f, 0x0021, 0x00de, 0x00df, 0x814c, 0x814d,
    0x814e, 0x005e, 0x007e, 0x005f, 0x8152, 0x8153, 0x8154, 0x8155, 0x8156, 0x8157, 0x8158, 0x8159, 0x815a, 0x00b0,
    0x815c, 0x815d, 0x002f, 0x815f, 0x8160, 0x8161, 0x007c, 0x8163, 0x8164, 0x0060, 0x0027, 0x8167, 0x0022, 0x0028,
    0x0029, 0x816b, 0x816c, 0x005b, 0x005d, 0x007b, 0x007d, 0x8171, 0x8172, 0x8173, 0x8174, 0x00a2, 0x00a3, 0x8177,
    0x8178, 0x8179, 0x817a, 0x002b, 0x002d, 0x817d, 0x817e, 0x817f, 0x8180, 0x003d, 0x8182, 0x003c, 0x003e, 0x8185,
    0x8186, 0x8187, 0x8188, 0x8189, 0x818a, 0x818b, 0x818c, 0x818d, 0x818e, 0x005c, 0x0024, 0x8191, 0x8192, 0x0025,
    0x0023, 0x0026, 0x002a, 0x0040,
];

/// `_mbctombb` on code page 932 of 0x824F to 0x829A (r3 `mbctombb-932-ctombb-824f` to `-828f`).
const CTOMBB_824F: [u16; 76] = [
    0x0030, 0x0031, 0x0032, 0x0033, 0x0034, 0x0035, 0x0036, 0x0037, 0x0038, 0x0039, 0x8259, 0x825a, 0x825b, 0x825c,
    0x825d, 0x825e, 0x825f, 0x0041, 0x0042, 0x0043, 0x0044, 0x0045, 0x0046, 0x0047, 0x0048, 0x0049, 0x004a, 0x004b,
    0x004c, 0x004d, 0x004e, 0x004f, 0x0050, 0x0051, 0x0052, 0x0053, 0x0054, 0x0055, 0x0056, 0x0057, 0x0058, 0x0059,
    0x005a, 0x827a, 0x827b, 0x827c, 0x827d, 0x827e, 0x827f, 0x8280, 0x0061, 0x0062, 0x0063, 0x0064, 0x0065, 0x0066,
    0x0067, 0x0068, 0x0069, 0x006a, 0x006b, 0x006c, 0x006d, 0x006e, 0x006f, 0x0070, 0x0071, 0x0072, 0x0073, 0x0074,
    0x0075, 0x0076, 0x0077, 0x0078, 0x0079, 0x007a,
];

/// `_mbctombb` on code page 932 of 0x8340 to 0x8396 (r3 `mbctombb-932-ctombb-8340` to `-8390`).
const CTOMBB_8340: [u16; 87] = [
    0x00a7, 0x00b1, 0x00a8, 0x00b2, 0x00a9, 0x00b3, 0x00aa, 0x00b4, 0x00ab, 0x00b5, 0x00b6, 0x00b6, 0x00b7, 0x00b7,
    0x00b8, 0x00b8, 0x00b9, 0x00b9, 0x00ba, 0x00ba, 0x00bb, 0x00bb, 0x00bc, 0x00bc, 0x00bd, 0x00bd, 0x00be, 0x00be,
    0x00bf, 0x00bf, 0x00c0, 0x00c0, 0x00c1, 0x00c1, 0x00af, 0x00c2, 0x00c2, 0x00c3, 0x00c3, 0x00c4, 0x00c4, 0x00c5,
    0x00c6, 0x00c7, 0x00c8, 0x00c9, 0x00ca, 0x00ca, 0x00ca, 0x00cb, 0x00cb, 0x00cb, 0x00cc, 0x00cc, 0x00cc, 0x00cd,
    0x00cd, 0x00cd, 0x00ce, 0x00ce, 0x00ce, 0x00cf, 0x00d0, 0x837f, 0x00d1, 0x00d2, 0x00d3, 0x00ac, 0x00d4, 0x00ad,
    0x00d5, 0x00ae, 0x00d6, 0x00d7, 0x00d8, 0x00d9, 0x00da, 0x00db, 0x00dc, 0x00dc, 0x00b2, 0x00b4, 0x00a6, 0x00dd,
    0x00b3, 0x00b6, 0x00b9,
];

/// `_mbbtombc` (D897): on code page 932 a single byte 0x20 to 0x7E or 0xA1
/// to 0xDF becomes its double-byte form, as r3 shows Windows' table; on
/// every other page, and for any other `c`, `c` (Learn "_mbbtombc": "it
/// returns c"; r3 `mbctombb-0-bbtombc identity=yes`; the other double-byte
/// pages inferred).
pub fn bbtombc(page: Page, c: u32) -> u32 {
    if !page.kanji() {
        return c;
    }
    match c {
        0x20..=0x7e => u32::from(BBTOMBC_20[(c - 0x20) as usize]),
        0xa1..=0xdf => u32::from(BBTOMBC_A1[(c - 0xa1) as usize]),
        _ => c,
    }
}

/// `_mbctombb` (D897): on code page 932 the double-byte characters r3
/// shows become Windows' single bytes (some, as the voiced katakana, the
/// byte of their unvoiced form; others stay); every other `c` and every
/// other page give `c` (Learn "_mbctombb": "otherwise it returns c";
/// outside r3's three ranges inferred).
pub fn ctombb(page: Page, c: u32) -> u32 {
    if !page.kanji() {
        return c;
    }
    match c {
        0x8140..=0x8197 => u32::from(CTOMBB_8140[(c - 0x8140) as usize]),
        0x824f..=0x829a => u32::from(CTOMBB_824F[(c - 0x824f) as usize]),
        0x8340..=0x8396 => u32::from(CTOMBB_8340[(c - 0x8340) as usize]),
        _ => c,
    }
}

// ------------------------------- double-byte classes on code page 932 (D897)

/// [`class_932`]'s classes.
pub const DB_ALPHA: u8 = 0x01;
pub const DB_UPPER: u8 = 0x02;
pub const DB_LOWER: u8 = 0x04;
pub const DB_DIGIT: u8 = 0x08;
pub const DB_SPACE: u8 = 0x10;
pub const DB_PUNCT: u8 = 0x20;
pub const DB_BLANK: u8 = 0x40;

/// The classes of a legal double-byte character of code page 932, as the
/// `_ismbc*` functions answer for it (D897). r3 observes `_ismbcalpha` and
/// `_ismbcupper(0x8260)`, `_ismbclower(0x8281)`, `_ismbcdigit(0x824F)`,
/// `_ismbcspace(0x8140)`, `_ismbcprint(0x8140)`, not `_ismbcgraph(0x8140)`,
/// and `_ismbcpunct(0x8141)`: the Unicode classes of the characters, which
/// Learn's tables do not give. The rest is inferred from JIS X 0208's
/// published layout, each row classed as those samples are: row 1 the
/// ideographic space (white space and blank) and symbols (punctuation; the
/// iteration and length marks and the ideographic marks of 0x8152 to
/// 0x815B letters), row 2's assigned symbols, row 3's full-width digits and
/// Latin letters, rows 4 and 5 kana, rows 6 and 7 Greek and Cyrillic
/// letters with their case, row 8 box drawing, and the kanji of levels 1
/// and 2 letters. Vendor rows (NEC, IBM) are not classed.
pub fn class_932(c: u32) -> u8 {
    if !Page(932).legal(c) {
        return 0;
    }
    match c {
        0x8140 => DB_SPACE | DB_BLANK,
        0x8152..=0x8155 | 0x8158..=0x815b => DB_ALPHA,
        0x8141..=0x81ac | 0x81b8..=0x81bf | 0x81c8..=0x81ce | 0x81da..=0x81e8 | 0x81f0..=0x81f7 | 0x81fc => DB_PUNCT,
        0x824f..=0x8258 => DB_DIGIT,
        0x8260..=0x8279 | 0x839f..=0x83b6 | 0x8440..=0x8460 => DB_ALPHA | DB_UPPER,
        0x8281..=0x829a | 0x83bf..=0x83d6 | 0x8470..=0x8491 => DB_ALPHA | DB_LOWER,
        0x829f..=0x82f1 | 0x8340..=0x8396 | 0x889f..=0x9872 | 0x989f..=0xeaa4 => DB_ALPHA,
        0x849f..=0x84be => DB_PUNCT,
        _ => 0,
    }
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
        // Half a character at the end (native runs C24 and C26).
        assert_eq!(spn(&[b'a', 0x82], b"a", sjis), 1);
        assert_eq!(cspn(&[b'a', 0x82], b"b", sjis), 2);
        assert_eq!(pbrk(&[b'a', 0x82], b"b", sjis), None);
        // One in the set stands for every character.
        for s in [&b"aB\x82"[..], b"aB\x82`zZ", b"\x82", b"\xb1zZ"] {
            assert_eq!((spn(s, b"q\x82", sjis), cspn(s, b"q\x82", sjis)), (s.len(), 0));
        }
        assert_eq!((pbrk(b"aB", b"q\x82", sjis), pbrk(b"\x82", b"q\x82", sjis)), (Some(0), Some(0)));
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
        // Half a character at the end (native run C26).
        let cut = b"aB\x82";
        assert_eq!(
            (rchr(cut, 0x71, sjis), rchr(cut, 0x61, sjis), rchr(b"\x82", 0x61, sjis)),
            (Some(3), Some(0), Some(1))
        );
        assert_eq!(
            (find(cut, b"\x82", sjis), find(cut, b"B\x82", sjis), find(b"\x82", b"\x82", sjis)),
            (Some(2), Some(1), Some(0))
        );
        assert_eq!((find(b"aB\x82/zZ", b"\x82", sjis), find(b"\x81\x82", b"\x82", sjis)), (Some(2), None));
    }

    #[test]
    fn comparisons() {
        let id = Some;
        let low = |c: u32| Some(if (0x41..=0x5a).contains(&c) { c + 0x20 } else { c });
        let cmp = |a: &[u8], b: &[u8], lead: fn(u8) -> bool, fold: fn(u32) -> Option<u32>| {
            super::cmp(a, b, lead, fold).unwrap_or(i32::MAX)
        };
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
        // `_mbsicmp` on 932 (native run C26).
        let page =
            |c: u32| if c > 0xff { Page(932).assigned(c).then(|| Page(932).double_case(c, false)) } else { Some(c) };
        assert_eq!(cmp(b"\x82`z", b"\x82\x81z", sjis, page), 0);
        assert_eq!(cmp(b"\x82`z", b"\x82\x82z", sjis, page), -1);
        for bad in [&b"a\x82/"[..], b"a\x81\xad"] {
            assert_eq!((cmp(b"a\x82", bad, sjis, page), cmp(bad, b"a\x82`", sjis, page)), (i32::MAX, i32::MAX));
            assert_eq!((cmp(bad, b"", sjis, page), cmp(bad, b"b", sjis, page)), (1, -1), "not reached");
        }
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
    fn case_in_place() {
        extern crate alloc;
        // Native run C26's texts on 932, `_mbslwr` and `_mbsupr`.
        let page = Page(932);
        let map = |s: &str, upper: bool| {
            let mut s: alloc::vec::Vec<u8> = s.chars().map(|c| c as u8).collect();
            let single = |c: u32| if upper { (c as u8).to_ascii_uppercase() } else { (c as u8).to_ascii_lowercase() };
            let n = s.len();
            let whole =
                map_case(&mut s[..], n, page, |c| if c > 0xff { page.double_case(c, upper) } else { single(c).into() });
            (whole, s)
        };
        assert_eq!(map("aB\u{82}`zZ", false), (true, b"ab\x82\x81zz".to_vec()));
        assert_eq!(map("aB\u{82}\u{81}zZ", true), (true, b"AB\x82`ZZ".to_vec()));
        assert_eq!(map("aB\u{82}", false), (false, b"\0b\x82".to_vec()));
        assert_eq!(map("aB\u{82}/zZ", true), (false, b"\0B\x82/zZ".to_vec()));
        assert_eq!(map("aB\u{81}\u{ad}zZ", false), (false, b"\0b\x81\xadzZ".to_vec()));
        let mut s = [b'a', 0x82, b'a'];
        assert!(map_case(&mut s[..], 3, Page(0), |c| (c as u8).to_ascii_uppercase().into()));
        assert_eq!(s, [b'A', 0x82, b'A']);
    }

    #[test]
    fn double_byte_letters_have_two_cases() {
        // The ends of the ranges of native run C26's "other cases of page 932".
        let page = Page(932);
        for (upper, lower) in [
            (0x8260, 0x8281),
            (0x8279, 0x829a),
            (0x839f, 0x83bf),
            (0x83b6, 0x83d6),
            (0x8440, 0x8470),
            (0x844e, 0x847e),
            (0x844f, 0x8480),
            (0x8460, 0x8491),
        ] {
            assert_eq!((page.double_case(upper, false), page.double_case(lower, true)), (lower, upper));
            assert_eq!((page.double_case(upper, true), page.double_case(lower, false)), (upper, lower));
            assert_eq!(Page(936).double_case(upper, false), upper);
        }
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
        assert!(
            p.valid(0x41)
                && !p.valid(0x81)
                && p.valid(0x82a0)
                && p.valid(0x827f)
                && !p.valid(0x8200)
                && !p.valid(0x15c)
        );
        let none = Page(0);
        assert_eq!((0..=255u8).map(|b| none.bits(b)).max(), Some(0));
        assert!(none.valid(0x81) && !none.valid(0x8140));
        // The other double-byte pages: lead bytes from D210 (1361's from
        // r3), trail bytes from r3 (D897).
        assert_eq!(Page(936).bits(0x81), M1 | M2);
        assert_eq!(Page(949).bits(0x5b), M2);
        assert_eq!(Page(950).bits(0x80), 0);
    }

    /// The pages' `_ismbblead` and `_ismbbtrail` ranges, as r3 prints them
    /// (`mbcs-<page>-lead` and `-trail`, D897).
    #[test]
    fn lead_and_trail_ranges_match_r3() {
        extern crate std;
        use std::{format, string::String, vec::Vec};
        fn ranges(f: impl Fn(u8) -> bool) -> String {
            let mut out = Vec::new();
            let mut start = None;
            for c in 0..=256u16 {
                let inside = c < 256 && f(c as u8);
                match (inside, start) {
                    (true, None) => start = Some(c),
                    (false, Some(s)) => {
                        out.push(if c - 1 == s { format!("{s:02x}") } else { format!("{s:02x}-{:02x}", c - 1) });
                        start = None;
                    }
                    _ => {}
                }
            }
            if out.is_empty() { "none".into() } else { out.join(",") }
        }
        for (page, lead, trail) in [
            (932, "81-9f,e0-fc", "40-7e,80-fc"),
            (936, "81-fe", "40-fe"),
            (949, "81-fe", "41-fe"),
            (950, "81-fe", "40-7e,a1-fe"),
            (1361, "81-d3,d8-de,e0-f9", "31-7e,81-fe"),
        ] {
            let p = Page(page);
            assert_eq!(ranges(|b| p.lead(b)), lead, "{page} lead");
            assert_eq!(ranges(|b| p.trail(b)), trail, "{page} trail");
        }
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
        let types: [Option<i32>; 6] = core::array::from_fn(|i| string_byte_type(at, i, p, print));
        assert_eq!(types[..5], [MBC_SINGLE, MBC_LEAD, MBC_TRAIL, MBC_SINGLE, MBC_ILLEGAL].map(Some));
        assert_eq!(types[5], None, "past the end (native run C26)");
        // A page without lead bytes: every byte single, the terminator too
        // (r3 `mbcs-0-mbsbtype-*`, D897).
        assert_eq!(string_byte_type(at, 2, Page(0), print), Some(MBC_SINGLE));
        assert_eq!(string_byte_type(at, 4, Page(0), print), Some(MBC_SINGLE));
    }

    #[test]
    fn counts_and_steps() {
        let s = [b'a', 0x82, 0xa0, b'b', 0x83];
        assert_eq!((nbcnt(&s, 0, sjis), nbcnt(&s, 1, sjis), nbcnt(&s, 2, sjis), nbcnt(&s, 9, sjis)), (0, 1, 3, 4));
        // A character whose lead byte is the last counted does not count
        // (r3 `mbcs-932-mbsnccnt-lead-last result=1`, D897).
        assert_eq!((nccnt(&s, 0, sjis), nccnt(&s, 1, sjis), nccnt(&s, 2, sjis), nccnt(&s, 3, sjis)), (0, 1, 1, 2));
        assert_eq!(nccnt(&s, 9, sjis), 3);
        assert_eq!((char_count(&s, sjis), char_count(&s, none)), (3, 5));
        assert!(begins_at(&s, 1, sjis) && !begins_at(&s, 2, sjis) && begins_at(&s, 2, none));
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
        // Half a character in the set is none (native run C26).
        assert_eq!(token(b"aB\x82/zZ", b"z\x82", sjis), Some((0, 4, 5)));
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
        for bad in [0x2020, 0x217f, 0x7f21, 0x41] {
            assert_eq!(jis_to_jms(bad), None);
        }
        assert_eq!(jis_to_jms(0x12121), Some(0x8140), "the upper half does not count (native run C24)");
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

    /// The 932 tables against r3's lines, read from the filed run (D897).
    #[test]
    fn mbbtombc_and_mbctombb_match_r3() {
        let run = include_str!(
            "../../../docs/m11-evidence/os-twins/run-49779783655/m11_os_twins_probe3/m11_os_twins_probe3-stdout.txt"
        );
        let p = Page(932);
        let (mut bb, mut cb, mut cr) = (0, 0, 0);
        for line in run.lines() {
            let Some(rest) = line.strip_prefix("observe mbctombb-932-") else { continue };
            let (name, values) = rest.split_once(' ').unwrap();
            let (kind, first) = name.rsplit_once('-').unwrap();
            let first = u32::from_str_radix(first, 16).unwrap();
            // The inputs of a row: consecutive, past 0x7E or 0xDF never.
            for (k, v) in values.split(' ').enumerate() {
                let v = u32::from_str_radix(v, 16).unwrap();
                let c = first + k as u32;
                match kind {
                    "bbtombc" => {
                        assert_eq!(bbtombc(p, c), v, "bbtombc {c:x}");
                        bb += 1;
                    }
                    "ctombb-of-bbtombc" => {
                        assert_eq!(ctombb(p, bbtombc(p, c)), v, "ctombb of {c:x}");
                        cb += 1;
                    }
                    "ctombb" => {
                        assert_eq!(ctombb(p, c), v, "ctombb {c:x}");
                        cr += 1;
                    }
                    _ => {}
                }
            }
        }
        assert_eq!((bb, cb, cr), (158, 158, 251));
        // Page 0 is the identity (r3 `mbctombb-0-*`).
        for c in [0x20, 0x41, 0xa1, 0x8140, 0x8260] {
            assert_eq!((bbtombc(Page(0), c), ctombb(Page(0), c)), (c, c));
        }
        assert_eq!((bbtombc(p, 0x7f), ctombb(p, 0x829f)), (0x7f, 0x829f));
    }

    /// r3's double-byte classes (`mbcs-932-ismbc*`, D897).
    #[test]
    fn double_byte_classes_on_932() {
        assert_eq!(class_932(0x8260), DB_ALPHA | DB_UPPER);
        assert_eq!(class_932(0x8281), DB_ALPHA | DB_LOWER);
        assert_eq!(class_932(0x824f), DB_DIGIT);
        assert_eq!(class_932(0x8140), DB_SPACE | DB_BLANK);
        assert_eq!(class_932(0x8141), DB_PUNCT);
        assert_eq!(
            (class_932(0x82a0), class_932(0x889f), class_932(0x817f), class_932(0x8259)),
            (DB_ALPHA, DB_ALPHA, 0, 0)
        );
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
