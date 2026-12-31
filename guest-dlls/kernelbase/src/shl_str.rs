//! shlwapi's string functions (`api-ms-win-downlevel-shlwapi-l1-1-0`, M11,
//! D1324, D1450): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::strs`' over the caller's buffers; the comparisons that sort as
//! people do are `CompareString`'s.
//!
//! A NULL string is answered as an absent one where Windows does so (runs B38 and B39):
//! nothing is found in it and its length is 0. Elsewhere it faults.

use core::cmp::Ordering;

use crt::windows_collation::{Letter, same_letter};
use shell::strs;

use crate::ansi::Page;
use crate::answer::or;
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
pub(crate) enum Case {
    Kept,
    Ignored,
}

/// The character that a unit is, but in UTF-8.
fn character<T: Unit>(c: u16) -> u16 {
    if T::WIDE { c } else { rtl::cp1252::to_unicode(c as u8) }
}

/// Do two units match? Without regard to case it is `CompareString` that says so, of the
/// two alone: `^` is U+02C6 then (run B39).
pub(crate) fn matcher<T: Unit>(case: Case) -> impl Fn(u16, u16) -> bool + Copy {
    let utf8 = !T::WIDE && crate::ansi::utf8();
    move |a, b| {
        a == b
            || match (case, a < 0x80 && b < 0x80) {
                (Case::Kept, _) => false,
                (Case::Ignored, true) => shell::text::upper(a) == shell::text::upper(b),
                (Case::Ignored, false) if utf8 => false,
                (Case::Ignored, false) => same_letter(character::<T>(a), character::<T>(b)),
            }
    }
}

