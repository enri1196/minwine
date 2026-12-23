//! Code pages and the `lstr*` functions.
//!
//! The ANSI code page is 1252 and the OEM code page 437 (D48, D314);
//! conversions support 1252, 437 (since M9 Task 26, for the clipboard's
//! CF_OEMTEXT, D368), UTF-8 (65001) and US-ASCII (20127). Best-fit mappings
//! come with NLS, so other code pages are invalid. `lstrcmp`/`lstrcmpi` compare by upcased units, not
//! by the linguistic sort Windows uses (M8).

use guest_common::ptr::{self, GuestPtr, GuestSlice, read_u8, read_u16, write_u32};
use nt_types::abi::{CpInfo, CpInfoExA, CpInfoExW};
use rtl::{cp437, cp1252, utf8};

use crate::base::{self, FALSE, TRUE, err, fail};
use nt_types::Ptr;

const CP_ACP: u32 = 0;
const CP_OEMCP: u32 = 1;
const CP_THREAD_ACP: u32 = 3;
const CP_UTF8: u32 = 65001;
const CP_ASCII: u32 = 20127;
const ANSI: u32 = 1252;
const OEM: u32 = 437;

/// The process's ANSI code page (D314).
fn acp() -> u32 {
    crate::ansi::acp()
}

const MB_ERR_INVALID_CHARS: u32 = 0x8;
/// The control codes as glyphs; code page 437 only (M9 Task 40, D664 item 4).
const MB_USEGLYPHCHARS: u32 = 0x4;
const WC_ERR_INVALID_CHARS: u32 = 0x80;

/// The code page a request means, if we convert it.
fn resolve(cp: u32) -> Option<u32> {
    match cp {
        CP_ACP | CP_THREAD_ACP => Some(acp()),
        ANSI => Some(ANSI),
        // The OEM code page, 437 (D314; M9 Task 26, D368's CF_OEMTEXT).
        CP_OEMCP | OEM => Some(OEM),
        CP_UTF8 => Some(CP_UTF8),
        CP_ASCII => Some(CP_ASCII),
        _ => None,
    }
}

/// `UINT GetACP(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetACP() -> u32 {
    acp()
}

/// `UINT GetOEMCP(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetOEMCP() -> u32 {
    OEM
}

/// `BOOL IsValidCodePage(UINT CodePage)`: the ones we convert.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidCodePage(cp: u32) -> u32 {
    if matches!(cp, ANSI | OEM | CP_UTF8 | CP_ASCII) {
        TRUE
    } else {
        base::set_error(err::INVALID_PARAMETER);
        FALSE
    }
}

/// `int MultiByteToWideChar(UINT CodePage, DWORD dwFlags, LPCCH lpMultiByteStr,
/// int cbMultiByte, LPWSTR lpWideCharStr, int cchWideChar)`
#[unsafe(no_mangle)]
pub extern "system" fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let Some(cp) = resolve(cp) else {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    };
    if src == 0 || len == 0 || cap < 0 || (cap > 0 && dst == 0) {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    if cp == CP_UTF8 && flags & !MB_ERR_INVALID_CHARS != 0 {
        base::set_error(err::INVALID_FLAGS);
        return 0;
    }
    let n = if len < 0 { ptr::strlen(src) + 1 } else { len as usize };
    // The program's bytes, read one at a time: no Rust reference covers
    // them while `dst`, which may overlap them, is written (D683).
    let bytes = (0..n).map(|i| GuestPtr::<u8>::new(src).add(i).read());
    let capacity = (cap > 0).then_some(cap as usize);
    let units = match cp {
        CP_UTF8 => {
            let r = utf8::to_utf16(bytes, capacity, |i, u| {
                if capacity.is_some() {
                    GuestPtr::<u16>::new(dst).add(i).write(u);
                }
            });
            if flags & MB_ERR_INVALID_CHARS != 0 && r.status == nt_types::NtStatus::SOME_NOT_MAPPED {
                base::set_error(err::NO_UNICODE_TRANSLATION);
                return 0;
            }
            if r.status == nt_types::NtStatus::BUFFER_TOO_SMALL {
                base::set_error(err::INSUFFICIENT_BUFFER);
                return 0;
            }
            r.units
        }
        _ => {
            if capacity.is_some_and(|c| c < n) {
                base::set_error(err::INSUFFICIENT_BUFFER);
                return 0;
            }
            if capacity.is_some() {
                for (i, b) in bytes.enumerate() {
                    let u = match cp {
                        CP_ASCII => (b & 0x7F) as u16,
                        OEM if flags & MB_USEGLYPHCHARS != 0 => cp437::to_glyph(b),
                        OEM => cp437::to_unicode(b),
                        _ => cp1252::to_unicode(b),
                    };
                    GuestPtr::<u16>::new(dst).add(i).write(u);
                }
            }
            n
        }
    };
    units as i32
}

