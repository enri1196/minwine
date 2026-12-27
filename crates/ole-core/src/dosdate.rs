//! MS-DOS dates and times (`CoFileTimeToDosDateTime`,
//! `CoDosDateTimeToFileTime`).

const DAY: u64 = 86_400 * 10_000_000;
/// Days from 1601-01-01 to 1980-01-01.
const DAYS_1980: u64 = 138_426;

fn leap(y: u64) -> bool {
    y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400))
}

fn month_days(y: u64, m: u64) -> u64 {
    match m {
        2 => 28 + u64::from(leap(y)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The FILETIME of a DOS date and time; `None` when either is not valid.
pub fn to_filetime(date: u16, time: u16) -> Option<u64> {
    let (y, m, d) = (1980 + u64::from(date >> 9), u64::from(date >> 5 & 15), u64::from(date & 31));
    let (h, min, s) = (u64::from(time >> 11), u64::from(time >> 5 & 63), 2 * u64::from(time & 31));
    if !(1..=12).contains(&m) || d == 0 || d > month_days(y, m) || h > 23 || min > 59 || s > 58 {
        return None;
    }
    let days = DAYS_1980
        + (1980..y).map(|y| 365 + u64::from(leap(y))).sum::<u64>()
        + (1..m).map(|m| month_days(y, m)).sum::<u64>()
        + d
        - 1;
    Some(days * DAY + (h * 3600 + min * 60 + s) * 10_000_000)
}

/// The DOS date and time of a FILETIME, seconds rounded up to an even
/// count; `None` before 1980 or after 2107.
pub fn from_filetime(ft: u64) -> Option<(u16, u16)> {
    // Two seconds are the unit; a part of one counts as a whole.
    let ft = ft.checked_next_multiple_of(20_000_000)?;
    let mut days = (ft / DAY).checked_sub(DAYS_1980)?;
    let secs = ft % DAY / 10_000_000;
    let mut y = 1980;
    while days >= 365 + u64::from(leap(y)) {
        days -= 365 + u64::from(leap(y));
        y += 1;
        if y > 2107 {
            return None;
        }
    }
    let mut m = 1;
    while days >= month_days(y, m) {
        days -= month_days(y, m);
        m += 1;
    }
    let date = (y - 1980) << 9 | m << 5 | (days + 1);
    let time = ((secs / 3600) << 11) | ((secs / 60 % 60) << 5) | (secs % 60 / 2);
    Some((date as u16, time as u16))
}
