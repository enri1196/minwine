//! The durations of `GetDurationFormatEx` (D1171), by its Learn page.

use crate::nls::{QUOTE, put_num, quoted, run};

const SECOND: u64 = 10_000_000;

/// LOCALE_SDURATION of English (United States); the invariant locale's is
/// inferred to be the same.
pub const DURATION: &str = "h:mm:ss";

/// The 100 ns intervals of a SYSTEMTIME's day, hour, minute, second and
/// millisecond, none of which has a bound (Learn).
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
        put_num(out, low, min);
    } else {
        number(out, high, min.saturating_sub(9));
        put_num(out, low, 9);
    }
}

/// Format `total` 100 ns intervals by the picture `pic` (read until a 0
/// unit). The first field takes the whole duration, a later one what its next
/// larger unit leaves (Learn has every field after a larger one; inferred for
/// another order). Everything is truncated, not rounded.
pub fn format(pic: impl Fn(usize) -> u16, total: u64, out: &mut impl FnMut(u16)) {
    let mut first = true;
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
        // The field's unit, and how many make the next larger one.
        let (unit, next) = match u8::try_from(c).unwrap_or(0) {
            b'd' => (86_400 * SECOND, u64::MAX),
            b'h' | b'H' => (3600 * SECOND, 24),
            b'm' => (60 * SECOND, 60),
            b's' => (SECOND, 60),
            b'f' => {
                let n = n.min(9);
                let value = if first { total } else { total % SECOND };
                let kept = value / 10u64.pow(7u32.saturating_sub(n as u32));
                number(out, kept, if first { 1 } else { n.min(7) });
                // Learn: below 100 ns every digit is 0.
                (7..n).for_each(|_| out(u16::from(b'0')));
                first = false;
                continue;
            }
            _ => {
                (0..n).for_each(|_| out(c));
                continue;
            }
        };
        let value = total / unit;
        number(out, if first { value } else { value % next }, n.min(2));
        first = false;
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

    #[test]
    fn limits() {
        assert_eq!(text("s.fff", 10_000), "0.001");
        assert_eq!(text("fff", 0), "0");
        assert_eq!(text("s", u64::MAX), "1844674407370");
        assert_eq!(text("fffffff", u64::MAX), "18446744073709551615");
        assert_eq!(text("d H", u64::MAX), "21350398 5");
        assert_eq!(text("s.ffffffffffff", 51_234_567), "5.123456700");
        assert_eq!(text("", 5), "");
        assert_eq!(text("'it''s 'm", 600_000_000), "it's 1");
        assert_eq!(intervals(1, 25, 61, 61, 1000), intervals(2, 2, 2, 2, 0));
    }
}
