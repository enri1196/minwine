//! `StrFormatByteSize*`, `StrFormatKBSize` and `StrFromTimeInterval` (M11,
//! D1324): sizes with three significant digits, sizes in whole KB, and times
//! with a number of digits, from the tables of Learn's pages. The words are
//! English, minwine's one language; the separators are the caller's.

/// The units of a size after bytes. A KB is 1024 bytes in Learn's tables and on
/// Windows (run 51923981536); Learn's remark that Windows 10 counts in thousands
/// does not hold for these functions.
const UNITS: [&str; 7] = [" bytes", " KB", " MB", " GB", " TB", " PB", " EB"];

fn text(s: &str, push: &mut impl FnMut(u16)) {
    s.bytes().for_each(|b| push(u16::from(b)));
}

/// `v` in decimal with at least `width` digits, `thousands` between groups
/// of three when given.
fn decimal(v: u64, width: usize, thousands: Option<&[u16]>, push: &mut impl FnMut(u16)) {
    let mut digits = [b'0'; 20];
    let (mut rest, mut n) = (v, 0);
    while rest != 0 || n < width.max(1) {
        digits[n] = b'0' + (rest % 10) as u8;
        rest /= 10;
        n += 1;
    }
    for i in (0..n).rev() {
        push(u16::from(digits[i]));
        if let Some(t) = thousands.filter(|_| i > 0 && i.is_multiple_of(3)) {
            t.iter().for_each(|&c| push(c));
        }
    }
}

/// `value` with three significant digits, the rest dropped or, with `round`,
/// rounded to the nearest. The unit is the largest it fills, or the next one
/// from 1000 on, so that there are never four digits: 1000 KB are "0.97 MB".
/// Bytes go to 1023 (run 51923981536).
pub fn byte_size(value: u64, round: bool, point: &[u16], mut push: impl FnMut(u16)) {
    let push = &mut push;
    let mut unit = (value.checked_ilog2().unwrap_or(0) / 10) as usize;
    if unit == 0 {
        decimal(value, 1, None, push);
        return text(UNITS[0], push);
    }
    // The value in hundredths, tenths or ones of the unit.
    let scaled = |decimals: u32, unit: usize| {
        let shift = 10 * unit as u32;
        let half = if round { 1u128 << (shift - 1) } else { 0 };
        ((u128::from(value) * 10u128.pow(decimals) + half) >> shift) as u64
    };
    let mut decimals = 2;
    let mut v = scaled(decimals, unit);
    while v >= 1000 && decimals > 0 {
        decimals -= 1;
        v = scaled(decimals, unit);
    }
    if v >= 1000 {
        (unit, decimals) = (unit + 1, 2);
        v = scaled(decimals, unit);
    }
    let one = 10u64.pow(decimals);
    decimal(v / one, 1, None, push);
    if decimals > 0 {
        point.iter().for_each(|&c| push(c));
        decimal(v % one, decimals as usize, None, push);
    }
    text(UNITS[unit], push);
}

/// [`byte_size`] of a signed value: a negative one is bytes with a sign (run
/// 51923981536).
pub fn signed_byte_size(value: i64, point: &[u16], mut push: impl FnMut(u16)) {
    if value >= 0 {
        return byte_size(value as u64, false, point, push);
    }
    push(u16::from(b'-'));
    decimal(value.unsigned_abs(), 1, None, &mut push);
    text(UNITS[0], &mut push);
}

/// `value` in whole KB, a part of one counting as one, its digits grouped. A
/// negative count is in parentheses, and the sum that rounds up wraps, so the
/// largest values come out negative too (run 51923981536).
pub fn kb_size(value: i64, thousands: &[u16], mut push: impl FnMut(u16)) {
    let kb = value.wrapping_add(1023) / 1024;
    text(if kb < 0 { "(" } else { "" }, &mut push);
    decimal(kb.unsigned_abs(), 1, Some(thousands), &mut push);
    text(if kb < 0 { ")" } else { "" }, &mut push);
    text(UNITS[1], &mut push);
}

