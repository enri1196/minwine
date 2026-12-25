//! kernel32's calendar functions (D1279): dates of the supported calendars
//! in CALDATETIME structures. They are kernel32's own code on Windows 26100
//! (native run 49113584341) and kernelbase does not export them. The
//! calendars themselves are `crt::calsys`.
//!
//! Learn documents nine of them and the structure; the parameters of
//! `CompareCalendarDates`, `GetCalendarDateFormat`, `GetCalendarDaysInMonth`,
//! `GetCalendarDifferenceInDays`, `GetCalendarMonthsInYear`,
//! `IsCalendarLeapDay` and `IsCalendarLeapMonth` are inferred from those, the
//! .NET calendar methods and the size of their x86 arguments.
//!
//! Learn's `ERROR_DATE_OUT_OF_RANGE` has no value in the SDK's headers: a
//! date out of a calendar's range is `ERROR_INVALID_PARAMETER` too.

use crt::calendar::{civil_from_days, days_from_civil};
use crt::calsys::{self, CalDate, Calendar, TICKS_PER_SECOND, Unit};
use crt::nls;
use guest_common::log::Once;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::{CalDateTime, SystemTime};

use crate::imports;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_INVALID_FLAGS: u32 = 1004;

const TICKS_PER_MINUTE: i64 = 60 * TICKS_PER_SECOND as i64;
const TICKS_PER_HOUR: i64 = 60 * TICKS_PER_MINUTE;

/// `CAL_UMALQURA`, which Learn lists and minwine has no table for.
const CAL_UMALQURA: u32 = 23;
static SAID: Once = Once::new();

/// The calendar of an identifier.
fn known(id: u32) -> Option<Calendar> {
    if id == CAL_UMALQURA {
        SAID.log(1, &[b"kernel32 calendars: CAL_UMALQURA is not supported"]);
    }
    Calendar::new(id)
}

/// The structure for `ticks` of `day`.
fn structure(id: u32, calendar: &Calendar, day: i64, ticks: i64) -> Option<CalDateTime> {
    let d = calendar.date(day).ok()?;
    Some(CalDateTime {
        calendar: id,
        era: d.era,
        year: d.year,
        month: d.month,
        day: d.day,
        day_of_week: calsys::weekday(day),
        hour: (ticks / TICKS_PER_HOUR) as u32,
        minute: (ticks % TICKS_PER_HOUR / TICKS_PER_MINUTE) as u32,
        second: (ticks % TICKS_PER_MINUTE / i64::from(TICKS_PER_SECOND)) as u32,
        tick: (ticks % i64::from(TICKS_PER_SECOND)) as u32,
    })
}

/// The calendar, the day and the ticks of the day; the day of the week is
/// not read.
fn read(at: u64) -> Option<(CalDateTime, Calendar, i64, i64)> {
    if at == 0 {
        return None;
    }
    let c = GuestPtr::<CalDateTime>::new(at).read();
    let calendar = known(c.calendar)?;
    let day = calendar.day(&CalDate { era: c.era, year: c.year, month: c.month, day: c.day }).ok()?;
    if c.hour > 23 || c.minute > 59 || c.second > 59 || c.tick >= TICKS_PER_SECOND {
        return None;
    }
    let ticks = i64::from(c.hour) * TICKS_PER_HOUR
        + i64::from(c.minute) * TICKS_PER_MINUTE
        + i64::from(c.second) * i64::from(TICKS_PER_SECOND)
        + i64::from(c.tick);
    Some((c, calendar, day, ticks))
}

/// TRUE, or FALSE with `ERROR_INVALID_PARAMETER`.
fn done(ok: Option<()>) -> u32 {
    if ok.is_none() {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
    }
    u32::from(ok.is_some())
}

/// The number asked for, or 0 with `ERROR_INVALID_PARAMETER`.
fn number(n: Option<u32>) -> u32 {
    done(n.map(|_| ()));
    n.unwrap_or(0)
}

/// The answer of a BOOL question: a FALSE that is an answer leaves
/// `ERROR_SUCCESS`, so that it can be told from a failure (inferred).
fn answer(yes: Option<bool>) -> u32 {
    if yes == Some(false) {
        imports::SetLastError(0);
    }
    number(yes.map(u32::from))
}

