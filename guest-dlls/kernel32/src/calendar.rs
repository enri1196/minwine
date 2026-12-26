//! kernel32's calendar functions (D1279, D1334): dates of the supported
//! calendars in CALDATETIME structures. They are kernel32's own code on
//! Windows 26100 (native run 49113584341) and kernelbase does not export
//! them. The calendars themselves are `crt::calsys`.
//!
//! Learn documents nine of them and the structure. The parameters of
//! `CompareCalendarDates`, `GetCalendarDateFormat`, `GetCalendarDaysInMonth`,
//! `GetCalendarDifferenceInDays`, `GetCalendarMonthsInYear`,
//! `IsCalendarLeapDay` and `IsCalendarLeapMonth`, and every error below, are
//! what native run 51923981536 (probe `text`) showed, unless a function says
//! "inferred".

use crt::calendar::{civil_from_days, days_from_civil};
use crt::calsys::{self, CalDate, Calendar, Error, TICKS_PER_SECOND, Unit};
use crt::nls;
use guest_common::log::Once;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::{CalDateTime, SystemTime};

use crate::imports;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// Learn's name; the SDK's headers do not give its value.
const ERROR_DATE_OUT_OF_RANGE: u32 = 288;
const ERROR_INVALID_FLAGS: u32 = 1004;

const CAL_GREGORIAN: u32 = 1;
const CAL_GREGORIAN_US: u32 = 2;
const CAL_JAPAN: u32 = 3;
const CAL_HIJRI: u32 = 6;
const CAL_HEBREW: u32 = 8;
/// `CAL_PERSIAN` and `CAL_UMALQURA`, which minwine has no table for.
const CAL_PERSIAN: u32 = 22;
const CAL_UMALQURA: u32 = 23;
static SAID: Once = Once::new();

/// The error of a refused date.
fn code(e: Error) -> u32 {
    match e {
        Error::Invalid => ERROR_INVALID_PARAMETER,
        Error::Range => ERROR_DATE_OUT_OF_RANGE,
    }
}

/// The calendar of an identifier.
fn known(id: u32) -> Result<Calendar, u32> {
    if matches!(id, CAL_PERSIAN | CAL_UMALQURA) {
        SAID.log(1, &[b"kernel32 calendars: CAL_PERSIAN and CAL_UMALQURA are not supported"]);
    }
    Calendar::new(id).ok_or(ERROR_INVALID_PARAMETER)
}

/// `c` with its date and day of the week those of `day`.
fn on(c: CalDateTime, calendar: &Calendar, day: i64) -> Result<CalDateTime, u32> {
    let d = calendar.date(day).map_err(code)?;
    Ok(CalDateTime { era: d.era, year: d.year, month: d.month, day: d.day, day_of_week: calsys::weekday(day), ..c })
}

/// The structure at `at`, its calendar and what `day` makes of its date.
fn read_with(
    at: u64,
    day: impl Fn(&Calendar, &CalDate, u32) -> Result<i64, Error>,
) -> Result<(CalDateTime, Calendar, i64), u32> {
    if at == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let c = GuestPtr::<CalDateTime>::new(at).read();
    let calendar = known(c.calendar)?;
    let date = CalDate { era: c.era, year: c.year, month: c.month, day: c.day };
    let day = day(&calendar, &date, c.day_of_week).map_err(code)?;
    if c.hour > 23 || c.minute > 59 || c.second > 59 || c.tick >= TICKS_PER_SECOND {
        return Err(ERROR_INVALID_PARAMETER);
    }
    Ok((c, calendar, day))
}

/// The structure at `at`, its calendar and its day. A wrong day of the week
/// is an error.
fn read(at: u64) -> Result<(CalDateTime, Calendar, i64), u32> {
    read_with(at, Calendar::exact_day)
}

/// TRUE with `ERROR_SUCCESS`, or FALSE with the error.
fn done(r: Result<(), u32>) -> u32 {
    imports::SetLastError(r.err().unwrap_or(0));
    u32::from(r.is_ok())
}

/// The number asked for with `ERROR_SUCCESS`, or 0 with the error.
fn number(n: Result<u32, u32>) -> u32 {
    done(n.map(|_| ()));
    n.unwrap_or(0)
}

