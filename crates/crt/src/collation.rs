//! CompareStringW's linguistic order (D185): the Unicode Collation
//! Algorithm over the root DUCET 16.0.0 table, with Learn's word sort and
//! the CompareStringEx flags, without guest memory or allocation.
//!
//! The strings are read as UTF-16 through `Fn(usize) -> u16` (guest buffers
//! may be unaligned). Each is turned lazily into collation elements and the
//! two element streams are compared level by level (UTS #10 section 7):
//! primary (Learn's "alphanumeric" weights), secondary (diacritics),
//! tertiary (case, width, kana), then Learn's word-sort special level for
//! the hyphen and the apostrophe.

use crate::nls::{
    LINGUISTIC_IGNORECASE, LINGUISTIC_IGNOREDIACRITIC, NORM_IGNORECASE, NORM_IGNOREKANATYPE, NORM_IGNORENONSPACE,
    NORM_IGNORESYMBOLS, NORM_IGNOREWIDTH, SORT_DIGITSASNUMBERS, SORT_STRINGSORT,
};
use core::cmp::Ordering;
use core::ops::RangeInclusive;

#[path = "collation_data.rs"]
mod data;

const APOSTROPHE: u32 = 0x27;
const HYPHEN: u32 = 0x2D;
/// SINGLE and CONTRACTIONS entry bits (see the generated table).
const SYMBOL: u32 = 0x40;
const STARTER: u32 = 0x20;
const COUNT: u32 = 0x1F;

/// The flags as the element streams use them.
#[derive(Clone, Copy)]
struct Opts {
    /// Word sort: the hyphen and the apostrophe weigh only at the special
    /// level (Learn, "Handling Sorting in Your Applications").
    word: bool,
    ignore_symbols: bool,
    numbers: bool,
    width: bool,
    kana: bool,
    string: bool,
}

impl Opts {
    fn of(flags: u32) -> Opts {
        let ignore_symbols = flags & NORM_IGNORESYMBOLS != 0;
        Opts {
            word: flags & SORT_STRINGSORT == 0 && !ignore_symbols,
            ignore_symbols,
            numbers: flags & SORT_DIGITSASNUMBERS != 0,
            width: flags & NORM_IGNOREWIDTH != 0,
            kana: flags & NORM_IGNOREKANATYPE != 0,
            string: flags & SORT_STRINGSORT != 0 && !ignore_symbols,
        }
    }
}

fn primary(e: u32) -> u32 {
    e >> 16
}

fn secondary(e: u32) -> u32 {
    (e >> 5) & 0x1FF
}

fn tertiary(e: u32) -> u32 {
    e & 0x1F
}

/// The code point at unit `i` and its length in units. An unpaired
/// surrogate stays a surrogate value, which no table lists: it weighs
/// nothing, as Learn says of unassigned code points (D185 choice).
fn decode(s: &impl Fn(usize) -> u16, n: usize, i: usize) -> (u32, usize) {
    let u = u32::from(s(i));
    if (0xD800..0xDC00).contains(&u) && i + 1 < n {
        let v = u32::from(s(i + 1));
        if (0xDC00..0xE000).contains(&v) {
            return (0x10000 + ((u - 0xD800) << 10) + (v - 0xDC00), 2);
        }
    }
    (u, 1)
}

/// NORM_IGNOREWIDTH (the `<wide>`/`<narrow>` counterpart) and
/// NORM_IGNOREKANATYPE (katakana as hiragana, Unicode's parallel layout).
fn fold(cp: u32, o: Opts) -> u32 {
    let mut c = cp;
    if o.width
        && let Ok(i) = data::WIDTH.binary_search_by_key(&c, |&(f, _)| f)
    {
        c = data::WIDTH[i].1;
    }
    if o.kana && matches!(c, 0x30A1..=0x30F6 | 0x30FD..=0x30FE) {
        c -= 0x60;
    }
    c
}

fn single(cp: u32) -> Option<u32> {
    data::SINGLE.binary_search_by_key(&cp, |&(c, _)| c).ok().map(|i| data::SINGLE[i].1)
}

fn contraction(seq: [u32; 3]) -> Option<u32> {
    data::CONTRACTIONS.binary_search_by_key(&seq, |&(s, _)| s).ok().map(|i| data::CONTRACTIONS[i].1)
}

