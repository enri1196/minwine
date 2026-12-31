//! D214: English-US, flags 0, from Windows run 42263530257, not DUCET.
//! Four 0001 delimiters separate primary, secondary, tertiary, kana and
//! special sections. Restore common lower-level weights (2), compose marks
//! additively, and omit trailing commons. This reproduces all 40 keys in run
//! 42259262682. Contextual kana/contractions and supplementary keys remain
//! unverified; the BMP sweep proves single-unit keys, not arbitrary strings.
use core::cmp::Ordering;

#[path = "windows_collation_data.rs"]
mod data;

/// The run in `data::RUNS` of every sixteenth unit: most runs are one unit, and a search through all
/// of them takes longer than what is done with the weights.
static STARTS: [u16; 0x1000] = {
    let mut starts = [0; 0x1000];
    let (mut run, mut i) = (0, 0);
    while i < starts.len() {
        while (data::RUNS[run].1 as usize) < i * 16 {
            run += 1;
        }
        starts[i] = run as u16;
        i += 1;
    }
    starts
};

fn unit_key(u: u16) -> &'static [u16] {
    let runs = &data::RUNS[usize::from(STARTS[usize::from(u >> 4)])..];
    // Where each of the 16 units is a run of its own, that is the place.
    let place = usize::from(u & 0xF);
    let (_, _, start, len) = match runs.get(place) {
        Some(&run) if run.0 <= u && u <= run.1 => run,
        _ => runs[runs[..runs.len().min(16)].partition_point(|&(_, last, _, _)| last < u)],
    };
    &data::KEYS[start as usize..start as usize + usize::from(len)]
}

fn sections(u: u16) -> [&'static [u16]; 5] {
    let key = unit_key(u);
    // Some expanded keys contain embedded 0001,0000 and 0000 units.
    // Preserve that payload; the final four 0001 units delimit the levels.
    let mut ends = [0; 4];
    let mut n = 4;
    for (i, &v) in key.iter().enumerate().rev() {
        if v == 1 {
            n -= 1;
            ends[n] = i;
            if n == 0 {
                break;
            }
        }
    }
    [
        &key[..ends[0]],
        &key[ends[0] + 1..ends[1]],
        &key[ends[1] + 1..ends[2]],
        &key[ends[2] + 1..ends[3]],
        &key[ends[3] + 1..],
    ]
}

/// What the flags of `CompareString` do to the weights. The sort keys of run B37 show it for every
/// unit alone under each flag, and those of B34 and B37 for 192 words. `SORT_DIGITSASNUMBERS` is
/// not here.
#[derive(Clone, Copy, Debug)]
pub struct Rules(u32);

/// `06` and the number of a hyphen or an apostrophe, its first weight under `SORT_STRINGSORT`.
static STRING_SORT: [[u16; 2]; 256] = {
    let mut all = [[6, 0]; 256];
    let mut i = 0;
    while i < 256 {
        all[i][1] = i as u16;
        i += 1;
    }
    all
};

impl Rules {
    const IGNORECASE: u32 = 0x1;
    const IGNORENONSPACE: u32 = 0x2;
    const IGNORESYMBOLS: u32 = 0x4;
    const LINGUISTIC_IGNORECASE: u32 = 0x10;
    const LINGUISTIC_IGNOREDIACRITIC: u32 = 0x20;
    const STRINGSORT: u32 = 0x1000;
    const IGNOREKANATYPE: u32 = 0x1_0000;
    const IGNOREWIDTH: u32 = 0x2_0000;
    const LINGUISTIC_CASING: u32 = 0x800_0000;

    /// The rules of `flags`, `None` with one that is not here.
    pub fn new(flags: u32) -> Option<Rules> {
        let known = Self::IGNORECASE
            | Self::IGNORENONSPACE
            | Self::IGNORESYMBOLS
            | Self::LINGUISTIC_IGNORECASE
            | Self::LINGUISTIC_IGNOREDIACRITIC
            | Self::STRINGSORT
            | Self::IGNOREKANATYPE
            | Self::IGNOREWIDTH
            | Self::LINGUISTIC_CASING;
        (flags & !known == 0).then_some(Rules(flags))
    }

    fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }

    /// The weights of a unit that count, each still as it is without flags: [`Rules::weight`].
    fn apply(self, mut parts: [&'static [u16]; 5]) -> [&'static [u16]; 5] {
        if self.0 == 0 {
            return parts;
        }
        // Punctuation and symbols have first weights from 0700 to 0CFF. One that is written with
        // an accent behind it (U+0385) stays.
        let symbol = !parts[4].is_empty() || matches!(parts[0], [7..=0xC, _]);
        if self.has(Self::IGNORESYMBOLS) && symbol {
            return [&[]; 5];
        }
        if let (true, &[_, _, number, _]) = (self.has(Self::STRINGSORT), parts[4]) {
            let lower = &parts[4][3..];
            parts = [&STRING_SORT[usize::from(number & 0xFF)], lower, lower, &[], &[]];
        }
        if self.has(Self::IGNORENONSPACE) || self.has(Self::LINGUISTIC_IGNOREDIACRITIC) && parts[0].is_empty() {
            parts[1] = &[];
        }
        parts[3] = self.kana(parts[3]);
        parts
    }

    /// The weights of the fourth level: `C4` in front is a small kana.
    fn kana(self, weights: &'static [u16]) -> &'static [u16] {
        const HIRAGANA: &[u16] = &[0xC4, 0xFF, 2, 0xC4, 0xFF, 0xFF];
        const HALF: &[u16] = &[0xC4, 0xFF, 2, 0xFF, 0xC4, 0xFF];
        const BOTH: &[u16] = &[0xC4, 0xFF, 2, 0xC4, 0xFF, 0xC4, 0xFF];
        let (small, rest) = match weights {
            [0xC4, rest @ ..] => (true, rest),
            _ => (false, weights),
        };
        let other = match (self.has(Self::IGNOREKANATYPE), self.has(Self::IGNOREWIDTH), rest) {
            (true, false, [0xFF, 2, 0xFF, 0xFF]) => Some(HIRAGANA),
            (false, true, [0xFF, 2, 0xFF, 0xFF]) => Some(HALF),
            (true, true, [0xFF, 2, ..]) | (false, true, [0xFF, 2, 0xC4, 0xFF, 0xFF]) => Some(BOTH),
            _ => None,
        };
        match (small && !self.has(Self::IGNORENONSPACE), other) {
            (true, other) => other.unwrap_or(weights),
            (false, Some(other)) => &other[1..],
            (false, None) => rest,
        }
    }

    /// Weight `at` of a level of what [`Rules::apply`] gave. An accent or a third weight that is
    /// not written is 2.
    fn weight(self, parts: &[&'static [u16]; 5], level: usize, at: usize) -> u16 {
        let written = parts[level].get(at).copied().unwrap_or(2);
        if self.0 == 0 || !matches!(level, 1 | 2 | 4) {
            return written;
        }
        // The first weight of the letter that this one belongs to, its script.
        let script = parts[0].get(at * 2).or(parts[0].first()).copied();
        // A hyphen or an apostrophe has both in one: the accent, and the third in the low bits.
        // `10` to `1F` are the accent 2 and a third up to F.
        let split = |w: u16| if w < 0x20 { (2, w & 0xF) } else { (w >> 3, w & 7) };
        match (level, script) {
            (4, _) if at == 3 => {
                let (accent, third) = split(written);
                self.accent(accent, None) << 3 | self.special_third(third)
            }
            (4, _) => written,
            (1, Some(6)) => self.accent(split(written).0, None),
            (_, Some(6)) => self.special_third(split(written).1),
            (1, _) => self.accent(written, script),
            _ => self.third(written, script),
        }
    }

    /// Whether the two LINGUISTIC flags look at letters of `script`: digits, Latin, Greek,
    /// Cyrillic, Georgian, Armenian, kana, Arabic, and marks alone. Not at symbols, Hebrew and what
    /// lies behind.
    fn linguistic(script: Option<u16>) -> bool {
        matches!(script, None | Some(0 | 1 | 3 | 0xD..=0x14 | 0x22 | 0x29))
    }

    fn accent(self, weight: u16, script: Option<u16>) -> u16 {
        if self.has(Self::LINGUISTIC_IGNOREDIACRITIC) && Self::linguistic(script) { 2 } else { weight }
    }

    /// The order of two units that have the same weights in the same places, but perhaps for the
    /// third (the case), which comes after all letters and accents. `None` for others.
    fn but_for_case(self, a: u16, b: u16) -> Option<Ordering> {
        if a == b {
            return Some(Ordering::Equal);
        }
        if a < 0x80 && b < 0x80 {
            // The two cases of a letter. What else weighs the same is left to the whole comparison.
            let letter = a ^ b == 0x20 && (0x61..=0x7A).contains(&(a | 0x20));
            let ignored = self.has(Self::IGNORECASE | Self::LINGUISTIC_IGNORECASE);
            return letter.then(|| if ignored { Ordering::Equal } else { b.cmp(&a) });
        }
        let [a, b] = [a, b].map(|unit| self.apply(sections(unit)));
        if [0, 1, 3, 4].iter().any(|&level| a[level] != b[level]) {
            return None;
        }
        // Units with the same letters and accents have as many third weights, and each that is
        // not written is 2 (all of them are compared in the test).
        let places = a[2].len().max(b[2].len());
        let order = |i| self.weight(&a, 2, i).cmp(&self.weight(&b, 2, i));
        Some((0..places).map(order).find(|order| order.is_ne()).unwrap_or(Ordering::Equal))
    }

    /// The third weight `weight` with the bits that count: 18 is the case, 20 the kana and 1 the
    /// width.
    fn third(self, weight: u16, script: Option<u16>) -> u16 {
        let all = Self::IGNORECASE | Self::IGNOREKANATYPE | Self::IGNOREWIDTH;
        if self.has(Self::LINGUISTIC_IGNORECASE) && Self::linguistic(script)
            || self.has(Self::IGNORECASE) && weight == 0
            || self.0 & all == all
        {
            return 2;
        }
        let ignored = [(Self::IGNORECASE, 0x18u16), (Self::IGNOREKANATYPE, 0x20), (Self::IGNOREWIDTH, 1)];
        ignored.iter().filter(|(flag, _)| self.has(*flag)).fold(weight, |weight, (_, bits)| weight & !bits)
    }

    /// The same of a hyphen or an apostrophe, which loses the bits even where all are ignored.
    fn special_third(self, weight: u16) -> u16 {
        let kept = Rules(self.0 & !Self::IGNOREKANATYPE);
        kept.third(weight, None)
    }
}

/// Untrimmed weights of a level, including common weights suppressed in a
/// single-unit key. The bool marks an additive primary-ignorable accent.
struct Raw<'a, S> {
    s: &'a S,
    len: usize,
    level: usize,
    unit: usize,
    at: usize,
    special_seen: usize,
    rules: Rules,
}
impl<'a, S: Fn(usize) -> u16> Raw<'a, S> {
    fn new(s: &'a S, len: usize, level: usize, rules: Rules, (unit, special_seen): (usize, usize)) -> Self {
        Self { s, len, level, unit, at: 0, special_seen, rules }
    }
}
impl<S: Fn(usize) -> u16> Iterator for Raw<'_, S> {
    type Item = (u16, bool);
    fn next(&mut self) -> Option<Self::Item> {
        while self.unit < self.len {
            let parts = self.rules.apply(sections((self.s)(self.unit)));
            let values = parts[self.level];
            let count = if matches!(self.level, 1 | 2) { values.len().max(parts[0].len() / 2) } else { values.len() };
            if self.at < count {
                let at = self.at;
                self.at += 1;
                let mut value = self.rules.weight(&parts, self.level, at);
                if self.level == 4 && at < 2 {
                    // Retain D185's later-position-first special tie rule.
                    // The sweep gives position zero (FFFF); subtract the
                    // preceding non-special units. Multi-special keys are
                    // inferred, not observed by either native capture.
                    let pos = self.unit.saturating_sub(self.special_seen).min(0xffff);
                    let weight = 0xffff - pos as u16;
                    value = if at == 0 { weight >> 8 } else { weight & 255 };
                }
                return Some((value, self.level == 1 && parts[0].is_empty() && at == 0));
            }
            if !parts[4].is_empty() {
                self.special_seen += 1;
            }
            self.unit += 1;
            self.at = 0;
        }
        None
    }
}

