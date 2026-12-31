//! shlwapi's string functions (`api-ms-win-downlevel-shlwapi-l1-1-0`, M11,
//! D1324, D1450): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::strs`' over the caller's buffers; the comparisons that sort as
//! people do are `CompareString`'s.
//!
//! A NULL string is answered as an absent one, without a fault (inferred):
//! nothing is found in it, its length is 0, it sorts before every other.

use shell::strs;

use crate::ansi::Page;
use crate::memory::LocalBlock;
use crate::nls;
use crate::ptr::{GuestPtr, GuestSlice, copy_places, keeping};
use crate::shl_text::{FALSE, InPlace, Unit, measured, place, widths};

const NORM_IGNORECASE: u32 = 1;
const SORT_DIGITSASNUMBERS: u32 = 8;
const STIF_SUPPORT_HEX: u32 = 1;

/// The upper case of a unit: a byte's is that of its character in code page
/// 1252, and ASCII's alone in UTF-8, where a byte of a longer sequence is no
/// character.
pub(crate) fn fold<T: Unit>() -> impl Fn(u16) -> u16 + Copy {
    let utf8 = !T::WIDE && crate::ansi::utf8();
    move |c| match c {
        0..0x80 => shell::text::upper(c),
        _ if utf8 => c,
        _ if T::WIDE => rtl::case::upcase(c),
        _ => rtl::case::upcase(rtl::cp1252::to_unicode(c as u8)),
    }
}

/// How a search takes two letters that differ in case alone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Kept,
    Ignored,
}

/// Do two units match?
fn matcher<T: Unit>(case: Case) -> impl Fn(u16, u16) -> bool + Copy {
    let f = fold::<T>();
    move |a, b| a == b || (case == Case::Ignored && f(a) == f(b))
}

/// What a `Str*Chr` function takes for `c`: the A forms take a `WORD`,
/// whose high byte is a double-byte character's second (none here).
fn wanted<T: Unit>(c: u16, case: Case) -> impl Fn(u16) -> bool {
    let (c, same) = (T::of(c).into(), matcher::<T>(case));
    move |unit| same(unit, c)
}

fn chr<T: Unit>(text: GuestPtr<T>, c: u16, most: Option<u32>, case: Case) -> GuestPtr<T> {
    if text.is_null() {
        return text;
    }
    place(text, strs::find_unit(&InPlace(text), most.map(|n| n as usize), wanted::<T>(c, case)))
}

/// The units of `text` before `end`, or all of them when it is NULL (Learn). An
/// end before the start is an empty text (inferred).
fn before<T: Unit>(text: GuestPtr<T>, end: GuestPtr<T>) -> usize {
    if end.is_null() { T::length(text) } else { end.count_from(text) }
}

fn rchr<T: Unit>(text: GuestPtr<T>, end: GuestPtr<T>, c: u16, case: Case) -> GuestPtr<T> {
    if text.is_null() {
        return text;
    }
    place(text, strs::rfind_unit(&InPlace(text), before(text, end), wanted::<T>(c, case)))
}

fn find<T: Unit>(text: GuestPtr<T>, what: GuestPtr<T>, most: Option<u32>, case: Case) -> GuestPtr<T> {
    if text.is_null() || what.is_null() {
        return GuestPtr::null();
    }
    let most = most.map(|n| n as usize);
    place(text, strs::find_str(&InPlace(text), most, &InPlace(what), matcher::<T>(case)))
}

/// What `count` says of a text and a set of characters; 0 without one of them.
fn counted<T: Unit>(text: GuestPtr<T>, set: GuestPtr<T>, count: impl FnOnce(&InPlace<T>, &InPlace<T>) -> usize) -> i32 {
    if text.is_null() || set.is_null() { 0 } else { count(&InPlace(text), &InPlace(set)) as i32 }
}

/// The order of NULL and a text, if one of the two is NULL.
fn without_text<T>(a: GuestPtr<T>, b: GuestPtr<T>) -> Option<i32> {
    (a.is_null() || b.is_null()).then(|| i32::from(!a.is_null()) - i32::from(!b.is_null()))
}

