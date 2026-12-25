//! Calendar information, the enumerations of calendars and formats, and
//! durations (D1136, D1279), for the locales D107 has: English (United
//! States) and the invariant one, each with the Gregorian calendar.

use crt::calsys::Calendar;
use crt::nls_user::MAX;
use crt::{duration, nls_user};
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::SystemTime;
use nt_types::{Ptr, SPtr};

use crate::base::{TRUE, err, fail};
use crate::nls::{Which, emit_into, locale_text, which_ex_name, which_lcid};
use crate::nls_user::{self as user, Text, User};

const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;
const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
const CAL_RETURN_NUMBER: u32 = 0x2000_0000;
const CAL_RETURN_GENITIVE_NAMES: u32 = 0x1000_0000;
/// `CAL_NOUSEROVERRIDE`, `CAL_USE_CP_ACP`: they combine with every type.
const CAL_FLAGS: u32 = LOCALE_NOUSEROVERRIDE | LOCALE_USE_CP_ACP;

const CAL_ICALINTVALUE: u32 = 0x01;
const CAL_SCALNAME: u32 = 0x02;
const CAL_SERASTRING: u32 = 0x04;
const CAL_ITWODIGITYEARMAX: u32 = 0x30;

/// `CAL_GREGORIAN`, the locales' only calendar, and `ENUM_ALL_CALENDARS`.
const CAL_GREGORIAN: u32 = 1;
const CAL_UMALQURA: u32 = 23;
const ENUM_ALL_CALENDARS: u32 = u32::MAX;

/// The locale item (`LCTYPE`) that holds the Gregorian calendar's `CALTYPE`
/// (Learn, "Calendar Type Information"): its date formats and names.
fn calendar_item(cal_type: u32) -> Option<u32> {
    Some(match cal_type {
        // CAL_SSHORTDATE, CAL_SLONGDATE.
        0x05 => 0x1f,
        0x06 => 0x20,
        // CAL_SDAYNAME1 to 7, CAL_SABBREVDAYNAME1 to 7.
        0x07..=0x0d => 0x2a + cal_type - 0x07,
        0x0e..=0x14 => 0x31 + cal_type - 0x0e,
        // CAL_SMONTHNAME1 to 13, CAL_SABBREVMONTHNAME1 to 13.
        0x15..=0x20 => 0x38 + cal_type - 0x15,
        0x21 => 0x100e,
        0x22..=0x2d => 0x44 + cal_type - 0x22,
        0x2e => 0x100f,
        // CAL_SYEARMONTH.
        0x2f => 0x1006,
        // CAL_SSHORTESTDAYNAME1 to 7, CAL_SMONTHDAY.
        0x31..=0x37 => 0x60 + cal_type - 0x31,
        0x38 => 0x78,
        _ => return None,
    })
}

/// The last year of two-digit years: the Gregorian one of current Windows
/// (Learn, .NET 8's "TwoDigitYearMax default is 2049": it is Windows'
/// setting), the same year of the calendars that count its years from
/// another, and .NET's values for the others (inferred to be Windows').
fn two_digit_year_max(calendar: u32) -> Option<u32> {
    Some(match calendar {
        1 | 2 | 9..=12 => 2049,
        3 | 4 => 99,
        5 => 2049 + 2333,
        7 => 2049 + 543,
        6 | CAL_UMALQURA => 1451,
        8 => 5790,
        _ => return None,
    })
}