/// `StrFromTimeInterval`: hours, minutes and seconds with `digits`
/// significant digits in all, each after a space; the fields that no digit is
/// left for are not written, nor hours and minutes that are zero. A count below
/// 0 is no limit (run 52351796023). The time is
/// rounded to the nearest second, and the sum that does so wraps (all in run
/// 51923981536; Learn says "Fractions of seconds are ignored").
pub fn time_interval(ms: u32, digits: i32, mut push: impl FnMut(u16)) {
    let seconds = ms.wrapping_add(500) / 1000;
    let fields = [(seconds / 3600, " hr"), (seconds / 60 % 60, " min"), (seconds % 60, " sec")];
    let mut left = u32::try_from(digits).unwrap_or(u32::MAX);
    for (i, (value, name)) in fields.into_iter().enumerate() {
        if (value == 0 && i + 1 < fields.len()) || left == 0 {
            continue;
        }
        let len = value.checked_ilog10().unwrap_or(0) + 1;
        // The digits beyond those left become zeros.
        let drop = 10u32.pow(len.saturating_sub(left));
        left = left.saturating_sub(len);
        push(u16::from(b' '));
        decimal(u64::from(value / drop * drop), 1, None, &mut push);
        text(name, &mut push);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::String;

    fn collect(f: impl FnOnce(&mut dyn FnMut(u16))) -> String {
        let mut s = String::new();
        f(&mut |c| s.push(char::from_u32(u32::from(c)).unwrap()));
        s
    }
    fn size(v: u64, round: bool) -> String {
        collect(|p| byte_size(v, round, &[u16::from(b'.')], p))
    }

    #[test]
    fn learns_sizes() {
        assert_eq!(size(532, false), "532 bytes");
        assert_eq!(size(1340, false), "1.30 KB");
        assert_eq!(size(23506, false), "22.9 KB");
        assert_eq!(size(2400016, false), "2.28 MB");
        assert_eq!(size(2400000000, false), "2.23 GB");
        assert_eq!(size(2147483647, true), "2.00 GB");
        assert_eq!(size(2147483647, false), "1.99 GB");
    }

    #[test]
    fn size_limits() {
        assert_eq!(size(0, false), "0 bytes");
        assert_eq!(size(1023, true), "1023 bytes");
        assert_eq!(size(1024, false), "1.00 KB");
        assert_eq!(size(10 << 10, false), "10.0 KB");
        assert_eq!(size(100 << 10, false), "100 KB");
        assert_eq!(size(999 << 10, false), "999 KB");
        assert_eq!(size((1000 << 10) - 1, false), "999 KB");
        assert_eq!(size((1000 << 10) - 1, true), "0.98 MB");
        assert_eq!(size(1000 << 10, false), "0.97 MB");
        assert_eq!(size(1010 << 20, false), "0.98 GB");
        assert_eq!(size(1023 << 40, false), "0.99 PB");
        assert_eq!(size((1 << 20) - 1, false), "0.99 MB");
        assert_eq!(size((1 << 20) - 1, true), "1.00 MB");
        assert_eq!(size((10 << 20) - 1, true), "10.0 MB");
        assert_eq!(size((10 << 20) - 1, false), "9.99 MB");
        assert_eq!(size(7 << 40, false), "7.00 TB");
        assert_eq!(size(u64::MAX, false), "15.9 EB");
        assert_eq!(size(u64::MAX, true), "16.0 EB");
        assert_eq!(collect(|p| byte_size(1536, false, &[0xB7, 0xB7], p)), "1\u{B7}\u{B7}50 KB");
    }

    #[test]
    fn negative_sizes() {
        let size = |v| collect(|p| signed_byte_size(v, &[u16::from(b'.')], p));
        assert_eq!(size(-1), "-1 bytes");
        assert_eq!(size(-70_000), "-70000 bytes");
        assert_eq!(size(i64::MIN), "-9223372036854775808 bytes");
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(1536), "1.50 KB");
        assert_eq!(size(i64::MAX), "7.99 EB");
    }

    #[test]
    fn kilobytes() {
        let kb = |v| collect(|p| kb_size(v, &[u16::from(b',')], p));
        assert_eq!(kb(0), "0 KB");
        assert_eq!(kb(1), "1 KB");
        assert_eq!(kb(1024), "1 KB");
        assert_eq!(kb(1025), "2 KB");
        assert_eq!(kb(1000 << 10), "1,000 KB");
        assert_eq!([kb(-1), kb(-2046), kb(-2047), kb(-70_000)], ["0 KB", "0 KB", "(1) KB", "(67) KB"]);
        // The sum wraps.
        assert_eq!(kb(i64::MAX), "(9,007,199,254,740,991) KB");
    }

    #[test]
    fn times() {
        let t = |ms, digits| collect(|p| time_interval(ms, digits, p));
        // Learn's table, and its program's 30 digits.
        assert_eq!([t(34000, 3), t(34000, 2), t(34000, 1)], [" 34 sec", " 34 sec", " 30 sec"]);
        assert_eq!([t(74000, 3), t(74000, 2), t(74000, 1)], [" 1 min 14 sec", " 1 min 10 sec", " 1 min"]);
        assert_eq!(t(34000, 30), " 34 sec");
        // No days.
        assert_eq!(t(4_294_960_000, 9), " 1193 hr 2 min 40 sec");
        assert_eq!(t(4_294_960_000, 2), " 1100 hr");
        // To the nearest second, in 32 bits.
        assert_eq!([t(1499, 3), t(1500, 3), t(499, 3)], [" 1 sec", " 2 sec", " 0 sec"]);
        assert_eq!([t(u32::MAX, 3), t(u32::MAX - 499, 3)], [" 0 sec", " 0 sec"]);
        assert_eq!(t(u32::MAX - 500, 2), " 1100 hr");
        // Minutes that are zero take no digit.
        assert_eq!([t(3_600_000, 5), t(3_600_000, 2)], [" 1 hr 0 sec", " 1 hr 0 sec"]);
        assert_eq!([t(3_661_000, 2), t(120_000, 2)], [" 1 hr 1 min", " 2 min 0 sec"]);
        assert_eq!(t(5000, 0), "");
        assert_eq!(t(93_784_000, -3), " 26 hr 3 min 4 sec");
    }
}
