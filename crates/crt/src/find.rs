//! The searches of `FindNLSStringEx` and `FindStringOrdinal` (D1117),
//! without guest memory.

use crate::collation;
use crate::nls::{LINGUISTIC_IGNOREDIACRITIC, NORM_IGNORENONSPACE};

/// The find flags of both functions.
const FIND_STARTSWITH: u32 = 0x10_0000;
const FIND_ENDSWITH: u32 = 0x20_0000;
const FIND_FROMSTART: u32 = 0x40_0000;
const FIND_FROMEND: u32 = 0x80_0000;

/// Where to look for the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    FromStart,
    FromEnd,
    StartsWith,
    EndsWith,
}

impl Mode {
    /// The mode in `flags` and the flags that are left; `None` for two modes
    /// at once (Learn: "mutually exclusive"). None is `FIND_FROMSTART`.
    pub fn split(flags: u32) -> Option<(Mode, u32)> {
        let all = FIND_STARTSWITH | FIND_ENDSWITH | FIND_FROMSTART | FIND_FROMEND;
        let mode = match flags & all {
            0 | FIND_FROMSTART => Mode::FromStart,
            FIND_FROMEND => Mode::FromEnd,
            FIND_STARTSWITH => Mode::StartsWith,
            FIND_ENDSWITH => Mode::EndsWith,
            _ => return None,
        };
        Some((mode, flags & !all))
    }
}

/// The start in a text of `n` units, tried in `mode`'s order, for which
/// `at` finds something.
fn search<T>(mode: Mode, n: usize, mut at: impl FnMut(usize) -> Option<T>) -> Option<T> {
    match mode {
        Mode::FromStart => (0..=n).find_map(at),
        Mode::FromEnd | Mode::EndsWith => (0..=n).rev().find_map(at),
        Mode::StartsWith => at(0),
    }
}

/// `FindStringOrdinal`: the index in a text of `n` units of a value of `vn`,
/// units compared by `same(text index, value index)`.
pub fn ordinal(mode: Mode, n: usize, vn: usize, same: impl Fn(usize, usize) -> bool) -> Option<usize> {
    let last = n.checked_sub(vn)?;
    let at = |i: usize| (0..vn).all(|k| same(i + k, k)).then_some(i);
    if mode == Mode::EndsWith { at(last) } else { search(mode, last, at) }
}

