//! kernel32's own forms of the locale functions (D1171): the ANSI ones that
//! kernelbase does not have (native run 49113584341) and
//! `GetDurationFormat`. Each calls the wide function, whose checks and data
//! it keeps. The text is in the locale's ANSI code page, 1252 for every
//! locale minwine has, or the process's with `LOCALE_USE_CP_ACP` (Learn;
//! D880).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::Ptr;
use nt_types::abi::{CurrencyFmtW, NumberFmtW};

use crate::imports::{self, HeapBlock};

const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_FLAGS: u32 = 1004;

const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
const CAL_RETURN_NUMBER: u32 = 0x2000_0000;
const TIME_NOSECONDS: u32 = 2;

const CP_ACP: u32 = 0;
const CP_1252: u32 = 1252;

/// 0 with an error.
fn fail(e: u32) -> u32 {
    imports::SetLastError(e);
    0
}

/// The code page of the text.
fn code_page(flags: u32) -> u32 {
    if flags & LOCALE_USE_CP_ACP != 0 { CP_ACP } else { CP_1252 }
}

/// A wide copy of the ANSI string at `s`; NULL stays NULL.
struct Wide(Option<HeapBlock>);

impl Wide {
    fn new(cp: u32, s: u64) -> Option<Wide> {
        if s == 0 {
            return Some(Wide(None));
        }
        let n = imports::MultiByteToWideChar(cp, 0, s, -1, 0, 0);
        let b = HeapBlock::new(2 * u64::try_from(n).ok()?)?;
        (imports::MultiByteToWideChar(cp, 0, s, -1, b.addr(), n) == n && n != 0).then_some(Wide(Some(b)))
    }

    fn addr(&self) -> u64 {
        self.0.as_ref().map_or(0, HeapBlock::addr)
    }
}

/// The wide string at `w` as ANSI with its terminator in `buf` of `cch`
/// bytes: the bytes, or for `cch` 0 those needed.
fn narrow(cp: u32, w: u64, buf: u64, cch: i32) -> i32 {
    imports::WideCharToMultiByte(cp, 0, w, -1, if cch == 0 { 0 } else { buf }, cch, 0, 0)
}

/// The body of a function that answers text: `wide` answers into a buffer
/// as Win32's do.
fn text(cp: u32, buf: u64, cch: i32, wide: impl Fn(u64, i32) -> i32) -> i32 {
    if cch < 0 || (buf == 0 && cch > 0) {
        return fail(ERROR_INVALID_PARAMETER) as i32;
    }
    let need = wide(0, 0);
    if need <= 0 {
        return 0;
    }
    let Some(w) = HeapBlock::new(2 * need as u64) else { return fail(ERROR_NOT_ENOUGH_MEMORY) as i32 };
    if wide(w.addr(), need) != need {
        return 0;
    }
    narrow(cp, w.addr(), buf, cch)
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// The caller's ANSI procedure and its code page, on the A function's
    /// stack: its address is the wide enumeration's `lParam`.
    #[repr(C)]
    struct Caller {
        callback: u64 = 0,
        cp: u32 = 8,
        with_calendar: u32 = 12,
    }
}

/// One wide text for the ANSI procedure: whether to go on.
fn pass_on(text: u64, calendar: u32, caller: u64) -> u32 {
    let caller = GuestPtr::<Caller>::new(caller);
    let callback = field!(caller, Caller.callback).read();
    let cp = field!(caller, Caller.cp).read();
    // At most 80 units, of three bytes each in UTF-8.
    let mut a = [0u8; 256];
    if narrow(cp, text, addr_of(&mut a), a.len() as i32) == 0 {
        return 0;
    }
    let r = if field!(caller, Caller.with_calendar).read() != 0 {
        ptr::call2(callback, addr_of(&mut a), u64::from(calendar))
    } else {
        ptr::call1(callback, addr_of(&mut a))
    };
    r as u32
}

/// `CALINFO_ENUMPROCEXEX`.
extern "system" fn calendar_thunk(text: Ptr, calendar: u32, _reserved: Ptr, caller: Ptr) -> u32 {
    pass_on(nt_types::wide(text), calendar, nt_types::wide(caller))
}

/// `DATEFMT_ENUMPROCEXEX`.
extern "system" fn date_thunk(text: Ptr, calendar: u32, caller: Ptr) -> u32 {
    pass_on(nt_types::wide(text), calendar, nt_types::wide(caller))
}

/// `TIMEFMT_ENUMPROCEX`.
extern "system" fn time_thunk(text: Ptr, caller: Ptr) -> u32 {
    pass_on(nt_types::wide(text), 0, nt_types::wide(caller))
}

