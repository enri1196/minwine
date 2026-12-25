//! What a user can change of a locale (D1171): the LCTYPEs `SetLocaleInfo`
//! takes, the values each allows (Learn, "Locale Information Constants" and
//! the constants' pages), and what other LCTYPEs follow from a changed one
//! (its table "Closely Related Locale Information Constants").
//!
//! The values are REG_SZ in the user's `Control Panel\International`, whose
//! value names are public knowledge (Windows' resource kits list them).

use crate::nls::{self, QUOTE, quoted, run};

/// The most units a value has, with its terminator.
pub const MAX: usize = 80;

/// What a value must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A decimal number up to this.
    Number(u32),
    /// Text of at least and at most so many units, the terminator not
    /// counted (Learn counts it).
    Text(usize, usize),
    /// Digits between semicolons ("3;2;0").
    Grouping,
    /// A calendar of the locale: the Gregorian one alone (Learn: the type
    /// "can only represent a calendar that is available for the
    /// corresponding locale").
    Calendar,
}

/// (LCTYPE, value name, kind). Learn's settable constants but
/// LOCALE_IREADINGLAYOUT, whose value name is not documented, and
/// LOCALE_SDATE, LOCALE_STIME and LOCALE_ITIME, which are parts of a picture
/// ([`part_of`]).
const ITEMS: &[(u32, &str, Kind)] = &[
    (0x0c, "sList", Kind::Text(1, 3)),
    (0x0d, "iMeasure", Kind::Number(1)),
    (0x0e, "sDecimal", Kind::Text(1, 3)),
    (0x0f, "sThousand", Kind::Text(0, 3)),
    (0x10, "sGrouping", Kind::Grouping),
    (0x11, "iDigits", Kind::Number(9)),
    (0x12, "iLZero", Kind::Number(1)),
    (0x13, "sNativeDigits", Kind::Text(10, 10)),
    (0x14, "sCurrency", Kind::Text(0, 12)),
    (0x16, "sMonDecimalSep", Kind::Text(1, 3)),
    (0x17, "sMonThousandSep", Kind::Text(0, 3)),
    (0x18, "sMonGrouping", Kind::Grouping),
    (0x19, "iCurrDigits", Kind::Number(9)),
    (0x1b, "iCurrency", Kind::Number(3)),
    (0x1c, "iNegCurr", Kind::Number(15)),
    (SHORT_DATE, "sShortDate", Kind::Text(1, MAX - 1)),
    (LONG_DATE, "sLongDate", Kind::Text(1, MAX - 1)),
    (0x28, "s1159", Kind::Text(0, 14)),
    (0x29, "s2359", Kind::Text(0, 14)),
    (0x50, "sPositiveSign", Kind::Text(0, 4)),
    (0x51, "sNegativeSign", Kind::Text(0, 4)),
    (0x79, "sShortTime", Kind::Text(1, MAX - 1)),
    (TIME, "sTimeFormat", Kind::Text(1, MAX - 1)),
    (0x1006, "sYearMonth", Kind::Text(1, MAX - 1)),
    (0x1009, "iCalendarType", Kind::Calendar),
    (0x100a, "iPaperSize", Kind::Number(65_535)),
    (0x100c, "iFirstDayOfWeek", Kind::Number(6)),
    (0x100d, "iFirstWeekOfYear", Kind::Number(2)),
    (0x1010, "iNegNumber", Kind::Number(4)),
    (0x1014, "NumShape", Kind::Number(2)),
];

/// LOCALE_SSHORTDATE, LOCALE_SLONGDATE, LOCALE_STIMEFORMAT.
const SHORT_DATE: u32 = 0x1f;
const LONG_DATE: u32 = 0x20;
const TIME: u32 = 0x1003;

const CURRENCY: u32 = 0x1b;
const NEGATIVE_CURRENCY: u32 = 0x1c;

/// LOCALE_SDATE, LOCALE_STIME, LOCALE_ITIME.
const DATE_SEPARATOR: u32 = 0x1d;
const TIME_SEPARATOR: u32 = 0x1e;
const CLOCK: u32 = 0x23;

/// The registry value name of a settable LCTYPE.
pub fn value_name(lctype: u32) -> Option<&'static str> {
    ITEMS.iter().find(|i| i.0 == lctype).map(|i| i.1)
}

/// Whether a user's change can alter `lctype`, itself or through what it is a
/// part of.
pub fn changeable(lctype: u32) -> bool {
    value_name(part_of(lctype).unwrap_or(lctype)).is_some()
}

