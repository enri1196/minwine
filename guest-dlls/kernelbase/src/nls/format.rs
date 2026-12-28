//! Dates, times, durations, numbers and amounts of money as texts (D183, D838, D1279).
//!
//! What a function is given is checked in Windows' order (run B34): the room, the locale,
//! the flags, the value. A picture and a value are copied once; the text is made of the
//! copy before any of it is written.

use crt::duration;
use crt::nls::{self, Parts, Rounded};
use nt_types::abi::{CurrencyFmtW, NumberFmtW, SystemTime};

use super::info::{self, LcType};
use super::user::{User, Value};
use super::{
    Form, INVALID_FLAGS, Lcid, Locale, NO_USER_OVERRIDE, Short, USE_CP_ACP, answer_start, composed, ended, room, upto,
};
use crate::ansi::Page;
use crate::answer::*;
use crate::ptr::GuestPtr;
use crate::text::Units;

const DATE_SHORTDATE: u32 = 0x1;
const DATE_LONGDATE: u32 = 0x2;
const DATE_USE_ALT_CALENDAR: u32 = 0x4;
const DATE_YEARMONTH: u32 = 0x8;
const DATE_LTRREADING: u32 = 0x10;
const DATE_RTLREADING: u32 = 0x20;
const DATE_AUTOLAYOUT: u32 = 0x40;

/// A SYSTEMTIME: the caller's, or the current local time.
fn system_time(time: GuestPtr<SystemTime>) -> SystemTime {
    if !time.is_null() {
        return time.read();
    }
    let mut now = SystemTime::default();
    crate::time::GetLocalTime(GuestPtr::of(&mut now));
    now
}

/// The caller's picture, copied; `None` for NULL.
fn picture<T: Form>(at: GuestPtr<T>, page: Page) -> R<Option<Units>> {
    if at.is_null() { Ok(None) } else { T::taken(upto(at, -1), page).map(Some) }
}

// ------------------------------------------------------------ dates

/// Print the date `d` by the picture `pic`, with the reading mark of `d` before each field
/// and before each quoted part (run B35).
fn put_date(pic: &[u16], d: &Parts, out: &mut dyn FnMut(u16)) {
    if d.mark == 0 {
        return nls::format_parts(ended(pic), d, &mut |u| out(u));
    }
    let quote = u16::from(b'\'');
    let mut rest = pic;
    while !rest.is_empty() {
        let quoted = rest[0] == quote;
        let n = if quoted { quoted_len(rest) } else { rest.iter().position(|&u| u == quote).unwrap_or(rest.len()) };
        let (part, after) = rest.split_at(n);
        if quoted {
            out(d.mark);
        }
        nls::format_parts(ended(part), d, &mut |u| out(u));
        rest = after;
    }
}

/// The units of the quoted part that `pic` starts with: two quotes in it are one of its
/// text, and it may lack the last.
fn quoted_len(pic: &[u16]) -> usize {
    let quote = u16::from(b'\'');
    let mut i = 1;
    while i < pic.len() {
        match (pic[i] == quote, pic.get(i + 1) == Some(&quote)) {
            (true, true) => i += 2,
            (true, false) => return i + 1,
            _ => i += 1,
        }
    }
    i
}

/// The body of `GetDateFormat*`: English (United States) or the invariant locale's
/// pictures (D838).
fn date<T: Form>(
    locale: R<Locale>,
    flags: u32,
    time: GuestPtr<SystemTime>,
    pic: GuestPtr<T>,
    to: GuestPtr<T>,
    count: i32,
) -> R<i32> {
    let room = room(to, count)?;
    let locale = locale?;
    // DATE_MONTHDAY: native W (D187) and Ex (run 48995863837, en-US and the invariant
    // locale) reject it.
    let kind = flags & (DATE_SHORTDATE | DATE_LONGDATE | DATE_YEARMONTH);
    let reading = flags & (DATE_LTRREADING | DATE_RTLREADING | DATE_AUTOLAYOUT);
    let any = reading | USE_CP_ACP | DATE_USE_ALT_CALENDAR;
    // Learn: the format flags only without a picture, one at a time, and one reading layout.
    if flags & !(any | if pic.is_null() { kind | NO_USER_OVERRIDE } else { 0 }) != 0
        || kind.count_ones() > 1
        || reading.count_ones() > 1
        // The A form refuses the two marks, though not the automatic layout (run B37).
        || size_of::<T>() == 1 && reading & (DATE_LTRREADING | DATE_RTLREADING) != 0
    {
        return Err(INVALID_FLAGS);
    }
    let t = system_time(time);
    let d = nls::date(t.year, t.month, t.day).ok_or(Win32::INVALID_PARAMETER)?;
    let page = T::page(flags);
    let given = picture(pic, page)?;
    // Neither locale has another calendar, so DATE_USE_ALT_CALENDAR changes nothing (run
    // 48995863837).
    let own = if given.is_none() {
        let item = match kind {
            DATE_LONGDATE => LcType::LONG_DATE,
            DATE_YEARMONTH => LcType::YEAR_MONTH,
            _ => LcType::SHORT_DATE,
        };
        info::text(locale, &User::of(locale, flags), item)
    } else {
        None
    };
    let pic = given.as_deref().or(own.as_deref()).unwrap_or(&[]);
    // U+200E and U+200F; the automatic layout of a language written from left to right is
    // that one's (run B35).
    let mark = match reading {
        0 => 0,
        DATE_RTLREADING => 0x200F,
        _ => 0x200E,
    };
    let parts = Parts { mark, ..Parts::english(u32::from(d.year), u32::from(d.month), u32::from(d.day), d.weekday) };
    let text = composed(&[0], |out| put_date(pic, &parts, out))?;
    drop(given);
    T::answer(text, page, room)
}