/// `BOOL ConvertSystemTimeToCalDateTime(const SYSTEMTIME *lpSysTime, CALID
/// calId, LPCALDATETIME lpCalDateTime)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn ConvertSystemTimeToCalDateTime(st: Ptr, id: u32, out: Ptr) -> u32 {
    let (st, out) = (nt_types::wide(st), nt_types::wide(out));
    let convert = || {
        let calendar = known(id)?;
        if st == 0 || out == 0 {
            return None;
        }
        let t = GuestPtr::<SystemTime>::new(st).read();
        nls::date(t.year, t.month, t.day)?;
        if !nls::valid_time(t.hour, t.minute, t.second, t.milliseconds) {
            return None;
        }
        let day = days_from_civil(i64::from(t.year), i64::from(t.month), i64::from(t.day));
        let ticks = i64::from(t.hour) * TICKS_PER_HOUR
            + i64::from(t.minute) * TICKS_PER_MINUTE
            + i64::from(t.second) * i64::from(TICKS_PER_SECOND)
            + i64::from(t.milliseconds) * i64::from(TICKS_PER_SECOND / 1000);
        GuestPtr::<CalDateTime>::new(out).write(structure(id, &calendar, day, ticks)?);
        Some(())
    };
    done(convert())
}

/// `BOOL ConvertCalDateTimeToSystemTime(const LPCALDATETIME lpCalDateTime,
/// SYSTEMTIME *lpSysTime)` (Learn): the ticks below a millisecond are dropped
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ConvertCalDateTimeToSystemTime(date: Ptr, st: Ptr) -> u32 {
    let (date, st) = (nt_types::wide(date), nt_types::wide(st));
    let convert = || {
        let (c, _, day, _) = read(date)?;
        if st == 0 {
            return None;
        }
        let (year, month, d) = civil_from_days(day);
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
        Some(())
    };
    done(convert())
}

/// `BOOL UpdateCalendarDayOfWeek(LPCALDATETIME lpCalDateTime)` (Learn): the
/// day is 0 for Sunday, as SYSTEMTIME's (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateCalendarDayOfWeek(date: Ptr) -> u32 {
    let date = nt_types::wide(date);
    done(read(date).map(|(mut c, _, day, _)| {
        c.day_of_week = calsys::weekday(day);
        GuestPtr::<CalDateTime>::new(date).write(c);
    }))
}

/// `BOOL AdjustCalendarDate(LPCALDATETIME lpCalDateTime, CALDATETIME_DATEUNIT
/// calUnit, INT amount)` (Learn): `EraUnit` and values that are no unit are
/// `ERROR_INVALID_PARAMETER` (inferred). A failure leaves the date as it was.
#[unsafe(no_mangle)]
pub extern "system" fn AdjustCalendarDate(date: Ptr, unit: u32, amount: i32) -> u32 {
    let date = nt_types::wide(date);
    let adjust = || {
        let (c, calendar, day, ticks) = read(date)?;
        let (day, ticks) = calendar.adjust(day, ticks, Unit::new(unit)?, amount).ok()?;
        GuestPtr::<CalDateTime>::new(date).write(structure(c.calendar, &calendar, day, ticks)?);
        Some(())
    };
    done(adjust())
}

/// `BOOL GetCalendarSupportedDateRange(CALID Calendar, LPCALDATETIME
/// lpCalMinDateTime, LPCALDATETIME lpCalMaxDateTime)` (Learn): the first
/// moment and the last.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarSupportedDateRange(id: u32, min: Ptr, max: Ptr) -> u32 {
    let (min, max) = (nt_types::wide(min), nt_types::wide(max));
    let range = || {
        let calendar = known(id)?;
        if min == 0 || max == 0 {
            return None;
        }
        let (first, last) = calendar.range();
        GuestPtr::<CalDateTime>::new(min).write(structure(id, &calendar, first, 0)?);
        GuestPtr::<CalDateTime>::new(max).write(structure(id, &calendar, last, 24 * TICKS_PER_HOUR - 1)?);
        Some(())
    };
    done(range())
}

/// `UINT GetCalendarDaysInMonth(CALID, UINT year, UINT month, UINT era)`
/// (inferred): 0 is a failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDaysInMonth(id: u32, year: u32, month: u32, era: u32) -> u32 {
    number(known(id).and_then(|c| c.days_in_month(year, month, era).ok()))
}

/// `UINT GetCalendarMonthsInYear(CALID, UINT year, UINT era)` (inferred): 0
/// is a failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarMonthsInYear(id: u32, year: u32, era: u32) -> u32 {
    number(known(id).and_then(|c| c.months_in_year(year, era).ok()))
}

/// `BOOL IsCalendarLeapYear(CALID calId, UINT year, UINT era)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IsCalendarLeapYear(id: u32, year: u32, era: u32) -> u32 {
    answer(known(id).and_then(|c| c.is_leap_year(year, era).ok()))
}

/// `BOOL IsCalendarLeapMonth(CALID, UINT year, UINT month, UINT era)`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsCalendarLeapMonth(id: u32, year: u32, month: u32, era: u32) -> u32 {
    answer(known(id).and_then(|c| c.is_leap_month(year, month, era).ok()))
}

/// `BOOL IsCalendarLeapDay(CALID, UINT year, UINT month, UINT day, UINT
/// era)` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsCalendarLeapDay(id: u32, year: u32, month: u32, day: u32, era: u32) -> u32 {
    answer(known(id).and_then(|c| c.is_leap_day(year, month, day, era).ok()))
}