/// The number in `units`, all of them digits.
pub fn number(units: &[u16]) -> Option<u32> {
    if units.is_empty() {
        return None;
    }
    units.iter().try_fold(0u32, |n, &c| {
        let d = u32::from(c).checked_sub(u32::from(b'0')).filter(|d| *d < 10)?;
        n.checked_mul(10)?.checked_add(d)
    })
}

/// Whether `units` is a value of the settable `lctype`.
pub fn valid(lctype: u32, units: &[u16]) -> bool {
    let Some(&(_, _, kind)) = ITEMS.iter().find(|i| i.0 == lctype) else { return false };
    match kind {
        Kind::Number(max) => number(units).is_some_and(|n| n <= max),
        Kind::Text(min, max) => (min..=max).contains(&units.len()),
        Kind::Calendar => number(units) == Some(1),
        Kind::Grouping => {
            // Learn: at most 10 characters with the terminator.
            units.len() <= 9 && units.split(|&c| c == u16::from(b';')).all(|g| g.len() == 1 && number(g).is_some())
        }
    }
}

/// The NUMBERFMT grouping of a LOCALE_SGROUPING: its digits, without the
/// final 0 that repeats the last group; one without it stops there, which
/// NUMBERFMT says with a 0 ("3;0" is 3, "3;2;0" is 32, "3" is 30).
pub fn grouping(units: &[u16]) -> u32 {
    let digits = || units.split(|&c| c == u16::from(b';')).filter_map(number);
    let n = digits().fold(0u32, |n, d| n.saturating_mul(10).saturating_add(d));
    if n != 0 && digits().next_back() == Some(0) { n / 10 } else { n.saturating_mul(10) }
}

/// The settable LCTYPE whose value `lctype` is a part of.
pub fn part_of(lctype: u32) -> Option<u32> {
    Some(match lctype {
        // SDATE, IDATE, ICENTURY, IDAYLZERO, IMONLZERO.
        DATE_SEPARATOR | 0x21 | 0x24 | 0x26 | 0x27 => SHORT_DATE,
        // ILDATE.
        0x22 => LONG_DATE,
        // STIME, ITIME, ITLZERO, ITIMEMARKPOSN.
        TIME_SEPARATOR | CLOCK | 0x25 | 0x1005 => TIME,
        // IPOSSYMPRECEDES, IPOSSEPBYSPACE.
        0x54 | 0x55 => CURRENCY,
        // INEGSIGNPOSN, INEGSYMPRECEDES, INEGSEPBYSPACE.
        0x53 | 0x56 | 0x57 => NEGATIVE_CURRENCY,
        _ => return None,
    })
}

/// One piece of a picture: a run of a letter, or literal text.
struct Pieces<'a> {
    pic: &'a [u16],
    at: usize,
    letters: &'a [u8],
}

impl Iterator for Pieces<'_> {
    /// (the letter or 0, the first index, the index after the last).
    type Item = (u8, usize, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let pic = |i: usize| self.pic.get(i).copied().unwrap_or(0);
        let letter = |i: usize| u8::try_from(pic(i)).ok().filter(|c| self.letters.contains(c));
        let start = self.at;
        if start >= self.pic.len() {
            return None;
        }
        if let Some(c) = letter(start) {
            self.at += run(&pic, start);
            return Some((c, start, self.at));
        }
        while self.at < self.pic.len() && letter(self.at).is_none() {
            self.at = if pic(self.at) == QUOTE { quoted(&pic, self.at + 1, &mut |_| {}) } else { self.at + 1 };
        }
        Some((0, start, self.at))
    }
}

fn pieces<'a>(pic: &'a [u16], letters: &'a [u8]) -> Pieces<'a> {
    Pieces { pic, at: 0, letters }
}

const DATE_LETTERS: &[u8] = b"dMy";
const TIME_LETTERS: &[u8] = b"hHms";

/// The literal between the first two fields of a picture.
fn separator<'a>(pic: &'a [u16], letters: &'a [u8]) -> &'a [u16] {
    let mut fields = pieces(pic, letters).skip_while(|p| p.0 == 0).skip(1);
    match (fields.next(), fields.next()) {
        (Some((0, a, b)), Some(_)) => &pic[a..b],
        _ => &[],
    }
}