/// `FindNLSStringEx`: the index and length of the part of the `n` units
/// `text` that compares equal to the `vn` units `value` under the CompareString
/// `flags`. `equal(start, length)` is that comparison.
///
/// A match takes whole characters with the marks on them: "a" is not found
/// in "a" + U+030A unless the flags ignore the mark. A match has nothing at
/// either end that the comparison ignores, such as a soft hyphen, or a mark or
/// symbol that the flags ignore, and one at the text's start or end may have
/// such characters beyond it. A value that is all ignored, an empty one too,
/// is found at the start or the end with no length (D1159).
pub fn linguistic(
    mode: Mode,
    text: impl Fn(usize) -> u16,
    n: usize,
    value: impl Fn(usize) -> u16,
    vn: usize,
    flags: u32,
    equal: impl Fn(usize, usize) -> bool,
) -> Option<(usize, usize)> {
    let marks_ignored = flags & (NORM_IGNORENONSPACE | LINGUISTIC_IGNOREDIACRITIC) != 0;
    let mark = |t: &dyn Fn(usize) -> u16, n: usize, i: usize| i < n && collation::is_mark(&|k| t(i + k), n - i);
    let ignored = |t: &dyn Fn(usize) -> u16, n: usize, i: usize| {
        collation::is_ignored(&|k| t(i + k), n - i, flags) || (marks_ignored && mark(t, n, i))
    };
    let split = |i: usize| i > 0 && i < n && text(i) & 0xFC00 == 0xDC00 && text(i - 1) & 0xFC00 == 0xD800;
    // Before the character at `i` of the text: may a match start, or end?
    let starts = |i: usize| !split(i) && !(i > 0 && mark(&text, n, i)) && !ignored(&text, n, i);
    let stops = |i: usize| !split(i) && (marks_ignored || !mark(&text, n, i));
    if (0..vn).all(|i| ignored(&value, vn, i)) {
        return Some((if matches!(mode, Mode::FromEnd | Mode::EndsWith) { n } else { 0 }, 0));
    }
    let at = |start: usize| {
        if !starts(start) {
            return None;
        }
        let mut ends = collation::ends(&|k| text(start + k), n - start, &value, vn, flags)?;
        let len = ends.find(|&len| stops(start + len) && equal(start, len))?;
        let last = mode != Mode::EndsWith || (start + len..n).all(|i| split(i) || ignored(&text, n, i));
        last.then_some((start, len))
    };
    if mode == Mode::StartsWith {
        return at((0..n).find(|&i| !split(i) && !ignored(&text, n, i))?);
    }
    search(mode, n, at)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::nls::{NORM_IGNORECASE, NORM_IGNORENONSPACE, NORM_IGNORESYMBOLS};

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn nls(mode: Mode, text: &str, value: &str, flags: u32) -> Option<(usize, usize)> {
        let (t, v) = (units(text), units(value));
        linguistic(
            mode,
            |i| t[i],
            t.len(),
            |i| v[i],
            v.len(),
            flags,
            |at, len| collation::compare(|i| t[at + i], len, |i| v[i], v.len(), flags).is_eq(),
        )
    }

    #[test]
    fn the_modes_exclude_each_other() {
        assert_eq!(Mode::split(1), Some((Mode::FromStart, 1)));
        assert_eq!(Mode::split(FIND_FROMEND | 1), Some((Mode::FromEnd, 1)));
        assert_eq!(Mode::split(FIND_FROMEND | FIND_FROMSTART), None);
    }

    #[test]
    fn ordinal_searches() {
        let find = |mode, t: &str, v: &str| {
            let (t, v) = (units(t), units(v));
            ordinal(mode, t.len(), v.len(), |i, k| t[i] == v[k])
        };
        assert_eq!(find(Mode::FromStart, "abcabc", "bc"), Some(1));
        assert_eq!(find(Mode::FromEnd, "abcabc", "bc"), Some(4));
        assert_eq!(find(Mode::StartsWith, "abcabc", "bc"), None);
        assert_eq!(find(Mode::StartsWith, "abcabc", "abc"), Some(0));
        assert_eq!(find(Mode::EndsWith, "abcabc", "abc"), Some(3));
        assert_eq!(find(Mode::EndsWith, "abcabc", "ab"), None);
        assert_eq!(find(Mode::FromStart, "ab", "abc"), None);
        assert_eq!((find(Mode::FromStart, "ab", ""), find(Mode::FromEnd, "ab", "")), (Some(0), Some(2)));
    }

    #[test]
    fn linguistic_searches() {
        use Mode::*;
        assert_eq!(nls(FromStart, "one Two two", "two", 0), Some((8, 3)));
        assert_eq!(nls(FromStart, "one Two two", "two", NORM_IGNORECASE), Some((4, 3)));
        assert_eq!(nls(FromEnd, "two Two one", "two", NORM_IGNORECASE), Some((4, 3)));
        assert_eq!(nls(StartsWith, "one two", "one", 0), Some((0, 3)));
        assert_eq!(nls(StartsWith, "one two", "two", 0), None);
        assert_eq!(nls(EndsWith, "one two", "TWO", NORM_IGNORECASE), Some((4, 3)));
        assert_eq!(nls(EndsWith, "one two", "one", 0), None);
        // Learn's example of two lengths: A ring, composed and not.
        assert_eq!(nls(FromStart, "xA\u{30a}y", "\u{c5}", 0), Some((1, 2)));
        assert_eq!(nls(FromStart, "x\u{c5}y", "A\u{30a}", 0), Some((1, 1)));
        assert_eq!(nls(FromStart, "xA\u{30a}y", "A", 0), None);
        assert_eq!(nls(FromStart, "xA\u{30a}y", "A", NORM_IGNORENONSPACE), Some((1, 1)));
        assert_eq!(nls(FromStart, "a co-op", "co-", 0), Some((2, 3)));
        assert_eq!(nls(FromStart, "a co-op", "co", 0), Some((2, 2)));
        assert_eq!(nls(FromStart, "a co-op", "coop", 0), None);
        assert_eq!(nls(FromStart, "a co-op", "coop", NORM_IGNORESYMBOLS), Some((2, 5)));
        // Learn's soft hyphen examples of CompareInfo.IndexOf.
        assert_eq!(nls(FromStart, "ani\u{ad}mal", "\u{ad}m", 0), Some((4, 1)));
        assert_eq!(nls(FromStart, "animal", "\u{ad}m", 0), Some((3, 1)));
        assert_eq!(nls(FromStart, "animal", "\u{ad}", 0).map(|m| m.0), Some(0));
        // The run of D1159, in the order of the modes.
        let modes = [FromStart, FromEnd, StartsWith, EndsWith];
        for (text, value, flags, want) in [
            ("ani\u{ad}mal", "m", 0, [Some((4, 1)), Some((4, 1)), None, None]),
            ("am\u{ad}", "m", 0, [Some((1, 1)), Some((1, 1)), None, Some((1, 1))]),
            ("\u{ad}ma", "m", 0, [Some((1, 1)), Some((1, 1)), Some((1, 1)), None]),
            ("abc", "\u{ad}", 0, [Some((0, 0)), Some((3, 0)), Some((0, 0)), Some((3, 0))]),
            ("abc", "", 0, [Some((0, 0)), Some((3, 0)), Some((0, 0)), Some((3, 0))]),
            ("xe\u{301}", "e", 0, [None; 4]),
            ("xe\u{301}\u{301}y", "e", NORM_IGNORENONSPACE, [Some((1, 1)), Some((1, 1)), None, None]),
            ("--a--", "a", NORM_IGNORESYMBOLS, [Some((2, 1)); 4]),
            ("", "a", 0, [None; 4]),
            // Not of the run.
            ("e\u{301}", "e", NORM_IGNORENONSPACE, [Some((0, 1)); 4]),
            ("\u{1f600}", "\u{1f600}", 0, [Some((0, 2)); 4]),
        ] {
            assert_eq!(modes.map(|m| nls(m, text, value, flags)), want, "{text:?} {value:?}");
        }
        // A part of an expansion is no match.
        assert_eq!(nls(FromStart, "\u{fb01}", "f", NORM_IGNORECASE), None);
    }
}