/// The text of `cal_type`, without its flags but `LOCALE_NOUSEROVERRIDE`. A
/// calendar the locale does not have is `ERROR_INVALID_PARAMETER`, but for
/// `CAL_ITWODIGITYEARMAX`, which every calendar has (Learn,
/// `SetCalendarInfo`); a type not kept here is `ERROR_INVALID_FLAGS`, as one
/// that does not exist (D1136).
fn calendar_text(which: Which, calendar: u32, cal_type: u32, flags: u32, out: &mut Text) -> Result<usize, u32> {
    if which == Which::Other {
        return Err(err::INVALID_PARAMETER);
    }
    let mut n = 0;
    let mut put = |c: u16| {
        out[n] = c;
        n += 1;
    };
    match cal_type {
        CAL_ITWODIGITYEARMAX => {
            let default = two_digit_year_max(calendar).ok_or(err::INVALID_PARAMETER)?;
            let changed = if flags & LOCALE_NOUSEROVERRIDE == 0 { user::two_digit_year_max(calendar) } else { None };
            duration::number(&mut put, u64::from(changed.unwrap_or(default)), 1);
            return Ok(n);
        }
        _ if calendar != CAL_GREGORIAN => return Err(err::INVALID_PARAMETER),
        CAL_ICALINTVALUE => "1".encode_utf16().for_each(put),
        CAL_SCALNAME => "Gregorian Calendar".encode_utf16().for_each(put),
        CAL_SERASTRING => crt::nls::ERA.encode_utf16().for_each(put),
        _ => {
            let item = calendar_item(cal_type).ok_or(err::INVALID_FLAGS)?;
            return locale_text(which, &User::for_item(which, flags, item), item, out).ok_or(err::INVALID_FLAGS);
        }
    }
    Ok(n)
}

/// Which procedure an enumeration calls: with the text alone, the text and
/// the calendar, or those and the caller's parameter (for the calendars, a
/// reserved NULL before it).
#[derive(Clone, Copy)]
enum Shape {
    Text,
    Calendar,
    Parameter(u64),
}

/// One call with a copy of `text`, which the procedure may write: whether to
/// go on.
fn call(callback: u64, text: &[u16], calendar: Option<u32>, shape: Shape, reserved: bool) -> bool {
    let mut copy = [0u16; MAX + 1];
    copy[..text.len()].copy_from_slice(text);
    let at = ptr::addr_of(&mut copy);
    let id = u64::from(CAL_GREGORIAN);
    let r = match (shape, calendar) {
        (Shape::Text, _) => ptr::call1(callback, at),
        (Shape::Calendar, _) => ptr::call2(callback, at, id),
        (Shape::Parameter(p), Some(_)) if reserved => ptr::call4(callback, at, id, 0, p),
        (Shape::Parameter(p), Some(_)) => ptr::call3(callback, at, id, p),
        (Shape::Parameter(p), None) => ptr::call2(callback, at, p),
    };
    r as u32 != 0
}

/// The body of `EnumCalendarInfo*`: one call for the Gregorian calendar.
fn enum_calendar(callback: u64, which: Which, calendar: u32, cal_type: u32, shape: Shape) -> u32 {
    if callback == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let calendar = if calendar == ENUM_ALL_CALENDARS { CAL_GREGORIAN } else { calendar };
    if calendar != CAL_GREGORIAN {
        return fail(err::INVALID_PARAMETER);
    }
    let mut text = [0; MAX];
    match calendar_text(which, calendar, cal_type & !CAL_FLAGS, cal_type & CAL_FLAGS, &mut text) {
        Ok(n) => {
            call(callback, &text[..n], Some(calendar), shape, true);
            TRUE
        }
        Err(e) => fail(e),
    }
}

/// `BOOL EnumCalendarInfoW(CALINFO_ENUMPROCW, LCID, CALID, CALTYPE)` (D1136).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoW(callback: Ptr, lcid: u32, calendar: u32, cal_type: u32) -> u32 {
    enum_calendar(nt_types::wide(callback), which_lcid(lcid), calendar, cal_type, Shape::Text)
}

/// `BOOL EnumCalendarInfoExW(CALINFO_ENUMPROCEXW, LCID, CALID, CALTYPE)`:
/// the callback gets the calendar's number too (D1136).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoExW(callback: Ptr, lcid: u32, calendar: u32, cal_type: u32) -> u32 {
    enum_calendar(nt_types::wide(callback), which_lcid(lcid), calendar, cal_type, Shape::Calendar)
}