/// `int WideCharToMultiByte(UINT CodePage, DWORD dwFlags, LPCWCH lpWideCharStr,
/// int cchWideChar, LPSTR lpMultiByteStr, int cbMultiByte, LPCCH lpDefaultChar,
/// LPBOOL lpUsedDefaultChar)`
#[unsafe(no_mangle)]
pub extern "system" fn WideCharToMultiByte(
    cp: u32,
    flags: u32,
    src: Ptr,
    len: i32,
    dst: Ptr,
    cap: i32,
    default: Ptr,
    used_default: Ptr,
) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let default = nt_types::wide(default);
    let used_default = nt_types::wide(used_default);
    let Some(cp) = resolve(cp) else {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    };
    if src == 0 || len == 0 || cap < 0 || (cap > 0 && dst == 0) {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let n = if len < 0 { ptr::wcslen(src) + 1 } else { len as usize };
    let units = GuestSlice::new(GuestPtr::<u16>::new(src), n).iter();
    let capacity = (cap > 0).then_some(cap as usize);
    if cp == CP_UTF8 {
        if default != 0 || used_default != 0 {
            base::set_error(err::INVALID_PARAMETER);
            return 0;
        }
        if flags & !WC_ERR_INVALID_CHARS != 0 {
            base::set_error(err::INVALID_FLAGS);
            return 0;
        }
        let r = utf8::to_utf8(units, capacity, |i, b| {
            if capacity.is_some() {
                GuestPtr::<u8>::new(dst).add(i).write(b);
            }
        });
        if flags & WC_ERR_INVALID_CHARS != 0 && r.status == nt_types::NtStatus::SOME_NOT_MAPPED {
            base::set_error(err::NO_UNICODE_TRANSLATION);
            return 0;
        }
        if r.status == nt_types::NtStatus::BUFFER_TOO_SMALL {
            base::set_error(err::INSUFFICIENT_BUFFER);
            return 0;
        }
        return r.units as i32;
    }
    if capacity.is_some_and(|c| c < n) {
        base::set_error(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    let def = if default != 0 { read_u8(default) } else { cp1252::DEFAULT_CHAR };
    let mut used = false;
    for (i, u) in units.enumerate() {
        let b = match cp {
            CP_ASCII if u < 0x80 => Some(u as u8),
            CP_ASCII => None,
            OEM => cp437::from_unicode(u),
            _ => cp1252::from_unicode(u),
        };
        let b = b.unwrap_or_else(|| {
            used = true;
            def
        });
        if capacity.is_some() {
            GuestPtr::<u8>::new(dst).add(i).write(b);
        }
    }
    if used_default != 0 {
        write_u32(used_default, used as u32);
    }
    n as i32
}

/// `CPINFO` for `cp`: no lead bytes, `?` the default character.
fn cpinfo(cp: u32) -> CpInfo {
    CpInfo { max_char_size: if cp == CP_UTF8 { 4 } else { 1 }, default_char: [b'?', 0], lead_byte: [0; 12], _pad0: 0 }
}

/// The `UnicodeDefaultChar` of the EX forms.
fn unicode_default(cp: u32) -> u16 {
    if cp == CP_UTF8 { 0xFFFD } else { b'?' as u16 }
}

/// `BOOL GetCPInfo(UINT CodePage, LPCPINFO lpCPInfo)`: all 20 bytes, the
/// hole zero.
#[unsafe(no_mangle)]
pub extern "system" fn GetCPInfo(cp: u32, info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let Some(cp) = resolve(cp) else { return fail(err::INVALID_PARAMETER) };
    GuestPtr::<CpInfo>::new(info).write(cpinfo(cp));
    TRUE
}

/// The names Windows gives the code pages.
fn cp_name(cp: u32) -> &'static str {
    match cp {
        ANSI => "1252  (ANSI - Latin I)",
        CP_UTF8 => "65001 (UTF-8)",
        _ => "20127 (US-ASCII)",
    }
}

/// `BOOL GetCPInfoExW(UINT CodePage, DWORD dwFlags, LPCPINFOEXW lpCPInfoEx)`:
/// all 544 bytes, the name's tail zero.
#[unsafe(no_mangle)]
pub extern "system" fn GetCPInfoExW(cp: u32, _flags: u32, info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let Some(cp) = resolve(cp) else { return fail(err::INVALID_PARAMETER) };
    let head = cpinfo(cp);
    let mut name = [0u16; 260];
    for (d, c) in name.iter_mut().zip(cp_name(cp).encode_utf16()) {
        *d = c;
    }
    GuestPtr::<CpInfoExW>::new(info).write(CpInfoExW {
        max_char_size: head.max_char_size,
        default_char: head.default_char,
        lead_byte: head.lead_byte,
        unicode_default_char: unicode_default(cp),
        code_page: cp,
        code_page_name: name,
    });
    TRUE
}

/// `BOOL GetCPInfoExA(UINT CodePage, DWORD dwFlags, LPCPINFOEXA lpCPInfoEx)`:
/// all 284 bytes, the name's tail zero.
#[unsafe(no_mangle)]
pub extern "system" fn GetCPInfoExA(cp: u32, _flags: u32, info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let Some(cp) = resolve(cp) else { return fail(err::INVALID_PARAMETER) };
    let head = cpinfo(cp);
    let mut name = [0u8; 260];
    for (d, c) in name.iter_mut().zip(cp_name(cp).bytes()) {
        *d = c;
    }
    GuestPtr::<CpInfoExA>::new(info).write(CpInfoExA {
        max_char_size: head.max_char_size,
        default_char: head.default_char,
        lead_byte: head.lead_byte,
        unicode_default_char: unicode_default(cp),
        code_page: cp,
        code_page_name: name,
    });
    TRUE
}

// ------------------------------------------------------------ lstr*

/// `int lstrlenW(LPCWSTR lpString)`: NULL is 0.
#[unsafe(no_mangle)]
pub extern "system" fn lstrlenW(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    if s == 0 { 0 } else { ptr::wcslen(s) as i32 }
}

/// `int lstrlenA(LPCSTR lpString)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrlenA(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    if s == 0 { 0 } else { ptr::strlen(s) as i32 }
}