/// `BOOL ConvertSystemTimeToCalDateTime(const SYSTEMTIME *lpSysTime, CALID
/// calId, LPCALDATETIME lpCalDateTime)` (Learn). The SYSTEMTIME's day of the
/// week must be right, but for the Hijri calendar, which takes it as it is
/// and counts February 30 as the day after the 29th. A date before 1601 is
/// out of range (that it is refused is observed, the error is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ConvertSystemTimeToCalDateTime(st: Ptr, id: u32, out: Ptr) -> u32 {
    let (st, out) = (nt_types::wide(st), nt_types::wide(out));
    let convert = || {
        let calendar = known(id)?;
        if st == 0 || out == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let t = GuestPtr::<SystemTime>::new(st).read();
        let (year, month, d) = (t.year.into(), t.month.into(), t.day.into());
        if !nls::valid_time(t.hour, t.minute, t.second, t.milliseconds) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let day = if id == CAL_HIJRI {
            if !(1..=12).contains(&t.month) || !(1..=31).contains(&t.day) {
                return Err(ERROR_INVALID_PARAMETER);
            }
            days_from_civil(year, month, d)
        } else {
            let date = CalDate { era: 1, year: t.year.into(), month: t.month.into(), day: t.day.into() };
            known(CAL_GREGORIAN)?.exact_day(&date, t.day_of_week.into()).map_err(code)?
        };
        if t.year < 1601 {
            return Err(ERROR_DATE_OUT_OF_RANGE);
        }
        let time = CalDateTime {
            calendar: id,
            era: 0,
            year: 0,
            month: 0,
            day: 0,
            day_of_week: 0,
            hour: t.hour.into(),
            minute: t.minute.into(),
            second: t.second.into(),
            tick: u32::from(t.milliseconds) * (TICKS_PER_SECOND / 1000),
        };
        let mut c = on(time, &calendar, day)?;
        if id == CAL_HIJRI {
            c.day_of_week = t.day_of_week.into();
        }
        GuestPtr::<CalDateTime>::new(out).write(c);
        Ok(())
    };
    done(convert())
}

/// `BOOL ConvertCalDateTimeToSystemTime(const LPCALDATETIME lpCalDateTime,
/// SYSTEMTIME *lpSysTime)` (Learn): the ticks below a millisecond are dropped
/// (inferred). `ERROR_DATE_OUT_OF_RANGE` is a date before 1601 alone, not one
/// its calendar does not have.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertCalDateTimeToSystemTime(date: Ptr, st: Ptr) -> u32 {
    let (date, st) = (nt_types::wide(date), nt_types::wide(st));
    let convert = || {
        let (c, _, day) = read(date).map_err(|_| ERROR_INVALID_PARAMETER)?;
        if st == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let (year, month, d) = civil_from_days(day);
        if year < 1601 {
            return Err(ERROR_DATE_OUT_OF_RANGE);
        }
        let t = SystemTime {
            year: year as u16,
            month: month as u16,
            day_of_week: calsys::weekday(day) as u16,
            day: d as u16,
            hour: c.hour as u16,
            minute: c.minute as u16,
            second: c.second as u16,
            milliseconds: (c.tick / (TICKS_PER_SECOND / 1000)) as u16,
        };
        GuestPtr::<SystemTime>::new(st).write(t);
        Ok(())
    };
    done(convert())
}

/// `BOOL UpdateCalendarDayOfWeek(LPCALDATETIME lpCalDateTime)` (Learn): the
/// day is 0 for Sunday, as SYSTEMTIME's.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateCalendarDayOfWeek(date: Ptr) -> u32 {
    let date = nt_types::wide(date);
    done(read_with(date, |calendar, date, _| calendar.day(date)).map(|(mut c, _, day)| {
        c.day_of_week = calsys::weekday(day);
        GuestPtr::<CalDateTime>::new(date).write(c);
    }))
}

/// `BOOL AdjustCalendarDate(LPCALDATETIME lpCalDateTime, CALDATETIME_DATEUNIT
/// calUnit, INT amount)` (Learn): a unit other than years, months, weeks and
/// days is FALSE without an error. A failure leaves the date as it was.
#[unsafe(no_mangle)]
pub extern "system" fn AdjustCalendarDate(date: Ptr, unit: u32, amount: i32) -> u32 {
    let date = nt_types::wide(date);
    let adjust = || {
        let (c, calendar, day) = read(date)?;
        let day = calendar.adjust(day, Unit::new(unit).ok_or(0u32)?, amount).map_err(code)?;
        GuestPtr::<CalDateTime>::new(date).write(on(c, &calendar, day)?);
        Ok(())
    };
    done(adjust())
}

/// `BOOL GetCalendarSupportedDateRange(CALID Calendar, LPCALDATETIME
/// lpCalMinDateTime, LPCALDATETIME lpCalMaxDateTime)` (Learn): the first
/// moment and the last. Success sets the last error for Japan alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarSupportedDateRange(id: u32, min: Ptr, max: Ptr) -> u32 {
    let (min, max) = (nt_types::wide(min), nt_types::wide(max));
    let range = || {
        let calendar = known(id)?;
        if min == 0 || max == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let (first, last) = calendar.range();
        let start = CalDateTime {
            calendar: id,
            era: 0,
            year: 0,
            month: 0,
            day: 0,
            day_of_week: 0,
            hour: 0,
            minute: 0,
            second: 0,
            tick: 0,
        };
        let end = CalDateTime { hour: 23, minute: 59, second: 59, tick: TICKS_PER_SECOND - 1, ..start };
        GuestPtr::<CalDateTime>::new(min).write(on(start, &calendar, first)?);
        GuestPtr::<CalDateTime>::new(max).write(on(end, &calendar, last)?);
        Ok(())
    };
    match range() {
        Ok(()) if id != CAL_JAPAN => 1,
        r => done(r),
    }
}