/// `BOOL EnumCalendarInfoExEx(CALINFO_ENUMPROCEXEX, LPCWSTR lpLocaleName,
/// CALID Calendar, LPCWSTR lpReserved, CALTYPE CalType, LPARAM lParam)`
/// (Learn): the callback gets the number, a NULL and `lParam`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoExEx(
    callback: Ptr,
    name: Ptr,
    calendar: u32,
    reserved: Ptr,
    cal_type: u32,
    lparam: SPtr,
) -> u32 {
    if nt_types::wide(reserved) != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let which = which_ex_name(nt_types::wide(name));
    let shape = Shape::Parameter(nt_types::wide_s(lparam));
    enum_calendar(nt_types::wide(callback), which, calendar, cal_type, shape)
}

/// The formats of a kind: LCTYPE, English (United States)'s, the invariant
/// locale's; the first of each is the locale's own. The lists are the date
/// and time patterns Learn's samples of `DateTime.GetDateTimeFormats`
/// (en-US) and `DateTimeFormatInfo.GetAllDateTimePatterns` (invariant) print,
/// in their order.
type Formats = (u32, &'static [&'static str], &'static [&'static str]);

const SHORT_DATES: Formats = (
    0x1f,
    &["M/d/yyyy", "M/d/yy", "MM/dd/yy", "MM/dd/yyyy", "yy/MM/dd", "yyyy-MM-dd", "dd-MMM-yy"],
    &["MM/dd/yyyy", "yyyy-MM-dd"],
);
const LONG_DATES: Formats =
    (0x20, &["dddd, MMMM d, yyyy", "MMMM d, yyyy", "dddd, d MMMM, yyyy", "d MMMM, yyyy"], &["dddd, dd MMMM yyyy"]);
const YEAR_MONTHS: Formats = (0x1006, &["MMMM yyyy"], &["yyyy MMMM"]);
const MONTH_DAYS: Formats = (0x78, &["MMMM d"], &["MMMM dd"]);
const TIMES: Formats = (0x1003, &["h:mm:ss tt", "hh:mm:ss tt", "H:mm:ss", "HH:mm:ss"], &["HH:mm:ss"]);
const SHORT_TIMES: Formats =
    (0x79, &["h:mm tt", "hh:mm tt", "H:mm", "HH:mm"], &["HH:mm", "hh:mm tt", "H:mm", "h:mm tt"]);

/// Enumerate: the user's format first (Learn), then the others.
fn enum_formats(callback: u64, which: Which, formats: Formats, calendar: Option<u32>, shape: Shape) -> u32 {
    if callback == 0 || which == Which::Other {
        return fail(err::INVALID_PARAMETER);
    }
    let (item, en_us, invariant) = formats;
    let list = if which == Which::EnUs { en_us } else { invariant };
    let mut changed = [0; MAX];
    let changed_len = User::for_item(which, 0, item).text(item, &mut changed);
    let changed = &changed[..changed_len.unwrap_or(0)];
    if !changed.is_empty() && !call(callback, changed, calendar, shape, false) {
        return TRUE;
    }
    for format in list {
        if format.encode_utf16().eq(changed.iter().copied()) {
            continue;
        }
        let mut text = [0; MAX];
        text.iter_mut().zip(format.encode_utf16()).for_each(|(to, c)| *to = c);
        if !call(callback, &text[..format.len()], calendar, shape, false) {
            break;
        }
    }
    TRUE
}

/// The body of `EnumDateFormats*`; no kind is the short dates (inferred).
fn enum_dates(callback: u64, which: Which, flags: u32, shape: Shape) -> u32 {
    let formats = match flags & !LOCALE_USE_CP_ACP {
        0 | 0x1 => SHORT_DATES,
        0x2 => LONG_DATES,
        0x8 => YEAR_MONTHS,
        0x80 => MONTH_DAYS,
        _ => return fail(err::INVALID_FLAGS),
    };
    enum_formats(callback, which, formats, Some(CAL_GREGORIAN), shape)
}

/// `BOOL EnumDateFormatsW(DATEFMT_ENUMPROCW lpDateFmtEnumProc, LCID Locale,
/// DWORD dwFlags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsW(callback: Ptr, lcid: u32, flags: u32) -> u32 {
    enum_dates(nt_types::wide(callback), which_lcid(lcid), flags, Shape::Text)
}