fn slice(entry: u32) -> &'static [u32] {
    let start = (entry >> 7) as usize;
    &data::ELEMENTS[start..start + (entry & COUNT) as usize]
}

/// UTS #10 section 10.1.3 implicit weights, or `None` for a code point
/// that weighs nothing (unassigned, noncharacter, surrogate).
fn implicit(cp: u32) -> Option<[u32; 2]> {
    let i = data::IMPLICIT.partition_point(|&(_, last, _, _)| last < cp);
    let &(first, _, base, start) = data::IMPLICIT.get(i)?;
    if cp < first {
        return None;
    }
    let (a, b) = if start == 0 {
        (u32::from(base) + (cp >> 15), (cp & 0x7FFF) | 0x8000)
    } else {
        (u32::from(base), (cp - start) | 0x8000)
    };
    Some([(a << 16) | (0x20 << 5) | 0x02, b << 16])
}

/// The value of a decimal digit (one element whose primary is a digit's).
pub fn digit(cp: u32) -> Option<u32> {
    let entry = single(cp)?;
    if entry & COUNT != 1 {
        return None;
    }
    let p = primary(slice(entry)[0]);
    let zero = u32::from(data::DIGIT_ZERO);
    (zero..zero + 10).contains(&p).then(|| p - zero)
}

/// A string's collation elements, produced lazily.
struct Elements<'s, S: Fn(usize) -> u16> {
    s: &'s S,
    n: usize,
    pos: usize,
    o: Opts,
    pending: &'static [u32],
    extra: [u32; 2],
    extra_len: usize,
    extra_at: usize,
    /// Hangul jamo still to weigh, after a decomposed syllable.
    jamo: [u32; 2],
    jamo_len: usize,
    /// The end of the current SORT_DIGITSASNUMBERS digit run.
    run_end: usize,
}

impl<'s, S: Fn(usize) -> u16> Elements<'s, S> {
    fn new(s: &'s S, n: usize, o: Opts) -> Self {
        Elements {
            s,
            n,
            pos: 0,
            o,
            pending: &[],
            extra: [0; 2],
            extra_len: 0,
            extra_at: 0,
            jamo: [0; 2],
            jamo_len: 0,
            run_end: 0,
        }
    }

    fn next_cp(&mut self) -> Option<(u32, usize)> {
        if self.pos >= self.n {
            return None;
        }
        let (cp, len) = decode(self.s, self.n, self.pos);
        Some((fold(cp, self.o), len))
    }

    fn peek_at(&self, at: usize) -> Option<(u32, usize)> {
        (at < self.n).then(|| {
            let (cp, len) = decode(self.s, self.n, at);
            (fold(cp, self.o), len)
        })
    }

    /// Read the next character and queue its elements; false at the end.
    fn advance(&mut self) -> bool {
        let at = self.pos;
        let Some((cp, len)) = self.next_cp() else { return false };
        self.pos += len;
        self.weigh(cp, at, true);
        true
    }

    /// Is every element of the characters read so far taken?
    fn idle(&self) -> bool {
        self.pending.is_empty() && self.extra_at == self.extra_len && self.jamo_len == 0
    }

    fn set_extra(&mut self, e: [u32; 2], len: usize) {
        self.extra = e;
        self.extra_len = len;
        self.extra_at = 0;
    }