/// What a `Str*Chr` function takes for `c`: the A forms take a `WORD`,
/// whose high byte is a double-byte character's second (none here). It answers as
/// [`matcher`] does, and looks at `c` once.
fn wanted<T: Unit>(c: u16, case: Case) -> impl Fn(u16) -> bool {
    let c: u16 = T::of(c).into();
    let same = matcher::<T>(case);
    // Two bytes of UTF-8 are not one letter in two cases, which `matcher` knows.
    let letter = (case == Case::Ignored && (T::WIDE || !crate::ansi::utf8())).then(|| Letter::new(character::<T>(c)));
    move |unit| letter.map_or_else(|| same(unit, c), |letter| letter.is(character::<T>(unit)))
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

/// `CompareString` of the first `n` units of each string, or of all of them for a negative
/// count: less than, equal to or greater than 0. Without one of the strings it is
/// `CompareString`'s failure, 0, less 2 as its other answers are, and the last error is
/// `ERROR_INVALID_PARAMETER` (run B39).
fn compare<T: Unit>(a: GuestPtr<T>, b: GuestPtr<T>, n: i32, flags: u32) -> i32 {
    let len = |text: GuestPtr<T>| match usize::try_from(n) {
        Ok(n) if !text.is_null() => strs::bounded(&InPlace(text), n) as i32,
        _ => -1,
    };
    compare_counted((a, len(a)), (b, len(b)), flags)
}

/// [`compare`] of two texts with their lengths.
pub(crate) fn compare_counted<T: Unit>(a: (GuestPtr<T>, i32), b: (GuestPtr<T>, i32), flags: u32) -> i32 {
    const NO_ANSWER: i32 = -2;
    or(nls::compare(flags, Page::process(), a, b).map(|order| order as i32), NO_ANSWER)
}

/// The body of the `StrCmp*C*` functions, which compare the units; of all of them for a
/// negative count. NULL faults, and with `case` ignored a byte has a sign (run B39).
fn compare_c<T: Unit>(a: GuestPtr<T>, b: GuestPtr<T>, n: i32, case: Case) -> i32 {
    strs::compare_c(&InPlace(a), &InPlace(b), usize::try_from(n).ok(), |c| match case {
        Case::Kept => c.into(),
        Case::Ignored if T::WIDE => strs::lower(c).into(),
        Case::Ignored => (strs::lower(c) as i8).into(),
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
        let number = number(text, flags);
        to.write(number.unwrap_or(0) as i32);
        number.is_some().into()
    }
    /// `BOOL StrToInt64Ex(PCTSTR pszString, STIF_FLAGS dwFlags, LONGLONG
    /// *pllRet)`: without a text, or a place for it, no result is written (run B39).
    fn StrToInt64ExA/StrToInt64ExW(text: GuestPtr<T>, flags: u32, to: GuestPtr<i64>) -> u32 {
        let number = number(text, flags);
        if !text.is_null() && !to.is_null() {
            to.write(number.unwrap_or(0));
        }
        number.is_some().into()
    }
    /// `int StrCmpNI(PCTSTR psz1, PCTSTR psz2, int nChar)`
    fn StrCmpNIA/StrCmpNIW(a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> i32 {
        // A negative count is all in the W form and nothing in the A form (run B39).
        compare(a, b, if T::WIDE { n } else { n.max(0) }, NORM_IGNORECASE)
    }
    /// `BOOL StrIsIntlEqual(BOOL fCaseSens, PCTSTR pszString1, PCTSTR
    /// pszString2, int nChar)`
    fn StrIsIntlEqualA/StrIsIntlEqualW(case: u32, a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> u32 {
        (compare(a, b, n, if case != 0 { 0 } else { NORM_IGNORECASE }) == 0).into()
    }
    /// `int StrCmpC(PCTSTR pszStr1, PCTSTR pszStr2)`
    fn StrCmpCA/StrCmpCW(a: GuestPtr<T>, b: GuestPtr<T>) -> i32 {
        compare_c(a, b, -1, Case::Kept)
    }
    /// `int StrCmpIC(PCTSTR pszStr1, PCTSTR pszStr2)`
    fn StrCmpICA/StrCmpICW(a: GuestPtr<T>, b: GuestPtr<T>) -> i32 {
        compare_c(a, b, -1, Case::Ignored)
    }
    /// `int StrCmpNC(PCTSTR pszStr1, PCTSTR pszStr2, int nChar)`
    fn StrCmpNCA/StrCmpNCW(a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> i32 {
        compare_c(a, b, n, Case::Kept)
    }
    /// `int StrCmpNIC(PCTSTR pszStr1, PCTSTR pszStr2, int nChar)`
    fn StrCmpNICA/StrCmpNICW(a: GuestPtr<T>, b: GuestPtr<T>, n: i32) -> i32 {
        compare_c(a, b, n, Case::Ignored)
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

/// `int StrCmpNW(PCWSTR psz1, PCWSTR psz2, int nChar)`
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpNW(a: GuestPtr<u16>, b: GuestPtr<u16>, n: i32) -> i32 {
    compare(a, b, n, 0)
}

/// `int StrCmpNA(PCSTR psz1, PCSTR psz2, int nChar)`: not the W form's order, but that of the
/// first characters that differ. A negative count is none, and NULL is equal to
/// everything (run B39).
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpNA(a: GuestPtr<u8>, b: GuestPtr<u8>, n: i32) -> i32 {
    if a.is_null() || b.is_null() {
        return 0;
    }
    let page = Page::process();
    for i in 0..usize::try_from(n).unwrap_or(0) {
        let (mut x, mut y) = (a.add(i).read(), b.add(i).read());
        if x != y {
            let (n, m) = (i32::from(x != 0), i32::from(y != 0));
            let order = nls::compare(0, page, (GuestPtr::of(&mut x), n), (GuestPtr::of(&mut y), m));
            if let Ok(order @ (Ordering::Less | Ordering::Greater)) = order {
                return order as i32;
            }
        }
        if x == 0 || y == 0 {
            break;
        }
    }
    0
}

/// `int StrCmpW(PCWSTR psz1, PCWSTR psz2)`
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    compare(a, b, -1, 0)
}

/// `int StrCmpIW(PCWSTR psz1, PCWSTR psz2)`
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpIW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    compare(a, b, -1, NORM_IGNORECASE)
}

/// `int StrCmpLogicalW(PCWSTR psz1, PCWSTR psz2)`: digits by their value,
/// case ignored (Learn); `CompareString`'s `SORT_DIGITSASNUMBERS`, which
/// Explorer's order is described with (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn StrCmpLogicalW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    compare(a, b, -1, NORM_IGNORECASE | SORT_DIGITSASNUMBERS)
}

/// `PWSTR StrCpyNW(PWSTR pszDst, PCWSTR pszSrc, int cchMax)`: a NULL source
/// is an empty string (run B39).
#[unsafe(no_mangle)]
pub extern "system" fn StrCpyNW(to: GuestPtr<u16>, text: GuestPtr<u16>, size: i32) -> GuestPtr<u16> {
    if size > 0 {
        if text.is_null() {
            to.write(0);
        } else {
            strs::copy_n(&mut InPlace(to), &InPlace(text), size as usize);
        }
    }
    to
}

/// `DWORD StrCatChainW(PWSTR pszDst, DWORD cchDst, DWORD ichAt, PCWSTR
/// pszSrc)`: `ichAt` -1 is the end of the text (Learn). NULL faults where it is looked at
/// (run B39).
#[unsafe(no_mangle)]
pub extern "system" fn StrCatChainW(to: GuestPtr<u16>, size: u32, at: u32, text: GuestPtr<u16>) -> u32 {
    let at = (at != u32::MAX).then_some(at as usize);
    strs::cat_chain(&mut InPlace(to), size as usize, at, &InPlace(text)) as u32
}

/// Whether `c` is white space, which is not `GetStringType`'s `C1_SPACE`: U+0085, U+1680
/// and U+2028 are none, U+200B and U+FEFF are (run B38, of every unit).
#[unsafe(no_mangle)]
pub extern "system" fn IsCharSpaceW(c: u16) -> u32 {
    matches!(c, 0x09..=0x0D | 0x20 | 0xA0 | 0x2000..=0x200B | 0x3000 | 0xFEFF).into()
}

/// `BOOL IsCharSpaceA(CHAR wch)`: the byte in the ANSI code page. A byte
/// from 0x80 on is part of a longer character in UTF-8, no space.
#[unsafe(no_mangle)]
pub extern "system" fn IsCharSpaceA(c: u8) -> u32 {
    if c >= 0x80 && crate::ansi::utf8() { FALSE } else { IsCharSpaceW(rtl::cp1252::to_unicode(c)) }
}
