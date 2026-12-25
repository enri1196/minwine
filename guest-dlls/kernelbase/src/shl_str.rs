//! shlwapi's string functions (`api-ms-win-downlevel-shlwapi-l1-1-0`, M11,
//! D1324): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::strs`' over the caller's buffers; the comparisons that sort as
//! people do are `CompareString`'s.
//!
//! A NULL string is answered as an absent one, without a fault (inferred):
//! nothing is found in it, its length is 0, it sorts before every other.

use guest_common::ptr::{self, GuestPtr};
use guest_common::{exports, exports_aw};
use nt_types::narrow;
use shell::strs;
use shell::text::Text;

use crate::nls;
use crate::pathcch::G;

const FALSE: u32 = 0;
const NORM_IGNORECASE: u32 = 1;
const SORT_DIGITSASNUMBERS: u32 = 8;
const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
const CT_CTYPE1: u32 = 1;
const C1_SPACE: u16 = 8;

pub(crate) fn g(p: u64, wide: bool) -> G {
    G { p, wide }
}

/// The address of unit `i` of the string at `p`, 0 for none.
fn addr(p: u64, wide: bool, i: Option<usize>) -> u64 {
    i.map_or(0, |i| g(p, wide).at_addr(i))
}

/// The upper case of a unit: a byte's is that of its character in code page
/// 1252, and ASCII's alone in UTF-8, where a byte of a longer sequence is no
/// character.
pub(crate) fn fold(wide: bool) -> impl Fn(u16) -> u16 + Copy {
    let utf8 = !wide && crate::ansi::utf8();
    move |c| match c {
        0..0x80 => shell::text::upper(c),
        _ if utf8 => c,
        _ if wide => rtl::case::upcase(c),
        _ => rtl::case::upcase(rtl::cp1252::to_unicode(c as u8)),
    }
}

/// Do two units match, their case ignored with `ignore`?
fn matcher(wide: bool, ignore: bool) -> impl Fn(u16, u16) -> bool + Copy {
    let f = fold(wide);
    move |a, b| a == b || (ignore && f(a) == f(b))
}

/// The character a `Str*Chr` function looks for: the A forms take a `WORD`,
/// whose high byte is a double-byte character's second (none here).
fn wanted(c: u16, wide: bool) -> u16 {
    if wide { c } else { c & 0xFF }
}

fn chr(t: u64, c: u16, max: Option<u32>, wide: bool, ignore: bool) -> u64 {
    if t == 0 {
        return 0;
    }
    let (c, eq) = (wanted(c, wide), matcher(wide, ignore));
    addr(t, wide, strs::find_unit(&g(t, wide), max.map(|m| m as usize), |u| eq(u, c)))
}

/// The units of `t` before `end`, or all of them when it is NULL (Learn). An
/// end before the start is an empty text (inferred).
fn before(t: u64, end: u64, wide: bool) -> usize {
    match end {
        0 => g(t, wide).len(),
        _ => (end.saturating_sub(t) >> u32::from(wide)) as usize,
    }
}

fn rchr(t: u64, end: u64, c: u16, wide: bool, ignore: bool) -> u64 {
    if t == 0 {
        return 0;
    }
    let (c, eq) = (wanted(c, wide), matcher(wide, ignore));
    addr(t, wide, strs::rfind_unit(&g(t, wide), before(t, end, wide), |u| eq(u, c)))
}

fn find(t: u64, s: u64, max: Option<u32>, wide: bool, ignore: bool) -> u64 {
    if t == 0 || s == 0 {
        return 0;
    }
    let at = strs::find_str(&g(t, wide), max.map(|m| m as usize), &g(s, wide), matcher(wide, ignore));
    addr(t, wide, at)
}

fn cspan(t: u64, set: u64, wide: bool, ignore: bool) -> i32 {
    if t == 0 || set == 0 {
        return 0;
    }
    strs::cspan(&g(t, wide), &g(set, wide), matcher(wide, ignore)) as i32
}