/// `CompareString` of the first `n` units of each string, or of all of them: less
/// than, equal to or greater than 0. A negative count is no units (inferred).
fn compare<T: Unit>(a: GuestPtr<T>, b: GuestPtr<T>, n: Option<i32>, flags: u32) -> i32 {
    /// Without memory there is no answer, and it counts as different.
    const DIFFERENT: i32 = -2;
    without_text(a, b).unwrap_or_else(|| {
        let len = |text| n.map_or(-1, |n| strs::bounded(&InPlace(text), n.max(0) as usize) as i32);
        nls::compare(flags, Page::process(), (a, len(a)), (b, len(b))).map_or(DIFFERENT, |order| order as i32)
    })
}

/// The body of the `StrCmp*C*` functions, which compare the units.
fn compare_c<T: Unit>(a: GuestPtr<T>, b: GuestPtr<T>, n: Option<i32>, case: Case) -> i32 {
    without_text(a, b).unwrap_or_else(|| {
        let n = n.map(|n| n.max(0) as usize);
        strs::compare_c(&InPlace(a), &InPlace(b), n, case == Case::Ignored)
    })
}

/// The number that the text begins with.
fn number<T: Unit>(text: GuestPtr<T>, flags: u32) -> Option<i64> {
    if text.is_null() { None } else { strs::to_int(&InPlace(text), flags & STIF_SUPPORT_HEX != 0) }
}