/// The name of a locale identifier for the `Ex` functions, in `name`: its
/// address, or `None` with the last error for a locale minwine lacks.
fn locale(lcid: u32, name: &mut [u16; 85]) -> Option<u64> {
    let at = addr_of(name);
    (imports::LCIDToLocaleName(lcid, at, 85, 0) != 0).then_some(at)
}

fn calendars(callback: Ptr, lcid: u32, calendar: u32, cal_type: u32, with_calendar: bool) -> u32 {
    let callback = nt_types::wide(callback);
    if callback == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut name = [0; 85];
    let Some(name) = locale(lcid, &mut name) else { return 0 };
    let mut caller = Caller { callback, cp: code_page(cal_type), with_calendar: u32::from(with_calendar) };
    let thunk = calendar_thunk as extern "system" fn(Ptr, u32, Ptr, Ptr) -> u32;
    imports::EnumCalendarInfoExEx(thunk as usize as u64, name, calendar, 0, cal_type, addr_of(&mut caller))
}

/// `BOOL EnumCalendarInfoA(CALINFO_ENUMPROCA, LCID, CALID, CALTYPE)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoA(callback: Ptr, lcid: u32, calendar: u32, cal_type: u32) -> u32 {
    calendars(callback, lcid, calendar, cal_type, false)
}

/// `BOOL EnumCalendarInfoExA(CALINFO_ENUMPROCEXA, LCID, CALID, CALTYPE)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoExA(callback: Ptr, lcid: u32, calendar: u32, cal_type: u32) -> u32 {
    calendars(callback, lcid, calendar, cal_type, true)
}

fn dates(callback: Ptr, lcid: u32, flags: u32, with_calendar: bool) -> u32 {
    let callback = nt_types::wide(callback);
    if callback == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut name = [0; 85];
    let Some(name) = locale(lcid, &mut name) else { return 0 };
    let mut caller = Caller { callback, cp: code_page(flags), with_calendar: u32::from(with_calendar) };
    let thunk = date_thunk as extern "system" fn(Ptr, u32, Ptr) -> u32;
    imports::EnumDateFormatsExEx(thunk as usize as u64, name, flags, addr_of(&mut caller))
}

/// `BOOL EnumDateFormatsA(DATEFMT_ENUMPROCA, LCID, DWORD)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsA(callback: Ptr, lcid: u32, flags: u32) -> u32 {
    dates(callback, lcid, flags, false)
}

/// `BOOL EnumDateFormatsExA(DATEFMT_ENUMPROCEXA, LCID, DWORD)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDateFormatsExA(callback: Ptr, lcid: u32, flags: u32) -> u32 {
    dates(callback, lcid, flags, true)
}

/// `BOOL EnumTimeFormatsA(TIMEFMT_ENUMPROCA, LCID, DWORD)` (Learn, by which
/// `TIME_NOSECONDS` does not work with this form: `ERROR_INVALID_FLAGS`,
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EnumTimeFormatsA(callback: Ptr, lcid: u32, flags: u32) -> u32 {
    let callback = nt_types::wide(callback);
    if callback == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if flags & TIME_NOSECONDS != 0 {
        return fail(ERROR_INVALID_FLAGS);
    }
    let mut name = [0; 85];
    let Some(name) = locale(lcid, &mut name) else { return 0 };
    let mut caller = Caller { callback, cp: code_page(flags), with_calendar: 0 };
    let thunk = time_thunk as extern "system" fn(Ptr, Ptr) -> u32;
    imports::EnumTimeFormatsEx(thunk as usize as u64, name, flags, addr_of(&mut caller))
}

/// `int GetCalendarInfoA(LCID, CALID, CALTYPE, LPSTR lpCalData, int cchData,
/// LPDWORD lpValue)` (Learn): the number's size is 4, in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetCalendarInfoA(
    lcid: u32,
    calendar: u32,
    cal_type: u32,
    buf: Ptr,
    cch: i32,
    value: Ptr,
) -> i32 {
    let (buf, value) = (nt_types::wide(buf), nt_types::wide(value));
    if cal_type & CAL_RETURN_NUMBER != 0 || value != 0 {
        return 2 * imports::GetCalendarInfoW(lcid, calendar, cal_type, buf, cch, value);
    }
    text(code_page(cal_type), buf, cch, |b, n| imports::GetCalendarInfoW(lcid, calendar, cal_type, b, n, 0))
}

/// `BOOL SetCalendarInfoA(LCID, CALID, CALTYPE, LPCSTR lpCalData)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetCalendarInfoA(lcid: u32, calendar: u32, cal_type: u32, data: Ptr) -> u32 {
    let Some(data) = Wide::new(code_page(cal_type), nt_types::wide(data)) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    imports::SetCalendarInfoW(lcid, calendar, cal_type, data.addr())
}

