//! The items of a locale: `GetLocaleInfo*` and `SetLocaleInfoW` (D183, D1279).

use crt::nls::{self, Info};
use crt::nls_user;

use super::user::{self, User, Value};
use super::{Form, INVALID_FLAGS, Lcid, Locale, Name, USE_CP_ACP, room, with_nul};
use crate::answer::*;
use crate::ptr::GuestPtr;
use crate::registry;

/// An `LCTYPE`: an item, and flags for the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct LcType(pub u32);

impl LcType {
    pub(crate) const DECIMAL: LcType = LcType(0x0E);
    pub(crate) const THOUSAND: LcType = LcType(0x0F);
    pub(crate) const GROUPING: LcType = LcType(0x10);
    pub(crate) const DIGITS: LcType = LcType(0x11);
    pub(crate) const LEADING_ZERO: LcType = LcType(0x12);
    pub(crate) const CURRENCY: LcType = LcType(0x14);
    pub(crate) const MONEY_DECIMAL: LcType = LcType(0x16);
    pub(crate) const MONEY_THOUSAND: LcType = LcType(0x17);
    pub(crate) const MONEY_GROUPING: LcType = LcType(0x18);
    pub(crate) const MONEY_DIGITS: LcType = LcType(0x19);
    pub(crate) const MONEY_ORDER: LcType = LcType(0x1B);
    pub(crate) const NEGATIVE_MONEY_ORDER: LcType = LcType(0x1C);
    const DATE_SEPARATOR: LcType = LcType(0x1D);
    const TIME_SEPARATOR: LcType = LcType(0x1E);
    pub(crate) const SHORT_DATE: LcType = LcType(0x1F);
    pub(crate) const LONG_DATE: LcType = LcType(0x20);
    const CLOCK: LcType = LcType(0x23);
    /// `LOCALE_S1159`, `LOCALE_S2359`.
    pub(crate) const MORNING: LcType = LcType(0x28);
    pub(crate) const AFTERNOON: LcType = LcType(0x29);
    pub(crate) const NEGATIVE_SIGN: LcType = LcType(0x51);
    const FONT_SIGNATURE: LcType = LcType(0x58);
    const NAME: LcType = LcType(0x5C);
    /// `LOCALE_IREADINGLAYOUT`: settable, its value name documented nowhere.
    const READING_LAYOUT: LcType = LcType(0x70);
    pub(crate) const MONTH_DAY: LcType = LcType(0x78);
    pub(crate) const SHORT_TIME: LcType = LcType(0x79);
    pub(crate) const TIME: LcType = LcType(0x1003);
    pub(crate) const YEAR_MONTH: LcType = LcType(0x1006);
    pub(crate) const NEGATIVE_ORDER: LcType = LcType(0x1010);

    const RETURN_NUMBER: u32 = 0x2000_0000;
    const RETURN_GENITIVE_NAMES: u32 = 0x1000_0000;
    const FLAGS: u32 = 0xF800_0000;

    fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }

    fn item(self) -> LcType {
        LcType(self.0 & !LcType::FLAGS)
    }
}

