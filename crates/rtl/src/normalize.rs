//! Unicode normalization behind `RtlNormalizeString` and
//! `RtlIsNormalizedString` (D1116): UAX #15's forms C, D, KC and KD without
//! an allocator.
//!
//! The text is read through a cloneable iterator, as often as needed, and
//! the result goes to a closure. Combining marks are put in order by reading
//! a run of them once per combining class it has, so a run may be of any
//! length. The data is Unicode 18's (`unicode_data.rs`); Windows documents
//! Unicode 4.0 for these functions, and which version a current Windows has
//! is not observed. Normalization is stable: assigned characters keep their
//! forms from one version to the next, and only characters newer than
//! Windows' data can differ.

use crate::unicode_data as data;

/// A normalization form, by its `NORM_FORM` number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    C = 1,
    D = 2,
    Kc = 5,
    Kd = 6,
}

impl Form {
    pub fn from_number(n: u32) -> Option<Form> {
        [Form::C, Form::D, Form::Kc, Form::Kd].into_iter().find(|f| *f as u32 == n)
    }

    fn compatible(self) -> bool {
        matches!(self, Form::Kc | Form::Kd)
    }

    fn composed(self) -> bool {
        matches!(self, Form::C | Form::Kc)
    }

    /// Every string of characters below this one is in the form.
    fn plain_below(self) -> u32 {
        match self {
            Form::C => 0x300,
            Form::D => 0xC0,
            Form::Kc | Form::Kd => 0xA0,
        }
    }
}

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const S_COUNT: u32 = L_COUNT * V_COUNT * T_COUNT;

/// The row of a table of `(first, last, ..)` ranges that has `c`.
pub(crate) fn in_range<T>(table: &[T], c: u32, range: impl Fn(&T) -> (u32, u32)) -> Option<&T> {
    let i = table.partition_point(|r| range(r).1 < c);
    table.get(i).filter(|r| range(r).0 <= c)
}

/// The text `table` (`(character, offset, length)` rows) gives for `c`.
pub(crate) fn lookup(table: &[(u32, u16, u8)], c: u32) -> Option<&'static [u32]> {
    let i = table.binary_search_by_key(&c, |r| r.0).ok()?;
    let (_, at, len) = table[i];
    data::POOL.get(usize::from(at)..usize::from(at) + usize::from(len))
}

fn combining_class(c: u32) -> u8 {
    if c < 0x300 {
        return 0;
    }
    in_range(data::COMBINING_CLASS, c, |r| (r.0, r.1)).map_or(0, |r| r.2)
}

fn compose(a: u32, b: u32) -> Option<u32> {
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return Some(S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT);
    }
    let s = a.wrapping_sub(S_BASE);
    if s < S_COUNT && s.is_multiple_of(T_COUNT) && (T_BASE + 1..T_BASE + T_COUNT).contains(&b) {
        return Some(a + (b - T_BASE));
    }
    let i = data::COMPOSITION.binary_search_by_key(&(a, b), |r| (r.0, r.1)).ok()?;
    Some(data::COMPOSITION[i].2)
}

/// The full decomposition of each character of `text`, marks not ordered yet.
#[derive(Clone)]
struct Decompose<I> {
    text: I,
    compatible: bool,
    /// What is left of the last character's decomposition.
    rest: &'static [u32],
    /// What is left of a Hangul syllable's: the vowel and the final (0: none).
    jamo: [u32; 2],
}

impl<I: Iterator<Item = u32>> Iterator for Decompose<I> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if let [first, rest @ ..] = self.rest {
            self.rest = rest;
            return Some(*first);
        }
        let [jamo, last] = self.jamo;
        if jamo != 0 {
            self.jamo = [last, 0];
            return Some(jamo);
        }
        let c = self.text.next()?;
        let s = c.wrapping_sub(S_BASE);
        if s < S_COUNT {
            let t = s % T_COUNT;
            self.jamo = [V_BASE + s / T_COUNT % V_COUNT, if t == 0 { 0 } else { T_BASE + t }];
            return Some(L_BASE + s / (V_COUNT * T_COUNT));
        }
        let to = if self.compatible { lookup(data::COMPATIBLE, c) } else { None };
        match to.or_else(|| lookup(data::CANONICAL, c)) {
            Some([first, rest @ ..]) => {
                self.rest = rest;
                Some(*first)
            }
            _ => Some(c),
        }
    }
}