/// `BOOL EnumDateFormatsExW(DATEFMT_ENUMPROCEXW, LCID, DWORD)`: the callback
/// gets the calendar's number too (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsExW(callback: Ptr, lcid: u32, flags: u32) -> u32 {
    enum_dates(nt_types::wide(callback), which_lcid(lcid), flags, Shape::Calendar)
}

/// `BOOL EnumDateFormatsExEx(DATEFMT_ENUMPROCEXEX, LPCWSTR lpLocaleName,
/// DWORD dwFlags, LPARAM lParam)`: and `lParam` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsExEx(callback: Ptr, name: Ptr, flags: u32, lparam: SPtr) -> u32 {
    let shape = Shape::Parameter(nt_types::wide_s(lparam));
    enum_dates(nt_types::wide(callback), which_ex_name(nt_types::wide(name)), flags, shape)
}

/// The body of `EnumTimeFormatsW` and `Ex`: `TIME_NOSECONDS` lists the short
/// ones (Learn).
fn enum_times(callback: u64, which: Which, flags: u32, shape: Shape) -> u32 {
    let formats = match flags & !LOCALE_USE_CP_ACP {
        0 => TIMES,
        crt::nls::TIME_NOSECONDS => SHORT_TIMES,
        _ => return fail(err::INVALID_FLAGS),
    };
    enum_formats(callback, which, formats, None, shape)
}

/// `BOOL EnumTimeFormatsW(TIMEFMT_ENUMPROCW lpTimeFmtEnumProc, LCID Locale,
/// DWORD dwFlags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumTimeFormatsW(callback: Ptr, lcid: u32, flags: u32) -> u32 {
    enum_times(nt_types::wide(callback), which_lcid(lcid), flags, Shape::Text)
}

/// `BOOL EnumTimeFormatsEx(TIMEFMT_ENUMPROCEX, LPCWSTR lpLocaleName, DWORD
/// dwFlags, LPARAM lParam)`: the callback gets `lParam` too (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumTimeFormatsEx(callback: Ptr, name: Ptr, flags: u32, lparam: SPtr) -> u32 {
    let shape = Shape::Parameter(nt_types::wide_s(lparam));
    enum_times(nt_types::wide(callback), which_ex_name(nt_types::wide(name)), flags, shape)
}

/// The body of `GetCalendarInfoW` and `Ex`.
fn calendar_info(which: Which, calendar: u32, cal_type: u32, buf: u64, cch: i32, value: u64) -> i32 {
    let none = |e: u32| fail(e) as i32;
    let kind = cal_type & !(CAL_FLAGS | CAL_RETURN_NUMBER | CAL_RETURN_GENITIVE_NAMES);
    let number = cal_type & CAL_RETURN_NUMBER != 0;
    // Learn: the number instead of the text, or the text instead of the
    // number.
    if cch < 0 || (buf == 0 && cch > 0) || number != (value != 0) || (number && (buf != 0 || cch != 0)) {
        return none(err::INVALID_PARAMETER);
    }
    // Learn: numbers for the CAL_I types, genitive names for the months.
    if number && !matches!(kind, CAL_ICALINTVALUE | CAL_ITWODIGITYEARMAX)
        || cal_type & CAL_RETURN_GENITIVE_NAMES != 0 && !matches!(kind, 0x15..=0x2e)
    {
        return none(err::INVALID_FLAGS);
    }
    let mut text = [0; MAX];
    let text = match calendar_text(which, calendar, kind, cal_type & CAL_FLAGS, &mut text) {
        Ok(n) => &text[..n],
        Err(e) => return none(e),
    };
    if number {
        ptr::write_u32(value, nls_user::number(text).unwrap_or(0));
        // Learn: the size of the DWORD in characters.
        return 2;
    }
    emit_into(buf, cch, |out| text.iter().for_each(|&c| out(c)))
}