/// `CompareString` in the thread's locale of the first `n` units of each
/// string, or of all of them: less than, equal to or greater than 0. A
/// negative count is no units (inferred).
fn compare(a: u64, b: u64, n: Option<i32>, flags: u32, wide: bool) -> i32 {
    if a == 0 || b == 0 {
        return i32::from(a != 0) - i32::from(b != 0);
    }
    let len = |s: u64| n.map_or(-1, |n| strs::bounded(&g(s, wide), n.max(0) as usize) as i32);
    let lcid = nls::GetThreadLocale();
    let r = if wide {
        nls::CompareStringW(lcid, flags, narrow(a), len(a), narrow(b), len(b))
    } else {
        nls::CompareStringA(lcid, flags | LOCALE_USE_CP_ACP, narrow(a), len(a), narrow(b), len(b))
    };
    // CSTR_LESS_THAN is 1, CSTR_EQUAL 2; 0, a failure, has no answer here and
    // counts as different.
    r - 2
}

/// The body of the `StrCmp*C*` functions, which compare the units.
fn compare_c(a: u64, b: u64, n: Option<i32>, fold: bool, wide: bool) -> i32 {
    if a == 0 || b == 0 {
        return i32::from(a != 0) - i32::from(b != 0);
    }
    strs::compare_c(&g(a, wide), &g(b, wide), n.map(|n| n.max(0) as usize), fold)
}

fn number(t: u64, hex: bool, wide: bool) -> Option<i64> {
    if t == 0 { None } else { strs::to_int(&g(t, wide), hex) }
}

/// Whether `c` is white space: `GetStringType`'s `C1_SPACE` (Learn names no
/// table: inferred).
fn is_space(c: u16) -> u32 {
    let mut kind = 0u16;
    let mut c = c;
    nls::GetStringTypeW(CT_CTYPE1, narrow(ptr::addr_of(&mut c)), 1, narrow(ptr::addr_of(&mut kind)));
    u32::from(kind & C1_SPACE != 0)
}

