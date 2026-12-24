//! Retained NLS/classification subset, with explicit unsupported inputs (D177).
use crate::base::{FALSE, TRUE, err, fail};
use crate::imports::HeapBlock;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{CurrencyFmtW, NumberFmtW, SystemTime};
use nt_types::{Ptr, SPtr};

#[unsafe(no_mangle)]
pub extern "system" fn IsDBCSLeadByteEx(cp: u32, byte: u8) -> u32 {
    match crt::classification::dbcs_lead_byte(cp, byte) {
        Some(lead) => u32::from(lead),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL IsDBCSLeadByte(BYTE TestChar)` (D738): `IsDBCSLeadByteEx` for
/// `CP_ACP` (Learn: "the system default Windows ANSI code page"). The ANSI
/// pages minwine has are single-byte (or UTF-8), so it is FALSE for every
/// byte, with the last error unchanged.
#[unsafe(no_mangle)]
pub extern "system" fn IsDBCSLeadByte(byte: u8) -> u32 {
    IsDBCSLeadByteEx(0, byte)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeW(kind: u32, src: Ptr, count: i32, out: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let out = nt_types::wide(out);
    if src == 0 || out == 0 || src == out {
        return fail(err::INVALID_PARAMETER);
    }
    match kind {
        1 => {}
        2 | 4 if count != 0 => {
            let n = if count < 0 { ptr::wcslen(src) + 1 } else { count as usize };
            for i in 0..n {
                let unit = GuestPtr::<u16>::new(src).add(i).read();
                let mask =
                    if kind == 2 { crt::classification::ctype2(unit) } else { crt::classification::ctype3(unit) };
                GuestPtr::<u16>::new(out).add(i).write(mask);
            }
            return TRUE;
        }
        // Preserve the pre-D206 zero-count error for these kinds.
        2 | 4 => return fail(err::CALL_NOT_IMPLEMENTED),
        _ => return fail(err::INVALID_FLAGS),
    }
    if count == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let n = if count < 0 { ptr::wcslen(src) + 1 } else { count as usize };
    // Validate the declared table coverage before mutating the output.
    for i in 0..n {
        if crt::classification::ctype1(GuestPtr::<u16>::new(src).add(i).read()).is_none() {
            return fail(err::CALL_NOT_IMPLEMENTED);
        }
    }
    for i in 0..n {
        let mask = crt::classification::ctype1(GuestPtr::<u16>::new(src).add(i).read()).unwrap_or(0);
        GuestPtr::<u16>::new(out).add(i).write(mask);
    }
    TRUE
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemLocalesW(callback: Ptr, flags: u32) -> u32 {
    let callback = nt_types::wide(callback);
    if callback == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if flags & !7 != 0 || flags & 3 == 3 {
        return fail(err::INVALID_FLAGS);
    }
    // ALTERNATE_SORTS alone requests only alternate sorts; none retained.
    if flags != 4 {
        let mut lcid = [48u16, 48, 48, 48, 48, 52, 48, 57, 0];
        ptr::call1(callback, lcid.as_mut_ptr() as u64);
    }
    TRUE
}

// ------------------------------------------------------------ D178: case mapping

/// The locales D107 retains, as LCIDs: neutral, user and system default,
/// English (United States) and the invariant locale.
fn known_lcid(lcid: u32) -> bool {
    matches!(lcid, 0 | 0x400 | 0x800 | 0x409 | 0x7f)
}

/// The same locales by name: NULL (user default), "" (invariant), "en-US"
/// and `LOCALE_NAME_SYSTEM_DEFAULT`.
fn known_name(name: u64) -> bool {
    if name == 0 {
        return true;
    }
    let n = ptr::wcslen(name);
    let eq = |s: &str| {
        n == s.len() && s.bytes().enumerate().all(|(i, b)| GuestPtr::<u16>::new(name).add(i).read() == u16::from(b))
    };
    n == 0 || eq("en-US") || eq("!x-sys-default-locale")
}

const LCMAP_LOWERCASE: u32 = 0x100;
const LCMAP_UPPERCASE: u32 = 0x200;
const LCMAP_LINGUISTIC_CASING: u32 = 0x0100_0000;
/// Every flag `LCMapStringEx` documents (mapping, sort key and NORM_*).
const LCMAP_KNOWN: u32 = 0x0100_0000
    | 0x0000_0100
    | 0x0000_0200
    | 0x0000_0300
    | 0x0000_0400
    | 0x0000_0800
    | 0x0004_0000
    | 0x0010_0000
    | 0x0020_0000
    | 0x0040_0000
    | 0x0080_0000
    | 0x0200_0000
    | 0x0400_0000
    | 0x2000_0000
    | 0x0000_0001
    | 0x0000_0002
    | 0x0000_0004
    | 0x0000_0008
    | 0x0000_0010
    | 0x0000_0020
    | 0x0001_0000
    | 0x0002_0000
    | 0x0000_1000
    | 0x0800_0000;

/// The retained mapping: `LCMAP_LOWERCASE` or `LCMAP_UPPERCASE`, optionally
/// with `LCMAP_LINGUISTIC_CASING`, over the declared table's simple case
/// mappings (D177, D178). Other documented flags fail with
/// `ERROR_CALL_NOT_IMPLEMENTED`; unknown or conflicting ones with
/// `ERROR_INVALID_FLAGS`.
fn map_string(flags: u32, src: u64, count: i32, dst: u64, cap: i32) -> i32 {
    let case = flags & (LCMAP_LOWERCASE | LCMAP_UPPERCASE);
    if flags & !LCMAP_KNOWN != 0 || case == 0 && flags & !LCMAP_LINGUISTIC_CASING == 0 {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    // LCMAP_TITLECASE is both bits; sort keys, widths, kana, Chinese and
    // the NORM_* flags are documented but not retained.
    if case == LCMAP_LOWERCASE | LCMAP_UPPERCASE || flags & !(case | LCMAP_LINGUISTIC_CASING) != 0 {
        fail(err::CALL_NOT_IMPLEMENTED);
        return 0;
    }
    if src == 0 || count == 0 || cap < 0 || (cap > 0 && dst == 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let n = if count < 0 { ptr::wcslen(src) + 1 } else { count as usize };
    let upper = flags & LCMAP_UPPERCASE != 0;
    for i in 0..n {
        if crt::classification::map_case(GuestPtr::<u16>::new(src).add(i).read(), upper).is_none() {
            fail(err::CALL_NOT_IMPLEMENTED);
            return 0;
        }
    }
    if cap == 0 {
        return n as i32;
    }
    if (cap as usize) < n {
        fail(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    for i in 0..n {
        let u = GuestPtr::<u16>::new(src).add(i).read();
        GuestPtr::<u16>::new(dst).add(i).write(crt::classification::map_case(u, upper).unwrap_or(u));
    }
    n as i32
}

/// `int LCMapStringW(LCID Locale, DWORD dwMapFlags, LPCWSTR lpSrcStr, int
/// cchSrc, LPWSTR lpDestStr, int cchDest)`: case mapping only (D178).
#[unsafe(no_mangle)]
pub extern "system" fn LCMapStringW(lcid: u32, flags: u32, src: Ptr, count: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if !known_lcid(lcid) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    map_string(flags, src, count, dst, cap)
}

/// `int LCMapStringEx(LPCWSTR lpLocaleName, DWORD dwMapFlags, LPCWSTR
/// lpSrcStr, int cchSrc, LPWSTR lpDestStr, int cchDest, LPNLSVERSIONINFO
/// lpVersionInformation, LPVOID lpReserved, LPARAM sortHandle)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LCMapStringEx(
    name: Ptr,
    flags: u32,
    src: Ptr,
    count: i32,
    dst: Ptr,
    cap: i32,
    version: Ptr,
    reserved: Ptr,
    handle: SPtr,
) -> i32 {
    let name = nt_types::wide(name);
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let version = nt_types::wide(version);
    let reserved = nt_types::wide(reserved);
    let handle = nt_types::wide_s(handle);
    if !known_name(name) || version != 0 || reserved != 0 || handle != 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    map_string(flags, src, count, dst, cap)
}

// ------------------------------------------------------------ D182: corpus-required NLS

const CSTR_LESS_THAN: i32 = 1;
const CSTR_EQUAL: i32 = 2;
const CSTR_GREATER_THAN: i32 = 3;

/// `int CompareStringOrdinal(LPCWCH s1, int n1, LPCWCH s2, int n2, BOOL ignore_case)`:
/// code-unit order; a negative count stops at the terminator (as the
/// oracle; Learn names -1). With `ignore_case`
/// both sides are upper-cased first with D178's table; a unit outside it
/// fails with `ERROR_CALL_NOT_IMPLEMENTED` (the table is a subset).
#[unsafe(no_mangle)]
pub extern "system" fn CompareStringOrdinal(s1: Ptr, n1: i32, s2: Ptr, n2: i32, ignore_case: u32) -> i32 {
    let s1 = nt_types::wide(s1);
    let s2 = nt_types::wide(s2);
    if s1 == 0 || s2 == 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let len = |s: u64, n: i32| if n < 0 { ptr::wcslen(s) } else { n as usize };
    let (l1, l2) = (len(s1, n1), len(s2, n2));
    let unit = |s: u64, i: usize| -> Option<u16> {
        let u = GuestPtr::<u16>::new(s).add(i).read();
        if ignore_case != 0 { crt::classification::map_case(u, true) } else { Some(u) }
    };
    for i in 0..l1.min(l2) {
        let (Some(a), Some(b)) = (unit(s1, i), unit(s2, i)) else {
            fail(err::CALL_NOT_IMPLEMENTED);
            return 0;
        };
        if a != b {
            return if a < b { CSTR_LESS_THAN } else { CSTR_GREATER_THAN };
        }
    }
    match l1.cmp(&l2) {
        core::cmp::Ordering::Less => CSTR_LESS_THAN,
        core::cmp::Ordering::Equal => CSTR_EQUAL,
        core::cmp::Ordering::Greater => CSTR_GREATER_THAN,
    }
}

/// `LCID GetUserDefaultLCID(void)`: D107/D177's only locale, English
/// (United States).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultLCID() -> u32 {
    0x409
}

/// `LANGID GetUserDefaultLangID()`: the user locale's language.
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultLangID() -> u16 {
    GetUserDefaultLCID() as u16
}

/// `LANGID GetSystemDefaultLangID()`: the system locale's language, the
/// same.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultLangID() -> u16 {
    GetUserDefaultLCID() as u16
}

