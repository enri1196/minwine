//! Dates: the calendar parts of a DATE and back (`VarUdateFromDate`,
//! `VarDateFromUdate` and the MS-DOS and SYSTEMTIME forms), and date text in
//! (`VarDateFromStr`).

use com::hr;
use com::variant::{date_parts, in_range, is_space};

use crate::locale::{Item, Locale, lctype};

/// `VAR_*` flags of dates (`oleauto.h`).
pub mod flag {
    pub const TIME_ONLY: u32 = 0x1;
    pub const DATE_ONLY: u32 = 0x2;
    pub const VALID: u32 = 0x4;
}

/// `UDATE`: a `SYSTEMTIME` and the day of the year.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Udate {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub millisecond: u16,
    pub day_of_year: u16,
}

const DAY: i64 = 86_400;

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// The days of a month from 1 to 12.
pub fn month_days(year: i64, month: i64) -> i64 {
    match month {
        2 => 28 + i64::from(leap(year)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 30 December 1899 to the first of a month, plus `day` - 1.
fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let before = year - 1;
    let years = 365 * before + before / 4 - before / 100 + before / 400;
    let months: i64 = (1..month).map(|m| month_days(year, m)).sum();
    // 30 December 1899 is day 693,593 when 1 January of year 1 is day 0.
    years + months + day - 1 - 693_593
}

/// The DATE of a day number and a time of day. The fraction counts away from
/// zero before 30 December 1899 too.
fn date(day: i64, seconds: i64) -> f64 {
    let time = seconds as f64 / DAY as f64;
    if day < 0 { day as f64 - time } else { day as f64 + time }
}

/// The DATE of calendar parts, to the second (Learn's
/// `SystemTimeToVariantTime`: "Any milliseconds in the input date are
/// ignored"). A day past the end of its month goes on in the next one, and
/// day 0 is the last of the month before (Learn's `VarDateFromUdate`). A
/// year without its century is taken as `century` says.
pub fn pack(u: &Udate, flags: u32, century: impl Fn(u16) -> u16) -> Result<f64, u32> {
    let mut day = 0;
    if flags & flag::TIME_ONLY == 0 {
        let year = if u.year < 100 { century(u.year) } else { u.year };
        if !(1..=12).contains(&u.month) || u.day > 31 || year > 9999 {
            return Err(hr::E_INVALIDARG);
        }
        day = day_number(year.into(), u.month.into(), u.day.into());
    }
    let mut seconds = 0;
    if flags & flag::DATE_ONLY == 0 {
        if u.hour > 23 || u.minute > 59 || u.second > 59 {
            return Err(hr::E_INVALIDARG);
        }
        seconds = i64::from(u.hour) * 3600 + i64::from(u.minute) * 60 + i64::from(u.second);
    }
    let d = date(day, seconds);
    if in_range(d) { Ok(d) } else { Err(hr::E_INVALIDARG) }
}

/// The calendar parts of a DATE.
pub fn unpack(d: f64, flags: u32) -> Result<Udate, u32> {
    let p = date_parts(d).ok_or(hr::E_INVALIDARG)?;
    let mut u = Udate {
        year: p.year,
        month: p.month,
        day_of_week: p.day_of_week,
        day: p.day,
        hour: p.hour,
        minute: p.minute,
        second: p.second,
        millisecond: 0,
        day_of_year: (1..p.month).map(|m| month_days(p.year.into(), m.into()) as u16).sum::<u16>() + p.day,
    };
    if flags & flag::DATE_ONLY != 0 {
        (u.hour, u.minute, u.second) = (0, 0, 0);
    }
    Ok(u)
}

/// The packed MS-DOS date and time as calendar parts.
pub fn from_dos(date: u16, time: u16) -> Udate {
    Udate {
        year: 1980 + (date >> 9),
        month: date >> 5 & 0xF,
        day: date & 0x1F,
        hour: time >> 11,
        minute: time >> 5 & 0x3F,
        second: 2 * (time & 0x1F),
        ..Udate::default()
    }
}

/// The last year of an MS-DOS date (Learn's `DosDateTimeToVariantTime`).
pub const DOS_LAST_YEAR: u16 = 2099;

/// Calendar parts as an MS-DOS date and time, if its years have them.
pub fn to_dos(u: &Udate) -> Option<(u16, u16)> {
    (1980..=DOS_LAST_YEAR)
        .contains(&u.year)
        .then(|| ((u.year - 1980) << 9 | u.month << 5 | u.day, u.hour << 11 | u.minute << 5 | (u.second / 2)))
}

/// A word or a number of date text.
#[derive(Clone, Copy, PartialEq)]
enum Token {
    Number {
        value: u32,
        digits: usize,
    },
    Month(u16),
    /// Whether it is the afternoon's.
    Half(bool),
}

/// The most parts a date and a time have: a day, a month, a year, an hour, a
/// minute, a second, and the half of the day.
const TOKENS: usize = 7;

struct Tokens {
    /// Each token with the character that joins it to the next: `:`, `/`,
    /// `-`, `.`, `,`, a space, or 0 for none.
    list: [(Token, u8); TOKENS],
    len: usize,
}

fn lower(c: u16) -> u16 {
    if (0x41..=0x5A).contains(&c) || (0xC0..=0xDE).contains(&c) && c != 0xD7 { c + 0x20 } else { c }
}

fn is_letter(c: u16) -> bool {
    matches!(c | 0x20, 0x61..=0x7A) || c >= 0xC0
}

/// Whether `word` is this text of the locale.
fn names(word: &[u16], text: &Item) -> bool {
    let text = text.as_slice();
    text.len() == word.len() && text.iter().zip(word).all(|(&a, &b)| lower(a) == lower(b))
}

fn word_token(word: &[u16], locale: &dyn Locale) -> Option<Token> {
    let is = |t: u32| names(word, &locale.text(t));
    for i in 0..12 {
        if is(lctype::SMONTHNAME1 + i) || is(lctype::SABBREVMONTHNAME1 + i) {
            return Some(Token::Month(i as u16 + 1));
        }
    }
    let ascii = |s: &str| names(word, &Item::of(s));
    if is(lctype::S1159) || ascii("am") || ascii("a") {
        Some(Token::Half(false))
    } else if is(lctype::S2359) || ascii("pm") || ascii("p") {
        Some(Token::Half(true))
    } else {
        None
    }
}

fn tokens(at: impl Fn(usize) -> u16, locale: &dyn Locale) -> Option<Tokens> {
    let mut t = Tokens { list: [(Token::Month(0), 0); TOKENS], len: 0 };
    let mut i = 0;
    while is_space(at(i)) {
        i += 1;
    }
    while at(i) != 0 {
        let start = i;
        let token = if (0x30..=0x39).contains(&at(i)) {
            let mut value = 0u32;
            while let Some(d) = at(i).checked_sub(0x30).filter(|&d| d < 10) {
                value = value.saturating_mul(10).saturating_add(d.into());
                i += 1;
            }
            Token::Number { value, digits: i - start }
        } else {
            let mut word = Item::EMPTY;
            while is_letter(at(i)) {
                *word.units.get_mut(word.len)? = at(i);
                word.len += 1;
                i += 1;
            }
            word_token(word.as_slice(), locale)?
        };
        // White space around a separator does not count ([MS-VBAL] 5.5.1.2.4).
        let mut join = 0;
        while is_space(at(i)) {
            join = b' ';
            i += 1;
        }
        if let c @ (0x2C | 0x2D | 0x2E | 0x2F | 0x3A) = at(i) {
            join = c as u8;
            i += 1;
            while is_space(at(i)) {
                i += 1;
            }
            // Nothing is joined to the end, but for the comma or the point
            // after a word or a day.
            if at(i) == 0 && !matches!(c, 0x2C | 0x2E) {
                return None;
            }
        }
        *t.list.get_mut(t.len)? = (token, join);
        t.len += 1;
    }
    Some(t)
}

/// The time that starts at `from`: seconds of the day and how many tokens it
/// takes; `None` when no time starts there.
fn time_at(t: &Tokens, from: usize) -> Option<(i64, usize)> {
    let mut parts = [0i64; 3];
    let mut n = 0;
    let mut joined = 0;
    let mut i = from;
    while n < 3
        && i < t.len
        && let (Token::Number { value, digits: 1..=2 }, join) = t.list[i]
    {
        parts[n] = value.into();
        n += 1;
        i += 1;
        if !matches!(join, b':' | b'.') {
            break;
        }
        joined = joined.max(join);
    }
    // The half of the day may stand behind the time or before it.
    let half = |i: usize| match t.list.get(i) {
        Some(&(Token::Half(pm), _)) if i < t.len => Some(pm),
        _ => None,
    };
    let (pm, i) = match half(i) {
        Some(pm) if n > 0 => (Some(pm), i + 1),
        _ => (None, i),
    };
    if n == 0 || n == 1 && pm.is_none() || t.list[i - 1].1 == b':' {
        return None;
    }
    // With points it is a time only when it can be one.
    let [mut h, m, s] = parts;
    if m > 59 || s > 59 || h > 23 || pm.is_some() && joined == 0 && !(1..=12).contains(&h) {
        return None;
    }
    // An hour of 24 has said which half it is.
    if let Some(pm) = pm.filter(|_| h <= 12) {
        h = h % 12 + 12 * i64::from(pm);
    }
    Some((h * 3600 + m * 60 + s, i - from))
}

/// The day of a month's name, or the order of three numbers.
fn day_of(
    numbers: &[(u32, usize)],
    month: Option<u16>,
    order: u8,
    this_year: u16,
    century: &dyn Fn(u16) -> u16,
) -> Option<i64> {
    let try_day = |y: (u32, usize), m: u32, d: u32| -> Option<i64> {
        let year = match y {
            (y, digits) if digits <= 2 => i64::from(century(y as u16)),
            (y, _) => y.into(),
        };
        let ok = (100..=9999).contains(&year)
            && (1..=12).contains(&m)
            && d >= 1
            && i64::from(d) <= month_days(year, m.into());
        ok.then(|| day_number(year, m.into(), d.into()))
    };
    let this = (u32::from(this_year), 4);
    match (numbers, month) {
        (&[a], Some(m)) => {
            // A day of this year, or a month of a year.
            try_day(this, m.into(), a.0).or_else(|| try_day(a, m.into(), 1))
        }
        (&[a, b], Some(m)) => try_day(b, m.into(), a.0).or_else(|| try_day(a, m.into(), b.0)),
        (&[a, b], None) => {
            let (m, d) = if order == 1 { (b, a) } else { (a, b) };
            try_day(this, m.0, d.0)
                .or_else(|| try_day(this, d.0, m.0))
                .or_else(|| try_day(b, a.0, 1))
                .or_else(|| try_day(a, b.0, 1))
        }
        (&[a, b, c], None) => {
            let mdy = || try_day(c, a.0, b.0);
            let dmy = || try_day(c, b.0, a.0);
            let ymd = || try_day(a, b.0, c.0);
            match order {
                _ if a.1 > 2 => ymd(),
                1 => dmy().or_else(mdy).or_else(ymd),
                2 => ymd().or_else(mdy).or_else(dmy),
                _ => mdy().or_else(ymd).or_else(dmy),
            }
        }
        _ => None,
    }
}

/// The DATE of a text: a date and a time in either order, a date, or a time.
///
/// Native run r5 of `m9_com_probe` shows for English (United States) that
/// `1.5` is the time 1:05, `1,5` is 5 January of this year, `1,234` is
/// January of the year 234, and a number alone is no date. `m11_b_p15_convert`
/// of run r2 has 31 more texts: the orders of the parts, a day before the
/// month where month-day-year is no date, and that the name of a weekday is
/// not taken. The rest is inferred from [MS-VBAL] 5.5.1.2.4 (a date and time,
/// a time or a date "in that precedence order", by the locale's settings);
/// the half of the day after an hour past 12 and points in a date are
/// inferred too.
pub fn parse(
    at: impl Fn(usize) -> u16,
    locale: &dyn Locale,
    flags: u32,
    this_year: u16,
    century: impl Fn(u16) -> u16,
) -> Result<f64, u32> {
    let t = tokens(at, locale).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    let order = locale.text(lctype::IDATE).units[0].wrapping_sub(0x30) as u8;
    // The time is where a run of numbers can be one, the date the rest.
    let time = (0..t.len)
        .filter(|&i| i == 0 || !matches!(t.list[i - 1].1, b':' | b'.' | b'/' | b'-'))
        .find_map(|i| time_at(&t, i).map(|(s, n)| (s, i, n)));
    let (seconds, from, n) = time.unwrap_or((0, 0, 0));
    let mut numbers = [(0, 0); 3];
    let (mut count, mut month) = (0, None);
    for i in (0..t.len).filter(|i| !(from..from + n).contains(i)) {
        let (token, join) = t.list[i];
        // Points between numbers are a date's only where dates have them.
        let numbers_follow = i + 1 < t.len && matches!(t.list[i + 1].0, Token::Number { .. });
        match token {
            _ if join == b':' => return Err(hr::DISP_E_TYPEMISMATCH),
            Token::Number { .. }
                if join == b'.' && numbers_follow && locale.text(lctype::SDATE).units[0] != u16::from(b'.') =>
            {
                return Err(hr::DISP_E_TYPEMISMATCH);
            }
            Token::Number { value, digits: digits @ 1..=4 } if count < 3 => {
                numbers[count] = (value, digits);
                count += 1;
            }
            Token::Month(m) if month.is_none() => month = Some(m),
            _ => return Err(hr::DISP_E_TYPEMISMATCH),
        }
    }
    let day = if count == 0 && month.is_none() {
        if n == 0 {
            return Err(hr::DISP_E_TYPEMISMATCH);
        }
        0
    } else {
        day_of(&numbers[..count], month, order, this_year, &century).ok_or(hr::DISP_E_TYPEMISMATCH)?
    };
    let day = if flags & flag::TIME_ONLY != 0 { 0 } else { day };
    Ok(date(day, if flags & flag::DATE_ONLY != 0 { 0 } else { seconds }))
}