/// `int GetCalendarInfoW(LCID Locale, CALID Calendar, CALTYPE CalType, LPWSTR
/// lpCalData, int cchData, LPDWORD lpValue)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarInfoW(
    lcid: u32,
    calendar: u32,
    cal_type: u32,
    buf: Ptr,
    cch: i32,
    value: Ptr,
) -> i32 {
    calendar_info(which_lcid(lcid), calendar, cal_type, nt_types::wide(buf), cch, nt_types::wide(value))
}

/// `int GetCalendarInfoEx(LPCWSTR lpLocaleName, CALID Calendar, LPCWSTR
/// lpReserved, CALTYPE CalType, LPWSTR lpCalData, int cchData, LPDWORD
/// lpValue)` (Learn): `lpReserved` must be NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarInfoEx(
    name: Ptr,
    calendar: u32,
    reserved: Ptr,
    cal_type: u32,
    buf: Ptr,
    cch: i32,
    value: Ptr,
) -> i32 {
    if nt_types::wide(reserved) != 0 {
        return fail(err::INVALID_PARAMETER) as i32;
    }
    let which = which_ex_name(nt_types::wide(name));
    calendar_info(which, calendar, cal_type, nt_types::wide(buf), cch, nt_types::wide(value))
}

/// `BOOL SetCalendarInfoW(LCID Locale, CALID Calendar, CALTYPE CalType,
/// LPCWSTR lpCalData)` (Learn): `CAL_ITWODIGITYEARMAX` alone, of any
/// calendar, for the user.
#[unsafe(no_mangle)]
pub extern "system" fn SetCalendarInfoW(lcid: u32, calendar: u32, cal_type: u32, data: Ptr) -> u32 {
    let data = nt_types::wide(data);
    if data == 0 || which_lcid(lcid) == Which::Other || Calendar::new(calendar).is_none() && calendar != CAL_UMALQURA {
        return fail(err::INVALID_PARAMETER);
    }
    if cal_type & !LOCALE_USE_CP_ACP != CAL_ITWODIGITYEARMAX {
        return fail(err::INVALID_FLAGS);
    }
    let year = user::string(data).and_then(|(v, n)| nls_user::number(&v[..n]));
    match year.filter(|y| user::YEARS.contains(y)) {
        Some(y) => match user::set_two_digit_year_max(calendar, y) {
            0 => TRUE,
            e => fail(e),
        },
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `int GetDurationFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, const
/// SYSTEMTIME *lpDuration, ULONGLONG ullDuration, LPCWSTR lpFormat, LPWSTR
/// lpDurationStr, int cchDuration)` (Learn). Flags other than
/// `LOCALE_NOUSEROVERRIDE`, and that one with a format, are
/// `ERROR_INVALID_PARAMETER`, the one of Learn's two errors that fits
/// (D1280).
#[unsafe(no_mangle)]
pub extern "system" fn GetDurationFormatEx(
    name: Ptr,
    flags: u32,
    time: Ptr,
    total: u64,
    fmt: Ptr,
    buf: Ptr,
    cch: i32,
) -> i32 {
    let (time, fmt, buf) = (nt_types::wide(time), nt_types::wide(fmt), nt_types::wide(buf));
    if cch < 0 || (buf == 0 && cch > 0) || which_ex_name(nt_types::wide(name)) == Which::Other {
        return fail(err::INVALID_PARAMETER) as i32;
    }
    if flags & !LOCALE_NOUSEROVERRIDE != 0 || (fmt != 0 && flags != 0) {
        return fail(err::INVALID_PARAMETER) as i32;
    }
    let total = if time == 0 {
        total
    } else {
        let t = GuestPtr::<SystemTime>::new(time).read();
        duration::intervals(t.day, t.hour, t.minute, t.second, t.milliseconds)
    };
    let pic = |i: usize| {
        if fmt != 0 {
            GuestPtr::<u16>::new(fmt).add(i).read()
        } else {
            duration::DURATION.as_bytes().get(i).map_or(0, |&b| u16::from(b))
        }
    };
    emit_into(buf, cch, |out| duration::format(pic, total, &mut |c| out(c)))
}