/// `UINT GetCalendarDaysInMonth(CALID, UINT month, UINT year, UINT era)`: 0
/// is a failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDaysInMonth(id: u32, month: u32, year: u32, era: u32) -> u32 {
    number(known(id).and_then(|c| c.days_in_month(year, month, era).map_err(code)))
}

/// `UINT GetCalendarMonthsInYear(CALID, UINT year, UINT era)`: 0 is a
/// failure. Success sets the last error for the Hebrew calendar and leaves
/// it for the Gregorian one, and so for the others with 12 months (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarMonthsInYear(id: u32, year: u32, era: u32) -> u32 {
    match known(id).and_then(|c| c.months_in_year(year, era).map_err(code)) {
        Ok(n) if id != CAL_HEBREW => n,
        r => number(r),
    }
}

/// `BOOL IsCalendarLeapYear(CALID calId, UINT year, UINT era)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IsCalendarLeapYear(id: u32, year: u32, era: u32) -> u32 {
    number(known(id).and_then(|c| c.is_leap_year(year, era).map(u32::from).map_err(code)))
}

/// `BOOL IsCalendarLeapMonth(CALID, UINT month, UINT year, UINT era)`.
#[unsafe(no_mangle)]
pub extern "system" fn IsCalendarLeapMonth(id: u32, month: u32, year: u32, era: u32) -> u32 {
    number(known(id).and_then(|c| c.is_leap_month(year, month, era).map(u32::from).map_err(code)))
}

/// `BOOL IsCalendarLeapDay(CALID, UINT day, UINT month, UINT year, UINT
/// era)`. That the day comes before the month is inferred from the order of
/// the others.
#[unsafe(no_mangle)]
pub extern "system" fn IsCalendarLeapDay(id: u32, day: u32, month: u32, year: u32, era: u32) -> u32 {
    number(known(id).and_then(|c| c.is_leap_day(year, month, day, era).map(u32::from).map_err(code)))
}

/// `DWORD ConvertNLSDayOfWeekToWin32DayOfWeek(DWORD)`: the day
/// `LOCALE_IFIRSTDAYOFWEEK` counts from Monday as SYSTEMTIME counts it from
/// Sunday; -1 for no day.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertNLSDayOfWeekToWin32DayOfWeek(day: u32) -> u32 {
    calsys::win32_day_of_week(day).unwrap_or_else(|| {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        u32::MAX
    })
}

/// The days of two dates, which must be of one calendar.
fn pair(a: u64, b: u64, result: u64) -> Result<[i64; 2], u32> {
    let ((a, _, day), (b, _, day2)) = (read(a)?, read(b)?);
    if a.calendar != b.calendar || result == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    Ok([day, day2])
}

/// `BOOL CompareCalendarDates(const LPCALDATETIME, const LPCALDATETIME,
/// LPINT)`: -1, 0 or 1 as the first day is earlier, the same or later. The
/// times do not count.
#[unsafe(no_mangle)]
pub extern "system" fn CompareCalendarDates(a: Ptr, b: Ptr, result: Ptr) -> u32 {
    let result = nt_types::wide(result);
    let days = pair(nt_types::wide(a), nt_types::wide(b), result);
    done(days.map(|[a, b]| ptr::write_u32(result, a.cmp(&b) as i32 as u32)))
}

/// `BOOL GetCalendarDifferenceInDays(const LPCALDATETIME, const
/// LPCALDATETIME, LPINT)`: the days from the first to the second, without
/// their times.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDifferenceInDays(a: Ptr, b: Ptr, days: Ptr) -> u32 {
    let out = nt_types::wide(days);
    let days = pair(nt_types::wide(a), nt_types::wide(b), out);
    done(days.map(|[a, b]| ptr::write_u32(out, (b - a) as i32 as u32)))
}

const DATE_SHORTDATE: u32 = 0x1;
const DATE_LONGDATE: u32 = 0x2;
const DATE_YEARMONTH: u32 = 0x8;
const DATE_LTRREADING: u32 = 0x10;
const DATE_RTLREADING: u32 = 0x20;
const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;
const LOCALE_INVARIANT: u32 = 0x7f;

/// LEFT-TO-RIGHT MARK and RIGHT-TO-LEFT MARK.
const MARKS: [u16; 2] = [0x200e, 0x200f];