widths! {
    /// `PTSTR StrChr(PCTSTR pszStart, WORD|WCHAR wMatch)`
    fn StrChrA/StrChrW(text: GuestPtr<T>, c: u16) -> GuestPtr<T> {
        chr(text, c, None, Case::Kept)
    }
    /// `PTSTR StrChrI(PCTSTR pszStart, WORD|WCHAR wMatch)`
    fn StrChrIA/StrChrIW(text: GuestPtr<T>, c: u16) -> GuestPtr<T> {
        chr(text, c, None, Case::Ignored)
    }
    /// `PTSTR StrRChr(PCTSTR pszStart, PCTSTR pszEnd, WORD|WCHAR wMatch)`
    fn StrRChrA/StrRChrW(text: GuestPtr<T>, end: GuestPtr<T>, c: u16) -> GuestPtr<T> {
        rchr(text, end, c, Case::Kept)
    }
    /// `PTSTR StrRChrI(PCTSTR pszStart, PCTSTR pszEnd, WORD|WCHAR wMatch)`
    fn StrRChrIA/StrRChrIW(text: GuestPtr<T>, end: GuestPtr<T>, c: u16) -> GuestPtr<T> {
        rchr(text, end, c, Case::Ignored)
    }
    /// `PTSTR StrStr(PCTSTR pszFirst, PCTSTR pszSrch)`
    fn StrStrA/StrStrW(text: GuestPtr<T>, what: GuestPtr<T>) -> GuestPtr<T> {
        find(text, what, None, Case::Kept)
    }
    /// `PTSTR StrStrI(PCTSTR pszFirst, PCTSTR pszSrch)`
    fn StrStrIA/StrStrIW(text: GuestPtr<T>, what: GuestPtr<T>) -> GuestPtr<T> {
        find(text, what, None, Case::Ignored)
    }
    /// `PTSTR StrRStrI(PCTSTR pszSource, PCTSTR pszLast, PCTSTR pszSrch)`: the
    /// last occurrence that starts before `pszLast` ([`strs::rfind_str`]).
    fn StrRStrIA/StrRStrIW(text: GuestPtr<T>, end: GuestPtr<T>, what: GuestPtr<T>) -> GuestPtr<T> {
        if text.is_null() || what.is_null() {
            return GuestPtr::null();
        }
        let same = matcher::<T>(Case::Ignored);
        place(text, strs::rfind_str(&InPlace(text), before(text, end), &InPlace(what), same))
    }
    /// `int StrSpn(PCTSTR psz, PCTSTR pszSet)`
    fn StrSpnA/StrSpnW(text: GuestPtr<T>, set: GuestPtr<T>) -> i32 {
        counted(text, set, strs::span)
    }
    /// `int StrCSpn(PCTSTR pszStr, PCTSTR pszSet)`
    fn StrCSpnA/StrCSpnW(text: GuestPtr<T>, set: GuestPtr<T>) -> i32 {
        counted(text, set, |text, set| strs::cspan(text, set, matcher::<T>(Case::Kept)))
    }
    /// `int StrCSpnI(PCTSTR pszStr, PCTSTR pszSet)`
    fn StrCSpnIA/StrCSpnIW(text: GuestPtr<T>, set: GuestPtr<T>) -> i32 {
        counted(text, set, |text, set| strs::cspan(text, set, matcher::<T>(Case::Ignored)))
    }
    /// `PTSTR StrPBrk(PTSTR psz, PCTSTR pszSet)`
    fn StrPBrkA/StrPBrkW(text: GuestPtr<T>, set: GuestPtr<T>) -> GuestPtr<T> {
        if text.is_null() || set.is_null() {
            return GuestPtr::null();
        }
        place(text, strs::pbrk(&InPlace(text), &InPlace(set)))
    }
    /// `PTSTR StrDup(PCTSTR pszSrch)`: a copy the caller gives to `LocalFree`
    /// (Learn).
    fn StrDupA/StrDupW(text: GuestPtr<T>) -> GuestPtr<T> {
        if text.is_null() {
            return text;
        }
        let text = measured(text);
        let bytes = GuestSlice::new(text.ptr(), text.len() + 1).byte_len();
        let Some(block) = LocalBlock::new(bytes as u64) else { return GuestPtr::null() };
        let to = block.ptr::<T>();
        let (block, ()) = keeping(block, |_| copy_places(to, text.ptr(), text.len()));
        to.add(text.len()).write(T::default());
        block.into_ptr()
    }
    /// `PTSTR StrCatBuff(PTSTR pszDest, PCTSTR pszSrc, int cchDestBuffSize)`
    fn StrCatBuffA/StrCatBuffW(to: GuestPtr<T>, text: GuestPtr<T>, size: i32) -> GuestPtr<T> {
        if !to.is_null() && !text.is_null() {
            strs::cat_buff(&mut InPlace(to), &InPlace(text), size.max(0) as usize);
        }
        to
    }
    /// `BOOL StrTrim(PTSTR psz, PCTSTR pszTrimChars)`
    fn StrTrimA/StrTrimW(text: GuestPtr<T>, set: GuestPtr<T>) -> u32 {
        (!text.is_null() && !set.is_null() && strs::trim(&mut InPlace(text), &InPlace(set))).into()
    }
    /// `int StrToInt(PCTSTR pszSrc)`: 0 without a number (Learn).
    fn StrToIntA/StrToIntW(text: GuestPtr<T>) -> i32 {
        if text.is_null() { 0 } else { strs::to_int_plain(&InPlace(text)).unwrap_or(0) as i32 }
    }
    /// `BOOL StrToIntEx(PCTSTR pszString, STIF_FLAGS dwFlags, int *piRet)`: without a
    /// number the result is 0 (run 51923981536).
    fn StrToIntExA/StrToIntExW(text: GuestPtr<T>, flags: u32, to: GuestPtr<i32>) -> u32 {
        if to.is_null() {
            return FALSE;
        }
        let number = number(text, flags);
        to.write(number.unwrap_or(0) as i32);
        number.is_some().into()
    }
    /// `BOOL StrToInt64Ex(PCTSTR pszString, STIF_FLAGS dwFlags, LONGLONG
    /// *pllRet)`
    fn StrToInt64ExA/StrToInt64ExW(text: GuestPtr<T>, flags: u32, to: GuestPtr<i64>) -> u32 {
        if to.is_null() {
            return FALSE;
        }
        let number = number(text, flags);
        to.write(number.unwrap_or(0));
        number.is_some().into()
    }
    /// `int StrCmpN(PCTSTR psz1, PCTSTR psz2, int nChar)`
    fn StrCmpNA/StrCmpNW(a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> i32 {
        compare(a, b, Some(n), 0)
    }
    /// `int StrCmpNI(PCTSTR psz1, PCTSTR psz2, int nChar)`
    fn StrCmpNIA/StrCmpNIW(a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> i32 {
        compare(a, b, Some(n), NORM_IGNORECASE)
    }
    /// `BOOL StrIsIntlEqual(BOOL fCaseSens, PCTSTR pszString1, PCTSTR
    /// pszString2, int nChar)`
    fn StrIsIntlEqualA/StrIsIntlEqualW(case: u32, a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> u32 {
        (compare(a, b, Some(n), if case != 0 { 0 } else { NORM_IGNORECASE }) == 0).into()
    }
    /// `int StrCmpC(PCTSTR pszStr1, PCTSTR pszStr2)`
    fn StrCmpCA/StrCmpCW(a: GuestPtr<T>, b: GuestPtr<T>) -> i32 {
        compare_c(a, b, None, Case::Kept)
    }
    /// `int StrCmpIC(PCTSTR pszStr1, PCTSTR pszStr2)`
    fn StrCmpICA/StrCmpICW(a: GuestPtr<T>, b: GuestPtr<T>) -> i32 {
        compare_c(a, b, None, Case::Ignored)
    }
    /// `int StrCmpNC(PCTSTR pszStr1, PCTSTR pszStr2, int nChar)`
    fn StrCmpNCA/StrCmpNCW(a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> i32 {
        compare_c(a, b, Some(n), Case::Kept)
    }
    /// `int StrCmpNIC(PCTSTR pszStr1, PCTSTR pszStr2, int nChar)`
    fn StrCmpNICA/StrCmpNICW(a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> i32 {
        compare_c(a, b, Some(n), Case::Ignored)
    }
}

/// `PWSTR StrChrNW(PCWSTR pszStart, WCHAR wMatch, UINT cchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn StrChrNW(text: GuestPtr<u16>, c: u16, most: u32) -> GuestPtr<u16> {
    chr(text, c, Some(most), Case::Kept)
}

/// `PWSTR StrChrNIW(PCWSTR pszStart, WCHAR wMatch, UINT cchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn StrChrNIW(text: GuestPtr<u16>, c: u16, most: u32) -> GuestPtr<u16> {
    chr(text, c, Some(most), Case::Ignored)
}

/// `PWSTR StrStrNW(PCWSTR pszFirst, PCWSTR pszSrch, UINT cchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn StrStrNW(text: GuestPtr<u16>, what: GuestPtr<u16>, most: u32) -> GuestPtr<u16> {
    find(text, what, Some(most), Case::Kept)
}

/// `PWSTR StrStrNIW(PCWSTR pszFirst, PCWSTR pszSrch, UINT cchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn StrStrNIW(text: GuestPtr<u16>, what: GuestPtr<u16>, most: u32) -> GuestPtr<u16> {
    find(text, what, Some(most), Case::Ignored)
}

/// `int StrCmpW(PCWSTR psz1, PCWSTR psz2)`
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    compare(a, b, None, 0)
}