/// The locale item (`LCTYPE`) that holds the Gregorian calendar's `CALTYPE`
/// (Learn, "Calendar Type Information"): its date formats and names.
fn calendar_item(cal_type: u32) -> Option<u32> {
    Some(match cal_type {
        CAL_SSHORTDATE => 0x1f,
        CAL_SLONGDATE => 0x20,
        // CAL_SDAYNAME1 to 7, CAL_SABBREVDAYNAME1 to 7.
        0x07..=0x0d => 0x2a + cal_type - 0x07,
        0x0e..=0x14 => 0x31 + cal_type - 0x0e,
        // CAL_SMONTHNAME1 to 12, CAL_SABBREVMONTHNAME1 to 12.
        0x15..=0x20 => 0x38 + cal_type - 0x15,
        0x22..=0x2d => 0x44 + cal_type - 0x22,
        CAL_SYEARMONTH => 0x1006,
        _ => return None,
    })
}

const CAL_ICALINTVALUE: u32 = 0x01;
const CAL_SCALNAME: u32 = 0x02;
const CAL_SERASTRING: u32 = 0x04;
const CAL_SSHORTDATE: u32 = 0x05;
const CAL_SLONGDATE: u32 = 0x06;
const CAL_SYEARMONTH: u32 = 0x2f;
/// `CAL_GREGORIAN`, English (United States)'s only calendar, and
/// `ENUM_ALL_CALENDARS`.
const CAL_GREGORIAN: u32 = 1;
const ENUM_ALL_CALENDARS: u32 = u32::MAX;
/// `CAL_NOUSEROVERRIDE`, `CAL_USE_CP_ACP`: nothing here has either.
const CAL_FLAGS: u32 = 0xc000_0000;

/// `EnumCalendarInfoW` and `ExW` (D1136): one call of `callback` with the
/// Gregorian calendar's text for `cal_type`. A calendar the locale does not
/// have is ERROR_INVALID_PARAMETER, a type not kept here
/// ERROR_INVALID_FLAGS, as an unknown one.
fn enum_calendar(callback: u64, lcid: u32, calendar: u32, cal_type: u32, with_id: bool) -> u32 {
    if callback == 0 || !matches!(which_lcid(lcid), Which::EnUs) {
        return fail(err::INVALID_PARAMETER);
    }
    if calendar != ENUM_ALL_CALENDARS && calendar != CAL_GREGORIAN {
        return fail(err::INVALID_PARAMETER);
    }
    let mut text = [0u16; 80];
    let cal_type = cal_type & !CAL_FLAGS;
    let fixed = match cal_type {
        CAL_ICALINTVALUE => "1",
        CAL_SCALNAME => "Gregorian Calendar",
        CAL_SERASTRING => "A.D.",
        _ => {
            let Some(item) = calendar_item(cal_type) else { return fail(err::INVALID_FLAGS) };
            let (at, cap) = (text.as_mut_ptr() as u64, text.len() as i32);
            if locale_info(which_lcid(lcid), item, at, cap, 2) == 0 {
                return 0;
            }
            ""
        }
    };
    for (to, c) in text.iter_mut().zip(fixed.encode_utf16()) {
        *to = c;
    }
    let text = text.as_mut_ptr() as u64;
    if with_id {
        ptr::call2(callback, text, u64::from(CAL_GREGORIAN));
    } else {
        ptr::call1(callback, text);
    }
    TRUE
}

/// `BOOL EnumCalendarInfoW(CALINFO_ENUMPROCW, LCID, CALID, CALTYPE)`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoW(callback: Ptr, lcid: u32, calendar: u32, cal_type: u32) -> u32 {
    enum_calendar(nt_types::wide(callback), lcid, calendar, cal_type, false)
}

/// `BOOL EnumCalendarInfoExW(CALINFO_ENUMPROCEXW, LCID, CALID, CALTYPE)`:
/// the callback gets the calendar's number too.
#[unsafe(no_mangle)]
pub extern "system" fn EnumCalendarInfoExW(callback: Ptr, lcid: u32, calendar: u32, cal_type: u32) -> u32 {
    enum_calendar(nt_types::wide(callback), lcid, calendar, cal_type, true)
}

