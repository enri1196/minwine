//! M11's text functions (D1116, D1117): the default locale identifiers,
//! `FindNLSString`, `FindStringOrdinal`, `FoldString`, `NormalizeString` and
//! the internationalized domain names.
//!
//! The only locales are English (United States) and the invariant one (D107).
//! `ntdll` has the normalization and the name conversion, `crt::find` the
//! searches.

use crate::base::{self, FALSE, TRUE, err, fail};
use crate::imports::{self, HeapBlock};
use crate::nls::{Which, which_ex_name, which_lcid};
use crt::find::{self, Mode};
use guest_common::ptr::{self, GuestPtr, addr_of, write_u32};
use nt_types::Ptr;
use rtl::normalize::{Form, encode, ligature};

/// English (United States), as a language and as a locale identifier.
const EN_US: u32 = 0x409;

/// `LCID GetSystemDefaultLCID(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultLCID() -> u32 {
    EN_US
}

/// `LCID ConvertDefaultLocale(LCID Locale)`: the default locales become the
/// user's, and a neutral language its default locale. Any other value comes
/// back as it is (Learn), `LOCALE_INVARIANT` and `LOCALE_CUSTOM_UI_DEFAULT`
/// too. A native run shows the languages 0x4, 0x9, 0x10, 0x14, 0x1A and
/// 0x7C04 (D1159); the others are inferred, and only those minwine knows
/// change.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertDefaultLocale(lcid: u32) -> u32 {
    // LOCALE_NEUTRAL, LOCALE_USER_DEFAULT, LOCALE_SYSTEM_DEFAULT,
    // LOCALE_CUSTOM_DEFAULT and _UNSPECIFIED; Chinese, simplified and
    // traditional, and Spanish; Norwegian, which `uilang` lacks. Then those
    // whose first country is not the default (D1262): Irish, Central Atlas
    // Tamazight, Nynorsk and Serbian in Latin letters.
    match lcid {
        0 | 0x400 | 0x800 | 0xC00 | 0x1000 => EN_US,
        0x4 => 0x804,
        0x7C04 => 0xC04,
        0xA => 0xC0A,
        0x14 => 0x414,
        0x3C => 0x83C,
        0x5F => 0x85F,
        0x7814 => 0x814,
        0x7C1A => 0x241A,
        1..=0x3FF if rtl::uilang::by_id(lcid as u16).is_some() => lcid | 0x400,
        other => other,
    }
}

// ------------------------------------------------------------ searches

fn units(s: u64) -> impl Fn(usize) -> u16 + Copy {
    move |i| GuestPtr::<u16>::new(s).add(i).read()
}

/// The length of the string at `s`: `n`, or up to its NUL for -1.
fn length(s: u64, n: i32) -> Option<usize> {
    match n {
        _ if s == 0 => None,
        -1 => Some(ptr::wcslen(s)),
        0.. => Some(n as usize),
        _ => None,
    }
}

/// -1, with the last error `e`.
fn none(e: u32) -> i32 {
    base::set_error(e);
    -1
}

/// The body of `FindNLSString` and `FindNLSStringEx`. `CompareStringW`'s
/// comparison finds the value, so a match is what that function calls equal.
#[allow(clippy::too_many_arguments)]
fn find_nls(which: Which, flags: u32, text: u64, n: i32, value: u64, vn: i32, found: u64) -> i32 {
    let (Some(ln), Some(lv)) = (length(text, n), length(value, vn)) else { return none(err::INVALID_PARAMETER) };
    // Learn: a length "cannot be 0". An empty string with -1 is no error
    // (D1159).
    if n == 0 || vn == 0 || matches!(which, Which::Other) {
        return none(err::INVALID_PARAMETER);
    }
    let Some((mode, compare)) = Mode::split(flags) else { return none(err::INVALID_FLAGS) };
    if compare & !crt::nls::COMPARE_FLAGS != 0 {
        return none(err::INVALID_FLAGS);
    }
    let windows = compare == 0 && matches!(which, Which::EnUs);
    let (t, v) = (units(text), units(value));
    let equal = |start: usize, len: usize| {
        let part = move |i: usize| t(start + i);
        if windows {
            crt::windows_collation::compare(&part, len, &v, lv).is_eq()
        } else {
            crt::nls::compare(part, len, v, lv, compare).is_eq()
        }
    };
    match find::linguistic(mode, t, ln, v, lv, compare, equal) {
        Some((at, len)) => {
            if found != 0 {
                write_u32(found, len as u32);
            }
            at as i32
        }
        None => none(err::SUCCESS),
    }
}

