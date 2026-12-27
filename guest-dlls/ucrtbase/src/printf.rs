//! `__stdio_common_v*printf`: `crt::printf` over guest memory (D106).
//!
//! The `va_list` is a pointer to 8-byte slots (Win64). Streams are held
//! for the whole call. The buffer functions follow the options word:
//! with `STANDARD_SNPRINTF_BEHAVIOR` they are C's `vsnprintf` (always
//! terminated, the full length returned); without it they are
//! `_vsnprintf` as Microsoft documents it (terminated only if there is
//! room, -1 when the output did not fit). Each entry point has an `_o_`
//! twin over the same core (D154, D888, D890).

use core::sync::atomic::Ordering;
use guest_common::ptr::GuestPtr;

use crt::printf::Config;
use crt_text::locale::LocalePtr;
use crt_text::stdio::{self, FilePtr, TextUnit};
use crt_text::unit::Unit;
// The cores this DLL shares with msvcrt.dll (D1322).
pub(crate) use crt_text::printf::*;

use crate::errno::State;
use crate::stdio::COUNT_OUTPUT;

/// The `_CRT_INTERNAL_PRINTF_...` bits of `corecrt_stdio_config.h`, which `crt::printf`
/// reads.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct PrintfOptions(u64);

/// The configuration of the call: `_set_printf_count_output`'s one setting
/// serves both CRT states (r1 `printf-twin-app-count-on`, D888).
pub(crate) fn config(options: PrintfOptions) -> Config {
    Config {
        options: options.0,
        mxcsr: crate::ptr::mxcsr(),
        count_output: COUNT_OUTPUT.load(Ordering::Relaxed) != 0,
        msvcrt: false,
        lenient: true,
        positional: false,
        t_size: true,
    }
}

/// The `_s` functions' configuration: every specification has to be one.
pub(crate) fn config_s(options: PrintfOptions) -> Config {
    Config { lenient: false, ..config(options) }
}

/// The `_p` functions' configuration: positions allowed (D182).
pub(crate) fn config_p(options: PrintfOptions) -> Config {
    Config { positional: true, ..config_s(options) }
}

fn vfprintf_in<U: TextUnit>(
    st: State,
    options: PrintfOptions,
    file: FilePtr,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    stdio::vfprintf_in(st, &config(options), file, format, va)
}

fn vfprintf_s_in<U: TextUnit>(
    st: State,
    options: PrintfOptions,
    file: FilePtr,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    stdio::vfprintf_in(st, &config_s(options), file, format, va)
}

fn vfprintf_p_in<U: TextUnit>(
    st: State,
    options: PrintfOptions,
    file: FilePtr,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    stdio::vfprintf_in(st, &config_p(options), file, format, va)
}

// Each entry point below and its OS-mode twin run one core with the CRT
// state first (D154, D888, D890): the twin converts in the OS locale and
// reports through the OS `errno` and handler; the stream table and
// `_set_printf_count_output` are the ones both states share (D888).

twin! {
    /// `int __stdio_common_vfprintf(unsigned __int64 options, FILE *stream,
    /// const char *format, _locale_t locale, va_list args)`
    __stdio_common_vfprintf, _o___stdio_common_vfprintf =>
        vfprintf_in(options: PrintfOptions, file: FilePtr, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vfwprintf(unsigned __int64 options, FILE *stream,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vfwprintf, _o___stdio_common_vfwprintf =>
        vfprintf_in(options: PrintfOptions, file: FilePtr, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}

fn vsprintf_in<U: Unit>(
    st: State,
    options: PrintfOptions,
    buf: GuestPtr<U>,
    count: usize,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    common_vsprintf_with(st, &config(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf(unsigned __int64 options, char *buffer,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsprintf, _o___stdio_common_vsprintf =>
        vsprintf_in(options: PrintfOptions, buf: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vswprintf(unsigned __int64 options, wchar_t *buffer,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf, _o___stdio_common_vswprintf =>
        vsprintf_in(options: PrintfOptions, buf: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}

fn vsprintf_s_in<U: Unit>(
    st: State,
    options: PrintfOptions,
    buf: GuestPtr<U>,
    count: usize,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    common_vsprintf_s(st, &config_s(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf_s(unsigned __int64 options, char *buffer,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsprintf_s, _o___stdio_common_vsprintf_s =>
        vsprintf_s_in(options: PrintfOptions, buf: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vswprintf_s(unsigned __int64 options, wchar_t *buffer,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf_s, _o___stdio_common_vswprintf_s =>
        vsprintf_s_in(options: PrintfOptions, buf: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}

// ------------------------------------------------ positional and secure forms (D182)

twin! {
    /// `int __stdio_common_vfprintf_p(options, FILE *stream, const char *format,
    /// _locale_t locale, va_list args)`: `%n$` and `*n$` positions.
    __stdio_common_vfprintf_p, _o___stdio_common_vfprintf_p =>
        vfprintf_p_in(options: PrintfOptions, file: FilePtr, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vfwprintf_p(options, FILE *stream, const wchar_t *format,
    /// _locale_t locale, va_list args)`
    __stdio_common_vfwprintf_p, _o___stdio_common_vfwprintf_p =>
        vfprintf_p_in(options: PrintfOptions, file: FilePtr, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}

fn vsprintf_p_in<U: Unit>(
    st: State,
    options: PrintfOptions,
    buf: GuestPtr<U>,
    count: usize,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    common_vsprintf_with(st, &config_p(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf_p(options, char *buffer, size_t count,
    /// const char *format, _locale_t locale, va_list args)`: the buffer rules
    /// of `__stdio_common_vsprintf`, with positions.
    __stdio_common_vsprintf_p, _o___stdio_common_vsprintf_p =>
        vsprintf_p_in(options: PrintfOptions, buf: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vswprintf_p(options, wchar_t *buffer, size_t count,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf_p, _o___stdio_common_vswprintf_p =>
        vsprintf_p_in(options: PrintfOptions, buf: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vfprintf_s(options, FILE *stream, const char *format,
    /// _locale_t locale, va_list args)`: Learn's `fprintf_s` checks the format
    /// for valid specifications (handler, -1, `EINVAL`); positions are not accepted.
    __stdio_common_vfprintf_s, _o___stdio_common_vfprintf_s =>
        vfprintf_s_in(options: PrintfOptions, file: FilePtr, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vfwprintf_s(options, FILE *stream, const wchar_t *format,
    /// _locale_t locale, va_list args)`
    __stdio_common_vfwprintf_s, _o___stdio_common_vfwprintf_s =>
        vfprintf_s_in(options: PrintfOptions, file: FilePtr, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}

#[allow(clippy::too_many_arguments)]
fn vsnprintf_s_in<U: Unit>(
    st: State,
    options: PrintfOptions,
    buf: GuestPtr<U>,
    size: usize,
    count: usize,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    common_vsnprintf_s(st, &config_s(options), buf, size, count, format, va)
}

twin! {
    /// `int __stdio_common_vsnprintf_s(options, char *buffer, size_t size,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsnprintf_s, _o___stdio_common_vsnprintf_s =>
        vsnprintf_s_in(options: PrintfOptions, buf: GuestPtr<u8>, size: usize, count: usize, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vsnwprintf_s(options, wchar_t *buffer, size_t size,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vsnwprintf_s, _o___stdio_common_vsnwprintf_s =>
        vsnprintf_s_in(options: PrintfOptions, buf: GuestPtr<u16>, size: usize, count: usize, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}