struct Level<'a, S> {
    raw: Raw<'a, S>,
    pending: Option<u16>,
    common: usize,
    ready: Option<u16>,
    ended: bool,
}
impl<'a, S: Fn(usize) -> u16> Level<'a, S> {
    fn new(s: &'a S, len: usize, level: usize, rules: Rules, start: (usize, usize)) -> Self {
        Self { raw: Raw::new(s, len, level, rules, start), pending: None, common: 0, ready: None, ended: false }
    }
    fn composed(&mut self) -> Option<u16> {
        if self.raw.level != 1 {
            return self.raw.next().map(|(w, _)| w);
        }
        loop {
            match self.raw.next() {
                Some((w, true)) if self.pending.is_some() => {
                    self.pending = self.pending.map(|p| p.saturating_add(w));
                }
                Some((w, _)) => {
                    if let Some(old) = self.pending.replace(w) {
                        return Some(old);
                    }
                }
                None => return self.pending.take(),
            }
        }
    }
}
impl<S: Fn(usize) -> u16> Iterator for Level<'_, S> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        if !matches!(self.raw.level, 1 | 2) {
            return self.composed();
        }
        loop {
            if self.ready.is_some() {
                if self.common > 0 {
                    self.common -= 1;
                    return Some(2);
                }
                return self.ready.take();
            }
            if self.ended {
                return None;
            }
            match self.composed() {
                Some(2) => self.common += 1,
                Some(w) => self.ready = Some(w),
                None => {
                    self.ended = true;
                    self.common = 0;
                }
            }
        }
    }
}

/// Streaming sort key: no allocation or raw guest memory access.
struct Key<'a, S> {
    s: &'a S,
    len: usize,
    level: usize,
    rules: Rules,
    /// The first unit that is looked at, and how many before it have a special weight.
    start: (usize, usize),
    weights: Level<'a, S>,
}
impl<'a, S: Fn(usize) -> u16> Key<'a, S> {
    fn new(s: &'a S, len: usize, rules: Rules) -> Self {
        Self::behind(s, len, rules, (0, 0))
    }
    fn behind(s: &'a S, len: usize, rules: Rules, start: (usize, usize)) -> Self {
        Self { s, len, level: 0, rules, start, weights: Level::new(s, len, 0, rules, start) }
    }
}
impl<S: Fn(usize) -> u16> Iterator for Key<'_, S> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        if self.level >= 5 {
            return None;
        }
        if let Some(w) = self.weights.next() {
            return Some(w);
        }
        self.level += 1;
        self.weights = Level::new(self.s, self.len, self.level, self.rules, self.start);
        (self.level < 5).then_some(1)
    }
}

pub fn compare(a: &impl Fn(usize) -> u16, la: usize, b: &impl Fn(usize) -> u16, lb: usize) -> Ordering {
    compare_with(a, la, b, lb, Rules(0))
}

/// [`compare`] under `rules`. A text that changes meanwhile gives some order, and no unit is
/// asked for behind `la` and `lb`.
pub fn compare_with(
    a: &impl Fn(usize) -> u16,
    la: usize,
    b: &impl Fn(usize) -> u16,
    lb: usize,
    rules: Rules,
) -> Ordering {
    // How many units weigh the same, and how many do but for the case.
    let (mut same, mut alike, mut case) = (0, 0, Ordering::Equal);
    while alike < la && alike < lb {
        let Some(order) = rules.but_for_case(a(alike), b(alike)) else { break };
        alike += 1;
        if case.is_eq() {
            case = order;
            same += usize::from(order.is_eq());
        }
    }
    if alike == la && alike == lb {
        return case;
    }
    if alike < la && alike < lb {
        // Two letters behind the same letters: the first weight that differs decides.
        let [first, second] = [a(alike), b(alike)].map(|unit| rules.apply(sections(unit))[0]);
        if let Some((x, y)) = first.iter().zip(second).find(|(x, y)| x != y) {
            return x.cmp(y);
        }
    }
    // What both begin with weighs the same. Its last letter is looked at again: it takes the
    // weight of an accent behind it, and leaves a weight where one text ends.
    let parts = |i| rules.apply(sections(a(i)));
    let start = (0..same).rev().find(|&i| !parts(i)[0].is_empty()).unwrap_or(0);
    // How many units before it have a special weight moves the places of both alike. It shows
    // only where a place is cut off at 0xFFFF.
    let counted = if la.max(lb) > 0xFFFF { start } else { 0 };
    let special = (0..counted).filter(|&i| !parts(i)[4].is_empty()).count();
    Key::behind(a, la, rules, (start, special)).cmp(Key::behind(b, lb, rules, (start, special)))
}