exports_aw! {
    /// `PTSTR StrChr(PCTSTR pszStart, WORD|WCHAR wMatch)`
    fn StrChrA/StrChrW(t: Ptr, c: u16; wide) -> u64 { chr(t, c, None, wide, false) }
    /// `PTSTR StrChrI(PCTSTR pszStart, WORD|WCHAR wMatch)`
    fn StrChrIA/StrChrIW(t: Ptr, c: u16; wide) -> u64 { chr(t, c, None, wide, true) }
    /// `PTSTR StrRChr(PCTSTR pszStart, PCTSTR pszEnd, WORD|WCHAR wMatch)`
    fn StrRChrA/StrRChrW(t: Ptr, end: Ptr, c: u16; wide) -> u64 { rchr(t, end, c, wide, false) }
    /// `PTSTR StrRChrI(PCTSTR pszStart, PCTSTR pszEnd, WORD|WCHAR wMatch)`
    fn StrRChrIA/StrRChrIW(t: Ptr, end: Ptr, c: u16; wide) -> u64 { rchr(t, end, c, wide, true) }
    /// `PTSTR StrStr(PCTSTR pszFirst, PCTSTR pszSrch)`
    fn StrStrA/StrStrW(t: Ptr, s: Ptr; wide) -> u64 { find(t, s, None, wide, false) }
    /// `PTSTR StrStrI(PCTSTR pszFirst, PCTSTR pszSrch)`
    fn StrStrIA/StrStrIW(t: Ptr, s: Ptr; wide) -> u64 { find(t, s, None, wide, true) }
    /// `PTSTR StrRStrI(PCTSTR pszSource, PCTSTR pszLast, PCTSTR pszSrch)`: the
    /// last occurrence that ends before `pszLast` (inferred; Learn says
    /// that the character there "is not included in the search").
    fn StrRStrIA/StrRStrIW(t: Ptr, end: Ptr, s: Ptr; wide) -> u64 {
        if t == 0 || s == 0 {
            return 0;
        }
        addr(t, wide, strs::rfind_str(&g(t, wide), before(t, end, wide), &g(s, wide), matcher(wide, true)))
    }
    /// `int StrSpn(PCTSTR psz, PCTSTR pszSet)`
    fn StrSpnA/StrSpnW(t: Ptr, set: Ptr; wide) -> i32 {
        if t == 0 || set == 0 { 0 } else { strs::span(&g(t, wide), &g(set, wide)) as i32 }
    }
    /// `int StrCSpn(PCTSTR pszStr, PCTSTR pszSet)`
    fn StrCSpnA/StrCSpnW(t: Ptr, set: Ptr; wide) -> i32 { cspan(t, set, wide, false) }
    /// `int StrCSpnI(PCTSTR pszStr, PCTSTR pszSet)`
    fn StrCSpnIA/StrCSpnIW(t: Ptr, set: Ptr; wide) -> i32 { cspan(t, set, wide, true) }
    /// `PTSTR StrPBrk(PTSTR psz, PCTSTR pszSet)`
    fn StrPBrkA/StrPBrkW(t: Ptr, set: Ptr; wide) -> u64 {
        if t == 0 || set == 0 { 0 } else { addr(t, wide, strs::pbrk(&g(t, wide), &g(set, wide))) }
    }
    /// `PTSTR StrDup(PCTSTR pszSrch)`: a copy the caller gives to `LocalFree`
    /// (Learn).
    fn StrDupA/StrDupW(t: Ptr; wide) -> u64 {
        if t == 0 {
            return 0;
        }
        let bytes = (g(t, wide).len() as u64 + 1) << u32::from(wide);
        crate::memory::LocalBlock::new(bytes).map_or(0, |copy| {
            ptr::copy(copy.addr(), t, bytes);
            copy.into_raw()
        })
    }
    /// `PTSTR StrCatBuff(PTSTR pszDest, PCTSTR pszSrc, int cchDestBuffSize)`
    fn StrCatBuffA/StrCatBuffW(dst: Ptr, src: Ptr, cch: i32; wide) -> u64 {
        if dst != 0 && src != 0 {
            strs::cat_buff(&mut g(dst, wide), &g(src, wide), cch.max(0) as usize);
        }
        dst
    }
    /// `BOOL StrTrim(PTSTR psz, PCTSTR pszTrimChars)`
    fn StrTrimA/StrTrimW(t: Ptr, set: Ptr; wide) -> u32 {
        u32::from(t != 0 && set != 0 && strs::trim(&mut g(t, wide), &g(set, wide)))
    }
    /// `int StrToInt(PCTSTR pszSrc)`: 0 without a number (Learn).
    fn StrToIntA/StrToIntW(t: Ptr; wide) -> i32 { number(t, false, wide).unwrap_or(0) as i32 }
    /// `BOOL StrToIntEx(PCTSTR pszString, STIF_FLAGS dwFlags, int *piRet)`
    fn StrToIntExA/StrToIntExW(t: Ptr, flags: u32, out: Ptr; wide) -> u32 {
        let n = number(t, flags & STIF_SUPPORT_HEX != 0, wide);
        if out == 0 {
            return FALSE;
        }
        // Without a number the result is 0 (inferred).
        ptr::write_u32(out, n.unwrap_or(0) as u32);
        u32::from(n.is_some())
    }
    /// `BOOL StrToInt64Ex(PCTSTR pszString, STIF_FLAGS dwFlags, LONGLONG
    /// *pllRet)`
    fn StrToInt64ExA/StrToInt64ExW(t: Ptr, flags: u32, out: Ptr; wide) -> u32 {
        let n = number(t, flags & STIF_SUPPORT_HEX != 0, wide);
        if out == 0 {
            return FALSE;
        }
        ptr::write_u64(out, n.unwrap_or(0) as u64);
        u32::from(n.is_some())
    }
    /// `int StrCmpN(PCTSTR psz1, PCTSTR psz2, int nChar)`
    fn StrCmpNA/StrCmpNW(a: Ptr, b: Ptr, n: i32; wide) -> i32 { compare(a, b, Some(n), 0, wide) }
    /// `int StrCmpNI(PCTSTR psz1, PCTSTR psz2, int nChar)`
    fn StrCmpNIA/StrCmpNIW(a: Ptr, b: Ptr, n: i32; wide) -> i32 { compare(a, b, Some(n), NORM_IGNORECASE, wide) }
    /// `BOOL StrIsIntlEqual(BOOL fCaseSens, PCTSTR pszString1, PCTSTR
    /// pszString2, int nChar)`
    fn StrIsIntlEqualA/StrIsIntlEqualW(case: u32, a: Ptr, b: Ptr, n: i32; wide) -> u32 {
        u32::from(compare(a, b, Some(n), if case != 0 { 0 } else { NORM_IGNORECASE }, wide) == 0)
    }
    /// `int StrCmpC(PCTSTR pszStr1, PCTSTR pszStr2)`
    fn StrCmpCA/StrCmpCW(a: Ptr, b: Ptr; wide) -> i32 { compare_c(a, b, None, false, wide) }
    /// `int StrCmpIC(PCTSTR pszStr1, PCTSTR pszStr2)`
    fn StrCmpICA/StrCmpICW(a: Ptr, b: Ptr; wide) -> i32 { compare_c(a, b, None, true, wide) }
    /// `int StrCmpNC(PCTSTR pszStr1, PCTSTR pszStr2, int nChar)`
    fn StrCmpNCA/StrCmpNCW(a: Ptr, b: Ptr, n: i32; wide) -> i32 { compare_c(a, b, Some(n), false, wide) }
    /// `int StrCmpNIC(PCTSTR pszStr1, PCTSTR pszStr2, int nChar)`
    fn StrCmpNICA/StrCmpNICW(a: Ptr, b: Ptr, n: i32; wide) -> i32 { compare_c(a, b, Some(n), true, wide) }
}