/// `int FindNLSString(LCID Locale, DWORD dwFindNLSStringFlags, LPCWSTR
/// lpStringSource, int cchSource, LPCWSTR lpStringValue, int cchValue, LPINT
/// pcchFound)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNLSString(lcid: u32, flags: u32, text: Ptr, n: i32, value: Ptr, vn: i32, found: Ptr) -> i32 {
    let text = nt_types::wide(text);
    let value = nt_types::wide(value);
    let found = nt_types::wide(found);
    find_nls(which_lcid(lcid), flags, text, n, value, vn, found)
}

/// `int FindNLSStringEx(LPCWSTR lpLocaleName, DWORD dwFindNLSStringFlags,
/// LPCWSTR lpStringSource, int cchSource, LPCWSTR lpStringValue, int cchValue,
/// LPINT pcchFound, LPNLSVERSIONINFO lpVersionInformation, LPVOID lpReserved,
/// LPARAM sortHandle)`: the last three must be NULL (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn FindNLSStringEx(
    name: Ptr,
    flags: u32,
    text: Ptr,
    n: i32,
    value: Ptr,
    vn: i32,
    found: Ptr,
    version: Ptr,
    reserved: Ptr,
    handle: Ptr,
) -> i32 {
    let name = nt_types::wide(name);
    let text = nt_types::wide(text);
    let value = nt_types::wide(value);
    let found = nt_types::wide(found);
    let version = nt_types::wide(version);
    let reserved = nt_types::wide(reserved);
    let handle = nt_types::wide(handle);
    if version != 0 || reserved != 0 || handle != 0 {
        return none(err::INVALID_PARAMETER);
    }
    find_nls(which_ex_name(name), flags, text, n, value, vn, found)
}

/// `int FindStringOrdinal(DWORD dwFindStringOrdinalFlags, LPCWSTR
/// lpStringSource, int cchSource, LPCWSTR lpStringValue, int cchValue, BOOL
/// bIgnoreCase)`: ignoring case compares the units in Windows' upper case
/// (`rtl::case`), "the operating system uppercase table" of Learn.
#[unsafe(no_mangle)]
pub extern "system" fn FindStringOrdinal(flags: u32, text: Ptr, n: i32, value: Ptr, vn: i32, ignore_case: u32) -> i32 {
    let text = nt_types::wide(text);
    let value = nt_types::wide(value);
    let (Some(ln), Some(lv)) = (length(text, n), length(value, vn)) else { return none(err::INVALID_PARAMETER) };
    let Some((mode, 0)) = Mode::split(flags) else { return none(err::INVALID_FLAGS) };
    let (t, v) = (units(text), units(value));
    let same = |i: usize, k: usize| {
        let (a, b) = (t(i), v(k));
        a == b || (ignore_case != 0 && rtl::case::upcase(a) == rtl::case::upcase(b))
    };
    match find::ordinal(mode, ln, lv, same) {
        Some(at) => at as i32,
        None => none(err::SUCCESS),
    }
}

// ------------------------------------------------------------ FoldString

const MAP_FOLDCZONE: u32 = 0x10;
const MAP_PRECOMPOSED: u32 = 0x20;
const MAP_COMPOSITE: u32 = 0x40;
const MAP_FOLDDIGITS: u32 = 0x80;
const MAP_EXPAND_LIGATURES: u32 = 0x2000;

/// The normalization form `flags` ask for, if any (Learn): or that they are
/// not valid.
fn fold_form(flags: u32) -> Result<Option<Form>, u32> {
    let all = MAP_FOLDCZONE | MAP_PRECOMPOSED | MAP_COMPOSITE | MAP_FOLDDIGITS | MAP_EXPAND_LIGATURES;
    let has = |f: u32| flags & f != 0;
    if flags & all == 0
        || flags & !all != 0
        || (has(MAP_COMPOSITE) && has(MAP_PRECOMPOSED | MAP_EXPAND_LIGATURES))
        || (has(MAP_PRECOMPOSED) && has(MAP_EXPAND_LIGATURES))
    {
        return Err(err::INVALID_FLAGS);
    }
    Ok(match (has(MAP_FOLDCZONE), has(MAP_COMPOSITE), has(MAP_PRECOMPOSED)) {
        (true, true, _) => Some(Form::Kd),
        (true, false, _) => Some(Form::Kc),
        (false, true, _) => Some(Form::D),
        (false, false, true) => Some(Form::C),
        _ => None,
    })
}

