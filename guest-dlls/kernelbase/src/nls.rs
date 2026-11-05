//! Retained NLS/classification subset, with explicit unsupported inputs (D177).
use crate::base::{FALSE, TRUE, err, fail};
use guest_common::ptr;

#[unsafe(no_mangle)]
pub extern "system" fn IsDBCSLeadByteEx(cp: u32, _byte: u8) -> u32 {
    if crt::classification::single_byte_page(cp) { FALSE } else { fail(err::INVALID_PARAMETER) }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeW(kind: u32, src: u64, count: i32, out: u64) -> u32 {
    if src == 0 || out == 0 || src == out {
        return fail(err::INVALID_PARAMETER);
    }
    match kind {
        1 => {}
        2 | 4 => return fail(err::CALL_NOT_IMPLEMENTED),
        _ => return fail(err::INVALID_PARAMETER),
    }
    let n = if count < 0 { ptr::wcslen(src) + 1 } else { count as usize };
    // Validate the declared table coverage before mutating the output.
    for i in 0..n {
        if crt::classification::ctype1(ptr::read_u16(src + 2 * i as u64)).is_none() {
            return fail(err::CALL_NOT_IMPLEMENTED);
        }
    }
    for i in 0..n {
        let mask = crt::classification::ctype1(ptr::read_u16(src + 2 * i as u64)).unwrap_or(0);
        ptr::write_u16(out + 2 * i as u64, mask);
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
        n == s.len() && s.bytes().enumerate().all(|(i, b)| ptr::read_u16(name + 2 * i as u64) == u16::from(b))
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
        if crt::classification::map_case(ptr::read_u16(src + 2 * i as u64), upper).is_none() {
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
        let u = ptr::read_u16(src + 2 * i as u64);
        ptr::write_u16(dst + 2 * i as u64, crt::classification::map_case(u, upper).unwrap_or(u));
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