/// A letter or an ideograph of those that most texts are of, in its small form: two of these are
/// equal under `NORM_IGNORECASE` when their small forms are one.
fn common(unit: u16) -> Option<u16> {
    match unit {
        0x41..=0x5A | 0xC0..=0xD6 | 0xD8..=0xDE | 0x410..=0x42F => Some(unit + 0x20),
        0x400..=0x40F => Some(unit + 0x50),
        0x20
        | 0x30..=0x39
        | 0x61..=0x7A
        | 0xDF..=0xF6
        | 0xF8..=0xFE
        | 0x430..=0x45F
        | 0x4E00..=0x9FA5
        | 0xAC00..=0xD7A3 => Some(unit),
        _ => None,
    }
}

/// The weights that a unit begins with, of its letter and its accent, which `NORM_IGNORECASE` leaves
/// as they are.
fn letter_and_accent(unit: u16) -> &'static [u16] {
    let key = unit_key(unit);
    let mut levels = 0;
    let end = key.iter().position(|&weight| {
        levels += usize::from(weight == 1);
        levels == 2
    });
    &key[..end.unwrap_or(key.len())]
}

/// A unit that is looked for without regard to case.
#[derive(Clone, Copy, Debug)]
pub struct Letter {
    unit: u16,
    common: Option<u16>,
    weights: &'static [u16],
}

impl Letter {
    pub fn new(unit: u16) -> Letter {
        Letter { unit, common: common(unit), weights: letter_and_accent(unit) }
    }

    /// Whether `other` is equal to it under `NORM_IGNORECASE`, each of them alone. A search asks
    /// this of every unit, so the whole comparison is made only when letter and accent are the same.
    pub fn is(&self, other: u16) -> bool {
        if other == self.unit {
            return true;
        }
        if let (Some(a), Some(b)) = (self.common, common(other)) {
            return a == b;
        }
        self.weights == letter_and_accent(other)
            && compare_with(&|_| self.unit, 1, &|_| other, 1, Rules(Rules::IGNORECASE)).is_eq()
    }
}

/// [`Letter::is`] of two units, neither of which is asked for again.
pub fn same_letter(a: u16, b: u16) -> bool {
    match (common(a), common(b)) {
        (Some(a), Some(b)) => a == b,
        _ => Letter::new(a).is(b),
    }
}