/// An item, its text, and the base of its number, 0 for one that has none.
type Row = (u32, &'static str, u32);

/// What English (United States) has beyond `crt::nls` (run B35).
const EN_US: &[Row] = &[
    (0x5B, "244", 10),
    (0x5E, "0409:00000409", 0),
    (0x69, "NaN", 0),
    (0x6A, "\u{221E}", 0),
    (0x6B, "-\u{221E}", 0),
    (0x6E, "en-US", 0),
    (0x6F, "English", 0),
    (0x70, "0", 10),
    (0x71, "0", 10),
    (0x72, "English (United States)", 0),
    (0x73, "English (United States)", 0),
    (0x74, "1", 10),
    (0x75, "1", 10),
    (0x76, "%", 0),
    (0x77, "\u{2030}", 0),
    (0x7A, "ENG ", 0),
    (0x7B, "en-US", 0),
    (0x7C, "dddd, MMMM d", 0),
    (0x7D, "0", 10),
    (0x7E, "a", 0),
    (0x7F, "p", 0),
    (0x100B, "2", 10),
    (0x1012, "037", 10),
    (0x1013, "Default", 0),
];

/// Where the invariant locale differs from it (run B35).
const INVARIANT: &[Row] = &[
    (0x01, "007f", 16),
    (0x02, "Invariant Language (Invariant Country)", 0),
    (0x03, "IVL", 0),
    (0x04, "Invariant Language", 0),
    (0x06, "Invariant Country", 0),
    (0x07, "", 0),
    (0x08, "Invariant Country", 0),
    (0x0D, "0", 10),
    (0x14, "\u{A4}", 0),
    (0x15, "XDR", 0),
    (0x1F, nls::INVARIANT_SHORT_DATE, 0),
    (0x20, nls::INVARIANT_LONG_DATE, 0),
    (0x22, "1", 10),
    (0x23, "1", 10),
    (0x25, "1", 10),
    (0x26, "1", 10),
    (0x27, "1", 10),
    (0x50, "+", 0),
    (0x59, "iv", 0),
    (0x5A, "IV", 0),
    (0x5C, "", 0),
    (0x5D, "hh:mm:ss", 0),
    (0x67, "ivl", 0),
    (0x68, "", 0),
    (0x6A, "Infinity", 0),
    (0x6B, "-Infinity", 0),
    (0x6D, "", 0),
    (0x6E, "", 0),
    (0x6F, "Invariant Language", 0),
    (0x72, "Invariant Language (Invariant Country)", 0),
    (0x73, "Invariant Language (Invariant Region)", 0),
    (0x74, "0", 10),
    (0x75, "0", 10),
    (0x78, "MMMM dd", 0),
    (0x79, "HH:mm", 0),
    (0x7A, "dflt", 0),
    (0x7B, "", 0),
    (0x7C, "dddd, MMMM dd", 0),
    (0x1001, "Invariant Language", 0),
    (0x1002, "Invariant Country", 0),
    (0x1003, nls::INVARIANT_TIME_FORMAT, 0),
    (0x1006, nls::INVARIANT_YEAR_MONTH, 0),
    (0x1007, "International Monetary Fund", 0),
    (0x1008, "International Monetary Fund", 0),
    (0x100A, "9", 10),
    (0x100B, "0", 10),
    (0x1013, "Math Alphanumerics", 0),
];

/// The text of `item` in `locale`, without the user's changes, and its number.
fn own(locale: Locale, item: LcType) -> Option<(&'static str, Option<u32>)> {
    let row = |rows: &'static [Row]| {
        let (_, text, base) = rows.iter().find(|r| r.0 == item.0)?;
        Some((*text, if *base == 0 { None } else { u32::from_str_radix(text, *base).ok() }))
    };
    let invariant = if locale == Locale::Invariant { row(INVARIANT) } else { None };
    invariant.or_else(|| match nls::info(item.0) {
        Info::Value(text, number) => Some((text, number)),
        Info::Unretained | Info::Invalid => row(EN_US),
    })
}

/// The error for an item that [`own`] does not have: it is none, or it is the font signature,
/// which minwine lacks.
fn missing(item: LcType) -> Win32 {
    if item == LcType::FONT_SIGNATURE { Win32::CALL_NOT_IMPLEMENTED } else { INVALID_FLAGS }
}

/// The text of `item`: the user's, else the locale's.
pub(crate) fn text(locale: Locale, user: &User, item: LcType) -> Option<Value> {
    user.text(item).or_else(|| own(locale, item).map(|(text, _)| Value::of(text.encode_utf16())))
}

/// The body of `GetLocaleInfo*` (runs B34 and B35). `A` checks the item before the locale,
/// and has no genitive names.
fn locale_info<T: Form>(name: Option<&Name>, locale: R<Locale>, kind: LcType, to: GuestPtr<T>, count: i32) -> R<i32> {
    let room = room(to, count)?;
    let item = kind.item();
    let narrow = size_of::<T>() == 1;
    // Of 0x70 to 0x7F the A form refuses the three that run B37 asked; the others inferred.
    let wide_only = kind.has(LcType::RETURN_GENITIVE_NAMES) || matches!(item.0, 0x70..=0x7F);
    if narrow && (wide_only || item.0 != 0 && own(Locale::EnUs, item).is_none()) {
        return Err(missing(item));
    }
    let locale = locale?;
    let (text, number) = own(locale, item).ok_or(missing(item))?;
    let changed = User::for_item(locale, kind.0, item).text(item);
    if kind.has(LcType::RETURN_NUMBER) {
        let number = number.ok_or(INVALID_FLAGS)?;
        let number = changed.and_then(|v| nls_user::number(&v)).unwrap_or(number);
        // A DWORD: 2 wide characters or 4 bytes (Learn).
        let need = size_of::<u32>() / size_of::<T>();
        if !room.is_empty() {
            if room.len() < need {
                return Err(Win32::INSUFFICIENT_BUFFER);
            }
            room.ptr().cast().write(number);
        }
        return Ok(need as i32);
    }
    let text = match changed {
        // The neutral "en" has a name of its own.
        None if item == LcType::NAME && name.is_some_and(Name::is_neutral) => Value::of("en".encode_utf16()),
        None => Value::of(text.encode_utf16()),
        Some(changed) => changed,
    };
    T::answer(with_nul(&text)?, T::page(kind.0), room)
}