/// `int GetDateFormatW(LCID Locale, DWORD dwFlags, const SYSTEMTIME *lpDate,
/// LPCWSTR lpFormat, LPWSTR lpDateStr, int cchDate)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDateFormatW(
    lcid: Lcid,
    flags: u32,
    time: GuestPtr<SystemTime>,
    pic: GuestPtr<u16>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    or(date(lcid.locale(), flags, time, pic, to, count), 0)
}

/// `int GetDateFormatA(LCID Locale, DWORD dwFlags, const SYSTEMTIME
/// *lpDate, LPCSTR lpFormat, LPSTR lpDateStr, int cchDate)` (D880)
#[unsafe(no_mangle)]
pub extern "system" fn GetDateFormatA(
    lcid: Lcid,
    flags: u32,
    time: GuestPtr<SystemTime>,
    pic: GuestPtr<u8>,
    to: GuestPtr<u8>,
    count: i32,
) -> i32 {
    or(date(lcid.locale(), flags, time, pic, to, count), 0)
}

/// `int GetDateFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, const
/// SYSTEMTIME *lpDate, LPCWSTR lpFormat, LPWSTR lpDateStr, int cchDate,
/// LPCWSTR lpCalendar)` (D838): `lpCalendar` must be NULL (run
/// 48995863837: "1" and "" are `ERROR_INVALID_PARAMETER`).
#[unsafe(no_mangle)]
pub extern "system" fn GetDateFormatEx(
    name: GuestPtr<u16>,
    flags: u32,
    time: GuestPtr<SystemTime>,
    pic: GuestPtr<u16>,
    to: GuestPtr<u16>,
    count: i32,
    calendar: GuestPtr<u16>,
) -> i32 {
    if !calendar.is_null() {
        return or(Err(Win32::INVALID_PARAMETER), 0);
    }
    or(date(Locale::named(name), flags, time, pic, to, count), 0)
}

// ------------------------------------------------------------ times

/// The body of `GetTimeFormat*`.
fn time<T: Form>(
    locale: R<Locale>,
    flags: u32,
    time: GuestPtr<SystemTime>,
    pic: GuestPtr<T>,
    to: GuestPtr<T>,
    count: i32,
) -> R<i32> {
    let room = room(to, count)?;
    let locale = locale?;
    let known = nls::TIME_NOMINUTESORSECONDS
        | nls::TIME_NOSECONDS
        | nls::TIME_NOTIMEMARKER
        | nls::TIME_FORCE24HOURFORMAT
        | USE_CP_ACP
        | if pic.is_null() { NO_USER_OVERRIDE } else { 0 };
    if flags & !known != 0 {
        return Err(INVALID_FLAGS);
    }
    let t = system_time(time);
    if !nls::valid_time(t.hour, t.minute, t.second, t.milliseconds) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let page = T::page(flags);
    let given = picture(pic, page)?;
    // A caller's picture without `t` needs nothing of the user's.
    let marked = given.as_ref().is_none_or(|pic| pic.contains(&u16::from(b't')));
    let (own, marks) = {
        let user = User::of(locale, if marked { flags } else { NO_USER_OVERRIDE });
        let own = if given.is_none() { info::text(locale, &user, LcType::TIME) } else { None };
        let mark = |item, default| user.short::<14>(item, default);
        (own, [mark(LcType::MORNING, nls::MARKS[0]), mark(LcType::AFTERNOON, nls::MARKS[1])])
    };
    let pic = given.as_deref().or(own.as_deref()).unwrap_or(&[]);
    let text = composed(&[0], |out| {
        nls::format_time(ended(pic), [t.hour, t.minute, t.second], flags, [&marks[0], &marks[1]], &mut |u| out(u));
    })?;
    drop(given);
    T::answer(text, page, room)
}