/// `BOOL IsValidLocale(LCID locale, DWORD flags)`: `LCID_INSTALLED` (1) or
/// `LCID_SUPPORTED` (2); only English (United States) is installed and
/// supported here. Other flags fail with `ERROR_INVALID_FLAGS`
/// (unverified choice).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidLocale(lcid: u32, flags: u32) -> u32 {
    if !matches!(flags, 1 | 2) {
        return fail(err::INVALID_FLAGS);
    }
    if lcid == 0x409 { TRUE } else { FALSE }
}

/// `LCID GetThreadLocale(void)` (D862): the TEB's `CurrentLocale`, which
/// the host sets to the user's default LCID for each new thread
/// (`Teb::DEFAULT_LOCALE`; focus probe run r3 `thread-locale 0x409`).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadLocale() -> u32 {
    use nt_types::abi::Teb;
    field!(ptr::this_teb(), Teb.current_locale).read()
}

/// `BOOL SetThreadLocale(LCID Locale)` (D862): `LOCALE_USER_DEFAULT` and
/// `LOCALE_SYSTEM_DEFAULT` are stored as the LCID they stand for (inferred),
/// English (United States) and `LOCALE_INVARIANT` (Learn lists it) as
/// given. Any other locale is FALSE with `ERROR_INVALID_PARAMETER` (the
/// code inferred): minwine has no other locale (D107), where Windows takes
/// any installed one.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadLocale(lcid: u32) -> u32 {
    use nt_types::abi::Teb;
    let stored = match lcid {
        0x400 | 0x800 | 0x409 => GetUserDefaultLCID(),
        LOCALE_INVARIANT => LOCALE_INVARIANT,
        _ => return fail(err::INVALID_PARAMETER),
    };
    field!(ptr::this_teb(), Teb.current_locale).write(stored);
    TRUE
}

// ------------------------------------------------------------ D183: locale basics

use crt::nls::{self, Info};

const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;
const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
const LOCALE_RETURN_NUMBER: u32 = 0x2000_0000;
const LOCALE_RETURN_GENITIVE_NAMES: u32 = 0x1000_0000;
const LOCALE_INVARIANT: u32 = 0x7f;

/// How a locale argument resolves (D183): English (United States), the
/// invariant locale (whose different data is not retained), or neither.
pub(crate) enum Which {
    EnUs,
    Invariant,
    Other,
}

pub(crate) fn which_lcid(lcid: u32) -> Which {
    match lcid {
        0 | 0x400 | 0x800 | 0x409 => Which::EnUs,
        LOCALE_INVARIANT => Which::Invariant,
        _ => Which::Other,
    }
}

/// NULL (user default), `LOCALE_NAME_SYSTEM_DEFAULT`, "en-US" (ASCII
/// case-insensitive) or "" (invariant).
fn which_name(name: u64) -> Which {
    if name == 0 {
        return Which::EnUs;
    }
    let n = ptr::wcslen(name);
    let eq = |s: &str| {
        n == s.len()
            && s.bytes().enumerate().all(|(i, b)| {
                let u = GuestPtr::<u16>::new(name).add(i).read();
                u < 128 && (u as u8).eq_ignore_ascii_case(&b)
            })
    };
    if n == 0 {
        Which::Invariant
    } else if eq("en-US") || eq("!x-sys-default-locale") {
        Which::EnUs
    } else {
        Which::Other
    }
}

/// Whether the wide string `name` is `s`, ASCII case-insensitively.
fn name_is(name: u64, s: &str) -> bool {
    ptr::wcslen(name) == s.len()
        && s.bytes().enumerate().all(|(i, b)| {
            let u = GuestPtr::<u16>::new(name).add(i).read();
            u < 128 && (u as u8).eq_ignore_ascii_case(&b)
        })
}

/// A locale name of the formatting and comparing Ex functions (D838):
/// [`which_name`]'s, plus the neutral "en" and "en_US", which run
/// 48995863837 formats as English (United States). Windows also formats
/// any other name (a real locale's data, or the invariant-like data of an
/// unknown one such as "xx-YY"); minwine has no data for those and fails
/// them with `ERROR_INVALID_PARAMETER` (D107).
pub(crate) fn which_ex_name(name: u64) -> Which {
    match which_name(name) {
        Which::Other if name_is(name, "en") || name_is(name, "en_US") => Which::EnUs,
        w => w,
    }
}

// ------------------------------------------------------------ D780: locale names

/// English (United States)'s name, the only locale's (D107).
const EN_US: &str = "en-US";

/// `name` and its terminator into `buf` of `cch` units: the units with the
/// terminator; with `cch` 0 the units needed (`query`); too small is
/// `small` (`ERROR_INSUFFICIENT_BUFFER` per Learn, or what Windows answers).
fn put_name(name: &str, buf: u64, cch: i32, query: bool, small: u32) -> i32 {
    let need = name.len() as i32 + 1;
    if query && cch == 0 {
        return need;
    }
    if cch < need || buf == 0 {
        fail(if cch < 0 || buf == 0 { err::INVALID_PARAMETER } else { small });
        return 0;
    }
    let out = GuestPtr::<u16>::new(buf);
    for (i, b) in name.bytes().enumerate() {
        out.add(i).write(u16::from(b));
    }
    out.add(name.len()).write(0);
    need
}

/// `ERROR_CANNOT_COPY`: what Windows' `GetUserDefaultLocaleName` answers
/// for a buffer too small (native run 48553838401, D784), not Learn's
/// `ERROR_INSUFFICIENT_BUFFER`.
const ERROR_CANNOT_COPY: u32 = 266;

/// `int GetUserDefaultLocaleName(LPWSTR lpLocaleName, int cchLocaleName)`
/// (M10, D780): "en-US", the locale `GetUserDefaultLCID` names; a buffer
/// too small is `ERROR_CANNOT_COPY` (observed, D784).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultLocaleName(buf: Ptr, cch: i32) -> i32 {
    let buf = nt_types::wide(buf);
    put_name(EN_US, buf, cch, false, ERROR_CANNOT_COPY)
}

/// `int GetSystemDefaultLocaleName(LPWSTR lpLocaleName, int cchLocaleName)`
/// (D780): "en-US", as the user's; a buffer too small is
/// `ERROR_INSUFFICIENT_BUFFER`, unlike the user's (native run 48571346960,
/// D786).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultLocaleName(buf: Ptr, cch: i32) -> i32 {
    let buf = nt_types::wide(buf);
    put_name(EN_US, buf, cch, false, err::INSUFFICIENT_BUFFER)
}

/// `LCID LocaleNameToLCID(LPCWSTR lpName, DWORD dwFlags)` (D780): NULL,
/// `LOCALE_NAME_SYSTEM_DEFAULT` and "en-US" are 0x409, "" (invariant) is
/// `LOCALE_INVARIANT`; any other name is 0 with `ERROR_INVALID_PARAMETER`,
/// as minwine has no other locale (D107; Windows knows every name it
/// ships). The flags change nothing (Learn's only one,
/// `LOCALE_ALLOW_NEUTRAL_NAMES`, matters for neutral names).
#[unsafe(no_mangle)]
pub extern "system" fn LocaleNameToLCID(name: Ptr, _flags: u32) -> u32 {
    let name = nt_types::wide(name);
    match which_name(name) {
        Which::EnUs => 0x409,
        Which::Invariant => LOCALE_INVARIANT,
        Which::Other => fail(err::INVALID_PARAMETER),
    }
}