/// The digit `MAP_FOLDDIGITS` makes of `u`: a decimal digit's value, and that
/// of the digits in brackets or with a full stop, of which a native run shows
/// U+2488 (D1159; the others inferred).
fn digit(u: u16) -> Option<u32> {
    match u {
        0x2474..=0x247C => Some(u32::from(u) - 0x2473),
        0x2488..=0x2490 => Some(u32::from(u) - 0x2487),
        _ => crt::collation::digit(u32::from(u)),
    }
}

/// The `n` units at `src` folded, on the process heap, and their count.
fn fold(flags: u32, src: u64, n: usize) -> Result<(HeapBlock, usize), u32> {
    let form = fold_form(flags)?;
    // Normalization first, then the digits and ligatures of what it gives
    // (inferred order; compatibility forms leave few of either).
    let normalized = match form {
        None => None,
        Some(form) => {
            let mut need = 0i32;
            let s = imports::RtlNormalizeString(form as u32, src, n as i32, 0, addr_of(&mut need));
            if s != 0 {
                return Err(imports::RtlNtStatusToDosError(s));
            }
            let b = HeapBlock::new(2 * (need as u64 + 1)).ok_or(err::NOT_ENOUGH_MEMORY)?;
            let s = imports::RtlNormalizeString(form as u32, src, n as i32, b.addr(), addr_of(&mut need));
            if s != 0 {
                return Err(imports::RtlNtStatusToDosError(s));
            }
            Some((b, need as usize))
        }
    };
    if flags & (MAP_FOLDDIGITS | MAP_EXPAND_LIGATURES) == 0
        && let Some(done) = normalized
    {
        return Ok(done);
    }
    let (from, len) = normalized.as_ref().map_or((src, n), |(b, len)| (b.addr(), *len));
    let each = |put: &mut dyn FnMut(u16)| {
        let mut put = |u: u16| put(u);
        for u in (0..len).map(units(from)) {
            if let Some(d) = digit(u).filter(|_| flags & MAP_FOLDDIGITS != 0) {
                put(u16::from(b'0') + d as u16);
            } else if let Some(parts) = ligature(u).filter(|_| flags & MAP_EXPAND_LIGATURES != 0) {
                parts.iter().for_each(|&c| encode(c, &mut put));
            } else {
                put(u);
            }
        }
    };
    let mut need = 0usize;
    each(&mut |_| need += 1);
    let out = HeapBlock::new(2 * (need as u64 + 1)).ok_or(err::NOT_ENOUGH_MEMORY)?;
    let mut at = 0;
    each(&mut |u| {
        if at < need {
            GuestPtr::<u16>::new(out.addr()).add(at).write(u);
            at += 1;
        }
    });
    Ok((out, need))
}

fn zero(e: u32) -> i32 {
    fail(e);
    0
}

/// `int FoldStringW(DWORD dwMapFlags, LPCWCH lpSrcStr, int cchSrc, LPWSTR
/// lpDestStr, int cchDest)`: Learn defines the accent and compatibility flags
/// as normalization forms. [`digit`] and `rtl::normalize`'s `ligature` have
/// what is a digit and a ligature. With `MAP_FOLDDIGITS` Learn lets the size
/// be more than needed; here it is exact.
#[unsafe(no_mangle)]
pub extern "system" fn FoldStringW(flags: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || n == 0 || cap < 0 || (cap > 0 && (dst == 0 || dst == src)) {
        return zero(err::INVALID_PARAMETER);
    }
    let n = if n < 0 { ptr::wcslen(src) + 1 } else { n as usize };
    match fold(flags, src, n) {
        Err(e) => zero(e),
        Ok((_, need)) if cap == 0 => need as i32,
        Ok((_, need)) if (cap as usize) < need => zero(err::INSUFFICIENT_BUFFER),
        Ok((out, need)) => {
            ptr::copy(dst, out.addr(), 2 * need as u64);
            need as i32
        }
    }
}

