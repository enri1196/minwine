//! Calendar information and the enumerations of calendars and formats (D1136, D1279,
//! D1404), for the locales D107 has: English (United States) with the two Gregorian
//! calendars, and the invariant one, of whose calendars only the first is known.

use crt::calsys::Calendar;
use crt::nls::{US_LONG_DATES, US_MONTH_DAY, US_SHORT_DATES, US_YEAR_MONTH};
use crt::nls_user::{self, MAX};

use super::info::{self, LcType};
use super::user::{self, User, Value, decimal};
use super::{Form, INVALID_FLAGS, Lcid, Locale, NO_USER_OVERRIDE, USE_CP_ACP, room, with_nul};
use crate::ansi::Page;
use crate::answer::*;
use crate::nt::Param;
use crate::ptr::{FnPtr, GuestPtr};

/// A `CALID`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct CalId(pub u32);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for CalId {}

impl CalId {
    const GREGORIAN: CalId = CalId(1);
    const GREGORIAN_US: CalId = CalId(2);
    const UMALQURA: CalId = CalId(23);
    /// `ENUM_ALL_CALENDARS`.
    const ALL: CalId = CalId(u32::MAX);

    /// The last year of two-digit years (native run 51923981536). Windows
    /// answers for identifiers that are no calendar, 13 to 21, too.
    fn two_digit_year_max(self) -> Option<u32> {
        Some(match self.0 {
            1 | 2 | 9..=13 => 2049,
            3 | 4 | 14..=21 => 99,
            5 => 2049 + 2333,
            7 => 2049 + 543,
            6 | 23 => 1451,
            8 => 5810,
            22 => 1429,
            _ => return None,
        })
    }
}

/// A `CALTYPE`: a kind of information, and flags for the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct CalType(pub u32);

impl CalType {
    const NUMBER: CalType = CalType(0x01);
    const NAME: CalType = CalType(0x02);
    const ERA: CalType = CalType(0x04);
    const SHORT_DATE: CalType = CalType(0x05);
    const LONG_DATE: CalType = CalType(0x06);
    const YEAR_MONTH: CalType = CalType(0x2F);
    const TWO_DIGIT_YEAR_MAX: CalType = CalType(0x30);
    const MONTH_DAY: CalType = CalType(0x38);

    const RETURN_NUMBER: u32 = 0x2000_0000;
    const RETURN_GENITIVE_NAMES: u32 = 0x1000_0000;
    /// `CAL_NOUSEROVERRIDE`, `CAL_USE_CP_ACP`: they combine with every kind.
    const FLAGS: u32 = NO_USER_OVERRIDE | USE_CP_ACP;

    fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }

    fn without(self, flags: u32) -> CalType {
        CalType(self.0 & !flags)
    }

    fn is_number(self) -> bool {
        matches!(self, CalType::NUMBER | CalType::TWO_DIGIT_YEAR_MAX)
    }

    fn is_month_name(self) -> bool {
        matches!(self.0, 0x15..=0x2E)
    }

    /// The locale's item that holds this of the Gregorian calendar (Learn, "Calendar Type
    /// Information"): its date formats and names.
    fn item(self) -> Option<LcType> {
        Some(LcType(match self.0 {
            0x05 => return Some(LcType::SHORT_DATE),
            0x06 => return Some(LcType::LONG_DATE),
            0x2F => return Some(LcType::YEAR_MONTH),
            0x38 => return Some(LcType::MONTH_DAY),
            // CAL_SDAYNAME1 to 7, CAL_SABBREVDAYNAME1 to 7.
            n @ 0x07..=0x0D => 0x2A + n - 0x07,
            n @ 0x0E..=0x14 => 0x31 + n - 0x0E,
            // CAL_SMONTHNAME1 to 13, CAL_SABBREVMONTHNAME1 to 13.
            n @ 0x15..=0x20 => 0x38 + n - 0x15,
            0x21 => 0x100E,
            n @ 0x22..=0x2D => 0x44 + n - 0x22,
            0x2E => 0x100F,
            // CAL_SSHORTESTDAYNAME1 to 7.
            n @ 0x31..=0x37 => 0x60 + n - 0x31,
            _ => return None,
        }))
    }
}