/// `int LCIDToLocaleName(LCID Locale, LPWSTR lpName, int cchName, DWORD
/// dwFlags)` (D780): English (United States) and the defaults that are it
/// are "en-US", `LOCALE_INVARIANT` is ""; `cchName` 0 asks the size
/// (Learn). Any other LCID is 0 with `ERROR_INVALID_PARAMETER` (D107).
#[unsafe(no_mangle)]
pub extern "system" fn LCIDToLocaleName(lcid: u32, buf: Ptr, cch: i32, _flags: u32) -> i32 {
    let buf = nt_types::wide(buf);
    match which_lcid(lcid) {
        Which::EnUs => put_name(EN_US, buf, cch, true, err::INSUFFICIENT_BUFFER),
        Which::Invariant => put_name("", buf, cch, true, err::INSUFFICIENT_BUFFER),
        Which::Other => {
            fail(err::INVALID_PARAMETER);
            0
        }
    }
}

/// `BOOL IsValidLocaleName(LPCWSTR lpLocaleName)` (D780): TRUE for "en-US"
/// (and `LOCALE_NAME_SYSTEM_DEFAULT`) and "" (invariant), FALSE for NULL
/// and any other name (D107; inferred for NULL).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidLocaleName(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    if name == 0 {
        return FALSE;
    }
    match which_name(name) {
        Which::EnUs | Which::Invariant => TRUE,
        Which::Other => FALSE,
    }
}

/// The shared body of `GetLocaleInfo*`: `unit` is 2 for W/Ex, 1 for A.
fn locale_info(which: Which, lctype: u32, buf: u64, cch: i32, unit: u64) -> i32 {
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    match which {
        Which::EnUs => {}
        Which::Invariant => {
            fail(err::CALL_NOT_IMPLEMENTED);
            return 0;
        }
        Which::Other => {
            fail(err::INVALID_PARAMETER);
            return 0;
        }
    }
    let flags = lctype & 0xf800_0000;
    let base = lctype & !0xf800_0000;
    let (text, number) = match nls::info(base) {
        Info::Value(t, n) => (t, n),
        Info::Unretained => {
            fail(err::CALL_NOT_IMPLEMENTED);
            return 0;
        }
        Info::Invalid => {
            fail(err::INVALID_FLAGS);
            return 0;
        }
    };
    let name = matches!(base, 0x2a..=0x4f | 0x100e | 0x100f);
    if flags & LOCALE_RETURN_GENITIVE_NAMES != 0 && !name {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    // LOCALE_NOUSEROVERRIDE, LOCALE_USE_CP_ACP and LOCALE_ALLOW_NEUTRAL_NAMES
    // change nothing here: no user overrides, ASCII data, one locale.
    if flags & LOCALE_RETURN_NUMBER != 0 {
        let Some(v) = number else {
            fail(err::INVALID_FLAGS);
            return 0;
        };
        // A DWORD: 2 wide characters or 4 bytes (Learn).
        let need = (4 / unit) as i32;
        if cch == 0 {
            return need;
        }
        if cch < need {
            fail(err::INSUFFICIENT_BUFFER);
            return 0;
        }
        ptr::write_u32(buf, v);
        return need;
    }
    let need = text.len() as i32 + 1;
    if cch == 0 {
        return need;
    }
    if cch < need {
        fail(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    // The retained data is ASCII: the same in every code page.
    for (i, b) in text.bytes().chain(core::iter::once(0)).enumerate() {
        if unit == 2 {
            GuestPtr::<u16>::new(buf).add(i).write(u16::from(b));
        } else {
            GuestPtr::<u8>::new(buf).add(i).write(b);
        }
    }
    need
}

/// `int GetLocaleInfoW(LCID Locale, LCTYPE LCType, LPWSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoW(lcid: u32, lctype: u32, buf: Ptr, cch: i32) -> i32 {
    let buf = nt_types::wide(buf);
    locale_info(which_lcid(lcid), lctype, buf, cch, 2)
}

/// `int GetLocaleInfoA(LCID Locale, LCTYPE LCType, LPSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoA(lcid: u32, lctype: u32, buf: Ptr, cch: i32) -> i32 {
    let buf = nt_types::wide(buf);
    locale_info(which_lcid(lcid), lctype, buf, cch, 1)
}

/// `int GetLocaleInfoEx(LPCWSTR lpLocaleName, LCTYPE LCType, LPWSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoEx(name: Ptr, lctype: u32, buf: Ptr, cch: i32) -> i32 {
    let name = nt_types::wide(name);
    let buf = nt_types::wide(buf);
    locale_info(which_name(name), lctype, buf, cch, 2)
}