/// `int GetTimeFormatW(LCID Locale, DWORD dwFlags, const SYSTEMTIME *lpTime,
/// LPCWSTR lpFormat, LPWSTR lpTimeStr, int cchTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeFormatW(
    lcid: Lcid,
    flags: u32,
    at: GuestPtr<SystemTime>,
    pic: GuestPtr<u16>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    or(time(lcid.locale(), flags, at, pic, to, count), 0)
}

/// `int GetTimeFormatA(LCID Locale, DWORD dwFlags, const SYSTEMTIME
/// *lpTime, LPCSTR lpFormat, LPSTR lpTimeStr, int cchTime)` (D880)
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeFormatA(
    lcid: Lcid,
    flags: u32,
    at: GuestPtr<SystemTime>,
    pic: GuestPtr<u8>,
    to: GuestPtr<u8>,
    count: i32,
) -> i32 {
    or(time(lcid.locale(), flags, at, pic, to, count), 0)
}

/// `int GetTimeFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, const
/// SYSTEMTIME *lpTime, LPCWSTR lpFormat, LPWSTR lpTimeStr, int cchTime)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeFormatEx(
    name: GuestPtr<u16>,
    flags: u32,
    at: GuestPtr<SystemTime>,
    pic: GuestPtr<u16>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    or(time(Locale::named(name), flags, at, pic, to, count), 0)
}

/// `int GetDurationFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, const
/// SYSTEMTIME *lpDuration, ULONGLONG ullDuration, LPCWSTR lpFormat, LPWSTR
/// lpDurationStr, int cchDuration)` (Learn). Any flag is
/// `ERROR_INVALID_FLAGS`: for `LOCALE_NOUSEROVERRIDE` without a format Windows
/// does not give the locale's either: `ERROR_INVALID_FLAGS` too. A SYSTEMTIME
/// has a time of day, and is refused beside a duration that is not 0: native
/// run 52106714478 never passed one without the other, and that it is formatted
/// alone is Learn's word (D1418). A room too small gets the start (run B34).
#[unsafe(no_mangle)]
pub extern "system" fn GetDurationFormatEx(
    name: GuestPtr<u16>,
    flags: u32,
    time: GuestPtr<SystemTime>,
    total: u64,
    pic: GuestPtr<u16>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    let answer = || {
        let room = room(to, count)?;
        Locale::named(name)?;
        let total = if time.is_null() {
            total
        } else {
            let t = time.read();
            if total != 0 || !nls::valid_time(t.hour, t.minute, t.second, t.milliseconds) {
                return Err(Win32::INVALID_PARAMETER);
            }
            duration::intervals(t.day, t.hour, t.minute, t.second, t.milliseconds)
        };
        // The time comes before the flags (run B37).
        if flags != 0 {
            return Err(INVALID_FLAGS);
        }
        let given = picture(pic, Page::Latin1)?;
        let own = Value::of(duration::DURATION.encode_utf16());
        let pic = given.as_deref().unwrap_or(&own);
        let text = composed(&[0], |out| duration::format(ended(pic), total, &mut |u| out(u)))?;
        drop(given);
        answer_start(text, room)
    };
    or(answer(), 0)
}

// ------------------------------------------------------------ numbers and money

/// NUMBERFMTW's members and the shared ones of CURRENCYFMTW.
struct Format {
    digits: u32,
    leading_zero: u32,
    grouping: u32,
    decimal: Short<4>,
    thousand: Short<4>,
    negative: u32,
}

impl Format {
    /// The user's for numbers, or for amounts of `money`, each the locale's where not
    /// changed (D1279).
    fn of_user(user: &User, money: bool) -> Format {
        let own = nls::LOCALE_NUMBER;
        let [decimal, thousand, grouping, digits, order] = if money {
            [
                LcType::MONEY_DECIMAL,
                LcType::MONEY_THOUSAND,
                LcType::MONEY_GROUPING,
                LcType::MONEY_DIGITS,
                LcType::NEGATIVE_MONEY_ORDER,
            ]
        } else {
            [LcType::DECIMAL, LcType::THOUSAND, LcType::GROUPING, LcType::DIGITS, LcType::NEGATIVE_ORDER]
        };
        let negative = if money { nls::LOCALE_NEGATIVE_CURRENCY } else { nls::LOCALE_NEGATIVE_NUMBER };
        Format {
            digits: user.number(digits, own.digits),
            leading_zero: user.number(LcType::LEADING_ZERO, own.leading_zero),
            grouping: user.grouping(grouping, own.grouping),
            decimal: user.short(decimal, own.decimal),
            thousand: user.short(thousand, own.thousand),
            negative: user.number(order, negative),
        }
    }

