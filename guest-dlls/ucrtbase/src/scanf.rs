//! `__stdio_common_v*scanf`: `crt::scanf` over guest strings and streams
//! (D106, D183).
//!
//! The `va_list` is a pointer to 8-byte slots (Win64). The string
//! functions read `count` units, or up to the NUL when the count is
//! `(size_t)-1`; a NUL inside the count ends the input too. The stream
//! functions hold the stream's lock for the call, read through its
//! buffer, and give back the characters they read but did not consume
//! (the one that stopped a field). The wide stream function reads an
//! ANSI-mode stream's multibyte characters in the locale's code page
//! (Learn's fwscanf: "behave identically if the stream is opened in ANSI
//! mode"); Unicode stream modes are not supported (D183, partial). Each
//! entry point has an `_o_` twin over the same core (D154, D888, D890).

use guest_common::ptr::GuestPtr;

use crt::scanf::Config;
use crt_text::locale::LocalePtr;
use crt_text::printf::VaPtr;
use crt_text::stdio::{self, FilePtr};
use crt_text::unit::Unit;
// The cores this DLL shares with msvcrt.dll (D1322).
pub(crate) use crt_text::scanf::*;

use crate::errno::State;

/// The `_CRT_INTERNAL_SCANF_...` bits of `corecrt_stdio_config.h`.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct ScanfOptions(u64);

impl ScanfOptions {
    pub(crate) fn config<U: Unit>(self) -> Config {
        Config::ucrt(self.0, U::WIDE)
    }
}

fn vfscanf_in<U: Unit>(
    st: State,
    options: ScanfOptions,
    file: FilePtr,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    stdio::vfscanf_in(st, options.config::<U>(), file, format, va)
}

// Each entry point and its OS-mode twin run one core with the CRT state
// first (D154, D888, D890): the twin converts in the OS locale and reports
// through the OS `errno` and handler; the stream table is shared (D888).

fn vsscanf_in<U: Unit>(
    st: State,
    options: ScanfOptions,
    input: GuestPtr<U>,
    count: usize,
    format: GuestPtr<U>,
    _locale: LocalePtr,
    va: VaPtr,
) -> i32 {
    common_vsscanf(st, options.config::<U>(), input, count, format, va)
}

twin! {
    /// `int __stdio_common_vsscanf(unsigned __int64 options, const char *input,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsscanf, _o___stdio_common_vsscanf =>
        vsscanf_in(options: ScanfOptions, input: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vswscanf(unsigned __int64 options, const wchar_t
    /// *input, size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswscanf, _o___stdio_common_vswscanf =>
        vsscanf_in(options: ScanfOptions, input: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vfscanf(unsigned __int64 options, FILE *stream,
    /// const char *format, _locale_t locale, va_list args)`
    __stdio_common_vfscanf, _o___stdio_common_vfscanf =>
        vfscanf_in(options: ScanfOptions, file: FilePtr, format: GuestPtr<u8>, _locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __stdio_common_vfwscanf(unsigned __int64 options, FILE *stream,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vfwscanf, _o___stdio_common_vfwscanf =>
        vfscanf_in(options: ScanfOptions, file: FilePtr, format: GuestPtr<u16>, _locale: LocalePtr, va: VaPtr) -> i32
}