/// Give `f` the first `n` marks of `marks` in canonical order, each with its
/// combining class.
fn ordered(marks: &(impl Iterator<Item = u32> + Clone), n: usize, mut f: impl FnMut(u32, u8)) {
    let classed = || marks.clone().take(n).map(|c| (c, combining_class(c)));
    let mut done = 0;
    while let Some(class) = classed().map(|(_, k)| k).filter(|&k| k > done).min() {
        classed().filter(|&(_, k)| k == class).for_each(|(c, k)| f(c, k));
        done = class;
    }
}

/// Send `text` in `form` to `emit`. Every item of `text` is a code point
/// (surrogates are the caller's to refuse).
pub fn normalize(form: Form, text: impl Iterator<Item = u32> + Clone, mut emit: impl FnMut(u32)) {
    if text.clone().all(|c| c < form.plain_below()) {
        text.for_each(emit);
        return;
    }
    let mut text = Decompose { text, compatible: form.compatible(), rest: &[], jamo: [0; 2] };
    // A starter that can still compose with the next one.
    let mut held: Option<u32> = None;
    loop {
        // The next starter, if one comes next, and the marks after it.
        let mut at = text.clone();
        let starter = at.next().filter(|&c| combining_class(c) == 0);
        if starter.is_some() {
            text = at;
        }
        let marks = text.clone();
        let mut n = 0;
        loop {
            let mut next = text.clone();
            match next.next() {
                Some(c) if combining_class(c) != 0 => (text, n) = (next, n + 1),
                _ => break,
            }
        }
        if starter.is_none() && n == 0 {
            break;
        }
        if !form.composed() {
            starter.into_iter().for_each(&mut emit);
            ordered(&marks, n, |c, _| emit(c));
            continue;
        }
        let first = match (held.take(), starter) {
            (Some(h), Some(s)) => compose(h, s).or_else(|| {
                emit(h);
                Some(s)
            }),
            (h, s) => s.or(h),
        };
        // What the starter becomes, and the marks that stay after it. A mark
        // is blocked by one of its own class or a higher one (UAX #15).
        let combine = |stays: &mut dyn FnMut(u32)| {
            let (mut base, mut last) = (first, 0);
            ordered(&marks, n, |c, class| match base.filter(|_| last < class).and_then(|b| compose(b, c)) {
                Some(b) => base = Some(b),
                None => {
                    last = class;
                    stays(c);
                }
            });
            base
        };
        let mut left = 0;
        let base = combine(&mut |_| left += 1);
        if left == 0 {
            held = base;
        } else {
            base.into_iter().for_each(&mut emit);
            combine(&mut emit);
        }
    }
    held.into_iter().for_each(emit);
}

/// Is `text` in `form` already?
pub fn is_normalized(form: Form, text: impl Iterator<Item = u32> + Clone) -> bool {
    let mut want = text.clone();
    let mut same = true;
    normalize(form, text, |c| same = same && want.next() == Some(c));
    same && want.next().is_none()
}

/// The code points of the UTF-16 units `unit(0..len)`. A lone surrogate comes
/// out as itself.
#[derive(Clone, Debug)]
pub struct Wide<F> {
    unit: F,
    at: usize,
    len: usize,
}

impl<F: Fn(usize) -> u16> Wide<F> {
    pub fn new(unit: F, len: usize) -> Wide<F> {
        Wide { unit, at: 0, len }
    }
}

impl<F: Fn(usize) -> u16> Iterator for Wide<F> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        let i = self.at;
        if i >= self.len {
            return None;
        }
        self.at = i + 1;
        let high = (self.unit)(i);
        if high & 0xFC00 == 0xD800 && i + 1 < self.len {
            let low = (self.unit)(i + 1);
            if low & 0xFC00 == 0xDC00 {
                self.at = i + 2;
                return Some(0x10000 + ((u32::from(high) & 0x3FF) << 10) + (u32::from(low) & 0x3FF));
            }
        }
        Some(u32::from(high))
    }
}

/// The index of the first unit that is not Unicode text: a lone surrogate,
/// or U+FFFE (which Windows' text functions take for a byte order mark read
/// the wrong way round; inferred).
pub fn first_invalid(unit: impl Fn(usize) -> u16, len: usize) -> Option<usize> {
    let mut text = Wide::new(unit, len);
    loop {
        let at = text.at;
        if matches!(text.next()?, 0xD800..=0xDFFF | 0xFFFE) {
            return Some(at);
        }
    }
}