    /// The caller's; a NULL separator, one longer than 3 units and an empty decimal one are
    /// refused (run 48995863837, whose empty separators were both), the last only if there are
    /// digits behind it (run B37). An empty thousand
    /// separator alone is not refused as a bad parameter (run 52106714478); that the digits
    /// are then written together is inferred.
    fn read(at: GuestPtr<NumberFmtW>) -> Option<Format> {
        let f = at.read();
        let format = Format {
            digits: f.num_digits,
            leading_zero: f.leading_zero,
            grouping: f.grouping,
            decimal: member(f.decimal_sep)?,
            thousand: member(f.thousand_sep)?,
            negative: f.negative_order,
        };
        let mut shown = format.with(&nls::MINUS);
        if format.digits == 0 && format.decimal.is_empty() {
            shown.decimal = nls::LOCALE_NUMBER.decimal;
        }
        nls::valid_number_format(&shown).then_some(format)
    }

    /// As `crt::nls` has it, with the sign of the locale or the user's. A number without
    /// digits behind the point always has one before it (run B37).
    fn with<'a>(&'a self, sign: &'a [u16]) -> nls::NumberFormat<'a> {
        nls::NumberFormat {
            digits: self.digits,
            leading_zero: if self.digits == 0 && self.leading_zero == 0 { 1 } else { self.leading_zero },
            grouping: self.grouping,
            decimal: &self.decimal,
            thousand: &self.thousand,
            sign,
        }
    }
}

/// The text at a member of the caller's format, `None` for NULL and for one too long.
fn member<const LEN: usize>(at: nt_types::Ptr) -> Option<Short<LEN>> {
    let at = GuestPtr::new(nt_types::wide(at));
    if at.is_null() { None } else { Short::read(at) }
}

/// The sign of negative numbers: the user's, whoever gave the format. Learn has
/// a CURRENCYFMT leave "the string value for the negative sign" to the
/// locale; that a NUMBERFMT does too, and that the user's change counts
/// there, is inferred (D1280).
fn negative_sign(r: &Rounded, user: Option<User>, locale: Locale, flags: u32) -> Short<4> {
    if !r.is_negative() {
        return Short::EMPTY;
    }
    user.unwrap_or_else(|| User::of(locale, flags)).short(LcType::NEGATIVE_SIGN, &nls::MINUS)
}

/// The value at `at` rounded to `digits`. None and a sign alone are 0 (run B34).
fn rounded(value: &[u16], digits: u32) -> R<Rounded> {
    let zero = [u16::from(b'0')];
    let value = if value.is_empty() || value == nls::MINUS { &zero } else { value };
    nls::parse_number(|i| value[i], value.len(), digits as usize).ok_or(Win32::INVALID_PARAMETER)
}

/// The checks that the four functions share before their format (runs 48995863837 and B34).
fn check_number<F>(locale: R<Locale>, flags: u32, value: GuestPtr<u16>, format: GuestPtr<F>) -> R<Locale> {
    let locale = locale?;
    if flags & !(USE_CP_ACP | if format.is_null() { NO_USER_OVERRIDE } else { 0 }) != 0 {
        return Err(INVALID_FLAGS);
    }
    given(value)?;
    Ok(locale)
}

/// The body of `GetNumberFormatW` and `Ex` (D838).
fn number(
    locale: R<Locale>,
    flags: u32,
    value: GuestPtr<u16>,
    format: GuestPtr<NumberFmtW>,
    to: GuestPtr<u16>,
    count: i32,
) -> R<i32> {
    let room = room(to, count)?;
    let locale = check_number(locale, flags, value, format)?;
    let caller = if format.is_null() {
        None
    } else {
        let format = Format::read(format).filter(|f| nls::valid_number_order(f.negative));
        Some(format.ok_or(Win32::INVALID_PARAMETER)?)
    };
    let value = u16::taken(upto(value, -1), Page::Latin1)?;
    let user = if caller.is_none() { Some(User::of(locale, flags)) } else { None };
    let format = caller.or_else(|| user.as_ref().map(|user| Format::of_user(user, false)));
    let format = format.ok_or(Win32::INVALID_PARAMETER)?;
    let r = rounded(&value, format.digits)?;
    let sign = negative_sign(&r, user, locale, flags);
    drop(value);
    let text = composed(&[0], |out| nls::put_number(&r, &format.with(&sign), format.negative, &mut |u| out(u)))?;
    u16::answer(text, Page::Latin1, room)
}