/// `LPWSTR lstrcpyW(LPWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpyW(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == 0 || src == 0 {
        return 0;
    }
    ptr::copy(dst, src, 2 * (ptr::wcslen(src) as u64 + 1));
    dst
}

/// `LPSTR lstrcpyA(LPSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpyA(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == 0 || src == 0 {
        return 0;
    }
    ptr::copy(dst, src, ptr::strlen(src) as u64 + 1);
    dst
}

/// `LPWSTR lstrcpynW(LPWSTR lpString1, LPCWSTR lpString2, int iMaxLength)`: at most
/// `iMaxLength - 1` units and a NUL.
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpynW(dst: Ptr, src: Ptr, max: i32) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == 0 || src == 0 || max <= 0 {
        return 0;
    }
    let (from, to) = (GuestPtr::<u16>::new(src), GuestPtr::<u16>::new(dst));
    let mut i = 0;
    while i + 1 < max as usize {
        let c = from.add(i).read();
        if c == 0 {
            break;
        }
        to.add(i).write(c);
        i += 1;
    }
    to.add(i).write(0);
    dst
}

/// `LPSTR lstrcpynA(LPSTR lpString1, LPCSTR lpString2, int iMaxLength)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpynA(dst: Ptr, src: Ptr, max: i32) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == 0 || src == 0 || max <= 0 {
        return 0;
    }
    let (from, to) = (GuestPtr::<u8>::new(src), GuestPtr::<u8>::new(dst));
    let mut i = 0;
    while i + 1 < max as usize {
        let c = from.add(i).read();
        if c == 0 {
            break;
        }
        to.add(i).write(c);
        i += 1;
    }
    to.add(i).write(0);
    dst
}

/// `LPWSTR lstrcatW(LPWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcatW(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == 0 || src == 0 {
        return 0;
    }
    lstrcpyW(nt_types::narrow(dst + 2 * ptr::wcslen(dst) as u64), nt_types::narrow(src));
    dst
}