/// The part `lctype` of `value`, the changed value of its [`part_of`], in
/// `out`: its units.
pub fn part(lctype: u32, value: &[u16], out: &mut [u16; MAX]) -> usize {
    let date = |c: u8| pieces(value, DATE_LETTERS).find(|p| p.0 == c).map_or(0, |p| p.2 - p.1);
    let first = |a: u8, b: u8| pieces(value, b"dMyhHt").map(|p| p.0).find(|c| [a, b].contains(c));
    let n = match lctype {
        DATE_SEPARATOR | TIME_SEPARATOR => {
            let s = separator(value, if lctype == DATE_SEPARATOR { DATE_LETTERS } else { TIME_LETTERS });
            let mut n = 0;
            let mut put = |c| {
                if n < MAX {
                    out[n] = c;
                    n += 1;
                }
            };
            let at = |i: usize| s.get(i).copied().unwrap_or(0);
            let mut i = 0;
            while i < s.len() {
                if at(i) == QUOTE {
                    i = quoted(&at, i + 1, &mut put);
                } else {
                    put(at(i));
                    i += 1;
                }
            }
            return n;
        }
        // 0 month-day-year, 1 day-month-year, 2 year-month-day.
        0x21 | 0x22 => match pieces(value, DATE_LETTERS).find(|p| p.0 != 0 && !(p.0 == b'd' && p.2 - p.1 > 2)) {
            Some((b'd', ..)) => 1,
            Some((b'y', ..)) => 2,
            _ => 0,
        },
        0x24 => u32::from(date(b'y') > 2),
        0x26 => u32::from(date(b'd') == 2),
        0x27 => u32::from(date(b'M') == 2),
        CLOCK => u32::from(first(b'h', b'H') == Some(b'H')),
        0x25 => u32::from(pieces(value, TIME_LETTERS).any(|p| matches!(p.0, b'h' | b'H') && p.2 - p.1 > 1)),
        0x1005 => {
            let hour = first(b'h', b'H').unwrap_or(b'h');
            u32::from(first(b't', hour) == Some(b't'))
        }
        _ => currency_part(lctype, number(value).unwrap_or(0)),
    };
    out[0] = u16::from(b'0') + n as u16;
    1
}

/// Learn, "LOCALE_INEGSIGNPOSN" and its neighbours, from the pattern of the
/// order.
fn currency_part(lctype: u32, order: u32) -> u32 {
    let pattern = nls::currency_pattern(lctype >= 0x56 || lctype == 0x53, order).as_bytes();
    let at = |c: u8| pattern.iter().position(|&p| p == c);
    let (symbol, amount) = (at(b'$'), at(b'n'));
    match lctype {
        0x54 | 0x56 => u32::from(symbol < amount),
        0x55 | 0x57 => u32::from(pattern.contains(&b' ')),
        _ => match (at(b'-'), symbol) {
            // Parentheses around both; before the symbol, after it; before
            // both, after both.
            (Some(s), Some(d)) if s + 1 == d => 3,
            (Some(s), Some(d)) if s == d + 1 => 4,
            (Some(0), _) => 1,
            (Some(_), _) => 2,
            _ => 0,
        },
    }
}