/// `int GetNumberFormatW(LCID Locale, DWORD dwFlags, LPCWSTR lpValue, const
/// NUMBERFMTW *lpFormat, LPWSTR lpNumberStr, int cchNumber)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberFormatW(
    lcid: Lcid,
    flags: u32,
    value: GuestPtr<u16>,
    format: GuestPtr<NumberFmtW>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    or(number(lcid.locale(), flags, value, format, to, count), 0)
}

/// `int GetNumberFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, LPCWSTR
/// lpValue, const NUMBERFMTW *lpFormat, LPWSTR lpNumberStr, int
/// cchNumber)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberFormatEx(
    name: GuestPtr<u16>,
    flags: u32,
    value: GuestPtr<u16>,
    format: GuestPtr<NumberFmtW>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    or(number(Locale::named(name), flags, value, format, to, count), 0)
}

/// The longest CURRENCYFMTW symbol taken, with its NUL (an inferred bound; Learn gives
/// LOCALE_SCURRENCY 13 characters with the terminator).
const SYMBOL_MAX: usize = 65;

/// CURRENCYFMTW's members beyond NUMBERFMTW's.
struct Money {
    positive: u32,
    symbol: Short<SYMBOL_MAX>,
}

/// The caller's CURRENCYFMTW.
fn read_money(at: GuestPtr<CurrencyFmtW>) -> Option<(Format, Money)> {
    let f = at.read();
    // It starts as a NUMBERFMTW does.
    let format = Format::read(at.cast())?;
    let money = Money { positive: f.positive_order, symbol: member(f.currency_symbol)? };
    nls::valid_currency_orders(money.positive, format.negative).then_some((format, money))
}

/// The body of `GetCurrencyFormatW` and `Ex` (D838):
/// "$" for English (United States), U+00A4 for the invariant locale
/// (run 48995863837), or the caller's symbol.
fn currency(
    locale: R<Locale>,
    flags: u32,
    value: GuestPtr<u16>,
    format: GuestPtr<CurrencyFmtW>,
    to: GuestPtr<u16>,
    count: i32,
) -> R<i32> {
    let room = room(to, count)?;
    let locale = check_number(locale, flags, value, format)?;
    let caller = if format.is_null() { None } else { Some(read_money(format).ok_or(Win32::INVALID_PARAMETER)?) };
    let value = u16::taken(upto(value, -1), Page::Latin1)?;
    let user = if caller.is_none() { Some(User::of(locale, flags)) } else { None };
    let of_user = |user: &User| {
        let symbol = info::text(locale, user, LcType::CURRENCY).unwrap_or(Value::EMPTY);
        let money = Money {
            positive: user.number(LcType::MONEY_ORDER, nls::LOCALE_POSITIVE_CURRENCY),
            symbol: Short::of(symbol.iter().copied()),
        };
        (Format::of_user(user, true), money)
    };
    let (format, money) = caller.or_else(|| user.as_ref().map(of_user)).ok_or(Win32::INVALID_PARAMETER)?;
    let r = rounded(&value, format.digits)?;
    let sign = negative_sign(&r, user, locale, flags);
    drop(value);
    let text = composed(&[0], |out| {
        let f = format.with(&sign);
        nls::put_currency(&r, &f, money.positive, format.negative, &money.symbol, &mut |u| out(u));
    })?;
    u16::answer(text, Page::Latin1, room)
}

/// `int GetCurrencyFormatW(LCID Locale, DWORD dwFlags, LPCWSTR lpValue,
/// const CURRENCYFMTW *lpFormat, LPWSTR lpCurrencyStr, int cchCurrency)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrencyFormatW(
    lcid: Lcid,
    flags: u32,
    value: GuestPtr<u16>,
    format: GuestPtr<CurrencyFmtW>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    or(currency(lcid.locale(), flags, value, format, to, count), 0)
}

/// `int GetCurrencyFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, LPCWSTR
/// lpValue, const CURRENCYFMTW *lpFormat, LPWSTR lpCurrencyStr, int
/// cchCurrency)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrencyFormatEx(
    name: GuestPtr<u16>,
    flags: u32,
    value: GuestPtr<u16>,
    format: GuestPtr<CurrencyFmtW>,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    or(currency(Locale::named(name), flags, value, format, to, count), 0)
}