/// Send the UTF-16 units of `c` to `emit`.
pub fn encode(c: u32, emit: &mut impl FnMut(u16)) {
    match c.checked_sub(0x10000) {
        Some(v) => {
            emit(0xD800 | (v >> 10) as u16);
            emit(0xDC00 | (v & 0x3FF) as u16);
        }
        None => emit(c as u16),
    }
}

/// What `MAP_EXPAND_LIGATURES` of `FoldString` makes of `c`, if it is a
/// ligature: the Latin letters that Unicode names, or named, a ligature.
/// Learn gives only "æ" as an example, so the set is inferred.
pub fn ligature(c: u16) -> Option<&'static [u32]> {
    match c {
        0xC6 => Some(&[0x41, 0x45]),
        0xE6 => Some(&[0x61, 0x65]),
        0x152 => Some(&[0x4F, 0x45]),
        0x153 => Some(&[0x6F, 0x65]),
        0x132 | 0x133 | 0xFB00..=0xFB06 => lookup(data::COMPATIBLE, u32::from(c)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::String;
    use std::vec::Vec;

    use unicode_normalization::UnicodeNormalization as _;

    use super::*;

    const FORMS: [Form; 4] = [Form::C, Form::D, Form::Kc, Form::Kd];

    fn ours(form: Form, s: &str) -> String {
        let mut out = String::new();
        normalize(form, s.chars().map(u32::from), |c| out.push(char::from_u32(c).unwrap()));
        out
    }

    fn theirs(form: Form, s: &str) -> String {
        match form {
            Form::C => s.nfc().collect(),
            Form::D => s.nfd().collect(),
            Form::Kc => s.nfkc().collect(),
            Form::Kd => s.nfkd().collect(),
        }
    }

    #[test]
    fn every_character_has_the_forms_of_the_generators_crate() {
        for c in (0..=0x10FFFF).filter_map(char::from_u32) {
            let s = String::from(c);
            for form in FORMS {
                let want = theirs(form, &s);
                assert_eq!(ours(form, &s), want, "{form:?} of U+{:04X}", c as u32);
                assert_eq!(is_normalized(form, s.chars().map(u32::from)), s == want);
            }
        }
    }

    /// Strings drawn from what composes, decomposes and reorders.
    #[test]
    fn random_strings_have_the_forms_of_the_generators_crate() {
        let mut pool: Vec<u32> = Vec::from([0x41, 0x61, 0x20, 0x1100, 0x1161, 0x11A8, 0xAC00, 0xAC01]);
        pool.extend(data::COMPOSITION.iter().flat_map(|r| [r.0, r.1, r.2]));
        pool.extend(data::COMBINING_CLASS.iter().map(|r| r.0));
        pool.extend(data::COMPATIBLE.iter().step_by(7).map(|r| r.0));
        let mut seed = 0x9E37_79B9u32;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize % n
        };
        for _ in 0..40_000 {
            let s: String = (0..1 + next(9)).map(|_| char::from_u32(pool[next(pool.len())]).unwrap()).collect();
            for form in FORMS {
                assert_eq!(
                    ours(form, &s),
                    theirs(form, &s),
                    "{form:?} of {:?}",
                    s.escape_unicode().collect::<String>()
                );
            }
        }
        // A run of marks longer than any buffer.
        let long: String = core::iter::once('a').chain((0..500).map(|i| ['\u{301}', '\u{316}'][i % 2])).collect();
        assert_eq!(ours(Form::C, &long), theirs(Form::C, &long));
    }

    #[test]
    fn units_and_their_errors() {
        let text = [0x61u16, 0xD83D, 0xDE00, 0x62];
        let at = |i: usize| text[i];
        assert_eq!(Wide::new(at, 4).collect::<Vec<_>>(), [0x61, 0x1F600, 0x62]);
        assert_eq!(first_invalid(at, 4), None);
        assert_eq!(first_invalid(at, 2), Some(1), "a high surrogate at the end");
        assert_eq!(first_invalid(|i| [0x61u16, 0xDE00][i], 2), Some(1));
        assert_eq!(first_invalid(|_| 0xFFFE, 1), Some(0));
        let mut back = Vec::new();
        Wide::new(at, 4).for_each(|c| encode(c, &mut |u| back.push(u)));
        assert_eq!(back, text);
        assert_eq!((Form::from_number(5), Form::from_number(3)), (Some(Form::Kc), None));
        assert_eq!(
            (ligature(0xE6), ligature(0xFB01), ligature(0x61)),
            (Some(&[0x61, 0x65][..]), Some(&[0x66, 0x69][..]), None)
        );
    }
}