/// The calendars of a locale, its own first.
fn calendars(locale: Locale) -> &'static [CalId] {
    match locale {
        Locale::EnUs => &[CalId::GREGORIAN, CalId::GREGORIAN_US],
        Locale::Invariant => &[CalId::GREGORIAN],
    }
}

/// The text of `kind`, which has no flags, with `LOCALE_NOUSEROVERRIDE` in `flags`. A
/// calendar the locale does not have is `ERROR_INVALID_PARAMETER`, but for
/// `CAL_ITWODIGITYEARMAX`, which every calendar has (Learn,
/// `SetCalendarInfo`); a type not kept here is `ERROR_INVALID_FLAGS`, as one
/// that does not exist (D1136).
fn text(locale: Locale, calendar: CalId, kind: CalType, flags: u32) -> R<Value> {
    if kind == CalType::TWO_DIGIT_YEAR_MAX {
        let default = calendar.two_digit_year_max().ok_or(Win32::INVALID_PARAMETER)?;
        let changed = if flags & NO_USER_OVERRIDE == 0 { user::two_digit_year_max(calendar) } else { None };
        return Ok(Value::of(decimal(changed.unwrap_or(default)).iter().copied()));
    }
    if !calendars(locale).contains(&calendar) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let us = calendar == CalId::GREGORIAN_US;
    let text = match kind {
        CalType::NUMBER => return Ok(Value::of(decimal(calendar.0).iter().copied())),
        CalType::NAME => "Gregorian Calendar",
        CalType::ERA => crt::nls::ERA,
        CalType::SHORT_DATE if us => US_SHORT_DATES[0],
        CalType::LONG_DATE if us => US_LONG_DATES[0],
        CalType::YEAR_MONTH if us => US_YEAR_MONTH,
        CalType::MONTH_DAY if us => US_MONTH_DAY,
        _ => {
            let item = kind.item().ok_or(INVALID_FLAGS)?;
            return info::text(locale, &User::for_item(locale, flags, item), item).ok_or(INVALID_FLAGS);
        }
    };
    Ok(Value::of(text.encode_utf16()))
}

// ------------------------------------------------------------ enumerations

/// `CALINFO_ENUMPROC`, `DATEFMT_ENUMPROC` and `TIMEFMT_ENUMPROC`: they get a text, which
/// they may write, and answer whether to go on.
pub type TextProc = extern "system" fn(GuestPtr<u16>) -> i32;
/// `CALINFO_ENUMPROCEX` and `DATEFMT_ENUMPROCEX`: the calendar too.
pub type CalendarProc = extern "system" fn(GuestPtr<u16>, CalId) -> i32;
/// `CALINFO_ENUMPROCEXEX`: the calendar, a reserved NULL and the caller's parameter.
pub type CalendarProcEx = extern "system" fn(GuestPtr<u16>, CalId, GuestPtr<u16>, Param) -> i32;
/// `DATEFMT_ENUMPROCEXEX`: the calendar and the caller's parameter.
pub type DateProcEx = extern "system" fn(GuestPtr<u16>, CalId, Param) -> i32;
/// `TIMEFMT_ENUMPROCEX`: the caller's parameter.
pub type TimeProcEx = extern "system" fn(GuestPtr<u16>, Param) -> i32;

/// Call `tell` with a copy of `text`: whether to go on. Nothing is open meanwhile.
fn told(tell: &impl Fn(GuestPtr<u16>, CalId) -> i32, text: &[u16], calendar: CalId) -> bool {
    let mut copy = [0u16; MAX + 1];
    copy.iter_mut().zip(text).for_each(|(to, &u)| *to = u);
    tell(GuestPtr::of(&mut copy).cast(), calendar) != 0
}