/// `LPSTR lstrcatA(LPSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcatA(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == 0 || src == 0 {
        return 0;
    }
    lstrcpyA(nt_types::narrow(dst + ptr::strlen(dst) as u64), nt_types::narrow(src));
    dst
}

fn sign(d: i32) -> i32 {
    d.signum()
}

fn cmp_w(a: u64, b: u64, fold: fn(u16) -> u16) -> i32 {
    match (a, b) {
        (0, 0) => return 0,
        (0, _) => return -1,
        (_, 0) => return 1,
        _ => {}
    }
    let (na, nb) = (ptr::wcslen(a), ptr::wcslen(b));
    let (a, b) = (GuestSlice::new(GuestPtr::<u16>::new(a), na), GuestSlice::new(GuestPtr::<u16>::new(b), nb));
    sign(rtl::compare(a.iter(), b.iter(), fold))
}

fn cmp_a(a: u64, b: u64, fold: fn(u16) -> u16) -> i32 {
    match (a, b) {
        (0, 0) => return 0,
        (0, _) => return -1,
        (_, 0) => return 1,
        _ => {}
    }
    let (na, nb) = (ptr::strlen(a), ptr::strlen(b));
    // Through the ANSI code page (D314), into small buffers; longer
    // strings compare on their first 1024 units.
    let mut ua = [0u16; 1024];
    let mut ub = [0u16; 1024];
    let (mut ka, mut kb) = (0usize, 0usize);
    crate::ansi::decode(a, na, |u| {
        if ka < ua.len() {
            ua[ka] = u;
            ka += 1;
        }
    });
    crate::ansi::decode(b, nb, |u| {
        if kb < ub.len() {
            ub[kb] = u;
            kb += 1;
        }
    });
    sign(rtl::compare(ua[..ka].iter().copied(), ub[..kb].iter().copied(), fold))
}

/// `int lstrcmpW(LPCWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpW(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    cmp_w(a, b, |c| c)
}

/// `int lstrcmpiW(LPCWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpiW(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    cmp_w(a, b, rtl::case::upcase)
}

/// `int lstrcmpA(LPCSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpA(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    cmp_a(a, b, |c| c)
}

/// `int lstrcmpiA(LPCSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpiA(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    cmp_a(a, b, rtl::case::upcase)
}

// ------------------------------------------------------------ uaw_*

/// `int uaw_lstrlenW(PCUWSTR String)`: unaligned strings are fine anyway.
#[unsafe(no_mangle)]
pub extern "system" fn uaw_lstrlenW(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    lstrlenW(nt_types::narrow(s))
}

/// `int uaw_lstrcmpW(PCUWSTR String1, PCUWSTR String2)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_lstrcmpW(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    lstrcmpW(nt_types::narrow(a), nt_types::narrow(b))
}

/// `int uaw_lstrcmpiW(PCUWSTR String1, PCUWSTR String2)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_lstrcmpiW(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    lstrcmpiW(nt_types::narrow(a), nt_types::narrow(b))
}

/// `size_t uaw_wcslen(PCUWSTR String)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcslen(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    ptr::wcslen(s) as u64
}

/// `PUWSTR uaw_wcscpy(PUWSTR Destination, PCUWSTR Source)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcscpy(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    lstrcpyW(nt_types::narrow(dst), nt_types::narrow(src))
}

/// `int uaw_wcsicmp(PCUWSTR String1, PCUWSTR String2)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcsicmp(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    lstrcmpiW(nt_types::narrow(a), nt_types::narrow(b))
}

/// `PUWSTR uaw_wcschr(PCUWSTR String, WCHAR Character)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcschr(s: Ptr, c: u16) -> u64 {
    let s = nt_types::wide(s);
    let n = ptr::wcslen(s) as u64;
    (0..=n).map(|i| s + 2 * i).find(|&p| read_u16(p) == c).unwrap_or(0)
}

/// `PUWSTR uaw_wcsrchr(PCUWSTR String, WCHAR Character)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcsrchr(s: Ptr, c: u16) -> u64 {
    let s = nt_types::wide(s);
    let n = ptr::wcslen(s) as u64;
    (0..=n).rev().map(|i| s + 2 * i).find(|&p| read_u16(p) == c).unwrap_or(0)
}