/// Measure, then write, the units `emit` produces, with the buffer rules
/// of GetDateFormat/GetTimeFormat (Learn): size 0 returns the length with
/// the terminator, too small is `ERROR_INSUFFICIENT_BUFFER`.
fn emit_into(buf: u64, cch: i32, emit: impl Fn(&mut dyn FnMut(u16))) -> i32 {
    let mut n = 0usize;
    emit(&mut |_| n += 1);
    let need = n as i32 + 1;
    if cch == 0 {
        return need;
    }
    if cch < need {
        fail(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    let out = GuestPtr::<u16>::new(buf);
    let mut k = 0;
    emit(&mut |c| {
        out.add(k).write(c);
        k += 1;
    });
    out.add(k).write(0);
    need
}

/// A SYSTEMTIME: the caller's, or the current local time.
fn system_time(st: u64) -> SystemTime {
    if st == 0 {
        let mut t = SystemTime::default();
        crate::time::GetLocalTime(nt_types::narrow(ptr::addr_of(&mut t)));
        t
    } else {
        GuestPtr::<SystemTime>::new(st).read()
    }
}

/// A picture: the caller's wide string or one of ours.
fn picture(fmt: u64, default: &'static str) -> impl Fn(usize) -> u16 {
    move |i| {
        if fmt != 0 {
            GuestPtr::<u16>::new(fmt).add(i).read()
        } else {
            default.as_bytes().get(i).map_or(0, |&b| u16::from(b))
        }
    }
}

const DATE_SHORTDATE: u32 = 0x1;
const DATE_LONGDATE: u32 = 0x2;
const DATE_USE_ALT_CALENDAR: u32 = 0x4;
const DATE_YEARMONTH: u32 = 0x8;
const DATE_LTRREADING: u32 = 0x10;
const DATE_RTLREADING: u32 = 0x20;
const DATE_AUTOLAYOUT: u32 = 0x40;
const DATE_MONTHDAY: u32 = 0x80;

/// The shared body of `GetDateFormatW`/`GetDateFormatEx`: English (United
/// States) or the invariant locale's pictures (D838: run 48995863837
/// observed the invariant ones); another locale `ERROR_INVALID_PARAMETER`.
fn date_format(which: Which, flags: u32, st: u64, fmt: u64, buf: u64, cch: i32) -> i32 {
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    if matches!(which, Which::Other) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let known = DATE_SHORTDATE
        | DATE_LONGDATE
        | DATE_USE_ALT_CALENDAR
        | DATE_YEARMONTH
        | DATE_LTRREADING
        | DATE_RTLREADING
        | DATE_AUTOLAYOUT
        | DATE_MONTHDAY
        | LOCALE_NOUSEROVERRIDE
        | LOCALE_USE_CP_ACP;
    let kind = flags & (DATE_SHORTDATE | DATE_LONGDATE | DATE_YEARMONTH | DATE_MONTHDAY);
    let reading = flags & (DATE_LTRREADING | DATE_RTLREADING | DATE_AUTOLAYOUT);
    // Learn: the format flags only without a picture, one at a time, and
    // one reading layout.
    if flags & !known != 0
        // DATE_MONTHDAY: native W (D187) and Ex (run 48995863837, en-US and
        // the invariant locale) reject it.
        || kind == DATE_MONTHDAY
        || kind.count_ones() > 1
        || reading.count_ones() > 1
        || (fmt != 0 && flags & !(LOCALE_USE_CP_ACP | DATE_USE_ALT_CALENDAR) != 0)
    {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    // No reading marks are retained; neither locale has an alternate
    // calendar, so DATE_USE_ALT_CALENDAR formats normally (run 48995863837).
    if reading != 0 {
        fail(err::CALL_NOT_IMPLEMENTED);
        return 0;
    }
    let t = system_time(st);
    let Some(d) = nls::date(t.year, t.month, t.day) else {
        fail(err::INVALID_PARAMETER);
        return 0;
    };
    let invariant = matches!(which, Which::Invariant);
    let default = match (kind, invariant) {
        (DATE_LONGDATE, false) => nls::LONG_DATE,
        (DATE_LONGDATE, true) => nls::INVARIANT_LONG_DATE,
        (DATE_YEARMONTH, false) => nls::YEAR_MONTH,
        (DATE_YEARMONTH, true) => nls::INVARIANT_YEAR_MONTH,
        (_, false) => nls::SHORT_DATE,
        (_, true) => nls::INVARIANT_SHORT_DATE,
    };
    let pic = picture(fmt, default);
    emit_into(buf, cch, |out| nls::format_date(&pic, &d, &mut |c| out(c)))
}

/// `int GetDateFormatW(LCID Locale, DWORD dwFlags, const SYSTEMTIME *lpDate,
/// LPCWSTR lpFormat, LPWSTR lpDateStr, int cchDate)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDateFormatW(lcid: u32, flags: u32, st: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let st = nt_types::wide(st);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    date_format(which_lcid(lcid), flags, st, fmt, buf, cch)
}

/// `int GetDateFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, const
/// SYSTEMTIME *lpDate, LPCWSTR lpFormat, LPWSTR lpDateStr, int cchDate,
/// LPCWSTR lpCalendar)` (D838): `lpCalendar` must be NULL (run
/// 48995863837: "1" and "" are `ERROR_INVALID_PARAMETER`).
#[unsafe(no_mangle)]
pub extern "system" fn GetDateFormatEx(
    name: Ptr,
    flags: u32,
    st: Ptr,
    fmt: Ptr,
    buf: Ptr,
    cch: i32,
    calendar: Ptr,
) -> i32 {
    let name = nt_types::wide(name);
    let st = nt_types::wide(st);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    let calendar = nt_types::wide(calendar);
    if calendar != 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    date_format(which_ex_name(name), flags, st, fmt, buf, cch)
}

/// The shared body of `GetTimeFormatW`/`GetTimeFormatEx` (the invariant
/// locale's "HH:mm:ss" from run 48995863837, D838).
fn time_format(which: Which, flags: u32, st: u64, fmt: u64, buf: u64, cch: i32) -> i32 {
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    if matches!(which, Which::Other) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let known = nls::TIME_NOMINUTESORSECONDS
        | nls::TIME_NOSECONDS
        | nls::TIME_NOTIMEMARKER
        | nls::TIME_FORCE24HOURFORMAT
        | LOCALE_NOUSEROVERRIDE
        | LOCALE_USE_CP_ACP;
    if flags & !known != 0 || (fmt != 0 && flags & LOCALE_NOUSEROVERRIDE != 0) {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    let t = system_time(st);
    if !nls::valid_time(t.hour, t.minute, t.second, t.milliseconds) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let default = if matches!(which, Which::Invariant) { nls::INVARIANT_TIME_FORMAT } else { nls::TIME_FORMAT };
    let pic = picture(fmt, default);
    emit_into(buf, cch, |out| nls::format_time(&pic, t.hour, t.minute, t.second, flags, &mut |c| out(c)))
}

/// `int GetTimeFormatW(LCID Locale, DWORD dwFlags, const SYSTEMTIME *lpTime,
/// LPCWSTR lpFormat, LPWSTR lpTimeStr, int cchTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeFormatW(lcid: u32, flags: u32, st: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let st = nt_types::wide(st);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    time_format(which_lcid(lcid), flags, st, fmt, buf, cch)
}

/// `int GetTimeFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, const
/// SYSTEMTIME *lpTime, LPCWSTR lpFormat, LPWSTR lpTimeStr, int cchTime)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeFormatEx(name: Ptr, flags: u32, st: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let name = nt_types::wide(name);
    let st = nt_types::wide(st);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    time_format(which_ex_name(name), flags, st, fmt, buf, cch)
}

/// `int CompareStringW(LCID Locale, DWORD dwCmpFlags, PCNZWCH lpString1, int
/// cchCount1, PCNZWCH lpString2, int cchCount2)`: English-US flags 0 uses
/// Windows BMP keys (D214); invariant/nonzero flags retain D185/D187.
#[unsafe(no_mangle)]
pub extern "system" fn CompareStringW(lcid: u32, flags: u32, s1: Ptr, n1: i32, s2: Ptr, n2: i32) -> i32 {
    let s1 = nt_types::wide(s1);
    let s2 = nt_types::wide(s2);
    if matches!(which_lcid(lcid), Which::Other) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    if flags & !nls::COMPARE_FLAGS != 0 {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    if s1 == 0 || s2 == 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let len = |s: u64, n: i32| if n < 0 { ptr::wcslen(s) } else { n as usize };
    let at = |s: u64| move |i: usize| GuestPtr::<u16>::new(s).add(i).read();
    let order = if flags == 0 && matches!(which_lcid(lcid), Which::EnUs) {
        crt::windows_collation::compare(&at(s1), len(s1, n1), &at(s2), len(s2, n2))
    } else {
        nls::compare(at(s1), len(s1, n1), at(s2), len(s2, n2), flags)
    };
    nls::cstr(order)
}

/// `int CompareStringA(LCID Locale, DWORD dwCmpFlags, PCNZCH lpString1, int
/// cchCount1, PCNZCH lpString2, int cchCount2)` (D435): both strings (a
/// negative count is NUL-terminated, a count is bytes) widened through the
/// locale's ANSI code page, or the process's with `LOCALE_USE_CP_ACP`,
/// then CompareStringW's comparison with its checks. Every locale minwine
/// has (English-US, invariant) has code page 1252.
#[unsafe(no_mangle)]
pub extern "system" fn CompareStringA(lcid: u32, flags: u32, s1: Ptr, n1: i32, s2: Ptr, n2: i32) -> i32 {
    let s1 = nt_types::wide(s1);
    let s2 = nt_types::wide(s2);
    if s1 == 0 || s2 == 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let utf8 = flags & LOCALE_USE_CP_ACP != 0 && crate::ansi::utf8();
    let bytes = |s: u64, n: i32| if n < 0 { ptr::strlen(s) } else { n as usize };
    let widen = |s: u64, n: usize| {
        // The units the string becomes (embedded NULs of a counted string
        // kept), then a NUL-terminated copy of them.
        let mut units = 0usize;
        crate::ansi::decode_as(utf8, s, n, |_| units += 1);
        let w = HeapBlock::new(2 * (units as u64 + 1))?;
        let mut at = w.addr();
        crate::ansi::decode_as(utf8, s, n, |u| {
            ptr::write_u16(at, u);
            at += 2;
        });
        ptr::write_u16(at, 0);
        Some((w, units))
    };
    let (Some((w1, u1)), Some((w2, u2))) = (widen(s1, bytes(s1, n1)), widen(s2, bytes(s2, n2))) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    CompareStringW(
        lcid,
        flags & !LOCALE_USE_CP_ACP,
        nt_types::narrow(w1.addr()),
        u1 as i32,
        nt_types::narrow(w2.addr()),
        u2 as i32,
    )
}

/// `BOOL GetStringTypeExW(LCID Locale, DWORD dwInfoType, LPCWSTR lpSrcStr,
/// int cchSrc, LPWORD lpCharType)` (D740 item 6): `GetStringTypeW`'s
/// answer; the locale only converts ANSI text (doc), so the W form does
/// not use it.
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeExW(_locale: u32, kind: u32, src: Ptr, count: i32, out: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let out = nt_types::wide(out);
    GetStringTypeW(kind, nt_types::narrow(src), count, nt_types::narrow(out))
}

// ------------------------------------------------------------ D838: numbers, currency, Ex functions

/// A wide string of 1 to `N` units at `at` (a separator or a symbol), or
/// `None` for NULL or a longer one.
fn short_string<const N: usize>(at: u64, min: usize) -> Option<([u16; N], usize)> {
    if at == 0 {
        return None;
    }
    let mut units = [0u16; N];
    let mut n = 0;
    loop {
        let u = GuestPtr::<u16>::new(at).add(n).read();
        if u == 0 {
            break;
        }
        if n == N {
            return None;
        }
        units[n] = u;
        n += 1;
    }
    (n >= min).then_some((units, n))
}

/// NUMBERFMTW's and CURRENCYFMTW's shared head: NumDigits, LeadingZero,
/// Grouping, lpDecimalSep (16), lpThousandSep (24), NegativeOrder (32).
struct Caller {
    digits: u32,
    leading_zero: u32,
    grouping: u32,
    decimal: ([u16; 3], usize),
    thousand: ([u16; 3], usize),
    negative: u32,
}

/// Read a caller's NUMBERFMTW/CURRENCYFMTW head; a NULL, empty or longer
/// than 3 units separator is `None` (run 48995863837).
fn caller_format(fmt: u64) -> Option<Caller> {
    let f = GuestPtr::<NumberFmtW>::new(fmt).read();
    let decimal = short_string::<3>(nt_types::wide(f.decimal_sep), 1)?;
    let thousand = short_string::<3>(nt_types::wide(f.thousand_sep), 1)?;
    Some(Caller {
        digits: f.num_digits,
        leading_zero: f.leading_zero,
        grouping: f.grouping,
        decimal,
        thousand,
        negative: f.negative_order,
    })
}

impl Caller {
    fn number(&self) -> nls::NumberFormat<'_> {
        nls::NumberFormat {
            digits: self.digits,
            leading_zero: self.leading_zero,
            grouping: self.grouping,
            decimal: &self.decimal.0[..self.decimal.1],
            thousand: &self.thousand.0[..self.thousand.1],
        }
    }
}

/// The checks GetNumberFormat and GetCurrencyFormat share before their
/// format (run 48995863837): the buffer, the locale, the flags
/// (`LOCALE_NOUSEROVERRIDE` and `LOCALE_USE_CP_ACP`, the first not with a
/// format) and a value.
fn number_checks(which: &Which, flags: u32, value: u64, fmt: u64, buf: u64, cch: i32) -> bool {
    if cch < 0 || (buf == 0 && cch > 0) || matches!(which, Which::Other) {
        fail(err::INVALID_PARAMETER);
        return false;
    }
    if flags & !(LOCALE_NOUSEROVERRIDE | LOCALE_USE_CP_ACP) != 0 || (fmt != 0 && flags & LOCALE_NOUSEROVERRIDE != 0) {
        fail(err::INVALID_FLAGS);
        return false;
    }
    if value == 0 {
        fail(err::INVALID_PARAMETER);
        return false;
    }
    true
}

/// The shared body of `GetNumberFormatW`/`GetNumberFormatEx` (D838).
fn number_format(which: Which, flags: u32, value: u64, fmt: u64, buf: u64, cch: i32) -> i32 {
    if !number_checks(&which, flags, value, fmt, buf, cch) {
        return 0;
    }
    let caller = if fmt != 0 {
        match caller_format(fmt) {
            Some(c) => Some(c),
            None => {
                fail(err::INVALID_PARAMETER);
                return 0;
            }
        }
    } else {
        None
    };
    let (f, order) = match &caller {
        Some(c) => (c.number(), c.negative),
        None => (nls::LOCALE_NUMBER, nls::LOCALE_NEGATIVE_NUMBER),
    };
    if !nls::valid_number_format(&f) || !nls::valid_number_order(order) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let at = |i: usize| GuestPtr::<u16>::new(value).add(i).read();
    let Some(r) = nls::parse_number(at, ptr::wcslen(value), f.digits as usize) else {
        fail(err::INVALID_PARAMETER);
        return 0;
    };
    emit_into(buf, cch, |out| nls::put_number(&r, &f, order, &mut |c| out(c)))
}

/// `int GetNumberFormatW(LCID Locale, DWORD dwFlags, LPCWSTR lpValue, const
/// NUMBERFMTW *lpFormat, LPWSTR lpNumberStr, int cchNumber)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let value = nt_types::wide(value);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    number_format(which_lcid(lcid), flags, value, fmt, buf, cch)
}

