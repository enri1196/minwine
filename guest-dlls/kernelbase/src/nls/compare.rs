//! Comparing texts and finding one in another. The order is `crt::windows_collation`'s, which
//! is Windows' for both locales (run B34). With `SORT_DIGITSASNUMBERS`, alone or beside other
//! flags, it is `crt::nls`', which differs from Windows in places (D185).

use core::cmp::Ordering;

use crt::find::{self, Mode};
use crt::nls::COMPARE_FLAGS;
use crt::windows_collation;
use guest_common::field;
use nt_types::abi::NlsVersionInfoEx;

use super::{Form, INVALID_FLAGS, Lcid, Locale, USE_CP_ACP, size, upto};
use crate::ansi::Page;
use crate::answer::*;
use crate::nt::Param;
use crate::ptr::{GuestPtr, GuestSlice, keeping};

/// How `CompareString` compares under its flags.
#[derive(Clone, Copy)]
pub(crate) enum Rules {
    Windows(windows_collation::Rules),
    /// The flags, `SORT_DIGITSASNUMBERS` among them.
    Digits(u32),
}

/// A flag that `CompareString` takes and that changes nothing (run B37). It is in no
/// documentation.
const NOTHING: u32 = 0x1000_0000;
const SORT_DIGITSASNUMBERS: u32 = 8;
const SORT_STRINGSORT: u32 = 0x1000;

impl Rules {
    fn of(flags: u32) -> R<Rules> {
        if flags & !(COMPARE_FLAGS | NOTHING) != 0 {
            return Err(INVALID_FLAGS);
        }
        let flags = flags & !(USE_CP_ACP | NOTHING);
        Ok(windows_collation::Rules::new(flags).map_or(Rules::Digits(flags), Rules::Windows))
    }

    /// The order of `n` units of `a` and `bn` of `b`.
    fn order(self, a: &impl Fn(usize) -> u16, n: usize, b: &impl Fn(usize) -> u16, bn: usize) -> Ordering {
        match self {
            Rules::Windows(rules) => windows_collation::compare_with(a, n, b, bn, rules),
            Rules::Digits(flags) => crt::nls::compare(a, n, b, bn, flags),
        }
    }
}

/// The units of the program's text, each read when it is asked for.
fn units(text: GuestSlice<u16>) -> impl Fn(usize) -> u16 + Copy {
    move |i| text.ptr().add(i).read()
}

/// The order of copies of the two texts.
fn copied<T: Form>(rules: Rules, page: Page, a: GuestSlice<T>, b: GuestSlice<T>) -> R<Ordering> {
    let (a, b) = keeping(T::taken(a, page)?, |_| T::taken(b, page));
    let b = b?;
    Ok(rules.order(&|i| a[i], a.len(), &|i| b[i], b.len()))
}

/// A form whose texts can be compared.
pub(crate) trait Compared: Form {
    fn order(rules: Rules, page: Page, a: GuestSlice<Self>, b: GuestSlice<Self>) -> R<Ordering>;
}

impl Compared for u16 {
    fn order(rules: Rules, page: Page, a: GuestSlice<u16>, b: GuestSlice<u16>) -> R<Ordering> {
        if matches!(rules, Rules::Digits(_)) {
            // That order counts the digits of a number and reads them again, and would not
            // end if they were others by then.
            return copied(rules, page, a, b);
        }
        Ok(rules.order(&units(a), a.len(), &units(b), b.len()))
    }
}

impl Compared for u8 {
    fn order(rules: Rules, page: Page, a: GuestSlice<u8>, b: GuestSlice<u8>) -> R<Ordering> {
        if page == Page::Latin1 {
            let units = |text: GuestSlice<u8>| move |i| rtl::cp1252::to_unicode(text.ptr().add(i).read());
            return Ok(rules.order(&units(a), a.len(), &units(b), b.len()));
        }
        copied(rules, page, a, b)
    }
}

/// The order of two texts of the program's, whose bytes are in `page`. For a negative
/// length a text goes to its NUL.
pub(crate) fn compare<T: Compared>(
    flags: u32,
    page: Page,
    (a, n): (GuestPtr<T>, i32),
    (b, bn): (GuestPtr<T>, i32),
) -> R<Ordering> {
    let rules = Rules::of(flags)?;
    T::order(rules, page, upto(given(a)?, n), upto(given(b)?, bn))
}