const STIF_SUPPORT_HEX: u32 = 1;

exports! {
    /// `PWSTR StrChrNW(PCWSTR pszStart, WCHAR wMatch, UINT cchMax)`
    fn StrChrNW(t: Ptr, c: u16, max: u32) -> u64 { chr(t, c, Some(max), true, false) }
    /// `PWSTR StrChrNIW(PCWSTR pszStart, WCHAR wMatch, UINT cchMax)`
    fn StrChrNIW(t: Ptr, c: u16, max: u32) -> u64 { chr(t, c, Some(max), true, true) }
    /// `PWSTR StrStrNW(PCWSTR pszFirst, PCWSTR pszSrch, UINT cchMax)`
    fn StrStrNW(t: Ptr, s: Ptr, max: u32) -> u64 { find(t, s, Some(max), true, false) }
    /// `PWSTR StrStrNIW(PCWSTR pszFirst, PCWSTR pszSrch, UINT cchMax)`
    fn StrStrNIW(t: Ptr, s: Ptr, max: u32) -> u64 { find(t, s, Some(max), true, true) }
    /// `int StrCmpW(PCWSTR psz1, PCWSTR psz2)`
    fn StrCmpW(a: Ptr, b: Ptr) -> i32 { compare(a, b, None, 0, true) }
    /// `int StrCmpIW(PCWSTR psz1, PCWSTR psz2)`
    fn StrCmpIW(a: Ptr, b: Ptr) -> i32 { compare(a, b, None, NORM_IGNORECASE, true) }
    /// `int StrCmpLogicalW(PCWSTR psz1, PCWSTR psz2)`: digits by their value,
    /// case ignored (Learn); `CompareString`'s `SORT_DIGITSASNUMBERS`, which
    /// Explorer's order is described with (inferred).
    fn StrCmpLogicalW(a: Ptr, b: Ptr) -> i32 {
        compare(a, b, None, NORM_IGNORECASE | SORT_DIGITSASNUMBERS, true)
    }
    /// `PWSTR StrCpyNW(PWSTR pszDst, PCWSTR pszSrc, int cchMax)`: a NULL source
    /// is an empty string (inferred).
    fn StrCpyNW(dst: Ptr, src: Ptr, cch: i32) -> u64 {
        if dst != 0 && cch > 0 {
            match src {
                0 => GuestPtr::<u16>::new(dst).write(0),
                _ => strs::copy_n(&mut g(dst, true), &g(src, true), cch as usize),
            }
        }
        dst
    }
    /// `DWORD StrCatChainW(PWSTR pszDst, DWORD cchDst, DWORD ichAt, PCWSTR
    /// pszSrc)`: `ichAt` -1 is the end of the text (Learn).
    fn StrCatChainW(dst: Ptr, cch: u32, at: u32, src: Ptr) -> u32 {
        if dst == 0 || src == 0 {
            return at;
        }
        let at = (at != u32::MAX).then_some(at as usize);
        strs::cat_chain(&mut g(dst, true), cch as usize, at, &g(src, true)) as u32
    }
    /// `BOOL IsCharSpaceW(WCHAR wch)`
    fn IsCharSpaceW(c: u16) -> u32 { is_space(c) }
    /// `BOOL IsCharSpaceA(CHAR wch)`: the byte in the ANSI code page. A byte
    /// from 0x80 on is part of a longer character in UTF-8, no space.
    fn IsCharSpaceA(c: u8) -> u32 {
        if c >= 0x80 && crate::ansi::utf8() { FALSE } else { is_space(rtl::cp1252::to_unicode(c)) }
    }
}