/// D212 sizing default: return required units, copy at most count, and
/// terminate only when count > required. Exact/short behavior is unverified
/// on Windows. C locale retains the existing identity copy behavior.
pub fn transform(
    s: impl Fn(usize) -> u16,
    len: usize,
    english: bool,
    count: usize,
    mut put: impl FnMut(usize, u16),
) -> usize {
    if english {
        let mut required = 0;
        for w in Key::new(&s, len, Rules(0)) {
            if required < count {
                put(required, w);
            }
            required += 1;
        }
        if count > required {
            put(required, 0);
        }
        required
    } else {
        if count > len {
            for i in 0..len {
                put(i, s(i));
            }
            put(len, 0);
        }
        len
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{vec, vec::Vec};

    const OBS: &str = include_str!("../../../tests/windows-observations/collation/run-42263530257-probe-stdout.txt");
    const MULTI: &str = include_str!("../../../tests/windows-observations/xfrm/keys.tsv");
    fn hex(s: &str) -> Vec<u16> {
        if s.is_empty() { Vec::new() } else { s.split(',').map(|x| u16::from_str_radix(x, 16).unwrap()).collect() }
    }
    fn key(s: &[u16]) -> Vec<u16> {
        Key::new(&|i| s[i], s.len(), Rules(0)).collect()
    }
    fn cmp(a: &str, b: &str) -> i32 {
        let a: Vec<_> = a.encode_utf16().collect();
        let b: Vec<_> = b.encode_utf16().collect();
        compare(&|i| a[i], a.len(), &|i| b[i], b.len()) as i32 + 2
    }
    #[test]
    fn fourteen_native_comparisons() {
        // CompareStringW LCID 0409 flags 0; run 42263530257 CMP i=0..13.
        for (a, b, want) in [
            ("a", "A", 1),
            ("A", "a", 3),
            ("a", "b", 1),
            ("ß", "ss", 2),
            ("Æ", "AE", 2),
            ("_", "!", 3),
            ("_", "$", 3),
            ("あ", "ア", 3),
            ("-", "_", 1),
            ("a", "á", 1),
            ("co-op", "coop", 3),
            ("cote", "côte", 1),
            ("e\u{301}", "é", 2),
            ("b", "a", 3),
        ] {
            assert_eq!(cmp(a, b), want, "{a:?} / {b:?}");
        }
    }
    /// Pairs of `words` that compare otherwise than `rows` says, a `<`, `=` or `>` for each pair.
    fn differences(words: &[&[u16]], rows: &str, rules: Rules) -> usize {
        let mut wrong = 0;
        assert_eq!(rows.split_whitespace().count(), words.len());
        for (a, row) in words.iter().zip(rows.split_whitespace()) {
            assert_eq!(row.len(), words.len());
            for (b, want) in words.iter().zip(row.chars()) {
                let ours = compare_with(&|i| a[i], a.len(), &|i| b[i], b.len(), rules);
                wrong += usize::from(ours != ['<', '=', '>'].iter().position(|&c| c == want).unwrap().cmp(&1));
            }
        }
        wrong
    }
    /// The key as Windows writes it, in bytes.
    fn bytes(text: &[u16], rules: Rules) -> Vec<u8> {
        Key::new(&|i| text[i], text.len(), rules).chain([0]).map(|w| u8::try_from(w).unwrap()).collect()
    }
    const B37: &str = include_str!("../../../docs/m11-evidence/typed/B37/m11_kernelbase_text-stdout.txt");
    /// The key of every unit under every flag: `T-weights` of run B37 has a sum for each 16.
    #[test]
    fn every_unit_under_each_flag_as_windows() {
        for (name, flags) in [
            ("0", 0),
            ("NORM_IGNORECASE", 0x1),
            ("NORM_IGNORENONSPACE", 0x2),
            ("NORM_IGNORESYMBOLS", 0x4),
            ("LINGUISTIC_IGNORECASE", 0x10),
            ("LINGUISTIC_IGNOREDIACRITIC", 0x20),
            ("SORT_STRINGSORT", 0x1000),
            ("NORM_IGNOREKANATYPE", 0x1_0000),
            ("NORM_IGNOREWIDTH", 0x2_0000),
            ("all but symbols", 0x3_0003),
            ("NORM_LINGUISTIC_CASING", 0x800_0000),
        ] {
            let rules = Rules::new(flags).unwrap();
            let title = std::format!("weights, {name}:");
            let sums = B37.lines().skip_while(|l| *l != title).skip(1).take(64);
            let sums: Vec<_> = sums.flat_map(|l| l.split_whitespace().skip(1)).collect();
            assert_eq!(sums.len(), 0x1000);
            for (start, want) in (0..=u16::MAX).step_by(16).zip(sums) {
                let keys: Vec<_> = (0..16).map(|i| bytes(&[start + i], rules)).collect();
                let mut sum = 2_166_136_261u32;
                for key in &keys {
                    sum = (sum ^ key.len() as u32).wrapping_mul(16_777_619);
                    sum = key.iter().fold(sum, |sum, &b| (sum ^ u32::from(b)).wrapping_mul(16_777_619));
                }
                let filled = keys.iter().any(|key| key.len() > 5);
                let ours = if filled { std::format!("{:04X}", (sum ^ sum >> 16) & 0xFFFF) } else { "-".into() };
                assert_eq!(ours, want, "{name} {start:04X}");
            }
        }
    }
    /// Two units are the same letter when they have one key, and only then: every unit against every
    /// other that `same_letter` does not refuse by letter and accent or by the small form.
    #[test]
    fn letters_are_the_same_as_their_keys_are() {
        use std::collections::{BTreeMap, BTreeSet};
        let rules = Rules::new(Rules::IGNORECASE).unwrap();
        // The first unit that has the same key.
        let mut first = BTreeMap::new();
        let first: Vec<_> = (0..=u16::MAX).map(|unit| *first.entry(bytes(&[unit], rules)).or_insert(unit)).collect();
        let one_key = |a: u16, b: u16| first[usize::from(a)] == first[usize::from(b)];
        let (mut starts, mut small) = (BTreeMap::<_, Vec<u16>>::new(), BTreeMap::<_, Vec<u16>>::new());
        // Units with the same weights, of which there are thousands without any, are one here.
        let mut seen = BTreeSet::new();
        for unit in 0..=u16::MAX {
            if seen.insert((unit_key(unit), common(unit).is_some())) {
                starts.entry(letter_and_accent(unit)).or_default().push(unit);
            }
            if let Some(letter) = common(unit) {
                small.entry(letter).or_default().push(unit);
            }
        }
        // What is refused has two keys: units with one key have one letter and accent, and two
        // common ones the same small form.
        for unit in 0..=u16::MAX {
            let other = first[usize::from(unit)];
            assert_eq!(letter_and_accent(unit), letter_and_accent(other), "{unit:04X} {other:04X}");
        }
        let mut forms = BTreeMap::new();
        for (letter, units) in &small {
            for &unit in units {
                assert_eq!(forms.entry(first[usize::from(unit)]).or_insert(letter), &letter, "{unit:04X}");
            }
        }
        assert!(forms.len() == small.len() && forms.len() > 32_000);
        // The rest, pair by pair.
        let mut equal = 0;
        for units in starts.values().chain(small.values()) {
            for &a in units {
                for &b in units {
                    assert_eq!([same_letter(a, b), Letter::new(a).is(b)], [one_key(a, b); 2], "{a:04X} {b:04X}");
                    equal += usize::from(a < b && one_key(a, b));
                }
            }
        }
        assert!(equal > 2_000, "{equal}");
        // Some letters against all units.
        for a in [0, 1, 0x20, 0x2D, 0x41, 0x61, 0xE9, 0xFF, 0x130, 0x301, 0x3C2, 0x436, 0x46F, 0x4E2D, 0xAD, 0xFF21] {
            for b in 0..=u16::MAX {
                assert_eq!([same_letter(a, b), Letter::new(a).is(b)], [one_key(a, b); 2], "{a:04X} {b:04X}");
            }
        }
        // Of ASCII it is the letters alone, which a search may compare without this.
        for (a, b) in (0..0x80u8).flat_map(|a| (0..0x80u8).map(move |b| (a, b))) {
            assert_eq!(same_letter(a.into(), b.into()), a.eq_ignore_ascii_case(&b), "{a:02X} {b:02X}");
        }
    }
    /// Keys and order of the 130 words of `T-words`, run B37. What differs is known: the keys of
    /// texts with several kana, and pairs that Windows orders otherwise than by its own keys: an
    /// accent before a letter against one behind it, U+0149 against its two letters, two hyphens
    /// against a wide one, and U+304C, which is not U+304B where accents do not count.
    #[test]
    fn more_words_as_windows() {
        #[rustfmt::skip]
        const WORDS: &[&[u16]] = &[&[102, 105, 108, 101, 49],&[70, 105, 108, 101, 50],&[70, 73, 76, 69, 49, 48],&[102, 105, 108, 101, 48, 49],&[102, 105, 108, 101, 95, 49],&[102, 105, 108, 101, 45, 49],&[102, 105, 108, 101, 32, 49],&[102, 105, 108, 101, 46, 49],&[118, 49, 46, 50, 46, 51],&[86, 49, 46, 50, 46, 49, 48],&[49, 97],&[49, 65],&[73],&[105],&[304],&[305],&[105, 775],&[73, 775],&[84, 73, 84, 76, 69],&[116, 304, 116, 108, 101],&[116, 305, 116, 108, 101],&[1],&[2],&[9],&[10],&[97, 9, 98],&[65, 32, 66],&[97, 1, 98],&[127],&[133],&[160],&[8195],&[963],&[962],&[931],&[940, 957],&[902, 925],&[1081],&[1049],&[1080, 774],&[1488],&[1488, 1456],&[1575],&[1570],&[1575, 1619],&[2309],&[2325, 2381],&[3585],&[3648, 3585],&[3585, 3648],&[4304],&[7312],&[1329],&[1377],&[12363],&[12364],&[12363, 12441],&[12459],&[65398],&[65398, 65438],&[12540],&[12459, 12540],&[12459, 12450],&[12445],&[12363, 12445],&[12353],&[12354],&[12354, 12450, 65393],&[12450, 12354, 65393],&[19968],&[20108],&[13312],&[55360, 56320],&[44033],&[4352, 4449],&[12593],&[63744],&[35912],&[45],&[45, 45],&[45, 97, 45, 98],&[97, 45, 45, 98],&[97, 45, 98, 45],&[97, 39, 45, 98],&[97, 45, 39, 98],&[99, 111, 45, 111, 112, 45, 115],&[99, 111, 111, 112, 45, 115],&[65293],&[65287],&[8208],&[8217],&[173],&[64257],&[102, 105],&[70, 73],&[452],&[453],&[454],&[100, 382],&[329],&[700, 110],&[189],&[49, 8260, 50],&[8551],&[118, 105, 105, 105],&[13217],&[8482],&[116, 109],&[101, 769, 803],&[101, 803, 769],&[7865, 769],&[769, 101],&[97, 769, 769],&[55348, 56670],&[233, 233],&[101, 233],&[233, 101],&[67, 58, 92, 80, 114, 111, 103, 114, 97, 109, 32, 70, 105, 108, 101, 115, 32, 40, 120, 56, 54, 41, 92, 83, 111, 109, 101, 32, 67, 111, 109, 112, 97, 110, 121, 92, 83, 111, 109, 101, 32, 71, 97, 109, 101, 92, 67, 111, 110, 116, 101, 110, 116, 92, 84, 101, 120, 116, 117, 114, 101, 115, 92, 69, 110, 118, 105, 114, 111, 110, 109, 101, 110, 116, 92, 82, 111, 99, 107, 115, 92, 97, 46, 100, 100, 115],&[67, 58, 92, 80, 114, 111, 103, 114, 97, 109, 32, 70, 105, 108, 101, 115, 32, 40, 120, 56, 54, 41, 92, 83, 111, 109, 101, 32, 67, 111, 109, 112, 97, 110, 121, 92, 83, 111, 109, 101, 32, 71, 97, 109, 101, 92, 67, 111, 110, 116, 101, 110, 116, 92, 84, 101, 120, 116, 117, 114, 101, 115, 92, 69, 110, 118, 105, 114, 111, 110, 109, 101, 110, 116, 92, 82, 111, 99, 107, 115, 92, 65, 46, 68, 68, 83],&[67, 58, 92, 80, 114, 111, 103, 114, 97, 109, 32, 70, 105, 108, 101, 115, 32, 40, 120, 56, 54, 41, 92, 83, 111, 109, 101, 32, 67, 111, 109, 112, 97, 110, 121, 92, 83, 111, 109, 101, 32, 71, 97, 109, 101, 92, 67, 111, 110, 116, 101, 110, 116, 92, 84, 101, 120, 116, 117, 114, 101, 115, 92, 69, 110, 118, 105, 114, 111, 110, 109, 101, 110, 116, 92, 82, 111, 99, 107, 115, 92, 98, 46, 100, 100, 115],&[67, 58, 47, 80, 114, 111, 103, 114, 97, 109, 32, 70, 105, 108, 101, 115, 32, 40, 120, 56, 54, 41, 47, 83, 111, 109, 101, 32, 67, 111, 109, 112, 97, 110, 121],&[64],&[126],&[91],&[94],&[96],&[43],&[60],&[61],&[124]];
        const KANA: [usize; 5] = [61, 62, 64, 67, 68];
        // In a key of LINGUISTIC_IGNOREDIACRITIC a mark leaves a trace on its letter. Windows
        // compares as if it did not.
        const MARKS: [usize; 11] = [16, 17, 39, 41, 44, 56, 59, 108, 109, 110, 112];
        for (flags, differ) in [
            (0, 8),
            (0x1, 8),
            (0x2, 2),
            (0x4, 8),
            (0x1_0000, 10),
            (0x2_0000, 8),
            (0x1000, 10),
            (0x10, 8),
            (0x20, 2),
            (0x3_0001, 10),
            (0x5, 8),
            (0x1001, 10),
        ] {
            let rules = Rules::new(flags).unwrap();
            // The keys of T-sort's words stand before these.
            let line = |start: std::string::String| B37.lines().rev().find_map(|l| l.strip_prefix(start.as_str()));
            for (i, word) in WORDS.iter().enumerate() {
                let want = line(std::format!("key, {flags:X}, word {i}: ")).unwrap();
                let ours: Vec<_> = bytes(word, rules).iter().map(|b| std::format!("{b:02X}")).collect();
                let known = KANA.contains(&i) || flags == 0x20 && MARKS.contains(&i);
                assert_eq!(ours.join(" ") != want, known, "{flags:X} {i} {word:X?}");
            }
            let rows = line(std::format!("order, {flags:X}: ")).unwrap();
            assert_eq!(differences(WORDS, rows, rules), differ, "{flags:X}");
        }
    }
    /// Every pair of the 62 words of `m11_kernelbase_text T-sort`, under each flag, as Windows
    /// compares them (run B34). Two pairs do not follow Windows' own sort keys: a hyphen and
    /// an apostrophe against a lone U+0301 under `SORT_STRINGSORT`.
    #[test]
    fn flags_as_windows() {
        const ORDERS: &str = include_str!("../../../docs/m11-evidence/typed/B34/m11_kernelbase_text-stdout.txt");
        #[rustfmt::skip]
        const WORDS: &[&[u16]] = &[&[97],&[65],&[98],&[225],&[97, 769],&[193],&[95],&[33],&[36],&[45],&[39],&[32],&[],&[99, 111, 45, 111, 112],&[99, 111, 111, 112],&[99, 111, 95, 111, 112],&[67, 79, 45, 79, 80],&[223],&[115, 115],&[83, 83],&[198],&[97, 101],&[65, 69],&[12354],&[12450],&[65393],&[65313],&[65345],&[49],&[48, 49],&[50],&[49, 48],&[97, 50],&[97, 49, 48],&[102, 105, 108, 101, 32, 57],&[102, 105, 108, 101, 32, 49, 48],&[1632],&[188],&[73],&[105],&[304],&[305],&[945],&[913],&[940],&[1078],&[1046],&[20013],&[44032],&[8205],&[173],&[65534],&[55357, 56832],&[97],&[105, 116, 39, 115],&[105, 116, 115],&[97, 32, 98],&[97, 98],&[769],&[9312],&[8364],&[189]];
        for (name, flags, differ) in [
            ("0", 0, 0),
            ("NORM_IGNORECASE", 0x1, 0),
            ("NORM_IGNORENONSPACE", 0x2, 0),
            ("NORM_IGNORESYMBOLS", 0x4, 0),
            ("LINGUISTIC_IGNORECASE", 0x10, 0),
            ("LINGUISTIC_IGNOREDIACRITIC", 0x20, 0),
            ("SORT_STRINGSORT", 0x1000, 4),
            ("NORM_IGNOREKANATYPE", 0x1_0000, 0),
            ("NORM_IGNOREWIDTH", 0x2_0000, 0),
            ("all but symbols", 0x3_0003, 0),
            ("NORM_LINGUISTIC_CASING", 0x800_0000, 0),
        ] {
            let rules = Rules::new(flags).unwrap();
            let start = std::format!("order, {name}: ");
            let rows = ORDERS.lines().find_map(|l| l.strip_prefix(start.as_str())).unwrap();
            assert_eq!(differences(WORDS, rows, rules), differ, "{name}");
        }
        assert!(Rules::new(0x8).is_none());
    }
    /// Units that are taken for the same but for the case compare so by their keys: every unit,
    /// one for each set of weights, against all that share its other weights.
    #[test]
    fn units_that_differ_in_case() {
        use std::collections::{BTreeMap, BTreeSet};
        for flags in [0, 1, 2, 4, 0x10, 0x20, 0x1000, 0x1_0000, 0x2_0000, 0x3_0001, 0x3_0003, 0x7] {
            let rules = Rules::new(flags).unwrap();
            let (mut seen, mut groups) = (BTreeSet::new(), BTreeMap::<_, Vec<u16>>::new());
            for unit in 0..=u16::MAX {
                let parts = rules.apply(sections(unit));
                if seen.insert(parts) || unit < 0x80 {
                    groups.entry([parts[0], parts[1], parts[3], parts[4]]).or_default().push(unit);
                }
            }
            let mut pairs = 0;
            for (&a, &b) in
                groups.values().flat_map(|group| group.iter().flat_map(|a| group.iter().map(move |b| (a, b))))
            {
                if let Some(order) = rules.but_for_case(a, b) {
                    pairs += usize::from(a != b);
                    // Alone, before a letter and before an accent.
                    for behind in [None, Some(0x61), Some(0x301)] {
                        let key = |unit| {
                            let text = move |i: usize| if i == 0 { unit } else { behind.unwrap() };
                            Key::new(&text, 1 + usize::from(behind.is_some()), rules).collect::<Vec<_>>()
                        };
                        assert_eq!(key(a).cmp(&key(b)), order, "{a:X} {b:X} {behind:X?} {flags:X}");
                    }
                }
            }
            assert!(pairs > 1000, "{pairs} {flags:X}");
        }
    }

    /// The way that skips what both texts begin with finds the order of the whole keys.
    #[test]
    fn a_common_beginning_changes_nothing() {
        const UNITS: &[u16] = &[
            0x61, 0x41, 0x62, 0x65, 0x45, 0xE9, 0xC9, 0x301, 0x300, 0x30, 0x32, 0x5F, 0x20, 0x2D, 0x27, 0x5C, 0xDF,
            0xC6, 0x3042, 0x30A2, 0xFF71, 0xFF21, 0x3B1, 0x391, 0xAC00, 0x4E2D, 0x200D, 0, 1, 0xD83D, 0xDE00, 0xFF0D,
            0x660, 0x130,
        ];
        let mut seed = 0x1448_1448u64;
        let mut below = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize % n
        };
        let flags = [0, 1, 2, 4, 0x10, 0x20, 0x1000, 0x1_0000, 0x2_0000, 0x3_0001, 0x3_0003, 0x1005, 0x7];
        for _ in 0..400_000 {
            let mut unit = || if below(9) == 0 { below(0x1_0000) as u16 } else { UNITS[below(UNITS.len())] };
            let start: [u16; 6] = core::array::from_fn(|_| unit());
            let ends: [[u16; 4]; 2] = core::array::from_fn(|_| core::array::from_fn(|_| unit()));
            let same = below(7);
            let [a, mut b] = ends.map(|end| [&start[..same], &end[..below(5)]].concat());
            // The same letters in the other case, half the time.
            for unit in &mut b[..same] {
                if below(2) == 0 && (0x61..=0x7A).contains(&(*unit | 0x20)) {
                    *unit ^= 0x20;
                }
            }
            let rules = Rules::new(flags[below(flags.len())]).unwrap();
            let (at, bt) = (|i: usize| a[i], |i: usize| b[i]);
            let whole = Key::new(&at, a.len(), rules).cmp(Key::new(&bt, b.len(), rules));
            assert_eq!(compare_with(&at, a.len(), &bt, b.len(), rules), whole, "{a:X?} {b:X?} {rules:?}");
        }
        // Places at and past 0xFFFF, where hyphens before them decide whether they are cut off.
        let rules = Rules::new(0).unwrap();
        for hyphens in [0, 1, 2, 3, 40] {
            for len in 0xFFFA..0x1_0006 {
                let unit = |i: usize| if i < hyphens { 0x2D } else { 0x61 };
                let (at, bt) =
                    (|i| if i == len { 0x2D } else { unit(i) }, |i| if i == len + 1 { 0x2D } else { unit(i) });
                let whole = Key::new(&at, len + 3, rules).cmp(Key::new(&bt, len + 3, rules));
                assert_eq!(compare_with(&at, len + 3, &bt, len + 3, rules), whole, "{hyphens} {len:X}");
            }
        }
    }
    #[test]
    fn all_bmp_keys_and_sampled_order() {
        // Stronger than run-boundary + 40-string-unit samples: verify every
        // original required/ret and key, then every neighbor and fixed seed.
        let mut keys = Vec::new();
        for line in OBS.lines().filter(|s| s.starts_with("WSX ")) {
            let fields: Vec<_> = line.split_whitespace().collect();
            let u = u16::from_str_radix(fields[1].strip_prefix("u=").unwrap(), 16).unwrap();
            let expected = hex(fields[4].strip_prefix("key=[").unwrap().strip_suffix(']').unwrap());
            assert_eq!(usize::from(u), keys.len());
            assert_eq!(fields[2].strip_prefix("req=").unwrap().parse::<usize>().unwrap(), expected.len());
            assert_eq!(fields[3].strip_prefix("ret=").unwrap().parse::<usize>().unwrap(), expected.len());
            assert_eq!(key(&[u]), expected, "unit {u:04x}");
            keys.push(expected);
        }
        assert_eq!(keys.len(), 65536);
        let check = |a: u16, b: u16| {
            assert_eq!(compare(&|_| a, 1, &|_| b, 1), keys[a as usize].cmp(&keys[b as usize]), "{a:04x}/{b:04x}")
        };
        for a in 0..65535 {
            check(a, a + 1);
        }
        let mut seed = 0x21426100u64;
        for _ in 0..100000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let a = seed as u16;
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            check(a, seed as u16);
        }
    }
    #[test]
    fn forty_keys_and_sizing_defaults() {
        // run 42259262682: req/ret and keys observed with count=64 only.
        let mut rows = 0;
        for line in MULTI.lines().filter(|s| !s.starts_with('#')).skip(1) {
            let f: Vec<_> = line.split('\t').collect();
            let input = hex(f[1]);
            let expected = hex(f[4]);
            let required = f[2].parse::<usize>().unwrap();
            assert_eq!(f[3].parse::<usize>().unwrap(), required);
            assert_eq!(key(&input), expected, "row {}", f[0]);
            for count in [0, 1, required - 1, required, required + 1, 64] {
                let mut dst = vec![0xbeef; count + 2];
                assert_eq!(transform(|i| input[i], input.len(), true, count, |i, w| dst[i] = w), required);
                let n = count.min(required);
                assert_eq!(&dst[..n], &expected[..n]);
                if count > required {
                    assert_eq!(dst[required], 0);
                }
                assert!(dst[count..].iter().all(|&w| w == 0xbeef));
                if count <= required {
                    assert!(dst[n..].iter().all(|&w| w == 0xbeef));
                }
            }
            rows += 1;
        }
        assert_eq!(rows, 40);
    }
    #[test]
    fn other_locale_identity_is_unchanged() {
        for input in [&[0x61, 0xe9][..], &[]] {
            for count in 0..5 {
                let mut out = [0xbeef; 6];
                assert_eq!(transform(|i| input[i], input.len(), false, count, |i, w| out[i] = w), input.len());
                if count > input.len() {
                    assert_eq!(&out[..input.len()], input);
                    assert_eq!(out[input.len()], 0);
                } else {
                    assert_eq!(out, [0xbeef; 6]);
                }
            }
        }
    }
}