/// The body of `EnumCalendarInfo*`: a call for the calendar, or for each the
/// locale has.
fn enum_calendars(
    locale: R<Locale>,
    calendar: CalId,
    kind: CalType,
    tell: impl Fn(GuestPtr<u16>, CalId) -> i32,
) -> R<()> {
    let locale = locale?;
    let all = calendars(locale);
    let one = [calendar];
    let list = if calendar == CalId::ALL { all } else { &one };
    if !list.iter().all(|c| all.contains(c)) {
        return Err(Win32::INVALID_PARAMETER);
    }
    for (i, &calendar) in list.iter().enumerate() {
        match text(locale, calendar, kind.without(CalType::FLAGS), kind.0) {
            Ok(text) if !told(&tell, &text, calendar) => break,
            Err(e) if i == 0 => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// `BOOL EnumCalendarInfoW(CALINFO_ENUMPROCW, LCID, CALID, CALTYPE)` (D1136).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoW(callback: FnPtr<TextProc>, lcid: Lcid, calendar: CalId, kind: CalType) -> u32 {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER);
    boolean(callback.and_then(|f| enum_calendars(lcid.locale(), calendar, kind, |text, _| f.call((text,)))))
}

/// `BOOL EnumCalendarInfoExW(CALINFO_ENUMPROCEXW, LCID, CALID, CALTYPE)`:
/// the callback gets the calendar's number too (D1136).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoExW(
    callback: FnPtr<CalendarProc>,
    lcid: Lcid,
    calendar: CalId,
    kind: CalType,
) -> u32 {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER);
    boolean(callback.and_then(|f| enum_calendars(lcid.locale(), calendar, kind, |text, id| f.call((text, id)))))
}

/// `BOOL EnumCalendarInfoExEx(CALINFO_ENUMPROCEXEX, LPCWSTR lpLocaleName,
/// CALID Calendar, LPCWSTR lpReserved, CALTYPE CalType, LPARAM lParam)`
/// (Learn): the callback gets the number, a NULL and `lParam`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoExEx(
    callback: FnPtr<CalendarProcEx>,
    name: GuestPtr<u16>,
    calendar: CalId,
    reserved: GuestPtr<u16>,
    kind: CalType,
    param: Param,
) -> u32 {
    let callback = callback.get().filter(|_| reserved.is_null()).ok_or(Win32::INVALID_PARAMETER);
    boolean(callback.and_then(|f| {
        enum_calendars(Locale::named(name), calendar, kind, |text, id| f.call((text, id, GuestPtr::null(), param)))
    }))
}

/// The formats of a kind, the first of each list being the locale's own. Native run
/// 51923981536 shows them all but the invariant long dates, months and short times, which
/// are what Learn's sample of `DateTimeFormatInfo.GetAllDateTimePatterns` prints. Of the
/// days of a month run 52106714478 shows all five, not which calendar each is of: that
/// `MMMM dd` starts the second's is inferred from `M/d` being there twice (D1418).
struct Formats {
    item: LcType,
    en_us: &'static [&'static str],
    invariant: &'static [&'static str],
    /// Those of [`CalId::GREGORIAN_US`] in English (United States).
    second: &'static [&'static str],
}

const SHORT_DATES: Formats = Formats {
    item: LcType::SHORT_DATE,
    en_us: &["M/d/yyyy", "M/d/yy", "MM/dd/yy", "MM/dd/yyyy", "yy/MM/dd", "yyyy-MM-dd", "dd-MMM-yy"],
    invariant: &["MM/dd/yyyy", "yyyy-MM-dd"],
    second: &US_SHORT_DATES,
};
const LONG_DATES: Formats = Formats {
    item: LcType::LONG_DATE,
    en_us: &["dddd, MMMM d, yyyy", "MMMM d, yyyy", "dddd, d MMMM, yyyy", "d MMMM, yyyy"],
    invariant: &["dddd, dd MMMM yyyy"],
    second: &US_LONG_DATES,
};
const YEAR_MONTHS: Formats =
    Formats { item: LcType::YEAR_MONTH, en_us: &["MMMM yyyy"], invariant: &["yyyy MMMM"], second: &[US_YEAR_MONTH] };
const MONTH_DAYS: Formats = Formats {
    item: LcType::MONTH_DAY,
    en_us: &["MMMM d", "M/d", "MMM d"],
    invariant: &["MMMM dd"],
    second: &[US_MONTH_DAY, "M/d"],
};
const TIMES: Formats = Formats {
    item: LcType::TIME,
    en_us: &["h:mm:ss tt", "hh:mm:ss tt", "H:mm:ss", "HH:mm:ss"],
    invariant: &["HH:mm:ss"],
    second: &[],
};
const SHORT_TIMES: Formats = Formats {
    item: LcType::SHORT_TIME,
    en_us: &["h:mm tt", "hh:mm tt", "H:mm", "HH:mm"],
    invariant: &["HH:mm", "hh:mm tt", "H:mm", "h:mm tt"],
    second: &[],
};

