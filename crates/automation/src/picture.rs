//! Dates and times by the pictures of a locale (`LOCALE_SSHORTDATE`,
//! `LOCALE_STIMEFORMAT`): what `GetDateFormat` and `GetTimeFormat` write,
//! but for every year a DATE has. A SYSTEMTIME starts in 1601, a DATE in 100.

use crate::date::{Udate, month_days};
use crate::locale::{Locale, lctype};

pub fn is_leap(year: u16) -> bool {
    month_days(year.into(), 2) == 29
}

/// Write `v` with at least `width` digits.
pub fn digits(v: u32, width: usize, out: &mut dyn FnMut(u16)) {
    let mut b = [b'0'; 10];
    let (mut n, mut v) = (0, v);
    while v > 0 || n == 0 {
        b[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
    }
    (n..width).for_each(|_| out(b'0'.into()));
    b[..n].iter().rev().for_each(|&d| out(d.into()));
}

fn put(locale: &dyn Locale, item: u32, out: &mut dyn FnMut(u16)) {
    locale.text(item).as_slice().iter().for_each(|&c| out(c));
}

/// The name of the day of the week, 0 being Sunday; the locale's first day is
/// Monday.
pub fn weekday(day: u16, short: bool, locale: &dyn Locale, out: &mut dyn FnMut(u16)) {
    let first = if short { lctype::SABBREVDAYNAME1 } else { lctype::SDAYNAME1 };
    put(locale, first + (u32::from(day) + 6) % 7, out);
}

/// The name of a month from 1.
pub fn month(month: u16, short: bool, locale: &dyn Locale, out: &mut dyn FnMut(u16)) {
    let first = if short { lctype::SABBREVMONTHNAME1 } else { lctype::SMONTHNAME1 };
    put(locale, first + u32::from(month) - 1, out);
}

/// Write the parts of `u` that `picture` names (Learn: "Day, Month, Year,
/// and Era Format Pictures" and "Hour, Minute, and Second Format Pictures").
/// `long_years` writes four digits where the picture has two.
pub fn write(u: &Udate, picture: &[u16], long_years: bool, locale: &dyn Locale, out: &mut dyn FnMut(u16)) {
    let mut i = 0;
    while let Some(&c) = picture.get(i) {
        let run = picture[i..].iter().take_while(|&&x| x == c).count();
        i += run;
        let hour12 = if u.hour.is_multiple_of(12) { 12 } else { u.hour % 12 };
        let two = run.min(2);
        match u8::try_from(c).unwrap_or(0) {
            b'\'' => {
                // `run` quotes: pairs are quotes, an odd one opens a text.
                (0..run / 2).for_each(|_| out(c));
                if run % 2 == 1 {
                    while let Some(&t) = picture.get(i) {
                        i += 1;
                        if t != c {
                            out(t);
                        } else if picture.get(i) == Some(&c) {
                            out(c);
                            i += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
            b'd' if run > 2 => weekday(u.day_of_week, run == 3, locale, out),
            b'd' => digits(u.day.into(), run, out),
            b'M' if run > 2 => month(u.month, run == 3, locale, out),
            b'M' => digits(u.month.into(), run, out),
            b'y' if run > 2 || long_years => digits(u.year.into(), 4, out),
            b'y' => digits((u.year % 100).into(), run, out),
            b'g' => {}
            b'h' => digits(hour12.into(), two, out),
            b'H' => digits(u.hour.into(), two, out),
            b'm' => digits(u.minute.into(), two, out),
            b's' => digits(u.second.into(), two, out),
            b't' => {
                let half = locale.text(if u.hour < 12 { lctype::S1159 } else { lctype::S2359 });
                half.as_slice().iter().take(if run == 1 { 1 } else { usize::MAX }).for_each(|&c| out(c));
            }
            _ => (0..run).for_each(|_| out(c)),
        }
    }
}
