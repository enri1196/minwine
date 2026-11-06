//! D214: English-US, flags 0, from Windows run 42263530257, not DUCET.
//! Four 0001 delimiters separate primary, secondary, tertiary, kana and
//! special sections. Restore common lower-level weights (2), compose marks
//! additively, and omit trailing commons. This reproduces all 40 keys in run
//! 42259262682. Contextual kana/contractions and supplementary keys remain
//! unverified; the BMP sweep proves single-unit keys, not arbitrary strings.
use core::cmp::Ordering;

#[path = "windows_collation_data.rs"]
mod data;

fn unit_key(u: u16) -> &'static [u16] {
    let i = data::RUNS.partition_point(|&(_, last, _, _)| last < u);
    let (_, _, start, len) = data::RUNS[i];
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

/// Untrimmed weights of a level, including common weights suppressed in a
/// single-unit key. The bool marks an additive primary-ignorable accent.
struct Raw<'a, S> {
    s: &'a S,
    len: usize,
    level: usize,
    unit: usize,
    at: usize,
    special_seen: usize,
}
impl<'a, S: Fn(usize) -> u16> Raw<'a, S> {
    fn new(s: &'a S, len: usize, level: usize) -> Self {
        Self { s, len, level, unit: 0, at: 0, special_seen: 0 }
    }
}
impl<S: Fn(usize) -> u16> Iterator for Raw<'_, S> {
    type Item = (u16, bool);
    fn next(&mut self) -> Option<Self::Item> {
        while self.unit < self.len {
            let parts = sections((self.s)(self.unit));
            let values = parts[self.level];
            let count = if matches!(self.level, 1 | 2) { values.len().max(parts[0].len() / 2) } else { values.len() };
            if self.at < count {
                let at = self.at;
                self.at += 1;
                let mut value = values.get(at).copied().unwrap_or(2);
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
    fn new(s: &'a S, len: usize, level: usize) -> Self {
        Self { raw: Raw::new(s, len, level), pending: None, common: 0, ready: None, ended: false }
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
    weights: Level<'a, S>,
}
impl<'a, S: Fn(usize) -> u16> Key<'a, S> {
    fn new(s: &'a S, len: usize) -> Self {
        Self { s, len, level: 0, weights: Level::new(s, len, 0) }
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
        self.weights = Level::new(self.s, self.len, self.level);
        (self.level < 5).then_some(1)
    }
}

pub fn compare(a: &impl Fn(usize) -> u16, la: usize, b: &impl Fn(usize) -> u16, lb: usize) -> Ordering {
    Key::new(a, la).cmp(Key::new(b, lb))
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
        for w in Key::new(&s, len) {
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
        Key::new(&|i| s[i], s.len()).collect()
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