/// A `CSTR_*` value, or 0 with the error set.
fn cstr(order: R<Ordering>) -> i32 {
    or(order.map(crt::nls::cstr), 0)
}

/// `int CompareStringW(LCID Locale, DWORD dwCmpFlags, PCNZWCH lpString1, int cchCount1,
/// PCNZWCH lpString2, int cchCount2)` (D183, D185)
#[unsafe(no_mangle)]
pub extern "system" fn CompareStringW(
    lcid: Lcid,
    flags: u32,
    a: GuestPtr<u16>,
    n: i32,
    b: GuestPtr<u16>,
    bn: i32,
) -> i32 {
    cstr(lcid.locale().and_then(|_| compare(flags, Page::Latin1, (a, n), (b, bn))))
}

/// `int CompareStringA(LCID Locale, DWORD dwCmpFlags, PCNZCH lpString1, int cchCount1,
/// PCNZCH lpString2, int cchCount2)`: the texts are in page 1252 or, with
/// `LOCALE_USE_CP_ACP`, the process's (D435, run B35). It does not take
/// `SORT_DIGITSASNUMBERS` (run B37).
#[unsafe(no_mangle)]
pub extern "system" fn CompareStringA(
    lcid: Lcid,
    flags: u32,
    a: GuestPtr<u8>,
    n: i32,
    b: GuestPtr<u8>,
    bn: i32,
) -> i32 {
    let compare = |_| {
        if flags & SORT_DIGITSASNUMBERS != 0 {
            return Err(INVALID_FLAGS);
        }
        compare(flags, u8::page(flags), (a, n), (b, bn))
    };
    cstr(lcid.locale().and_then(compare))
}

