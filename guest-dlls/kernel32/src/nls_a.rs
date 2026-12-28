//! kernel32's own forms of the locale functions (D1279): the ANSI ones that
//! kernelbase does not have (native run 49113584341) and
//! `GetDurationFormat`. Each calls the wide function, whose checks and data
//! it keeps. The text is in the locale's ANSI code page, 1252 for every
//! locale minwine has, or the process's with `LOCALE_USE_CP_ACP` (Learn;
//! D880).

use nt_types::abi::{CurrencyFmtW, NumberFmtW, SystemTime};
use nt_types::{Ptr, narrow, wide};

use crate::error::*;
use crate::imports;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::{ACP, Text, Units, ptr_of, touch_room, zeroed};
use crate::touch;

const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
const CAL_RETURN_NUMBER: u32 = 0x2000_0000;
const TIME_NOSECONDS: u32 = 2;

const CP_1252: u32 = 1252;

/// The code page of the text.
fn code_page(flags: u32) -> u32 {
    if flags & LOCALE_USE_CP_ACP != 0 { ACP } else { CP_1252 }
}

/// The wide text at `from` as ANSI with its terminator at `to`, which has room
/// for `cch` bytes: the bytes, or for `cch` 0 those needed.
fn narrowed(cp: u32, from: GuestPtr<u16>, to: GuestPtr<u8>, cch: i32) -> i32 {
    let to = if cch == 0 { GuestPtr::null() } else { to };
    imports::WideCharToMultiByte(cp, 0, from, -1, to, cch, GuestPtr::null(), GuestPtr::null())
}

/// The room of an answer, touched before anything is held.
fn room(to: GuestPtr<u8>, cch: i32) {
    touch_room(GuestSlice::new(to, usize::try_from(cch).unwrap_or(0)));
}

/// The body of a function that answers text: `answer` answers into a buffer
/// as Win32's do.
fn text(cp: u32, to: GuestPtr<u8>, cch: i32, answer: impl Fn(GuestPtr<u16>, i32) -> i32) -> R<i32> {
    if cch < 0 || (to.is_null() && cch > 0) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let some = |n: i32| if n > 0 { Ok(n) } else { Err(last()) };
    loop {
        let need = some(answer(GuestPtr::null(), 0))?;
        let mut units: Units = zeroed(need as usize)?;
        match some(answer(ptr::start_of_mut(&mut units), need)) {
            Ok(_) => return Ok(narrowed(cp, ptr::start_of(&units), to, cch)),
            // Another thread changed the locale's data since.
            Err(Win32::INSUFFICIENT_BUFFER) => {}
            Err(e) => return Err(e),
        }
    }
}

/// `CALINFO_ENUMPROCA`, `DATEFMT_ENUMPROCA` and `TIMEFMT_ENUMPROCA`.
pub type TextProc = extern "system" fn(GuestPtr<u8>) -> u32;
/// `CALINFO_ENUMPROCEXA` and `DATEFMT_ENUMPROCEXA`: the text and its calendar.
pub type CalendarProc = extern "system" fn(GuestPtr<u8>, u32) -> u32;

/// The caller's ANSI procedure, one of the two, and its code page, on the A
/// function's stack: its address is the wide enumeration's `lParam`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Caller {
    plain: FnPtr<TextProc>,
    with_calendar: FnPtr<CalendarProc>,
    cp: u32,
}

impl Caller {
    fn plain(callback: FnPtr<TextProc>, flags: u32) -> Caller {
        Caller { plain: callback, with_calendar: FnPtr::null(), cp: code_page(flags) }
    }

    fn with_calendar(callback: FnPtr<CalendarProc>, flags: u32) -> Caller {
        Caller { plain: FnPtr::null(), with_calendar: callback, cp: code_page(flags) }
    }

    /// The locale's name for an `Ex` function; ERROR_INVALID_PARAMETER without a
    /// procedure.
    fn locale(&self, lcid: u32) -> R<Locale> {
        if self.plain.is_null() && self.with_calendar.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        Locale::new(lcid)
    }