    /// Queue the elements of `cp` (just read from unit `at`, ending at
    /// `self.pos`; `from_string` is false for a decomposed jamo).
    fn weigh(&mut self, cp: u32, at: usize, from_string: bool) {
        // Hangul syllables: the canonical decomposition (Unicode chapter 3.12);
        // DUCET weighs the jamo.
        if (0xAC00..=0xD7A3).contains(&cp) {
            let index = cp - 0xAC00;
            let (l, v, t) = (0x1100 + index / 588, 0x1161 + (index % 588) / 28, index % 28);
            self.jamo = if t == 0 { [v, 0] } else { [0x11A7 + t, v] };
            self.jamo_len = if t == 0 { 1 } else { 2 };
            return self.weigh(l, at, false);
        }
        if self.o.word && (cp == HYPHEN || cp == APOSTROPHE) {
            return;
        }
        if self.o.numbers && from_string && at >= self.run_end && digit(cp).is_some() {
            // A digit run: the digit primary as a marker, the number of
            // significant digits, then those digits (leading zeros weigh
            // nothing, D183). Each digit is read once here, and `cp` not
            // again: another thread may change the text (D1448).
            let (mut i, mut next, mut count) = (at, Some((cp, self.pos - at)), 0usize);
            // All zeros: the last one is significant.
            let mut first_significant = at;
            while let Some((c, len)) = next
                && let Some(d) = digit(c)
            {
                if count > 0 {
                    count += 1;
                } else {
                    first_significant = i;
                    count = usize::from(d != 0);
                }
                i += len;
                next = self.peek_at(i);
            }
            self.run_end = i;
            self.pos = first_significant;
            let count = count.clamp(1, 0xFFFF) as u32;
            self.set_extra([u32::from(data::DIGIT_ZERO) << 16, count << 16], 2);
            return;
        }
        let Some(mut entry) = single(cp) else {
            if let Some(e) = implicit(cp) {
                self.set_extra(e, 2);
            }
            return;
        };
        if entry & STARTER != 0 && from_string {
            // The longest contiguous contraction (no discontiguous match).
            if let Some((c1, l1)) = self.peek_at(self.pos) {
                let c2 = self.peek_at(self.pos + l1);
                if let Some((c2, l2)) = c2
                    && let Some(e) = contraction([cp, c1, c2])
                {
                    entry = e;
                    self.pos += l1 + l2;
                } else if let Some(e) = contraction([cp, c1, 0]) {
                    entry = e;
                    self.pos += l1;
                }
            }
        }
        if self.o.ignore_symbols && entry & SYMBOL != 0 {
            return;
        }
        if self.o.string && cp == APOSTROPHE {
            // Native Windows orders ASCII apostrophe before hyphen, unlike
            // DUCET. Keep the generated Unicode table intact (D187).
            self.set_extra([(0x020C << 16) | (0x20 << 5) | 2, 0], 1);
            return;
        }
        self.pending = slice(entry);
    }
}

impl<S: Fn(usize) -> u16> Iterator for Elements<'_, S> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        loop {
            if let Some((&e, rest)) = self.pending.split_first() {
                self.pending = rest;
                return Some(e);
            }
            if self.extra_at < self.extra_len {
                self.extra_at += 1;
                return Some(self.extra[self.extra_at - 1]);
            }
            if self.jamo_len > 0 {
                self.jamo_len -= 1;
                let cp = self.jamo[self.jamo_len];
                self.weigh(cp, self.pos, false);
                continue;
            }
            if !self.advance() {
                return None;
            }
        }
    }
}

/// Compare one level: the non-zero weights `w` gives, in order.
fn level<S: Fn(usize) -> u16, T: Fn(usize) -> u16>(
    a: Elements<'_, S>,
    b: Elements<'_, T>,
    w: impl Fn(u32) -> u32,
) -> Ordering {
    let mut x = a.map(&w).filter(|&v| v != 0);
    let mut y = b.map(&w).filter(|&v| v != 0);
    loop {
        match (x.next(), y.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(p), Some(q)) if p != q => return p.cmp(&q),
            _ => {}
        }
    }
}

fn string_punctuation(e: u32) -> bool {
    matches!(primary(e), 0x020C | 0x020D)
}

/// A trailing apostrophe/hyphen is deferred until after case, but one
/// between letters still precedes alphanumerics (native ASCII matrix).
fn string_primary<S: Fn(usize) -> u16, T: Fn(usize) -> u16>(a: Elements<'_, S>, b: Elements<'_, T>) -> Ordering {
    let mut x = a.filter(|&e| primary(e) != 0);
    let mut y = b.filter(|&e| primary(e) != 0);
    loop {
        match (x.next(), y.next()) {
            (None, None) => return Ordering::Equal,
            (Some(p), None) => {
                return if string_punctuation(p) && x.all(string_punctuation) {
                    Ordering::Equal
                } else {
                    Ordering::Greater
                };
            }
            (None, Some(q)) => {
                return if string_punctuation(q) && y.all(string_punctuation) {
                    Ordering::Equal
                } else {
                    Ordering::Less
                };
            }
            (Some(p), Some(q)) if primary(p) != primary(q) => return primary(p).cmp(&primary(q)),
            _ => {}
        }
    }
}

