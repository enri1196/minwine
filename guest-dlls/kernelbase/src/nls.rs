//! Retained NLS/classification subset, with explicit unsupported inputs (D177).
use crate::base::{FALSE, TRUE, err, fail};
use crate::imports::HeapBlock;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::SystemTime;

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
pub extern "system" fn GetStringTypeW(kind: u32, src: u64, count: i32, out: u64) -> u32 {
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
pub extern "system" fn EnumSystemLocalesW(callback: u64, flags: u32) -> u32 {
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
pub extern "system" fn LCMapStringW(lcid: u32, flags: u32, src: u64, count: i32, dst: u64, cap: i32) -> i32 {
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
    name: u64,
    flags: u32,
    src: u64,
    count: i32,
    dst: u64,
    cap: i32,
    version: u64,
    reserved: u64,
    handle: u64,
) -> i32 {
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
pub extern "system" fn CompareStringOrdinal(s1: u64, n1: i32, s2: u64, n2: i32, ignore_case: u32) -> i32 {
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

// ------------------------------------------------------------ D183: locale basics

use crt::nls::{self, Info};

const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;
const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
const LOCALE_RETURN_NUMBER: u32 = 0x2000_0000;
const LOCALE_RETURN_GENITIVE_NAMES: u32 = 0x1000_0000;
const LOCALE_INVARIANT: u32 = 0x7f;

/// How a locale argument resolves (D183): English (United States), the
/// invariant locale (whose different data is not retained), or neither.
enum Which {
    EnUs,
    Invariant,
    Other,
}

fn which_lcid(lcid: u32) -> Which {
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
pub extern "system" fn GetUserDefaultLocaleName(buf: u64, cch: i32) -> i32 {
    put_name(EN_US, buf, cch, false, ERROR_CANNOT_COPY)
}

/// `int GetSystemDefaultLocaleName(LPWSTR lpLocaleName, int cchLocaleName)`
/// (D780): "en-US", as the user's; a buffer too small is
/// `ERROR_INSUFFICIENT_BUFFER`, unlike the user's (native run 48571346960,
/// D786).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultLocaleName(buf: u64, cch: i32) -> i32 {
    put_name(EN_US, buf, cch, false, err::INSUFFICIENT_BUFFER)
}

/// `LCID LocaleNameToLCID(LPCWSTR lpName, DWORD dwFlags)` (D780): NULL,
/// `LOCALE_NAME_SYSTEM_DEFAULT` and "en-US" are 0x409, "" (invariant) is
/// `LOCALE_INVARIANT`; any other name is 0 with `ERROR_INVALID_PARAMETER`,
/// as minwine has no other locale (D107; Windows knows every name it
/// ships). The flags change nothing (Learn's only one,
/// `LOCALE_ALLOW_NEUTRAL_NAMES`, matters for neutral names).
#[unsafe(no_mangle)]
pub extern "system" fn LocaleNameToLCID(name: u64, _flags: u32) -> u32 {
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
pub extern "system" fn LCIDToLocaleName(lcid: u32, buf: u64, cch: i32, _flags: u32) -> i32 {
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
pub extern "system" fn IsValidLocaleName(name: u64) -> u32 {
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
pub extern "system" fn GetLocaleInfoW(lcid: u32, lctype: u32, buf: u64, cch: i32) -> i32 {
    locale_info(which_lcid(lcid), lctype, buf, cch, 2)
}

/// `int GetLocaleInfoA(LCID Locale, LCTYPE LCType, LPSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoA(lcid: u32, lctype: u32, buf: u64, cch: i32) -> i32 {
    locale_info(which_lcid(lcid), lctype, buf, cch, 1)
}

/// `int GetLocaleInfoEx(LPCWSTR lpLocaleName, LCTYPE LCType, LPWSTR lpLCData, int cchData)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLocaleInfoEx(name: u64, lctype: u32, buf: u64, cch: i32) -> i32 {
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
        crate::time::GetLocalTime(ptr::addr_of(&mut t));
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

/// `int GetDateFormatW(LCID Locale, DWORD dwFlags, const SYSTEMTIME *lpDate,
/// LPCWSTR lpFormat, LPWSTR lpDateStr, int cchDate)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDateFormatW(lcid: u32, flags: u32, st: u64, fmt: u64, buf: u64, cch: i32) -> i32 {
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    match which_lcid(lcid) {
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
        // DATE_MONTHDAY belongs to the Ex API; native W rejects it (D187).
        || kind == DATE_MONTHDAY
        || kind.count_ones() > 1
        || reading.count_ones() > 1
        || (fmt != 0 && flags & !(LOCALE_USE_CP_ACP | DATE_USE_ALT_CALENDAR) != 0)
    {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    // No reading marks and no month/day pattern are retained; en-US has
    // no alternate calendar, so DATE_USE_ALT_CALENDAR formats normally.
    if reading != 0 {
        fail(err::CALL_NOT_IMPLEMENTED);
        return 0;
    }
    let t = system_time(st);
    let Some(d) = nls::date(t.year, t.month, t.day) else {
        fail(err::INVALID_PARAMETER);
        return 0;
    };
    let default = match kind {
        DATE_LONGDATE => nls::LONG_DATE,
        DATE_YEARMONTH => nls::YEAR_MONTH,
        _ => nls::SHORT_DATE,
    };
    let pic = picture(fmt, default);
    emit_into(buf, cch, |out| nls::format_date(&pic, &d, &mut |c| out(c)))
}

/// `int GetTimeFormatW(LCID Locale, DWORD dwFlags, const SYSTEMTIME *lpTime,
/// LPCWSTR lpFormat, LPWSTR lpTimeStr, int cchTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeFormatW(lcid: u32, flags: u32, st: u64, fmt: u64, buf: u64, cch: i32) -> i32 {
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    match which_lcid(lcid) {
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
    let pic = picture(fmt, nls::TIME_FORMAT);
    emit_into(buf, cch, |out| nls::format_time(&pic, t.hour, t.minute, t.second, flags, &mut |c| out(c)))
}

/// `int CompareStringW(LCID Locale, DWORD dwCmpFlags, PCNZWCH lpString1, int
/// cchCount1, PCNZWCH lpString2, int cchCount2)`: English-US flags 0 uses
/// Windows BMP keys (D214); invariant/nonzero flags retain D185/D187.
#[unsafe(no_mangle)]
pub extern "system" fn CompareStringW(lcid: u32, flags: u32, s1: u64, n1: i32, s2: u64, n2: i32) -> i32 {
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
pub extern "system" fn CompareStringA(lcid: u32, flags: u32, s1: u64, n1: i32, s2: u64, n2: i32) -> i32 {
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
    CompareStringW(lcid, flags & !LOCALE_USE_CP_ACP, w1.addr(), u1 as i32, w2.addr(), u2 as i32)
}

/// `BOOL GetStringTypeExW(LCID Locale, DWORD dwInfoType, LPCWSTR lpSrcStr,
/// int cchSrc, LPWORD lpCharType)` (D740 item 6): `GetStringTypeW`'s
/// answer; the locale only converts ANSI text (doc), so the W form does
/// not use it.
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeExW(_locale: u32, kind: u32, src: u64, count: i32, out: u64) -> u32 {
    GetStringTypeW(kind, src, count, out)
}