/// Whether a routine is told of which calendar a format is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Told {
    Text,
    Calendar,
}

/// Enumerate: the user's format first (Learn), then the others, then those of
/// the second calendar. A routine that is not told the calendar does not
/// get the first format again.
fn enum_formats(locale: Locale, formats: &Formats, what: Told, tell: impl Fn(GuestPtr<u16>, CalId) -> i32) {
    let (list, second) = match locale {
        Locale::EnUs => (formats.en_us, formats.second),
        Locale::Invariant => (formats.invariant, &[][..]),
    };
    let changed = User::for_item(locale, 0, formats.item).text(formats.item).unwrap_or(Value::EMPTY);
    if !changed.is_empty() && !told(&tell, &changed, CalId::GREGORIAN) {
        return;
    }
    let same = |format: &str| format.encode_utf16().eq(changed.iter().copied());
    let first = list.iter().filter(|f| !same(f)).map(|f| (f, CalId::GREGORIAN));
    let again = |f: &str| if changed.is_empty() { f == list[0] } else { same(f) };
    let second = second.iter().filter(|f| what == Told::Calendar || !again(f)).map(|f| (f, CalId::GREGORIAN_US));
    for (format, calendar) in first.chain(second) {
        if !told(&tell, &Value::of(format.encode_utf16()), calendar) {
            break;
        }
    }
}

/// The body of `EnumDateFormats*`; no kind is the short dates.
fn enum_dates(locale: R<Locale>, flags: u32, what: Told, tell: impl Fn(GuestPtr<u16>, CalId) -> i32) -> R<()> {
    let formats = match flags & !USE_CP_ACP {
        0 | 0x1 => SHORT_DATES,
        0x2 => LONG_DATES,
        0x8 => YEAR_MONTHS,
        0x80 => MONTH_DAYS,
        _ => return Err(INVALID_FLAGS),
    };
    enum_formats(locale?, &formats, what, tell);
    Ok(())
}

/// `BOOL EnumDateFormatsW(DATEFMT_ENUMPROCW lpDateFmtEnumProc, LCID Locale,
/// DWORD dwFlags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsW(callback: FnPtr<TextProc>, lcid: Lcid, flags: u32) -> u32 {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER);
    boolean(callback.and_then(|f| enum_dates(lcid.locale(), flags, Told::Text, |text, _| f.call((text,)))))
}

/// `BOOL EnumDateFormatsExW(DATEFMT_ENUMPROCEXW, LCID, DWORD)`: the callback
/// gets the calendar's number too (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsExW(callback: FnPtr<CalendarProc>, lcid: Lcid, flags: u32) -> u32 {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER);
    boolean(callback.and_then(|f| enum_dates(lcid.locale(), flags, Told::Calendar, |text, id| f.call((text, id)))))
}

/// `BOOL EnumDateFormatsExEx(DATEFMT_ENUMPROCEXEX, LPCWSTR lpLocaleName,
/// DWORD dwFlags, LPARAM lParam)`: and `lParam` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsExEx(
    callback: FnPtr<DateProcEx>,
    name: GuestPtr<u16>,
    flags: u32,
    param: Param,
) -> u32 {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER);
    boolean(
        callback
            .and_then(|f| enum_dates(Locale::named(name), flags, Told::Calendar, |text, id| f.call((text, id, param)))),
    )
}

/// The body of `EnumTimeFormatsW` and `Ex`: `TIME_NOSECONDS` lists the short
/// ones (Learn).
fn enum_times(locale: R<Locale>, flags: u32, tell: impl Fn(GuestPtr<u16>) -> i32) -> R<()> {
    let formats = match flags & !USE_CP_ACP {
        0 => TIMES,
        crt::nls::TIME_NOSECONDS => SHORT_TIMES,
        _ => return Err(INVALID_FLAGS),
    };
    enum_formats(locale?, &formats, Told::Text, |text, _| tell(text));
    Ok(())
}