/// The picture `pic` with the part `lctype` (LOCALE_SDATE, LOCALE_STIME or
/// LOCALE_ITIME) set to `value`: every separator between two fields, or the
/// letters of the hour. `None` for a value that is none, or one too long.
pub fn with_part(lctype: u32, pic: &[u16], value: &[u16], out: &mut [u16; MAX]) -> Option<usize> {
    let letters = if lctype == DATE_SEPARATOR { DATE_LETTERS } else { TIME_LETTERS };
    let clock = match lctype {
        // Learn: at most 4 characters with the terminator.
        DATE_SEPARATOR | TIME_SEPARATOR if (1..=3).contains(&value.len()) && !value.contains(&QUOTE) => None,
        CLOCK => Some(if number(value).filter(|&n| n < 2)? == 1 { b'H' } else { b'h' }),
        _ => return None,
    };
    let old = separator(pic, letters);
    let mut n = 0;
    let mut put = |c: u16| {
        // Room for the terminator.
        let slot = out[..MAX - 1].get_mut(n)?;
        *slot = c;
        n += 1;
        Some(())
    };
    for (letter, a, b) in pieces(pic, letters) {
        for &c in &pic[a..b] {
            match (letter, clock) {
                (b'h' | b'H', Some(to)) => put(u16::from(to))?,
                (0, None) if !old.is_empty() && &pic[a..b] == old => {
                    value.iter().try_for_each(|&c| put(c))?;
                    break;
                }
                _ => put(c)?,
            }
        }
    }
    Some(n)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn part_str(lctype: u32, value: &str) -> String {
        let mut out = [0; MAX];
        let n = part(lctype, &units(value), &mut out);
        String::from_utf16(&out[..n]).unwrap()
    }

    #[test]
    fn values() {
        let ok = |t, s: &str| valid(t, &units(s));
        assert!(ok(0x0e, ",") && !ok(0x0e, "") && ok(0x0e, "abc") && !ok(0x0e, "abcd"));
        assert!(ok(0x0f, ""));
        assert!(ok(0x11, "9") && !ok(0x11, "10") && !ok(0x11, "x") && !ok(0x11, "") && !ok(0x11, "-1"));
        assert!(ok(0x10, "3;2;0") && ok(0x10, "3") && !ok(0x10, "3;") && !ok(0x10, "33;0") && !ok(0x10, "3;2;2;2;2;0"));
        assert!(ok(0x13, "0123456789") && !ok(0x13, "012345678"));
        assert!(ok(0x1f, &"y".repeat(79)) && !ok(0x1f, &"y".repeat(80)) && !ok(0x1f, ""));
        assert!(ok(0x1009, "1") && !ok(0x1009, "2") && !ok(0x1009, "23") && !ok(0x1009, "0"));
        // LOCALE_SDATE follows LOCALE_SSHORTDATE; a day's name and the
        // locale's own name are fixed.
        assert!(changeable(0x1f) && changeable(0x1d) && !changeable(0x2a) && !changeable(0x5c));
        // A name or a part cannot be set as a value.
        assert!(!ok(0x2a, "Monday") && !ok(0x1d, "/") && value_name(0x02).is_none());
        assert_eq!(value_name(0x1f), Some("sShortDate"));
        assert_eq!(number(&units("4294967295")), Some(u32::MAX));
        assert_eq!(number(&units("4294967296")), None);
    }

    #[test]
    fn groupings() {
        for (s, want) in [("3;0", 3), ("3;2;0", 32), ("3", 30), ("3;2", 320), ("0", 0), ("0;0", 0)] {
            assert_eq!(grouping(&units(s)), want, "{s}");
        }
    }

    /// The parts of English (United States)'s own values are its table's.
    #[test]
    fn parts_of_the_defaults() {
        for t in 1..=0x1014 {
            let Some(whole) = part_of(t) else { continue };
            let (nls::Info::Value(whole, _), nls::Info::Value(want, _)) = (nls::info(whole), nls::info(t)) else {
                panic!("{t:#x} is not retained")
            };
            assert_eq!(part_str(t, whole), want, "{t:#x}");
        }
    }

    #[test]
    fn parts() {
        assert_eq!(part_str(0x1d, "dd.MM.yy"), ".");
        assert_eq!(part_str(0x1d, "d' of 'MMMM"), " of ");
        assert_eq!(part_str(0x1d, "yyyy"), "");
        let date = |s: &str| [0x21, 0x24, 0x26, 0x27].map(|t| part_str(t, s)).concat();
        assert_eq!(
            (date("dd.MM.yy"), date("yyyy-M-dd"), date("M/d/yyyy")),
            ("1011".into(), "2110".into(), "0100".into())
        );
        assert_eq!((part_str(0x22, "dddd, d MMMM yyyy"), part_str(0x22, "yyyy, MMMM d")), ("1".into(), "2".into()));
        let time = |s: &str| [0x23, 0x25, 0x1005].map(|t| part_str(t, s)).concat();
        assert_eq!((time("HH:mm:ss"), time("tt h:mm"), time("hh.mm tt")), ("110".into(), "001".into(), "010".into()));
        // INEGSIGNPOSN, INEGSYMPRECEDES, INEGSEPBYSPACE of -$n, $-n, n- $, n -$.
        let negative = |s: &str| [0x53, 0x56, 0x57].map(|t| part_str(t, s)).concat();
        assert_eq!(["1", "2", "13", "3", "8"].map(negative), ["310", "410", "201", "210", "101"]);
        assert_eq!([0x54, 0x55].map(|t| part_str(t, "3")).concat(), "01");
    }

    #[test]
    fn changed_parts() {
        let with = |t, pic: &str, v: &str| {
            let mut out = [0; MAX];
            let n = with_part(t, &units(pic), &units(v), &mut out)?;
            Some(String::from_utf16(&out[..n]).unwrap())
        };
        assert_eq!(with(0x1d, "M/d/yyyy", "-").as_deref(), Some("M-d-yyyy"));
        assert_eq!(with(0x1d, "dddd, M/d/yyyy", " . ").as_deref(), Some("dddd . M/d/yyyy"));
        assert_eq!(with(0x1e, "h:mm:ss tt", ".").as_deref(), Some("h.mm.ss tt"));
        assert_eq!(with(0x23, "hh:mm:ss 'h'", "1").as_deref(), Some("HH:mm:ss 'h'"));
        assert_eq!(with(0x23, "HH:mm", "0").as_deref(), Some("hh:mm"));
        for bad in [(0x23, "2"), (0x23, "x"), (0x1d, ""), (0x1d, "abcd"), (0x1d, "'"), (0x0e, ".")] {
            assert_eq!(with(bad.0, "M/d/yyyy", bad.1), None, "{bad:?}");
        }
        assert_eq!(with(0x1d, &"M/d/".repeat(19), "---"), None);
    }
}