/// `int GetLocaleInfoW(LCID Locale, LCTYPE LCType, LPWSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoW(lcid: Lcid, kind: LcType, to: GuestPtr<u16>, count: i32) -> i32 {
    or(locale_info(None, lcid.locale(), kind, to, count), 0)
}

/// `int GetLocaleInfoA(LCID Locale, LCTYPE LCType, LPSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoA(lcid: Lcid, kind: LcType, to: GuestPtr<u8>, count: i32) -> i32 {
    or(locale_info(None, lcid.locale(), kind, to, count), 0)
}

/// `int GetLocaleInfoEx(LPCWSTR lpLocaleName, LCTYPE LCType, LPWSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoEx(name: GuestPtr<u16>, kind: LcType, to: GuestPtr<u16>, count: i32) -> i32 {
    let answer = || {
        if name.is_null() {
            return locale_info(None, Ok(Locale::EnUs), kind, to, count);
        }
        let name = Name::read(name).ok_or(Win32::INVALID_PARAMETER)?;
        locale_info(Some(&name), name.locale(), kind, to, count)
    };
    or(answer(), 0)
}

/// `BOOL SetLocaleInfoW(LCID Locale, LCTYPE LCType, LPCWSTR lpLCData)`
/// (Learn): the locale is ignored. LOCALE_SDATE, LOCALE_STIME and
/// LOCALE_ITIME change the short date and the time format they are parts of
/// (Learn's table of related constants; inferred for this direction). A
/// constant that cannot be set is `ERROR_INVALID_FLAGS`, a value it does not
/// allow `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn SetLocaleInfoW(_lcid: Lcid, kind: LcType, data: GuestPtr<u16>) -> u32 {
    boolean(set(LcType(kind.0 & !USE_CP_ACP), data))
}

fn set(item: LcType, data: GuestPtr<u16>) -> R<()> {
    given(data)?;
    if item == LcType::READING_LAYOUT {
        user::say_no_reading();
        return Err(Win32::CALL_NOT_IMPLEMENTED);
    }
    if let Some(name) = nls_user::value_name(item.0) {
        let value = Value::read(data).filter(|v| nls_user::valid(item.0, v)).ok_or(Win32::INVALID_PARAMETER)?;
        // A date has a day, a month, a year or an era (run B37 for "." and "-").
        let is_date = matches!(item, LcType::SHORT_DATE | LcType::LONG_DATE);
        if is_date && !value.iter().any(|&u| u8::try_from(u).is_ok_and(|b| b"dMyg".contains(&b))) {
            return Err(Win32::INVALID_PARAMETER);
        }
        return registry::set_user_text(user::INTERNATIONAL, name, &value);
    }
    let is_part = matches!(item, LcType::DATE_SEPARATOR | LcType::TIME_SEPARATOR | LcType::CLOCK);
    let whole = nls_user::part_of(item.0).filter(|_| is_part).ok_or(INVALID_FLAGS)?;
    let name = nls_user::value_name(whole).ok_or(INVALID_FLAGS)?;
    let part = Value::read(data);
    let old = text(Locale::EnUs, &User::of(Locale::EnUs, 0), LcType(whole)).ok_or(INVALID_FLAGS)?;
    let new = part.and_then(|part| Value::filled(|out| nls_user::with_part(item.0, &old, &part, out)));
    registry::set_user_text(user::INTERNATIONAL, name, &new.ok_or(Win32::INVALID_PARAMETER)?)
}
