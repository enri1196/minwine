//! Formatting into and scanning from the caller's wide strings, and the
//! dates (D1322): `crt_text::printf`, `crate::scanf::wide_text` and
//! `crt_text::time` for msvcrt.
//!
//! The variadic exports are the thunks in [`crate::ptr`], which call the
//! functions here with a `va_list`. `%s` and `%c` take wide arguments, as in
//! ucrtbase's wide functions by default.

use crt::calendar::Tm;
use crt_text::locale::LocalePtr;
use crt_text::printf::{VaPtr, common_vsprintf_s, common_vsprintf_with};
use crt_text::time::*;
use crt_text::unit::Unit;
use guest_common::ptr::GuestPtr;

use super::{Msvcrt, Vc};
use crate::printf::{checked, config, positional};
use crate::scanf::wide_text;

/// `int swprintf(wchar_t *buffer, const wchar_t *format, ...)`: msvcrt's has
/// no `count`, which Visual C++ 2005 put into the header as an inline function
/// (Learn, "sprintf, _sprintf_l, swprintf, ..."); the buffer has no bound.
pub extern "C" fn swprintf_va(buf: GuestPtr<u16>, format: GuestPtr<u16>, va: VaPtr) -> i32 {
    common_vsprintf_with(Vc, &config(), buf, usize::MAX, format, va)
}

/// `int swprintf_s(wchar_t *buffer, size_t size, const wchar_t *format, ...)`:
/// a text that does not fit is `ERANGE`, -1 and an empty string.
pub extern "C" fn swprintf_s_va(buf: GuestPtr<u16>, size: usize, format: GuestPtr<u16>, va: VaPtr) -> i32 {
    common_vsprintf_s(Vc, &checked(), buf, size, format, va)
}

/// `int _swprintf_s_l(buffer, size, format, _locale_t locale, ...)`
pub extern "C" fn swprintf_s_l_va(
    buf: GuestPtr<u16>,
    size: usize,
    format: GuestPtr<u16>,
    locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    common_vsprintf_s(Msvcrt(locale), &checked(), buf, size, format, va)
}

/// `int _swprintf_c(wchar_t *buffer, size_t count, const wchar_t *format,
/// ...)`: ISO C's `swprintf`: see [`conforming`].
pub extern "C" fn swprintf_c_va(buf: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, va: VaPtr) -> i32 {
    conforming(Vc, buf, count, format, va)
}

/// `int _swprintf_c_l(buffer, count, format, _locale_t locale, ...)`
pub extern "C" fn swprintf_c_l_va(
    buf: GuestPtr<u16>,
    count: usize,
    format: GuestPtr<u16>,
    locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    conforming(Msvcrt(locale), buf, count, format, va)
}

/// A text of `count` units or more gives -1: the first `count` are written, and
/// then the first one becomes the NUL (native run r1, 51923981536). `count` 0
/// stores nothing, and without a buffer it is the length (native run C20).
pub fn conforming<C: Unit>(st: Msvcrt, buf: GuestPtr<C>, count: usize, format: GuestPtr<C>, va: VaPtr) -> i32 {
    let n = common_vsprintf_with(st, &config(), buf, count, format, va);
    if n >= 0 && (n as usize) < count || buf.is_null() {
        return n;
    }
    if count != 0 {
        buf.write(C::NUL);
    }
    -1
}

/// `_vswprintf_c`'s own answer to that: -1, and the text cut at the last unit,
/// which is the NUL (native run 52106714478, D1418).
pub fn conforming_list(st: Msvcrt, buf: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, va: VaPtr) -> i32 {
    let n = common_vsprintf_with(st, &config(), buf, count, format, va);
    if n >= 0 && (n as usize) < count || buf.is_null() {
        return n;
    }
    if count != 0 {
        buf.add(count - 1).write(0);
    }
    -1
}

/// `int _swprintf_p_l(wchar_t *buffer, size_t count, const wchar_t *format,
/// _locale_t locale, ...)`: `%n$` and `*n$` name arguments by position.
pub extern "C" fn swprintf_p_l_va(
    buf: GuestPtr<u16>,
    count: usize,
    format: GuestPtr<u16>,
    locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    positional_text(Msvcrt(locale), buf, count, format, va)
}

/// The `_p` functions': a text without room for its NUL is -1 too (native run C20 for a
/// `count` of 0; inferred for others).
pub fn positional_text<C: Unit>(st: Msvcrt, buf: GuestPtr<C>, count: usize, format: GuestPtr<C>, va: VaPtr) -> i32 {
    let n = common_vsprintf_with(st, &positional(), buf, count, format, va);
    if n >= 0 && n as usize == count && !buf.is_null() { -1 } else { n }
}

fn scan(st: Msvcrt, input: GuestPtr<u16>, format: GuestPtr<u16>, va: VaPtr, secure: bool) -> i32 {
    wide_text(st, secure, input, usize::MAX, format, va)
}

/// `int swscanf(const wchar_t *input, const wchar_t *format, ...)`
pub extern "C" fn swscanf_va(input: GuestPtr<u16>, format: GuestPtr<u16>, va: VaPtr) -> i32 {
    scan(Vc, input, format, va, false)
}

/// `int _swscanf_l(input, format, _locale_t locale, ...)`
pub extern "C" fn swscanf_l_va(input: GuestPtr<u16>, format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) -> i32 {
    scan(Msvcrt(locale), input, format, va, false)
}

/// `int swscanf_s(const wchar_t *input, const wchar_t *format, ...)`: the size
/// of the buffer follows each `%c`, `%s` and `%[` destination.
pub extern "C" fn swscanf_s_va(input: GuestPtr<u16>, format: GuestPtr<u16>, va: VaPtr) -> i32 {
    scan(Vc, input, format, va, true)
}

/// `int _swscanf_s_l(input, format, _locale_t locale, ...)`
pub extern "C" fn swscanf_s_l_va(input: GuestPtr<u16>, format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) -> i32 {
    scan(Msvcrt(locale), input, format, va, true)
}

text! {
    _strdate => strdate_in(out: GuestPtr<u8>) -> GuestPtr<u8>;
    _strtime => strtime_in(out: GuestPtr<u8>) -> GuestPtr<u8>;
    _wcsftime_l => wcsftime_l_in(buf: GuestPtr<u16>, size: usize, format: GuestPtr<u16>, tm: GuestPtr<Tm>, locale: LocalePtr) -> usize;
    wcsftime => wcsftime_in(buf: GuestPtr<u16>, size: usize, format: GuestPtr<u16>, tm: GuestPtr<Tm>) -> usize;
}