/// `int StrCmpIW(PCWSTR psz1, PCWSTR psz2)`
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpIW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    compare(a, b, None, NORM_IGNORECASE)
}

/// `int StrCmpLogicalW(PCWSTR psz1, PCWSTR psz2)`: digits by their value,
/// case ignored (Learn); `CompareString`'s `SORT_DIGITSASNUMBERS`, which
/// Explorer's order is described with (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpLogicalW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    compare(a, b, None, NORM_IGNORECASE | SORT_DIGITSASNUMBERS)
}

/// `PWSTR StrCpyNW(PWSTR pszDst, PCWSTR pszSrc, int cchMax)`: a NULL source
/// is an empty string (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn StrCpyNW(to: GuestPtr<u16>, text: GuestPtr<u16>, size: i32) -> GuestPtr<u16> {
    if !to.is_null() && size > 0 {
        if text.is_null() {
            to.write(0);
        } else {
            strs::copy_n(&mut InPlace(to), &InPlace(text), size as usize);
        }
    }
    to
}

/// `DWORD StrCatChainW(PWSTR pszDst, DWORD cchDst, DWORD ichAt, PCWSTR
/// pszSrc)`: `ichAt` -1 is the end of the text (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn StrCatChainW(to: GuestPtr<u16>, size: u32, at: u32, text: GuestPtr<u16>) -> u32 {
    if to.is_null() || text.is_null() {
        return at;
    }
    let at = (at != u32::MAX).then_some(at as usize);
    strs::cat_chain(&mut InPlace(to), size as usize, at, &InPlace(text)) as u32
}

/// Whether `c` is white space: `GetStringType`'s `C1_SPACE` (Learn names no
/// table: inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsCharSpaceW(c: u16) -> u32 {
    nls::is_space(c).into()
}

/// `BOOL IsCharSpaceA(CHAR wch)`: the byte in the ANSI code page. A byte
/// from 0x80 on is part of a longer character in UTF-8, no space.
#[unsafe(no_mangle)]
pub extern "system" fn IsCharSpaceA(c: u8) -> u32 {
    if c >= 0x80 && crate::ansi::utf8() { FALSE } else { IsCharSpaceW(rtl::cp1252::to_unicode(c)) }
}