    /// One wide text for the ANSI procedure: whether to go on.
    fn pass_on(&self, text: GuestPtr<u16>, calendar: u32) -> u32 {
        // At most 80 units, of three bytes each in UTF-8.
        let mut a = [0u8; 256];
        let at = ptr::start_of_mut(&mut a);
        if narrowed(self.cp, text, at, 256) == 0 {
            return 0;
        }
        match (self.plain.get(), self.with_calendar.get()) {
            (Some(callback), _) => callback.call((at,)),
            (None, Some(callback)) => callback.call((at, calendar)),
            (None, None) => 0,
        }
    }
}

/// `CALINFO_ENUMPROCEXEX`, with the caller as its `lParam`.
pub type CalendarInfoEx = extern "system" fn(GuestPtr<u16>, u32, GuestPtr<u16>, GuestPtr<Caller>) -> u32;
/// `DATEFMT_ENUMPROCEXEX`.
pub type DateFormatEx = extern "system" fn(GuestPtr<u16>, u32, GuestPtr<Caller>) -> u32;
/// `TIMEFMT_ENUMPROCEX`.
pub type TimeFormatEx = extern "system" fn(GuestPtr<u16>, GuestPtr<Caller>) -> u32;

extern "system" fn calendar_info(
    text: GuestPtr<u16>,
    calendar: u32,
    _reserved: GuestPtr<u16>,
    caller: GuestPtr<Caller>,
) -> u32 {
    caller.read().pass_on(text, calendar)
}

extern "system" fn date_format(text: GuestPtr<u16>, calendar: u32, caller: GuestPtr<Caller>) -> u32 {
    caller.read().pass_on(text, calendar)
}

extern "system" fn time_format(text: GuestPtr<u16>, caller: GuestPtr<Caller>) -> u32 {
    caller.read().pass_on(text, 0)
}

/// `LOCALE_NAME_MAX_LENGTH`.
const LOCALE_NAME: usize = 85;

/// The name of a locale identifier, for the `Ex` functions.
struct Locale([u16; LOCALE_NAME]);

impl Locale {
    /// The error is of a locale that minwine lacks.
    fn new(lcid: u32) -> R<Locale> {
        let mut name = [0; LOCALE_NAME];
        done(imports::LCIDToLocaleName(lcid, ptr::start_of_mut(&mut name), LOCALE_NAME as i32, 0) as u32)?;
        Ok(Locale(name))
    }

    fn name(&self) -> GuestPtr<u16> {
        ptr::start_of(&self.0)
    }
}

/// The `BOOL` of an enumeration, whose function has set its error.
fn answered(r: R<u32>) -> u32 {
    or(r, 0)
}

fn calendars(mut caller: Caller, lcid: u32, calendar: u32, kind: u32) -> u32 {
    answered(caller.locale(lcid).map(|locale| {
        let (each, to) = (FnPtr::of(calendar_info as CalendarInfoEx), GuestPtr::of(&mut caller));
        imports::EnumCalendarInfoExEx(each, locale.name(), calendar, GuestPtr::null(), kind, to)
    }))
}

/// `BOOL EnumCalendarInfoA(CALINFO_ENUMPROCA, LCID, CALID, CALTYPE)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoA(callback: FnPtr<TextProc>, lcid: u32, calendar: u32, kind: u32) -> u32 {
    calendars(Caller::plain(callback, kind), lcid, calendar, kind)
}

/// `BOOL EnumCalendarInfoExA(CALINFO_ENUMPROCEXA, LCID, CALID, CALTYPE)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoExA(callback: FnPtr<CalendarProc>, lcid: u32, calendar: u32, kind: u32) -> u32 {
    calendars(Caller::with_calendar(callback, kind), lcid, calendar, kind)
}