/// `BOOL EnumTimeFormatsW(TIMEFMT_ENUMPROCW lpTimeFmtEnumProc, LCID Locale,
/// DWORD dwFlags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumTimeFormatsW(callback: FnPtr<TextProc>, lcid: Lcid, flags: u32) -> u32 {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER);
    boolean(callback.and_then(|f| enum_times(lcid.locale(), flags, |text| f.call((text,)))))
}

/// `BOOL EnumTimeFormatsEx(TIMEFMT_ENUMPROCEX, LPCWSTR lpLocaleName, DWORD
/// dwFlags, LPARAM lParam)`: the callback gets `lParam` too (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumTimeFormatsEx(
    callback: FnPtr<TimeProcEx>,
    name: GuestPtr<u16>,
    flags: u32,
    param: Param,
) -> u32 {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER);
    boolean(callback.and_then(|f| enum_times(Locale::named(name), flags, |text| f.call((text, param)))))
}

// ------------------------------------------------------------ information

/// The body of `GetCalendarInfoW` and `Ex`.
fn calendar_info(
    locale: R<Locale>,
    calendar: CalId,
    kind: CalType,
    to: GuestPtr<u16>,
    count: i32,
    value: GuestPtr<u32>,
) -> R<i32> {
    let room = room(to, count)?;
    let number = kind.has(CalType::RETURN_NUMBER);
    // Learn: the number instead of the text, or the text instead of the
    // number.
    if number == value.is_null() || (number && (!to.is_null() || count != 0)) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let which = kind.without(CalType::FLAGS | CalType::RETURN_NUMBER | CalType::RETURN_GENITIVE_NAMES);
    // Learn: numbers for the CAL_I types, genitive names for the months.
    if number && !which.is_number() || kind.has(CalType::RETURN_GENITIVE_NAMES) && !which.is_month_name() {
        return Err(INVALID_FLAGS);
    }
    let text = text(locale?, calendar, which, kind.0)?;
    if number {
        value.write(nls_user::number(&text).unwrap_or(0));
        // Learn: the size of the DWORD in characters.
        return Ok(2);
    }
    u16::answer(with_nul(&text)?, Page::Latin1, room)
}

/// `int GetCalendarInfoW(LCID Locale, CALID Calendar, CALTYPE CalType, LPWSTR
/// lpCalData, int cchData, LPDWORD lpValue)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarInfoW(
    lcid: Lcid,
    calendar: CalId,
    kind: CalType,
    to: GuestPtr<u16>,
    count: i32,
    value: GuestPtr<u32>,
) -> i32 {
    or(calendar_info(lcid.locale(), calendar, kind, to, count, value), 0)
}

/// `int GetCalendarInfoEx(LPCWSTR lpLocaleName, CALID Calendar, LPCWSTR
/// lpReserved, CALTYPE CalType, LPWSTR lpCalData, int cchData, LPDWORD
/// lpValue)` (Learn). `lpReserved` is ignored: that it is not refused as
/// invalid is observed, the rest inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarInfoEx(
    name: GuestPtr<u16>,
    calendar: CalId,
    _reserved: GuestPtr<u16>,
    kind: CalType,
    to: GuestPtr<u16>,
    count: i32,
    value: GuestPtr<u32>,
) -> i32 {
    or(calendar_info(Locale::named(name), calendar, kind, to, count, value), 0)
}

/// `BOOL SetCalendarInfoW(LCID Locale, CALID Calendar, CALTYPE CalType,
/// LPCWSTR lpCalData)` (Learn): `CAL_ITWODIGITYEARMAX` alone, of any
/// calendar, for the user.
#[unsafe(no_mangle)]
pub extern "system" fn SetCalendarInfoW(lcid: Lcid, calendar: CalId, kind: CalType, data: GuestPtr<u16>) -> u32 {
    let set = || {
        given(data)?;
        lcid.locale()?;
        if Calendar::new(calendar.0).is_none() && calendar != CalId::UMALQURA {
            return Err(Win32::INVALID_PARAMETER);
        }
        if kind.without(USE_CP_ACP) != CalType::TWO_DIGIT_YEAR_MAX {
            return Err(INVALID_FLAGS);
        }
        let year = Value::read(data).and_then(|text| nls_user::number(&text)).filter(|y| user::YEARS.contains(y));
        user::set_two_digit_year_max(calendar, year.ok_or(Win32::INVALID_PARAMETER)?)
    };
    boolean(set())
}