/// `DWORD ConvertNLSDayOfWeekToWin32DayOfWeek(DWORD)` (inferred): the day
/// `LOCALE_IFIRSTDAYOFWEEK` counts from Monday as SYSTEMTIME counts it from
/// Sunday.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertNLSDayOfWeekToWin32DayOfWeek(day: u32) -> u32 {
    calsys::win32_day_of_week(day)
}

/// Two dates, which may be of different calendars.
fn pair(a: u64, b: u64) -> Option<[(i64, i64); 2]> {
    let (_, _, day, ticks) = read(a)?;
    let (_, _, day2, ticks2) = read(b)?;
    Some([(day, ticks), (day2, ticks2)])
}

/// `BOOL CompareCalendarDates(const LPCALDATETIME, const LPCALDATETIME,
/// LPINT)` (inferred): -1, 0 or 1 as the first is earlier, the same moment
/// or later.
#[unsafe(no_mangle)]
pub extern "system" fn CompareCalendarDates(a: Ptr, b: Ptr, result: Ptr) -> u32 {
    let result = nt_types::wide(result);
    let dates = pair(nt_types::wide(a), nt_types::wide(b)).filter(|_| result != 0);
    done(dates.map(|[a, b]| ptr::write_u32(result, a.cmp(&b) as i32 as u32)))
}

/// `BOOL GetCalendarDifferenceInDays(const LPCALDATETIME, const
/// LPCALDATETIME, LPINT)` (inferred): the days from the first to the second,
/// without their times.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDifferenceInDays(a: Ptr, b: Ptr, days: Ptr) -> u32 {
    let days = nt_types::wide(days);
    let dates = pair(nt_types::wide(a), nt_types::wide(b)).filter(|_| days != 0);
    done(dates.map(|[(a, _), (b, _)]| ptr::write_u32(days, (b - a) as i32 as u32)))
}

const DATE_SHORTDATE: u32 = 0x1;
const DATE_LONGDATE: u32 = 0x2;
const DATE_YEARMONTH: u32 = 0x8;
const DATE_LTRREADING: u32 = 0x10;
const DATE_RTLREADING: u32 = 0x20;
const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;
const LOCALE_INVARIANT: u32 = 0x7f;

/// The body of `GetCalendarDateFormat` and `Ex` for a locale minwine has:
/// the picture, or the locale's for the flags, with the date's calendar.
fn date_format(lcid: u32, flags: u32, date: u64, fmt: u64, buf: u64, cch: i32) -> Result<i32, u32> {
    if cch < 0 || (buf == 0 && cch > 0) {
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
    let (_, calendar, day, _) = read(date).ok_or(ERROR_INVALID_PARAMETER)?;
    let parts = calendar.parts(day).map_err(|_| ERROR_INVALID_PARAMETER)?;
    // No reading marks are retained, as GetDateFormatEx (D183).
    if reading != 0 {
        return Err(ERROR_CALL_NOT_IMPLEMENTED);
    }
    let mut own = [0u16; 80];
    if fmt == 0 && lcid == LOCALE_INVARIANT {
        let text = match kind {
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
    if cch == 0 {
        return Ok(need);
    }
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
    Ok(need)
}

fn count(r: Result<i32, u32>) -> i32 {
    r.unwrap_or_else(|e| {
        imports::SetLastError(e);
        0
    })
}

/// `int GetCalendarDateFormatEx(LPCWSTR lpszLocale, DWORD dwFlags, const
/// LPCALDATETIME lpCalDateTime, LPCWSTR lpFormat, LPWSTR lpDateStr, int
/// cchDate)` (Learn). A locale minwine does not have is
/// `ERROR_INVALID_PARAMETER` (D107).
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDateFormatEx(name: Ptr, flags: u32, date: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let lcid = imports::LocaleNameToLCID(nt_types::wide(name), 0);
    if lcid == 0 {
        return 0;
    }
    count(date_format(lcid, flags, nt_types::wide(date), nt_types::wide(fmt), nt_types::wide(buf), cch))
}

/// `int GetCalendarDateFormat(LCID, DWORD, const LPCALDATETIME, LPCWSTR,
/// LPWSTR, int)` (inferred): `GetCalendarDateFormatEx` with an LCID.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarDateFormat(lcid: u32, flags: u32, date: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    // The default locales are English (United States), 0x409.
    let lcid = match lcid {
        0 | 0x400 | 0x800 | 0x409 => 0x409,
        LOCALE_INVARIANT => LOCALE_INVARIANT,
        _ => return count(Err(ERROR_INVALID_PARAMETER)),
    };
    count(date_format(lcid, flags, nt_types::wide(date), nt_types::wide(fmt), nt_types::wide(buf), cch))
}