/// The body of `GetCalendarDateFormat` and `Ex` for a locale minwine has:
/// the picture, or the locale's for the flags. The date is looked at before
/// the flags. A calendar the locale does not have is
/// `ERROR_INVALID_PARAMETER`: English (United States) has the two Gregorian
/// ones, and of the invariant locale only the first is known.
fn date_format(lcid: u32, flags: u32, date: u64, fmt: u64, buf: u64, cch: i32) -> Result<(), u32> {
    if cch < 0 || (buf == 0 && cch > 0) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let (c, _, _) = read(date)?;
    let us = c.calendar == CAL_GREGORIAN_US && lcid != LOCALE_INVARIANT;
    if c.calendar != CAL_GREGORIAN && !us {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let kind = flags & (DATE_SHORTDATE | DATE_LONGDATE | DATE_YEARMONTH);
    let reading = flags & (DATE_LTRREADING | DATE_RTLREADING);
    if flags & !(kind | reading | LOCALE_NOUSEROVERRIDE) != 0
        || kind.count_ones() > 1
        || reading.count_ones() > 1
        || (fmt != 0 && flags != 0)
    {
        return Err(ERROR_INVALID_FLAGS);
    }
    let mut parts = nls::Parts::english(c.year, c.month, c.day, c.day_of_week as u16);
    // Learn: a one-digit year is written with a zero.
    parts.year_digits = 2;
    parts.mark = match reading {
        DATE_LTRREADING => MARKS[0],
        DATE_RTLREADING => MARKS[1],
        _ => 0,
    };
    let mut own = [0u16; 80];
    if fmt == 0 && (us || lcid == LOCALE_INVARIANT) {
        // The second calendar's are the first of `EnumDateFormatsExEx`
        // (inferred).
        let text = match kind {
            DATE_LONGDATE if us => nls::US_LONG_DATES[0],
            DATE_YEARMONTH if us => nls::US_YEAR_MONTH,
            _ if us => nls::US_SHORT_DATES[0],
            DATE_LONGDATE => nls::INVARIANT_LONG_DATE,
            DATE_YEARMONTH => nls::INVARIANT_YEAR_MONTH,
            _ => nls::INVARIANT_SHORT_DATE,
        };
        own.iter_mut().zip(text.encode_utf16()).for_each(|(to, c)| *to = c);
    } else if fmt == 0 {
        // The locale's picture, with the user's change of it.
        let item = match kind {
            DATE_LONGDATE => 0x20,
            DATE_YEARMONTH => 0x1006,
            _ => 0x1f,
        };
        let item = item | flags & LOCALE_NOUSEROVERRIDE;
        if imports::GetLocaleInfoW(lcid, item, ptr::addr_of(&mut own), own.len() as i32) == 0 {
            return Err(imports::GetLastError());
        }
    }
    let pic = |i: usize| {
        if fmt != 0 { GuestPtr::<u16>::new(fmt).add(i).read() } else { own.get(i).copied().unwrap_or(0) }
    };
    let mut need = 1;
    nls::format_parts(pic, &parts, &mut |_| need += 1);
    if cch < need {
        return Err(ERROR_INSUFFICIENT_BUFFER);
    }
    let out = GuestPtr::<u16>::new(buf);
    let mut n = 0;
    nls::format_parts(pic, &parts, &mut |c| {
        out.add(n).write(c);
        n += 1;
    });
    out.add(n).write(0);
    Ok(())
}

/// `int GetCalendarDateFormatEx(LPCWSTR lpszLocale, DWORD dwFlags, const
/// LPCALDATETIME lpCalDateTime, LPCWSTR lpFormat, LPWSTR lpDateStr, int
/// cchDate)` (Learn). Windows returns TRUE, not Learn's length, and a size of
/// 0 is one too small. A locale minwine does not have is
/// `ERROR_INVALID_PARAMETER` (D107).
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDateFormatEx(name: Ptr, flags: u32, date: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> u32 {
    let lcid = imports::LocaleNameToLCID(nt_types::wide(name), 0);
    if lcid == 0 {
        return 0;
    }
    done(date_format(lcid, flags, nt_types::wide(date), nt_types::wide(fmt), nt_types::wide(buf), cch))
}

/// `BOOL GetCalendarDateFormat(LCID, DWORD, const LPCALDATETIME, LPCWSTR,
/// LPWSTR, int)`: `GetCalendarDateFormatEx` with an LCID.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDateFormat(lcid: u32, flags: u32, date: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> u32 {
    // The default locales are English (United States), 0x409.
    let lcid = match lcid {
        0 | 0x400 | 0x800 | 0x409 => 0x409,
        LOCALE_INVARIANT => LOCALE_INVARIANT,
        _ => return done(Err(ERROR_INVALID_PARAMETER)),
    };
    done(date_format(lcid, flags, nt_types::wide(date), nt_types::wide(fmt), nt_types::wide(buf), cch))
}
