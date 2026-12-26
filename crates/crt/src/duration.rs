//! The durations of `GetDurationFormatEx` (D1279), by its Learn page and
//! native run 51923981536 (probe `text`, D1334).

use crate::nls::{QUOTE, put_num, quoted, run};

const SECOND: u64 = 10_000_000;

/// LOCALE_SDURATION of English (United States); the invariant locale's is
/// inferred to be the same.
pub const DURATION: &str = "h:mm:ss";

/// The 100 ns intervals of a SYSTEMTIME's day, hour, minute, second and
/// millisecond.
pub fn intervals(day: u16, hour: u16, minute: u16, second: u16, ms: u16) -> u64 {
    let hours = u64::from(day) * 24 + u64::from(hour);
    let seconds = (hours * 60 + u64::from(minute)) * 60 + u64::from(second);
    seconds * SECOND + u64::from(ms) * (SECOND / 1000)
}

/// Prints `v` with at least `min` digits.
pub fn number(out: &mut impl FnMut(u16), v: u64, min: usize) {
    const HALF: u64 = 1_000_000_000;
    let (high, low) = (v / HALF, (v % HALF) as u32);
    if high == 0 {
        // `put_num` pads to ten digits at most.
        (10..min).for_each(|_| out(u16::from(b'0')));
        put_num(out, low, min.min(10));
    } else {
        number(out, high, min.saturating_sub(9));
        put_num(out, low, 9);
    }
}

/// The unit a letter stands for, 0 for days to 4 for a second's fraction.
fn field(c: u16) -> Option<usize> {
    b"dhmsf".iter().position(|&f| u16::from(f) == c || f == b'h' && c == u16::from(b'H'))
}

/// Format `total` 100 ns intervals by the picture `pic` (read until a 0
/// unit). The largest unit in it takes the whole duration, wherever it is,
/// and every other one what its next larger unit leaves. Each has at least as
/// many digits as letters. Everything is truncated, not rounded.
pub fn format(pic: impl Fn(usize) -> u16, total: u64, out: &mut impl FnMut(u16)) {
    let mut largest = usize::MAX;
    let mut i = 0;
    while pic(i) != 0 {
        if pic(i) == QUOTE {
            i = quoted(&pic, i + 1, &mut |_| {});
            continue;
        }
        largest = largest.min(field(pic(i)).unwrap_or(usize::MAX));
        i += 1;
    }
    let mut i = 0;
    loop {
        let c = pic(i);
        if c == 0 {
            return;
        }
        if c == QUOTE {
            i = quoted(&pic, i + 1, out);
            continue;
        }
        let n = run(&pic, i);
        i += n;
        let Some(field) = field(c) else {
            (0..n).for_each(|_| out(c));
            continue;
        };
        let whole = field == largest;
        // The field's unit, and how many make the next larger one.
        let (unit, next) = match field {
            0 => (86_400 * SECOND, u64::MAX),
            1 => (3600 * SECOND, 24),
            2 => (60 * SECOND, 60),
            3 => (SECOND, 60),
            _ => {
                let n = n.min(9);
                let value = if whole { total } else { total % SECOND };
                number(out, value / 10u64.pow(7u32.saturating_sub(n as u32)), n.min(7));
                // Learn: below 100 ns every digit is 0.
                (7..n).for_each(|_| out(u16::from(b'0')));
                continue;
            }
        };
        let value = total / unit;
        number(out, if whole { value } else { value % next }, n);
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn text(pic: &str, total: u64) -> String {
        let p: Vec<u16> = pic.encode_utf16().collect();
        let mut out = Vec::new();
        format(|i| p.get(i).copied().unwrap_or(0), total, &mut |c| out.push(c));
        String::from_utf16(&out).unwrap()
    }

    #[test]
    fn learns_examples() {
        let long = intervals(14, 2, 45, 12, 247);
        for (pic, want) in [
            ("d:hh:mm:ss", "14:02:45:12"),
            ("hh:mm:ss:ff", "338:45:12:24"),
            ("hh:mm:ss:fff", "338:45:12:247"),
            ("h' h 'mm' m 'ss' s'", "338 h 45 m 12 s"),
        ] {
            assert_eq!(text(pic, long), want);
        }
        let seconds = intervals(0, 0, 0, 345, 0);
        for (pic, want) in [
            ("hh:mm:ss", "00:05:45"),
            ("h:mm:ss", "0:05:45"),
            ("mm:ss", "05:45"),
            ("m:ss", "5:45"),
            ("mm' m 'ss' s'", "05 m 45 s"),
            ("ss", "345"),
            ("ss' seconds'", "345 seconds"),
        ] {
            assert_eq!(text(pic, seconds), want);
        }
        for (pic, want) in [
            ("s.fff", "5.123"),
            ("s.ffffff", "5.123456"),
            ("s.fffffffff", "5.123456700"),
            ("fff 'ms'", "5123 ms"),
            ("ffffff 'microseconds'", "5123456 microseconds"),
            ("fffffffff 'ns'", "5123456700 ns"),
        ] {
            assert_eq!(text(pic, 51_234_567), want);
        }
    }

    /// Run 51923981536: each picture for 1234567890123, 599999999 and
    /// 7812001234567.
    #[test]
    fn as_windows() {
        for (pic, want) in [
            (DURATION, ["34:17:36", "0:00:59", "217:00:00"]),
            ("d:hh:mm:ss", ["1:10:17:36", "0:00:00:59", "9:01:00:00"]),
            ("ss mm hh d", ["36 17 10 1", "59 00 00 0", "00 00 01 9"]),
            ("h:mm", ["34:17", "0:00", "217:00"]),
            ("hhh", ["034", "000", "217"]),
            ("s.f", ["123456.7", "59.9", "781200.1"]),
            ("s.ffffffffff", ["123456.789012300", "59.999999900", "781200.123456700"]),
            ("mm:ss 'min'", ["2057:36 min", "00:59 min", "13020:00 min"]),
            ("m'm'", ["2057m", "0m", "13020m"]),
            ("x", ["x", "x", "x"]),
            ("f", ["1234567", "599", "7812001"]),
            ("ss.ff d", ["36.78 1", "59.99 0", "00.12 9"]),
        ] {
            for (total, want) in [1_234_567_890_123, 599_999_999, 7_812_001_234_567].into_iter().zip(want) {
                assert_eq!(text(pic, total), want, "{pic} of {total}");
            }
        }
    }

    #[test]
    fn limits() {
        assert_eq!(text("s.fff", 10_000), "0.001");
        assert_eq!(text("fff", 0), "000");
        assert_eq!(text("s", u64::MAX), "1844674407370");
        assert_eq!(text("fffffff", u64::MAX), "18446744073709551615");
        assert_eq!(text("d H", u64::MAX), "21350398 5");
        assert_eq!(text("hhhhhhhhhhhh", 0), "000000000000");
        assert_eq!(text("s.ffffffffffff", 51_234_567), "5.123456700");
        assert_eq!(text("", 5), "");
        assert_eq!(text("'it''s 'm", 600_000_000), "it's 1");
        assert_eq!(intervals(1, 25, 61, 61, 1000), intervals(2, 2, 2, 2, 0));
    }
}