/// `int GetNumberFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, LPCWSTR
/// lpValue, const NUMBERFMTW *lpFormat, LPWSTR lpNumberStr, int
/// cchNumber)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberFormatEx(name: Ptr, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    number_format(which_ex_name(name), flags, value, fmt, buf, cch)
}

/// The longest CURRENCYFMTW symbol taken (an inferred bound; Learn gives
/// LOCALE_SCURRENCY 13 characters with the terminator).
const SYMBOL_MAX: usize = 64;

/// The shared body of `GetCurrencyFormatW`/`GetCurrencyFormatEx` (D838):
/// "$" for English (United States), U+00A4 for the invariant locale
/// (run 48995863837); a caller's PositiveOrder (36) and lpCurrencySymbol
/// (40, not NULL) after NUMBERFMTW's fields.
fn currency_format(which: Which, flags: u32, value: u64, fmt: u64, buf: u64, cch: i32) -> i32 {
    if !number_checks(&which, flags, value, fmt, buf, cch) {
        return 0;
    }
    let mut symbol = [0u16; SYMBOL_MAX];
    let mut symbol_len = 0;
    let caller = if fmt != 0 {
        let head = caller_format(fmt);
        let f = GuestPtr::<CurrencyFmtW>::new(fmt);
        let sym = short_string::<SYMBOL_MAX>(nt_types::wide(field!(f, CurrencyFmtW.currency_symbol).read()), 0);
        match (head, sym) {
            (Some(c), Some((s, n))) => {
                symbol = s;
                symbol_len = n;
                Some((c, field!(f, CurrencyFmtW.positive_order).read()))
            }
            _ => {
                fail(err::INVALID_PARAMETER);
                return 0;
            }
        }
    } else {
        let s = if matches!(which, Which::Invariant) { nls::INVARIANT_CURRENCY } else { nls::EN_US_CURRENCY };
        for u in s.encode_utf16() {
            symbol[symbol_len] = u;
            symbol_len += 1;
        }
        None
    };
    let (f, positive, negative) = match &caller {
        Some((c, positive)) => (c.number(), *positive, c.negative),
        None => (nls::LOCALE_NUMBER, nls::LOCALE_POSITIVE_CURRENCY, nls::LOCALE_NEGATIVE_CURRENCY),
    };
    if !nls::valid_number_format(&f) || !nls::valid_currency_orders(positive, negative) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let at = |i: usize| GuestPtr::<u16>::new(value).add(i).read();
    let Some(r) = nls::parse_number(at, ptr::wcslen(value), f.digits as usize) else {
        fail(err::INVALID_PARAMETER);
        return 0;
    };
    let symbol = &symbol[..symbol_len];
    emit_into(buf, cch, |out| nls::put_currency(&r, &f, positive, negative, symbol, &mut |c| out(c)))
}

