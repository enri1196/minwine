//! `RtlTimeToTimeFields` and `RtlTimeFieldsToTime`: 100 ns units since
//! 1601-01-01 (a `FILETIME`, `LARGE_INTEGER` time) to and from calendar
//! fields, on the proleptic Gregorian calendar, as Windows counts.

/// `TIME_FIELDS` (and `SYSTEMTIME`, which has the same members in another
/// order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeFields {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
    /// 0 is Sunday.
    pub weekday: u16,
}

pub const TICKS_PER_SECOND: i64 = 10_000_000;
const TICKS_PER_DAY: i64 = 86_400 * TICKS_PER_SECOND;
/// Days from 1601-01-01 (a Monday) to 1970-01-01.
pub const DAYS_1601_TO_1970: i64 = 134_774;
/// Seconds from 1601 to 1970 and to 1980.
pub const SECONDS_1601_TO_1970: i64 = DAYS_1601_TO_1970 * 86_400;
pub const SECONDS_1601_TO_1980: i64 = (DAYS_1601_TO_1970 + 3652) * 86_400;

/// Days since 0000-03-01 of a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    (y, m, d)
}

fn epoch_1601() -> i64 {
    days_from_civil(1601, 1, 1)
}

pub fn is_leap(y: u16) -> bool {
    let y = y as i64;
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

pub fn days_in_month(y: u16, m: u16) -> u16 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// `RtlTimeToTimeFields`. Negative times give `None` (`FileTimeToSystemTime`
/// fails on them).
pub fn to_fields(t: i64) -> Option<TimeFields> {
    if t < 0 {
        return None;
    }
    let days = t / TICKS_PER_DAY;
    let rest = t % TICKS_PER_DAY;
    let (y, m, d) = civil_from_days(epoch_1601() + days);
    let secs = rest / TICKS_PER_SECOND;
    Some(TimeFields {
        year: u16::try_from(y).ok()?,
        month: m as u16,
        day: d as u16,
        hour: (secs / 3600) as u16,
        minute: (secs / 60 % 60) as u16,
        second: (secs % 60) as u16,
        milliseconds: ((rest % TICKS_PER_SECOND) / 10_000) as u16,
        // 1601-01-01 was a Monday.
        weekday: ((days + 1) % 7) as u16,
    })
}

/// `RtlTimeFieldsToTime`: `None` for fields out of range (the weekday is
/// ignored).
pub fn from_fields(f: &TimeFields) -> Option<i64> {
    if f.year < 1601
        || !(1..=12).contains(&f.month)
        || f.day < 1
        || f.day > days_in_month(f.year, f.month)
        || f.hour > 23
        || f.minute > 59
        || f.second > 59
        || f.milliseconds > 999
    {
        return None;
    }
    let days = days_from_civil(f.year as i64, f.month as i64, f.day as i64) - epoch_1601();
    let secs = days * 86_400 + f.hour as i64 * 3600 + f.minute as i64 * 60 + f.second as i64;
    Some(secs * TICKS_PER_SECOND + f.milliseconds as i64 * 10_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f([year, month, day, hour, minute, second, ms, wd]: [u16; 8]) -> TimeFields {
        TimeFields { year, month, day, hour, minute, second, milliseconds: ms, weekday: wd }
    }

    #[test]
    fn known_dates() {
        assert_eq!(to_fields(0), Some(f([1601, 1, 1, 0, 0, 0, 0, 1])), "a Monday");
        let unix = SECONDS_1601_TO_1970 * TICKS_PER_SECOND;
        assert_eq!(to_fields(unix), Some(f([1970, 1, 1, 0, 0, 0, 0, 4])), "a Thursday");
        assert_eq!(unix, 116_444_736_000_000_000);
        let t = unix + (951_782_400 + 3_661) * TICKS_PER_SECOND + 1_234_567;
        assert_eq!(to_fields(t), Some(f([2000, 2, 29, 1, 1, 1, 123, 2])), "2000-02-29, a Tuesday");
        assert_eq!(from_fields(&f([2000, 2, 29, 1, 1, 1, 123, 0])), Some(t - 4567));
        assert_eq!(SECONDS_1601_TO_1980 * TICKS_PER_SECOND, from_fields(&f([1980, 1, 1, 0, 0, 0, 0, 0])).unwrap());
        assert_eq!(to_fields(-1), None);
    }

    #[test]
    fn round_trips_and_rejects() {
        for &t in &[0i64, 1, 864_000_000_000, 132_000_000_000_000_000, 2_650_467_743_999_999_999] {
            let fields = to_fields(t).unwrap();
            assert_eq!(from_fields(&fields), Some(t - t % 10_000), "{t}");
        }
        assert_eq!(from_fields(&f([2001, 2, 29, 0, 0, 0, 0, 0])), None);
        assert_eq!(from_fields(&f([1600, 12, 31, 0, 0, 0, 0, 0])), None);
        assert_eq!(from_fields(&f([2020, 13, 1, 0, 0, 0, 0, 0])), None);
        assert_eq!(from_fields(&f([2020, 1, 1, 24, 0, 0, 0, 0])), None);
        assert_eq!(from_fields(&f([2020, 1, 1, 0, 0, 0, 1000, 0])), None);
        assert!(is_leap(2000) && !is_leap(1900) && is_leap(2024));
    }
}