/// `int CompareStringEx(LPCWSTR lpLocaleName, DWORD dwCmpFlags, LPCWCH lpString1, int
/// cchCount1, LPCWCH lpString2, int cchCount2, LPNLSVERSIONINFO lpVersionInformation,
/// LPVOID lpReserved, LPARAM lParam)`: of the version only the size is looked at.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CompareStringEx(
    name: GuestPtr<u16>,
    flags: u32,
    a: GuestPtr<u16>,
    n: i32,
    b: GuestPtr<u16>,
    bn: i32,
    version: GuestPtr<NlsVersionInfoEx>,
    _reserved: GuestPtr<u8>,
    param: Param,
) -> i32 {
    let compare = || {
        Locale::named(name)?;
        Rules::of(flags)?;
        if param != Param::NONE {
            return Err(Win32::INVALID_PARAMETER);
        }
        given(a).and(given(b))?;
        if !version.is_null() && field!(version, NlsVersionInfoEx.size).read() < 12 {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        compare(flags, Page::Latin1, (a, n), (b, bn))
    };
    cstr(compare())
}

/// `n` units at `from`, or for -1 those up to the NUL. Any other length is an error.
fn exactly(from: GuestPtr<u16>, n: i32) -> R<GuestSlice<u16>> {
    if n < -1 { Err(Win32::INVALID_PARAMETER) } else { Ok(upto(given(from)?, n)) }
}

/// `int CompareStringOrdinal(LPCWCH lpString1, int cchCount1, LPCWCH lpString2, int
/// cchCount2, BOOL bIgnoreCase)`: the order of the units, or of their upper case.
#[unsafe(no_mangle)]
pub extern "system" fn CompareStringOrdinal(
    a: GuestPtr<u16>,
    n: i32,
    b: GuestPtr<u16>,
    bn: i32,
    ignore_case: u32,
) -> i32 {
    let compare = || {
        given(a).and(given(b))?;
        let (a, b) = (exactly(a, n)?.iter(), exactly(b, bn)?.iter());
        Ok(if ignore_case != 0 { a.map(rtl::case::upcase).cmp(b.map(rtl::case::upcase)) } else { a.cmp(b) })
    };
    cstr(compare())
}

// ------------------------------------------------------------ finding

/// The index that a search answers. -1 is not found, whose last error is
/// `ERROR_SUCCESS` as that of a match is, or an error.
fn index(found: R<Option<usize>>) -> i32 {
    let at = found.and_then(|at| {
        set_last(Win32::SUCCESS);
        at.map_or(Ok(-1), size)
    });
    or(at, -1)
}

/// The body of `FindNLSString` and `FindNLSStringEx`. `CompareString`'s comparison finds
/// the value, so a match is what that function calls equal. Nothing is found in every text,
/// at its start or, from the end, behind it; a length may be 0, whatever Learn says (run B37).
fn find_nls(
    locale: R<Locale>,
    flags: u32,
    (text, n): (GuestPtr<u16>, i32),
    (value, vn): (GuestPtr<u16>, i32),
    found: GuestPtr<u32>,
) -> R<Option<usize>> {
    given(text).and(given(value))?;
    let (text, value) = (exactly(text, n)?, exactly(value, vn)?);
    locale?;
    let (mode, flags) = Mode::split(flags).ok_or(INVALID_FLAGS)?;
    if flags & (SORT_DIGITSASNUMBERS | SORT_STRINGSORT | NOTHING | USE_CP_ACP) != 0 {
        return Err(INVALID_FLAGS);
    }
    let rules = Rules::of(flags)?;
    let (t, v) = (units(text), units(value));
    let equal = |start: usize, len: usize| rules.order(&|i| t(start + i), len, &v, value.len()).is_eq();
    let Some((at, len)) = find::linguistic(mode, t, text.len(), v, value.len(), flags, equal) else {
        return Ok(None);
    };
    if !found.is_null() {
        found.write(len as u32);
    }
    Ok(Some(at))
}

/// `int FindNLSString(LCID Locale, DWORD dwFindNLSStringFlags, LPCWSTR lpStringSource, int
/// cchSource, LPCWSTR lpStringValue, int cchValue, LPINT pcchFound)` (D1117)
#[unsafe(no_mangle)]
pub extern "system" fn FindNLSString(
    lcid: Lcid,
    flags: u32,
    text: GuestPtr<u16>,
    n: i32,
    value: GuestPtr<u16>,
    vn: i32,
    found: GuestPtr<u32>,
) -> i32 {
    index(find_nls(lcid.locale(), flags, (text, n), (value, vn), found))
}

/// `int FindNLSStringEx(LPCWSTR lpLocaleName, DWORD dwFindNLSStringFlags, LPCWSTR
/// lpStringSource, int cchSource, LPCWSTR lpStringValue, int cchValue, LPINT pcchFound,
/// LPNLSVERSIONINFO lpVersionInformation, LPVOID lpReserved, LPARAM sortHandle)`: the last
/// three must be NULL (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn FindNLSStringEx(
    name: GuestPtr<u16>,
    flags: u32,
    text: GuestPtr<u16>,
    n: i32,
    value: GuestPtr<u16>,
    vn: i32,
    found: GuestPtr<u32>,
    version: GuestPtr<NlsVersionInfoEx>,
    reserved: GuestPtr<u8>,
    sort: Param,
) -> i32 {
    if !version.is_null() || !reserved.is_null() || sort != Param::NONE {
        return index(Err(Win32::INVALID_PARAMETER));
    }
    match find_nls(Locale::named(name), flags, (text, n), (value, vn), found).map(|at| at.map(size)) {
        // A match leaves the last error, unlike that of `FindNLSString` (run B35).
        Ok(Some(at)) => or(at, -1),
        Ok(None) => index(Ok(None)),
        Err(error) => index(Err(error)),
    }
}

/// `int FindStringOrdinal(DWORD dwFindStringOrdinalFlags, LPCWSTR lpStringSource, int
/// cchSource, LPCWSTR lpStringValue, int cchValue, BOOL bIgnoreCase)`: ignoring case
/// compares the units in Windows' upper case (`rtl::case`), "the operating system uppercase
/// table" of Learn.
#[unsafe(no_mangle)]
pub extern "system" fn FindStringOrdinal(
    flags: u32,
    text: GuestPtr<u16>,
    n: i32,
    value: GuestPtr<u16>,
    vn: i32,
    ignore_case: u32,
) -> i32 {
    let find = || {
        given(text).and(given(value))?;
        let (text, value) = (exactly(text, n)?, exactly(value, vn)?);
        let Some((mode, 0)) = Mode::split(flags) else { return Err(INVALID_FLAGS) };
        let (t, v) = (units(text), units(value));
        let same = |i: usize, k: usize| {
            let (a, b) = (t(i), v(k));
            a == b || (ignore_case != 0 && rtl::case::upcase(a) == rtl::case::upcase(b))
        };
        Ok(find::ordinal(mode, text.len(), value.len(), same))
    };
    index(find())
}