/// `int GetCurrencyFormatW(LCID Locale, DWORD dwFlags, LPCWSTR lpValue,
/// const CURRENCYFMTW *lpFormat, LPWSTR lpCurrencyStr, int cchCurrency)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrencyFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let value = nt_types::wide(value);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    currency_format(which_lcid(lcid), flags, value, fmt, buf, cch)
}

/// `int GetCurrencyFormatEx(LPCWSTR lpLocaleName, DWORD dwFlags, LPCWSTR
/// lpValue, const CURRENCYFMTW *lpFormat, LPWSTR lpCurrencyStr, int
/// cchCurrency)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrencyFormatEx(name: Ptr, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    currency_format(which_ex_name(name), flags, value, fmt, buf, cch)
}

const LOCALE_WINDOWS: u32 = 0x1;
const LOCALE_SUPPLEMENTAL: u32 = 0x2;
const LOCALE_ALTERNATE_SORTS: u32 = 0x4;
const LOCALE_NEUTRALDATA: u32 = 0x10;
const LOCALE_SPECIFICDATA: u32 = 0x20;

/// The locales minwine has, in Windows' order, with the flags run
/// 48995863837 passes for them: the invariant locale (0x21, though listed
/// among the neutral ones), "en" (0x11) and "en-US" (0x21).
const ENUM_LOCALES: [(&str, u32, bool); 3] = [("", 0x21, true), ("en", 0x11, true), ("en-US", 0x21, false)];

/// `BOOL EnumSystemLocalesEx(LOCALE_ENUMPROCEX lpLocaleEnumProcEx, DWORD
/// dwFlags, LPARAM lParam, LPVOID lpReserved)` (D838): run 48995863837's
/// filters over minwine's three locales. `LOCALE_WINDOWS` lists every
/// Windows locale whatever the data bits; otherwise `LOCALE_NEUTRALDATA`
/// and `LOCALE_SPECIFICDATA` select, and 0 (`LOCALE_ALL`) lists all.
/// There are no supplemental locales or alternate sorts here; Windows'
/// `LOCALE_REPLACEMENT` and unknown bits are `ERROR_INVALID_FLAGS`. The
/// callback's FALSE stops the enumeration, which still returns TRUE.
#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemLocalesEx(callback: Ptr, flags: u32, lparam: SPtr, reserved: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let lparam = nt_types::wide_s(lparam);
    let reserved = nt_types::wide(reserved);
    if callback == 0 || reserved != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let known =
        LOCALE_WINDOWS | LOCALE_SUPPLEMENTAL | LOCALE_ALTERNATE_SORTS | LOCALE_NEUTRALDATA | LOCALE_SPECIFICDATA;
    if flags & !known != 0 {
        return fail(err::INVALID_FLAGS);
    }
    for (name, locale_flags, neutral) in ENUM_LOCALES {
        let listed = flags == 0
            || flags & LOCALE_WINDOWS != 0
            || (flags & LOCALE_NEUTRALDATA != 0 && neutral)
            || (flags & LOCALE_SPECIFICDATA != 0 && !neutral);
        if !listed {
            continue;
        }
        let mut wide = [0u16; 8];
        for (i, b) in name.bytes().enumerate() {
            wide[i] = u16::from(b);
        }
        if ptr::call3(callback, wide.as_mut_ptr() as u64, u64::from(locale_flags), lparam) as u32 == 0 {
            break;
        }
    }
    TRUE
}