/// Equal numeric values retain a leading-zero tie: 02 < 2 (D187).
fn numeric_ties(a: &impl Fn(usize) -> u16, la: usize, b: &impl Fn(usize) -> u16, lb: usize) -> Ordering {
    let zeros = |s: &dyn Fn(usize) -> u16, n: usize, i: &mut usize| -> Option<usize> {
        while *i < n {
            let (cp, len) = decode(&s, n, *i);
            *i += len;
            if let Some(d) = digit(cp) {
                let mut leading = d == 0;
                let mut count = usize::from(leading);
                while *i < n {
                    let (cp, len) = decode(&s, n, *i);
                    let Some(d) = digit(cp) else { break };
                    *i += len;
                    leading &= d == 0;
                    count += usize::from(leading);
                }
                return Some(count);
            }
        }
        None
    };
    let (mut i, mut j) = (0, 0);
    while let (Some(x), Some(y)) = (zeros(a, la, &mut i), zeros(b, lb, &mut j)) {
        if x != y {
            return y.cmp(&x);
        }
    }
    Ordering::Equal
}

/// Word sort's special level: each hyphen or apostrophe as (code points
/// before it that are neither, kind: apostrophe 0, hyphen 1). None sorts
/// first, then the one whose next special character comes later, then the
/// apostrophe (D183's oracle-agreed rules, unverified on Windows).
fn special(a: &impl Fn(usize) -> u16, la: usize, b: &impl Fn(usize) -> u16, lb: usize) -> Ordering {
    let next = |s: &dyn Fn(usize) -> u16, n: usize, k: &mut usize, seen: &mut usize| -> Option<(usize, u8)> {
        while *k < n {
            let (cp, len) = decode(&s, n, *k);
            *k += len;
            match cp {
                APOSTROPHE => return Some((*seen, 0)),
                HYPHEN => return Some((*seen, 1)),
                _ => *seen += 1,
            }
        }
        None
    };
    let (mut i, mut j, mut si, mut sj) = (0, 0, 0, 0);
    loop {
        match (next(a, la, &mut i, &mut si), next(b, lb, &mut j, &mut sj)) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.0 != y.0 => return y.0.cmp(&x.0),
            (Some(x), Some(y)) if x.1 != y.1 => return x.1.cmp(&y.1),
            _ => {}
        }
    }
}

/// The lengths at which a start of `text` (`n` units) has the primary weights
/// of `value` (`vn` units), and so may compare equal to it under `flags`:
/// from the end of the last character that weighs to the next one that does.
/// `None` when it has other weights, or ends inside a character's.
pub fn ends(
    text: &impl Fn(usize) -> u16,
    n: usize,
    value: &impl Fn(usize) -> u16,
    vn: usize,
    flags: u32,
) -> Option<RangeInclusive<usize>> {
    let o = Opts::of(flags);
    let mut e = Elements::new(text, n, o);
    for want in Elements::new(value, vn, o).map(primary).filter(|&p| p != 0) {
        if e.by_ref().map(primary).find(|&p| p != 0) != Some(want) {
            return None;
        }
    }
    let mut found = None;
    loop {
        while !e.idle() {
            if e.next().is_some_and(|e| primary(e) != 0) {
                return found;
            }
        }
        found = Some(found.map_or(e.pos, |f: RangeInclusive<usize>| *f.start())..=e.pos);
        if !e.advance() {
            return found;
        }
    }
}

/// Has the first character of `text` (`n` units) no weight at all under
/// `flags`, as a soft hyphen has none?
pub fn is_ignored(text: &impl Fn(usize) -> u16, n: usize, flags: u32) -> bool {
    let o = Opts::of(flags);
    let mut e = Elements::new(text, n, o);
    if o.word && n > 0 && matches!(u32::from(text(0)), HYPHEN | APOSTROPHE) {
        return false;
    }
    if !e.advance() {
        return false;
    }
    while !e.idle() {
        if e.next().is_some_and(|e| e != 0) {
            return false;
        }
    }
    true
}

/// Is the first character of `text` (`n` units) a mark on the one before it:
/// has it only weights below the primary level?
pub fn is_mark(text: &impl Fn(usize) -> u16, n: usize) -> bool {
    let mut e = Elements::new(text, n, Opts::of(0));
    e.advance();
    let mut mark = false;
    while !e.idle() {
        match e.next() {
            Some(e) if primary(e) != 0 => return false,
            Some(e) => mark |= secondary(e) != 0,
            None => break,
        }
    }
    mark
}