/// `BOOL SetLocaleInfoA(LCID Locale, LCTYPE LCType, LPCSTR lpLCData)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetLocaleInfoA(lcid: u32, lctype: u32, data: Ptr) -> u32 {
    let Some(data) = Wide::new(code_page(lctype), nt_types::wide(data)) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    imports::SetLocaleInfoW(lcid, lctype, data.addr())
}

/// `int GetGeoInfoA(GEOID Location, GEOTYPE GeoType, LPSTR lpGeoData, int
/// cchData, LANGID LangId)` (Learn). No locale names a code page here, so
/// it is 1252, minwine's one (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetGeoInfoA(location: i32, kind: u32, buf: Ptr, cch: i32, langid: u16) -> i32 {
    text(CP_1252, nt_types::wide(buf), cch, |b, n| imports::GetGeoInfoW(location, kind, b, n, langid))
}

/// `int GetNumberFormatA(LCID, DWORD dwFlags, LPCSTR lpValue, const
/// NUMBERFMTA *lpFormat, LPSTR lpNumberStr, int cchNumber)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberFormatA(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let cp = code_page(flags);
    let fmt = nt_types::wide(fmt);
    let no_memory = || fail(ERROR_NOT_ENOUGH_MEMORY) as i32;
    let Some(value) = Wide::new(cp, nt_types::wide(value)) else { return no_memory() };
    if fmt == 0 {
        return text(cp, nt_types::wide(buf), cch, |b, n| {
            imports::GetNumberFormatW(lcid, flags, value.addr(), 0, b, n)
        });
    }
    // NUMBERFMTA is NUMBERFMTW with ANSI strings.
    let mut f = GuestPtr::<NumberFmtW>::new(fmt).read();
    let (Some(decimal), Some(thousand)) =
        (Wide::new(cp, nt_types::wide(f.decimal_sep)), Wide::new(cp, nt_types::wide(f.thousand_sep)))
    else {
        return no_memory();
    };
    f.decimal_sep = nt_types::narrow(decimal.addr());
    f.thousand_sep = nt_types::narrow(thousand.addr());
    let fmt = addr_of(&mut f);
    text(cp, nt_types::wide(buf), cch, |b, n| imports::GetNumberFormatW(lcid, flags, value.addr(), fmt, b, n))
}

/// `int GetCurrencyFormatA(LCID, DWORD dwFlags, LPCSTR lpValue, const
/// CURRENCYFMTA *lpFormat, LPSTR lpCurrencyStr, int cchCurrency)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrencyFormatA(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let cp = code_page(flags);
    let fmt = nt_types::wide(fmt);
    let no_memory = || fail(ERROR_NOT_ENOUGH_MEMORY) as i32;
    let Some(value) = Wide::new(cp, nt_types::wide(value)) else { return no_memory() };
    if fmt == 0 {
        return text(cp, nt_types::wide(buf), cch, |b, n| {
            imports::GetCurrencyFormatW(lcid, flags, value.addr(), 0, b, n)
        });
    }
    // CURRENCYFMTA is CURRENCYFMTW with ANSI strings.
    let mut f = GuestPtr::<CurrencyFmtW>::new(fmt).read();
    let (Some(decimal), Some(thousand), Some(symbol)) = (
        Wide::new(cp, nt_types::wide(f.decimal_sep)),
        Wide::new(cp, nt_types::wide(f.thousand_sep)),
        Wide::new(cp, nt_types::wide(f.currency_symbol)),
    ) else {
        return no_memory();
    };
    f.decimal_sep = nt_types::narrow(decimal.addr());
    f.thousand_sep = nt_types::narrow(thousand.addr());
    f.currency_symbol = nt_types::narrow(symbol.addr());
    let fmt = addr_of(&mut f);
    text(cp, nt_types::wide(buf), cch, |b, n| imports::GetCurrencyFormatW(lcid, flags, value.addr(), fmt, b, n))
}

/// `int GetDurationFormat(LCID Locale, DWORD dwFlags, const SYSTEMTIME
/// *lpDuration, ULONGLONG ullDuration, LPCWSTR lpFormat, LPWSTR
/// lpDurationStr, int cchDuration)` (Learn): `GetDurationFormatEx` for an
/// identifier.
#[unsafe(no_mangle)]
pub extern "system" fn GetDurationFormat(
    lcid: u32,
    flags: u32,
    time: Ptr,
    total: u64,
    fmt: Ptr,
    buf: Ptr,
    cch: i32,
) -> i32 {
    let mut name = [0; 85];
    let Some(name) = locale(lcid, &mut name) else { return 0 };
    imports::GetDurationFormatEx(
        name,
        flags,
        nt_types::wide(time),
        total,
        nt_types::wide(fmt),
        nt_types::wide(buf),
        cch,
    )
}