/// `int FoldStringA(DWORD dwMapFlags, LPCCH lpSrcStr, int cchSrc, LPSTR
/// lpDestStr, int cchDest)`: `FoldStringW` through the ANSI code page. What
/// the code page has no character for, such as the accents of
/// `MAP_COMPOSITE`, becomes its default character.
#[unsafe(no_mangle)]
pub extern "system" fn FoldStringA(flags: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || n == 0 || cap < 0 || (cap > 0 && (dst == 0 || dst == src)) {
        return zero(err::INVALID_PARAMETER);
    }
    let n = if n < 0 { ptr::strlen(src) + 1 } else { n as usize };
    let utf8 = crate::ansi::utf8();
    let Some((w, units)) = crate::nls_a::widen(utf8, src, n) else { return zero(err::NOT_ENOUGH_MEMORY) };
    match fold(flags, w.addr(), units) {
        Err(e) => zero(e),
        Ok((out, need)) => crate::nls_a::narrow(utf8, out.addr(), need, dst, cap),
    }
}

// ------------------------------------------------------------ normalization and names

/// `int NormalizeString(NORM_FORM NormForm, LPCWSTR lpSrcString, int
/// cwSrcLength, LPWSTR lpDstString, int cwDstLength)`. Learn: 0 or less is a
/// failure, minus the length to try next for `ERROR_INSUFFICIENT_BUFFER` and
/// minus the index of what is wrong for `ERROR_NO_UNICODE_TRANSLATION`.
/// With no room the length is Windows' estimate (D1159).
#[unsafe(no_mangle)]
pub extern "system" fn NormalizeString(form: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let mut len = cap;
    let s = imports::RtlNormalizeString(form, src, n, dst, addr_of(&mut len));
    if s == 0 {
        base::set_error(err::SUCCESS);
        return len;
    }
    match base::nt_error(s) {
        err::INSUFFICIENT_BUFFER | err::NO_UNICODE_TRANSLATION => -len,
        _ => 0,
    }
}

/// `BOOL IsNormalizedString(NORM_FORM NormForm, LPCWSTR lpString, int
/// cwLength)`: FALSE without an error is `ERROR_SUCCESS` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IsNormalizedString(form: u32, s: Ptr, n: i32) -> u32 {
    let s = nt_types::wide(s);
    let mut yes = 0u8;
    let status = imports::RtlIsNormalizedString(form, s, n, addr_of(&mut yes));
    if status != 0 {
        base::nt_error(status);
        return FALSE;
    }
    base::set_error(err::SUCCESS);
    if yes != 0 { TRUE } else { FALSE }
}

/// The flags of the three `IdnTo*` functions; `IDN_RAW_PUNYCODE` is
/// `IdnToUnicode`'s alone (D1159).
const IDN_FLAGS: u32 = {
    use rtl::idn::{ALLOW_UNASSIGNED, EMAIL_ADDRESS, USE_STD3_ASCII_RULES};
    ALLOW_UNASSIGNED | USE_STD3_ASCII_RULES | EMAIL_ADDRESS
};

/// The body of the `IdnTo*` functions around `convert`, whose flags are `all`.
fn idn(convert: fn(u32, u64, i32, u64, u64) -> u32, all: u32, flags: u32, src: u64, n: i32, dst: u64, cap: i32) -> i32 {
    if flags & !all != 0 {
        return zero(err::INVALID_FLAGS);
    }
    let mut len = cap;
    let s = convert(flags, src, n, dst, addr_of(&mut len));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    len
}

/// `int IdnToAscii(DWORD dwFlags, LPCWSTR lpUnicodeCharStr, int
/// cchUnicodeChar, LPWSTR lpASCIICharStr, int cchASCIIChar)`: IDNA 2003 (the
/// flags are RFC 3490's). `rtl::idn` has the form of an address' local part.
#[unsafe(no_mangle)]
pub extern "system" fn IdnToAscii(flags: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    idn(imports::RtlIdnToAscii, IDN_FLAGS, flags, src, n, dst, cap)
}

/// `int IdnToNameprepUnicode(DWORD dwFlags, LPCWSTR lpUnicodeCharStr, int
/// cchUnicodeChar, LPWSTR lpNameprepCharStr, int cchNameprepChar)`
#[unsafe(no_mangle)]
pub extern "system" fn IdnToNameprepUnicode(flags: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    idn(imports::RtlIdnToNameprepUnicode, IDN_FLAGS, flags, src, n, dst, cap)
}

/// `int IdnToUnicode(DWORD dwFlags, LPCWSTR lpASCIICharStr, int cchASCIIChar,
/// LPWSTR lpUnicodeCharStr, int cchUnicodeChar)`
#[unsafe(no_mangle)]
pub extern "system" fn IdnToUnicode(flags: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    idn(imports::RtlIdnToUnicode, IDN_FLAGS | rtl::idn::RAW_PUNYCODE, flags, src, n, dst, cap)
}