fn dates(mut caller: Caller, lcid: u32, flags: u32) -> u32 {
    answered(caller.locale(lcid).map(|locale| {
        let each = FnPtr::of(date_format as DateFormatEx);
        imports::EnumDateFormatsExEx(each, locale.name(), flags, GuestPtr::of(&mut caller))
    }))
}

/// `BOOL EnumDateFormatsA(DATEFMT_ENUMPROCA, LCID, DWORD)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsA(callback: FnPtr<TextProc>, lcid: u32, flags: u32) -> u32 {
    dates(Caller::plain(callback, flags), lcid, flags)
}

/// `BOOL EnumDateFormatsExA(DATEFMT_ENUMPROCEXA, LCID, DWORD)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsExA(callback: FnPtr<CalendarProc>, lcid: u32, flags: u32) -> u32 {
    dates(Caller::with_calendar(callback, flags), lcid, flags)
}

/// `BOOL EnumTimeFormatsA(TIMEFMT_ENUMPROCA, LCID, DWORD)` (Learn, by which
/// `TIME_NOSECONDS` does not work with this form: `ERROR_INVALID_FLAGS`,
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EnumTimeFormatsA(callback: FnPtr<TextProc>, lcid: u32, flags: u32) -> u32 {
    if !callback.is_null() && flags & TIME_NOSECONDS != 0 {
        return boolean(Err(INVALID_FLAGS));
    }
    let mut caller = Caller::plain(callback, flags);
    answered(caller.locale(lcid).map(|locale| {
        let each = FnPtr::of(time_format as TimeFormatEx);
        imports::EnumTimeFormatsEx(each, locale.name(), flags, GuestPtr::of(&mut caller))
    }))
}

/// `int GetCalendarInfoA(LCID, CALID, CALTYPE, LPSTR lpCalData, int cchData,
/// LPDWORD lpValue)` (Learn): the number's size is 4, in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarInfoA(
    lcid: u32,
    calendar: u32,
    kind: u32,
    to: GuestPtr<u8>,
    cch: i32,
    value: GuestPtr<u32>,
) -> i32 {
    if kind & CAL_RETURN_NUMBER != 0 || !value.is_null() {
        // No text is written, and `to` is not used.
        return 2 * imports::GetCalendarInfoW(lcid, calendar, kind, to.cast(), cch, value);
    }
    room(to, cch);
    let info = |to, n| imports::GetCalendarInfoW(lcid, calendar, kind, to, n, GuestPtr::null());
    or(text(code_page(kind), to, cch, info), 0)
}

/// `BOOL SetCalendarInfoA(LCID, CALID, CALTYPE, LPCSTR lpCalData)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetCalendarInfoA(lcid: u32, calendar: u32, kind: u32, data: GuestPtr<u8>) -> u32 {
    let data = Text::in_page(code_page(kind), data);
    answered(data.map(|data| imports::SetCalendarInfoW(lcid, calendar, kind, ptr_of(&data))))
}

/// `BOOL SetLocaleInfoA(LCID Locale, LCTYPE LCType, LPCSTR lpLCData)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetLocaleInfoA(lcid: u32, kind: u32, data: GuestPtr<u8>) -> u32 {
    let data = Text::in_page(code_page(kind), data);
    answered(data.map(|data| imports::SetLocaleInfoW(lcid, kind, ptr_of(&data))))
}

/// `int GetGeoInfoA(GEOID Location, GEOTYPE GeoType, LPSTR lpGeoData, int
/// cchData, LANGID LangId)` (Learn). No locale names a code page here, so
/// it is 1252, minwine's one (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetGeoInfoA(location: i32, kind: u32, to: GuestPtr<u8>, cch: i32, language: u16) -> i32 {
    room(to, cch);
    or(text(CP_1252, to, cch, |to, n| imports::GetGeoInfoW(location, kind, to, n, language)), 0)
}

/// A text of a format, by its member.
fn member(at: Ptr) -> GuestPtr<u8> {
    GuestPtr::new(wide(at))
}

