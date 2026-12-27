//! Formatting into and scanning from the caller's wide strings, and the
//! dates (D1322): `crt_text::printf`, `crate::scanf::wide_text` and
//! `crt_text::time` for msvcrt.
//!
//! The variadic exports are the thunks in [`crate::ptr`], which call the
//! functions here with a `va_list`. `%s` and `%c` take wide arguments, as in
//! ucrtbase's wide functions by default.

use crt::printf::{Config, Unit};
use crt_text::printf::{common_vsprintf_s, common_vsprintf_with};
use crt_text::time::*;
use guest_common::ptr::{GuestPtr, Pod};
use nt_types::{Ptr, wide};

use super::{Msvcrt, Vc};
use crate::printf::{checked, config};
use crate::scanf::wide_text;

/// `int swprintf(wchar_t *buffer, const wchar_t *format, ...)`: msvcrt's has
/// no `count`, which Visual C++ 2005 put into the header as an inline function
/// (Learn, "sprintf, _sprintf_l, swprintf, ..."); the buffer has no bound.
pub extern "C" fn swprintf_va(buf: Ptr, format: Ptr, va: Ptr) -> i32 {
    common_vsprintf_with::<u16>(Vc, &config(), wide(buf), u64::MAX, wide(format), wide(va))
}

/// `int swprintf_s(wchar_t *buffer, size_t size, const wchar_t *format, ...)`:
/// a text that does not fit is `ERANGE`, -1 and an empty string.
pub extern "C" fn swprintf_s_va(buf: Ptr, size: Ptr, format: Ptr, va: Ptr) -> i32 {
    common_vsprintf_s::<u16>(Vc, &checked(), wide(buf), wide(size), wide(format), wide(va))
}

/// `int _swprintf_s_l(buffer, size, format, _locale_t locale, ...)`
pub extern "C" fn swprintf_s_l_va(buf: Ptr, size: Ptr, format: Ptr, locale: Ptr, va: Ptr) -> i32 {
    common_vsprintf_s::<u16>(Msvcrt(wide(locale)), &checked(), wide(buf), wide(size), wide(format), wide(va))
}

/// `int _swprintf_c(wchar_t *buffer, size_t count, const wchar_t *format,
/// ...)`: ISO C's `swprintf`: see [`conforming`].
pub extern "C" fn swprintf_c_va(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) -> i32 {
    conforming::<u16>(Vc, wide(buf), wide(count), wide(format), wide(va))
}

/// `int _swprintf_c_l(buffer, count, format, _locale_t locale, ...)`
pub extern "C" fn swprintf_c_l_va(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) -> i32 {
    conforming::<u16>(Msvcrt(wide(locale)), wide(buf), wide(count), wide(format), wide(va))
}

/// A text of `count` units or more gives -1: the first `count` are written, and
/// then the first one becomes the NUL (native run r1, 51923981536). `count` 0
/// stores nothing.
pub fn conforming<C: Unit + Pod>(st: Msvcrt, buf: u64, count: u64, format: u64, va: u64) -> i32 {
    let n = common_vsprintf_with::<C>(st, &config(), buf, count, format, va);
    if n >= 0 && (n as u64) < count {
        return n;
    }
    if buf != 0 && count != 0 {
        GuestPtr::<C>::new(buf).write(C::default());
    }
    -1
}

/// `_vswprintf_c`'s own answer to that: -1, and the text cut at the last unit,
/// which is the NUL (native run 52106714478, D1418).
pub fn conforming_list(st: Msvcrt, buf: u64, count: u64, format: u64, va: u64) -> i32 {
    let n = common_vsprintf_with::<u16>(st, &config(), buf, count, format, va);
    if n >= 0 && (n as u64) < count {
        return n;
    }
    if buf != 0 && count != 0 {
        GuestPtr::<u16>::new(buf).add(count as usize - 1).write(0);
    }
    -1
}

/// `int _swprintf_p_l(wchar_t *buffer, size_t count, const wchar_t *format,
/// _locale_t locale, ...)`: `%n$` and `*n$` name arguments by position.
pub extern "C" fn swprintf_p_l_va(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) -> i32 {
    let cfg = Config { positional: true, ..checked() };
    common_vsprintf_with::<u16>(Msvcrt(wide(locale)), &cfg, wide(buf), wide(count), wide(format), wide(va))
}

fn scan(st: Msvcrt, input: Ptr, format: Ptr, va: Ptr, secure: bool) -> i32 {
    wide_text(st, secure, wide(input), u64::MAX, wide(format), wide(va))
}

/// `int swscanf(const wchar_t *input, const wchar_t *format, ...)`
pub extern "C" fn swscanf_va(input: Ptr, format: Ptr, va: Ptr) -> i32 {
    scan(Vc, input, format, va, false)
}

/// `int _swscanf_l(input, format, _locale_t locale, ...)`
pub extern "C" fn swscanf_l_va(input: Ptr, format: Ptr, locale: Ptr, va: Ptr) -> i32 {
    scan(Msvcrt(wide(locale)), input, format, va, false)
}

/// `int swscanf_s(const wchar_t *input, const wchar_t *format, ...)`: the size
/// of the buffer follows each `%c`, `%s` and `%[` destination.
pub extern "C" fn swscanf_s_va(input: Ptr, format: Ptr, va: Ptr) -> i32 {
    scan(Vc, input, format, va, true)
}

/// `int _swscanf_s_l(input, format, _locale_t locale, ...)`
pub extern "C" fn swscanf_s_l_va(input: Ptr, format: Ptr, locale: Ptr, va: Ptr) -> i32 {
    scan(Msvcrt(wide(locale)), input, format, va, true)
}

text! {
    _strdate => strdate_in(out: Ptr) -> u64;
    _strtime => strtime_in(out: Ptr) -> u64;
    _wcsftime_l => wcsftime_l_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, locale: Ptr) -> u64;
    wcsftime => wcsftime_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr) -> u64;
}