/// `int CompareStringEx(LPCWSTR lpLocaleName, DWORD dwCmpFlags, LPCWCH
/// lpString1, int cchCount1, LPCWCH lpString2, int cchCount2,
/// LPNLSVERSIONINFO lpVersionInformation, LPVOID lpReserved, LPARAM
/// lParam)` (D838): `CompareStringW`'s comparison for the locale. Run
/// 48995863837: a version structure whose size is 0 is
/// `ERROR_INSUFFICIENT_BUFFER` (sizes 12 and 32 taken; others are taken
/// from 12 up, inferred), lpReserved is ignored, a nonzero lParam is
/// `ERROR_INVALID_PARAMETER`, `LOCALE_USE_CP_ACP` changes nothing.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CompareStringEx(
    name: Ptr,
    flags: u32,
    s1: Ptr,
    n1: i32,
    s2: Ptr,
    n2: i32,
    version: Ptr,
    _reserved: Ptr,
    lparam: SPtr,
) -> i32 {
    let name = nt_types::wide(name);
    let s1 = nt_types::wide(s1);
    let s2 = nt_types::wide(s2);
    let version = nt_types::wide(version);
    let _reserved = nt_types::wide(_reserved);
    let lparam = nt_types::wide_s(lparam);
    let lcid = match which_ex_name(name) {
        Which::EnUs => 0x409,
        Which::Invariant => LOCALE_INVARIANT,
        Which::Other => {
            fail(err::INVALID_PARAMETER);
            return 0;
        }
    };
    if flags & !nls::COMPARE_FLAGS != 0 {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    if s1 == 0 || s2 == 0 || lparam != 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    if version != 0 && ptr::read_u32(version) < 12 {
        fail(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    CompareStringW(lcid, flags & !LOCALE_USE_CP_ACP, nt_types::narrow(s1), n1, nt_types::narrow(s2), n2)
}

/// `int ResolveLocaleName(LPCWSTR lpNameToResolve, LPWSTR lpLocaleName, int
/// cchLocaleName)` (D838): the closest locale minwine has. A name whose
/// language is English ("en", "en-XX", "en_US", any case) is "en-US"
/// (run 48995863837 for those; "en-GB" is "en-GB" there, a locale minwine
/// lacks); NULL is the user default; every other name, the invariant
/// locale and "x-IV" included, is "" (Windows' answer for no match). A
/// NULL buffer returns the size whatever `cchLocaleName`; a buffer too
/// small or a negative size is `ERROR_INSUFFICIENT_BUFFER`.
#[unsafe(no_mangle)]
pub extern "system" fn ResolveLocaleName(name: Ptr, buf: Ptr, cch: i32) -> i32 {
    let name = nt_types::wide(name);
    let buf = nt_types::wide(buf);
    let english = name == 0 || {
        let n = ptr::wcslen(name);
        let unit = |i: usize| GuestPtr::<u16>::new(name).add(i).read();
        n >= 2
            && (unit(0) | 0x20) == u16::from(b'e')
            && (unit(1) | 0x20) == u16::from(b'n')
            && (n == 2 || unit(2) == u16::from(b'-') || unit(2) == u16::from(b'_'))
    };
    let resolved = if english { EN_US } else { "" };
    let need = resolved.len() as i32 + 1;
    if buf == 0 {
        return need;
    }
    if cch < need {
        fail(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    let out = GuestPtr::<u16>::new(buf);
    for (i, b) in resolved.bytes().enumerate() {
        out.add(i).write(u16::from(b));
    }
    out.add(resolved.len()).write(0);
    need
}

// ------------------------------------------------------------ D838: geographical locations

/// GEOCLASS_NATION, GEOCLASS_REGION.
const GEOCLASS_NATION: u32 = 16;
const GEOCLASS_REGION: u32 = 14;
/// GEOID_NOT_AVAILABLE.
const GEOID_NOT_AVAILABLE: i32 = -1;
/// The user's nation and region: the United States (244) in the World
/// (39070), as run 48995863837's machine.
const USER_NATION: i32 = 244;
const USER_REGION: i32 = 39070;

/// A location: its GeoID, its GetGeoInfoEx names, and the text of
/// GEO_NATION (1) to GEO_ID (18) for GetGeoInfoW (`None`: not answered,
/// 0 with the last error untouched, as GEO_TIMEZONES and
/// GEO_OFFICIALLANGUAGES in run 48995863837). GEO_PARENT (13) is a GeoID
/// for GetGeoInfoW and the UN M.49 code for GetGeoInfoEx.
struct Geo {
    id: i32,
    names: [&'static str; 2],
    text: [Option<&'static str>; 18],
    m49_parent: &'static str,
}

/// Run 48995863837's rows for the United States, Germany and Japan, and
/// GetGeoInfoEx's "World" rows (its GetGeoInfoW rows were not captured:
/// `ERROR_CALL_NOT_IMPLEMENTED`).
const GEOS: [Geo; 4] = [
    Geo {
        id: 244,
        names: ["US", "US"],
        text: [
            Some("244"),
            Some("39.450"),
            Some("-98.908"),
            Some("US"),
            Some("USA"),
            Some("en-us"),
            Some("00000409"),
            Some("United States"),
            Some("United States of America"),
            None,
            None,
            Some("840"),
            Some("23581"),
            Some("1"),
            Some("USD"),
            Some("$"),
            Some("US"),
            Some("244"),
        ],
        m49_parent: "021",
    },
    Geo {
        id: 94,
        names: ["DE", "DE"],
        text: [
            Some("94"),
            Some("51.202"),
            Some("10.382"),
            Some("DE"),
            Some("DEU"),
            Some("en-de"),
            Some("00000409"),
            Some("Germany"),
            Some("Federal Republic of Germany"),
            None,
            None,
            Some("276"),
            Some("10210824"),
            Some("49"),
            Some("EUR"),
            Some("\u{20ac}"),
            Some("DE"),
            Some("94"),
        ],
        m49_parent: "155",
    },
    Geo {
        id: 122,
        names: ["JP", "JP"],
        text: [
            Some("122"),
            Some("35.156"),
            Some("136.060"),
            Some("JP"),
            Some("JPN"),
            Some("en-jp"),
            Some("00000409"),
            Some("Japan"),
            Some("Japan"),
            None,
            None,
            Some("392"),
            Some("47600"),
            Some("81"),
            Some("JPY"),
            Some("\u{a5}"),
            Some("JP"),
            Some("122"),
        ],
        m49_parent: "030",
    },
    Geo {
        id: 39070,
        names: ["001", "XX"],
        text: [
            None,
            None,
            None,
            Some("XX"),
            Some("XX"),
            None,
            None,
            Some("World"),
            None,
            None,
            None,
            None,
            None,
            None,
            Some("XDR"),
            None,
            Some("001"),
            Some("39070"),
        ],
        m49_parent: "001",
    },
];

/// Which GEO_* answers were captured for the World (the others are
/// `ERROR_CALL_NOT_IMPLEMENTED` rather than a guess).
fn world_captured(geo_type: u32) -> bool {
    matches!(geo_type, 4 | 5 | 8 | 13 | 15 | 17 | 18)
}

/// `GEOID GetUserGeoID(GEOCLASS GeoClass)` (D838): the nation 244 and the
/// region 39070; any other class `GEOID_NOT_AVAILABLE`, the last error
/// untouched (run 48995863837).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserGeoID(class: u32) -> i32 {
    match class {
        GEOCLASS_NATION => USER_NATION,
        GEOCLASS_REGION => USER_REGION,
        _ => GEOID_NOT_AVAILABLE,
    }
}

/// `int GetUserDefaultGeoName(LPWSTR geoName, int geoNameCount)` (D838):
/// the user nation's ISO 3166 code "US"; the size protocol of run
/// 48995863837 (a buffer too small untouched).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultGeoName(buf: Ptr, cch: i32) -> i32 {
    let buf = nt_types::wide(buf);
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    emit_into(buf, cch, |out| "US".encode_utf16().for_each(&mut *out))
}

/// The answer of one GEO_* type for a location, in `buf`: types 1 to 18
/// (others `ERROR_INVALID_FLAGS`), `ex` for GetGeoInfoEx's GEO_PARENT.
fn geo_info(geo: &Geo, geo_type: u32, buf: u64, cch: i32, ex: bool) -> i32 {
    if !(1..=18).contains(&geo_type) {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    if geo.id == USER_REGION && !world_captured(geo_type) {
        fail(err::CALL_NOT_IMPLEMENTED);
        return 0;
    }
    let text = if ex && geo_type == 13 { Some(geo.m49_parent) } else { geo.text[geo_type as usize - 1] };
    match text {
        Some(t) => emit_into(buf, cch, |out| t.encode_utf16().for_each(&mut *out)),
        None => 0,
    }
}

/// `int GetGeoInfoW(GEOID Location, GEOTYPE GeoType, LPWSTR lpGeoData, int
/// cchData, LANGID LangId)` (D838): run 48995863837's answers for the
/// locations minwine knows (the United States, Germany, Japan); another
/// GeoID `ERROR_INVALID_PARAMETER`, as Windows answers for an unknown one
/// (Windows knows about 300). The names are English whatever LangId (run
/// 48995863837, 0x0407); a LangId whose primary language is not a defined
/// one (beyond 0x9f, an inferred bound) is `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetGeoInfoW(location: i32, geo_type: u32, buf: Ptr, cch: i32, langid: u16) -> i32 {
    let buf = nt_types::wide(buf);
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let Some(geo) = GEOS.iter().find(|g| g.id == location && g.id != USER_REGION) else {
        fail(err::INVALID_PARAMETER);
        return 0;
    };
    if !(1..=18).contains(&geo_type) {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    if langid & 0x3ff > 0x9f {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    geo_info(geo, geo_type, buf, cch, false)
}

/// `int GetGeoInfoEx(PWSTR location, GEOTYPE geoType, PWSTR geoData, int
/// geoDataCount)` (D838): the location by its ISO 3166 code (any case) or
/// UN M.49 code; "XX" and "001" are the World (run 48995863837). GEO_NATION
/// and GEO_LCID are `ERROR_INVALID_FLAGS` here (observed); GEO_PARENT is the
/// M.49 code. An empty or unknown location is `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetGeoInfoEx(location: Ptr, geo_type: u32, buf: Ptr, cch: i32) -> i32 {
    let location = nt_types::wide(location);
    let buf = nt_types::wide(buf);
    if cch < 0 || (buf == 0 && cch > 0) || location == 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let Some(geo) = GEOS.iter().find(|g| g.names.iter().any(|n| name_is(location, n))) else {
        fail(err::INVALID_PARAMETER);
        return 0;
    };
    if matches!(geo_type, 1 | 7) {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    geo_info(geo, geo_type, buf, cch, true)
}