/// `int GetNumberFormatA(LCID, DWORD dwFlags, LPCSTR lpValue, const
/// NUMBERFMTA *lpFormat, LPSTR lpNumberStr, int cchNumber)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberFormatA(
    lcid: u32,
    flags: u32,
    value: GuestPtr<u8>,
    // NUMBERFMTA is NUMBERFMTW with ANSI strings.
    format: GuestPtr<NumberFmtW>,
    to: GuestPtr<u8>,
    cch: i32,
) -> i32 {
    let cp = code_page(flags);
    let mut own = (!format.is_null()).then(|| format.read());
    touch!(value);
    if let Some(f) = own {
        touch!(member(f.decimal_sep), member(f.thousand_sep));
    }
    room(to, cch);
    let mut convert = || {
        let value = Text::in_page(cp, value)?;
        let (mut texts, mut format) = ([None, None], GuestPtr::null());
        if let Some(f) = &mut own {
            texts = [Text::in_page(cp, member(f.decimal_sep))?, Text::in_page(cp, member(f.thousand_sep))?];
            [f.decimal_sep, f.thousand_sep] = texts.each_ref().map(|text| narrow(ptr_of(text).addr()));
            format = GuestPtr::of(f);
        }
        let n = text(cp, to, cch, |to, n| imports::GetNumberFormatW(lcid, flags, ptr_of(&value), format, to, n));
        drop(texts);
        n
    };
    or(convert(), 0)
}

/// `int GetCurrencyFormatA(LCID, DWORD dwFlags, LPCSTR lpValue, const
/// CURRENCYFMTA *lpFormat, LPSTR lpCurrencyStr, int cchCurrency)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrencyFormatA(
    lcid: u32,
    flags: u32,
    value: GuestPtr<u8>,
    // CURRENCYFMTA is CURRENCYFMTW with ANSI strings.
    format: GuestPtr<CurrencyFmtW>,
    to: GuestPtr<u8>,
    cch: i32,
) -> i32 {
    let cp = code_page(flags);
    let mut own = (!format.is_null()).then(|| format.read());
    touch!(value);
    if let Some(f) = own {
        touch!(member(f.decimal_sep), member(f.thousand_sep), member(f.currency_symbol));
    }
    room(to, cch);
    let mut convert = || {
        let value = Text::in_page(cp, value)?;
        let (mut texts, mut format) = ([None, None, None], GuestPtr::null());
        if let Some(f) = &mut own {
            texts = [
                Text::in_page(cp, member(f.decimal_sep))?,
                Text::in_page(cp, member(f.thousand_sep))?,
                Text::in_page(cp, member(f.currency_symbol))?,
            ];
            [f.decimal_sep, f.thousand_sep, f.currency_symbol] =
                texts.each_ref().map(|text| narrow(ptr_of(text).addr()));
            format = GuestPtr::of(f);
        }
        let n = text(cp, to, cch, |to, n| imports::GetCurrencyFormatW(lcid, flags, ptr_of(&value), format, to, n));
        drop(texts);
        n
    };
    or(convert(), 0)
}

/// `int GetDurationFormat(LCID Locale, DWORD dwFlags, const SYSTEMTIME
/// *lpDuration, ULONGLONG ullDuration, LPCWSTR lpFormat, LPWSTR
/// lpDurationStr, int cchDuration)` (Learn): `GetDurationFormatEx` for an
/// identifier.
#[unsafe(no_mangle)]
pub extern "system" fn GetDurationFormat(
    lcid: u32,
    flags: u32,
    time: GuestPtr<SystemTime>,
    total: u64,
    format: GuestPtr<u16>,
    to: GuestPtr<u16>,
    cch: i32,
) -> i32 {
    let locale = Locale::new(lcid);
    or(locale.map(|locale| imports::GetDurationFormatEx(locale.name(), flags, time, total, format, to, cch)), 0)
}