/// Compare `a` (`la` units) and `b` (`lb` units) with CompareString
/// `flags` already checked against [`crate::nls::COMPARE_FLAGS`] (D185).
pub fn compare(a: impl Fn(usize) -> u16, la: usize, b: impl Fn(usize) -> u16, lb: usize, flags: u32) -> Ordering {
    let o = Opts::of(flags);
    let ea = || Elements::new(&a, la, o);
    let eb = || Elements::new(&b, lb, o);
    // NORM_IGNORENONSPACE ignores the secondary level; it and
    // LINGUISTIC_IGNOREDIACRITIC drop the nonspacing elements (primary
    // zero, secondary non-zero) at every level (Learn's CompareStringEx).
    let marks = flags & (NORM_IGNORENONSPACE | LINGUISTIC_IGNOREDIACRITIC) != 0;
    let mark = move |e: u32| marks && primary(e) == 0 && secondary(e) != 0;
    let r = if o.string { string_primary(ea(), eb()) } else { level(ea(), eb(), primary) };
    if r != Ordering::Equal {
        return r;
    }
    if flags & NORM_IGNORENONSPACE == 0 {
        let r = level(ea(), eb(), |e| if mark(e) || o.string && string_punctuation(e) { 0 } else { secondary(e) });
        if r != Ordering::Equal {
            return r;
        }
    }
    if flags & NORM_IGNORECASE == 0 {
        // LINGUISTIC_IGNORECASE: upper-case tertiaries (UTS #10 section 10.2,
        // 0x08..0x0C) as their lower-case forms (0x02..0x06).
        let linguistic = flags & LINGUISTIC_IGNORECASE != 0;
        let r = level(ea(), eb(), |e| match tertiary(e) {
            _ if mark(e) || o.string && string_punctuation(e) => 0,
            t @ 0x08..=0x0C if linguistic => t - 6,
            t => t,
        });
        if r != Ordering::Equal {
            return r;
        }
    }
    if o.numbers {
        let r = numeric_ties(&a, la, &b, lb);
        if r != Ordering::Equal {
            return r;
        }
    }
    if o.string {
        return level(ea(), eb(), primary);
    }
    if o.word {
        return special(&a, la, &b, lb);
    }
    Ordering::Equal
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::nls::{NORM_LINGUISTIC_CASING, SORT_DIGITSASNUMBERS};
    use Ordering::*;
    use std::vec::Vec;

    fn cmp(a: &str, b: &str, flags: u32) -> Ordering {
        let (x, y): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
        compare(|i| x[i], x.len(), |i| y[i], y.len(), flags)
    }

    /// Each list is in strictly increasing order under `flags`.
    fn sorted(list: &[&str], flags: u32) {
        for w in list.windows(2) {
            assert_eq!(cmp(w[0], w[1], flags), Less, "{:?} < {:?} (flags {flags:#x})", w[0], w[1]);
            assert_eq!(cmp(w[1], w[0], flags), Greater, "{:?} > {:?} (flags {flags:#x})", w[1], w[0]);
        }
    }

    #[test]
    fn generated_table_is_sorted() {
        assert!(data::SINGLE.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(data::CONTRACTIONS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(data::IMPLICIT.windows(2).all(|w| w[0].1 < w[1].0 && w[0].0 <= w[0].1));
        assert!(data::WIDTH.windows(2).all(|w| w[0].0 < w[1].0));
        // DUCET's own lines.
        assert_eq!(single(0x61).map(slice), Some(&[(0x2380 << 16) | (0x20 << 5) | 0x02][..]));
        assert_eq!(single(0x41).map(slice), Some(&[(0x2380 << 16) | (0x20 << 5) | 0x08][..]));
        assert_eq!(single(0xE9).map(slice).map(<[u32]>::len), Some(2));
    }

    #[test]
    fn ascii_order() {
        sorted(&["", "0", "1", "10", "9", "a", "ab", "abc", "abd", "b", "z"], 0);
        assert_eq!(cmp("abc", "abc", 0), Equal);
        // Symbols before digits and letters (non-ignorable DUCET weights).
        sorted(&[" ", "!", "#", "+", "0", "a"], 0);
        assert_eq!(cmp("a b", "ab", 0), Less);
    }

    #[test]
    fn case_is_tertiary() {
        sorted(&["a", "A", "ab", "aB", "Ab", "AB", "b"], 0);
        assert_eq!(cmp("ABC", "abc", NORM_IGNORECASE), Equal);
        assert_eq!(cmp("ABC", "abc", LINGUISTIC_IGNORECASE), Equal);
        // A primary difference outweighs case.
        assert_eq!(cmp("Ab", "ac", 0), Less);
        assert_eq!(cmp("Ab", "ab", NORM_IGNORENONSPACE | NORM_LINGUISTIC_CASING), Greater);
    }

    #[test]
    fn accents_are_secondary() {
        // cab <3 Cab <2 cáb <1 dab (UTS #10 Figure 3).
        sorted(&["cab", "Cab", "c\u{e1}b", "dab"], 0);
        sorted(&["e", "\u{e9}", "\u{e8}", "f"], 0);
        assert_eq!(cmp("\u{e9}", "e\u{301}", 0), Equal, "precomposed and decomposed");
        assert_eq!(cmp("\u{fc}", "u\u{308}", 0), Equal);
        assert_eq!(cmp("\u{e9}", "e", NORM_IGNORENONSPACE), Equal);
        assert_eq!(cmp("\u{e9}", "e", LINGUISTIC_IGNOREDIACRITIC), Equal);
        assert_eq!(cmp("\u{c9}", "e", NORM_IGNORENONSPACE), Greater);
        assert_eq!(cmp("\u{c9}", "e", NORM_IGNORENONSPACE | NORM_IGNORECASE), Equal);
        // A secondary difference outweighs case: "Ea" < "éa" though E is upper.
        assert_eq!(cmp("Ea", "\u{e9}a", 0), Less);
    }

    #[test]
    fn other_scripts() {
        // Greek, Cyrillic, Hebrew, Arabic, Thai, after Latin.
        sorted(&["z", "\u{3b1}", "\u{3b2}", "\u{430}", "\u{431}", "\u{5d0}", "\u{627}", "\u{e01}"], 0);
        assert_eq!(cmp("\u{391}", "\u{3b1}", 0), Greater);
        assert_eq!(cmp("\u{391}", "\u{3b1}", NORM_IGNORECASE), Equal);
        // Thai prevowel contraction: SARA E + KO KAI sorts by KO KAI first.
        assert_eq!(cmp("\u{e40}\u{e01}", "\u{e01}\u{e40}", 0), Equal);
        sorted(&["\u{e40}\u{e01}", "\u{e02}"], 0);
        // Hangul syllables decompose to jamo; CJK ideographs take implicit
        // weights in code point order, after the scripts DUCET lists.
        assert_eq!(cmp("\u{ac00}", "\u{1100}\u{1161}", 0), Equal);
        sorted(&["\u{ac00}", "\u{ac01}", "\u{ae4c}", "\u{4e00}", "\u{4e01}", "\u{9fa5}", "\u{3400}"], 0);
        sorted(&["\u{4e00}", "\u{20000}"], 0);
        // Kana: hiragana before katakana at the tertiary level.
        assert_eq!(cmp("\u{3042}", "\u{30a2}", 0), Less);
        assert_eq!(cmp("\u{3042}", "\u{30a2}", NORM_IGNOREKANATYPE), Equal);
        assert_eq!(cmp("\u{ff75}", "\u{30aa}", 0), Greater);
        assert_eq!(cmp("\u{ff75}", "\u{30aa}", NORM_IGNOREWIDTH), Equal);
        assert_eq!(cmp("\u{ff75}", "\u{304a}", NORM_IGNOREWIDTH | NORM_IGNOREKANATYPE), Equal);
        assert_eq!(cmp("\u{ff22}", "B", 0), Greater);
        assert_eq!(cmp("\u{ff22}", "B", NORM_IGNOREWIDTH), Equal);
        assert_eq!(cmp("\u{ff22}", "b", NORM_IGNORECASE), Equal);
    }

    #[test]
    fn ignorable_code_points() {
        // DUCET's completely ignorable characters, and Learn's no-weight
        // code points (ZWNJ, ZWJ, kashida, unassigned, U+FFFF).
        for s in ["a\0b", "a\u{200c}b", "a\u{200d}b", "a\u{640}b", "a\u{58b}b", "a\u{ffff}b", "a\u{e0001}b"] {
            assert_eq!(cmp(s, "ab", 0), Equal, "{s:?}");
        }
        let lone = [0x61u16, 0xD800, 0x62];
        let ab = [0x61u16, 0x62];
        assert_eq!(compare(|i| lone[i], 3, |i| ab[i], 2, 0), Equal);
        // A surrogate pair is one code point: U+20000 (implicit weights).
        let pair = [0xD840u16, 0xDC00];
        assert_eq!(compare(|i| pair[i], 2, |i| ab[i], 2, 0), Greater);
        // Private use: implicit weights after everything else.
        sorted(&["\u{4e00}", "\u{e000}", "\u{e001}"], 0);
    }

    #[test]
    fn word_string_sort_and_symbols() {
        // Learn's table.
        sorted(&["billet", "bills", "bill's"], 0);
        sorted(&["cannot", "cant", "can't"], 0);
        sorted(&["con", "coop", "co-op"], 0);
        sorted(&["bill's", "billet", "bills"], SORT_STRINGSORT);
        sorted(&["can't", "cannot", "cant"], SORT_STRINGSORT);
        sorted(&["co-op", "con", "coop"], SORT_STRINGSORT);
        assert_eq!(cmp("co-op", "coop", NORM_IGNORESYMBOLS), Equal);
        assert_eq!(cmp("a-bc", "ab-c", 0), Greater);
        assert_eq!(cmp("a-b", "a--b", 0), Less);
        assert_eq!(cmp("a'", "a-", 0), Less);
        // Native Windows overrides DUCET's ASCII punctuation order (D187).
        assert_eq!(cmp("a-", "a'", SORT_STRINGSORT), Greater);
        assert_eq!(cmp("a-", "A", SORT_STRINGSORT), Less);
        assert_eq!(cmp("", "-", 0), Less);
        // NORM_IGNORESYMBOLS: Learn's EQUALS SIGN, space, currency symbols.
        assert_eq!(cmp("a = b", "ab", NORM_IGNORESYMBOLS), Equal);
        assert_eq!(cmp("$5", "5", NORM_IGNORESYMBOLS), Equal);
        assert_eq!(cmp("a b", "ab", NORM_IGNORESYMBOLS), Equal);
        assert_eq!(cmp("a.b", "ab", 0), Less);
    }

    /// A comparison ends though another thread changes digits between two looks:
    /// here each look at a unit gives a digit or a letter at random.
    #[test]
    fn digits_that_change_meanwhile() {
        let seed = core::cell::Cell::new(1u32);
        let any = |_: usize| {
            seed.set(seed.get().wrapping_mul(1_103_515_245).wrapping_add(12345));
            b"000019ax"[(seed.get() >> 16) as usize % 8].into()
        };
        for n in 0..2000 {
            let looks = core::cell::Cell::new(0);
            let text = |i: usize| {
                assert!(i < n % 9 + 1);
                looks.set(looks.get() + 1);
                assert!(looks.get() < 2000, "no end");
                any(i)
            };
            compare(text, n % 9 + 1, text, n % 9 + 1, SORT_DIGITSASNUMBERS);
        }
    }

    #[test]
    fn digits_as_numbers() {
        sorted(&["1", "2", "10", "11", "100"], SORT_DIGITSASNUMBERS);
        sorted(&["a2", "a10", "b1"], SORT_DIGITSASNUMBERS);
        assert_eq!(cmp("02", "2", SORT_DIGITSASNUMBERS), Less);
        assert_eq!(cmp("0", "00", SORT_DIGITSASNUMBERS), Greater);
        assert_eq!(cmp("0", "1", SORT_DIGITSASNUMBERS), Less);
        assert_eq!(cmp("a000", "a0", SORT_DIGITSASNUMBERS), Less);
        assert_eq!(cmp("a0070", "a69", SORT_DIGITSASNUMBERS), Greater);
        assert_eq!(cmp("9", "a", SORT_DIGITSASNUMBERS), Less);
        // Other scripts' decimal digits have the same values.
        assert_eq!(cmp("\u{661}\u{660}", "10", SORT_DIGITSASNUMBERS), Equal);
        assert_eq!(cmp("\u{ff12}", "10", SORT_DIGITSASNUMBERS), Less);
        assert_eq!(cmp("2", "10", 0), Greater);
    }
}
