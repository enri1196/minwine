//! `__stdio_common_v*printf`: `crt::printf` over guest memory (D106).
//!
//! The `va_list` is a pointer to 8-byte slots (Win64). Streams are locked
//! for the whole call. The buffer functions follow the options word:
//! with `STANDARD_SNPRINTF_BEHAVIOR` they are C's `vsnprintf` (always
//! terminated, the full length returned); without it they are
//! `_vsnprintf` as Microsoft documents it (terminated only if there is
//! room, -1 when the output did not fit). Each entry point has an `_o_`
//! twin over the same core (D154, D888, D890).

use core::sync::atomic::Ordering;
use nt_types::Ptr;

use crt::printf::{self, Config, Out};
// The cores this DLL shares with msvcrt.dll (D1322).
pub(crate) use crt_text::printf::*;

use crate::errno::{self, EILSEQ, State};
use crate::stdio::{self, COUNT_OUTPUT, Stream};
use crate::{invalid, locale};

/// The configuration of the call: `_set_printf_count_output`'s one setting
/// serves both CRT states (r1 `printf-twin-app-count-on`, D888).
pub(crate) fn config(options: u64) -> Config {
    Config {
        options,
        mxcsr: crate::ptr::mxcsr(),
        count_output: COUNT_OUTPUT.load(Ordering::Relaxed) != 0,
        msvcrt: false,
        lenient: false,
        positional: false,
        t_size: true,
    }
}

/// The `_p` functions' configuration: positions allowed (D182).
pub(crate) fn config_p(options: u64) -> Config {
    Config { positional: true, ..config(options) }
}

/// Narrow output to a locked stream, its errors in `st`.
struct StreamOut<'a> {
    s: &'a Stream,
    st: State,
}

impl Out<u8> for StreamOut<'_> {
    fn put(&mut self, s: &[u8]) {
        self.s.write_in(self.st, s.as_ptr() as u64, s.len() as u64);
    }
}

/// Wide output to a locked stream: each character in the code page of
/// `st`'s locale, as UCRT does for a stream in ANSI text mode.
struct WideStreamOut<'a> {
    s: &'a Stream,
    st: State,
    unmappable: bool,
}

impl Out<u16> for WideStreamOut<'_> {
    fn put(&mut self, units: &[u16]) {
        let mut buf = [0u8; 512];
        let mut n = 0;
        for &u in units {
            match locale::wide_to_mb_in(self.st, u32::from(u)) {
                Some((b, k)) => {
                    buf[n..n + k].copy_from_slice(&b[..k]);
                    n += k;
                }
                None => self.unmappable = true,
            }
            if n > buf.len() - 4 {
                self.s.write_in(self.st, buf.as_ptr() as u64, n as u64);
                n = 0;
            }
        }
        self.s.write_in(self.st, buf.as_ptr() as u64, n as u64);
    }
}

// Each entry point below and its OS-mode twin run one core with the CRT
// state first (D154, D888, D890): the twin converts in the OS locale and
// reports through the OS `errno` and handler; the stream table and
// `_set_printf_count_output` are the ones both states share (D888).

twin! {
    /// `int __stdio_common_vfprintf(unsigned __int64 options, FILE *stream,
    /// const char *format, _locale_t locale, va_list args)`
    __stdio_common_vfprintf, _o___stdio_common_vfprintf =>
        vfprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfprintf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfprintf_with(st, file, format, va, &config(options))
}

fn vfprintf_with(st: State, file: u64, format: u64, va: u64, cfg: &Config) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail_in(st, -1);
    }
    stdio::write_with_in(st, file, -1, |s| {
        let failed = s.failed();
        let r = printf::format::<u8, _, _>(format, &mut GuestEnv::new_in(st, va), &mut StreamOut { s, st }, cfg);
        let n = to_result(st, r);
        if n >= 0 && s.failed() && !failed { -1 } else { n }
    })
}

twin! {
    /// `int __stdio_common_vfwprintf(unsigned __int64 options, FILE *stream,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vfwprintf, _o___stdio_common_vfwprintf =>
        vfwprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfwprintf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfwprintf_with(st, file, format, va, &config(options))
}

fn vfwprintf_with(st: State, file: u64, format: u64, va: u64, cfg: &Config) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail_in(st, -1);
    }
    stdio::write_with_in(st, file, -1, |s| {
        let failed = s.failed();
        let mut out = WideStreamOut { s, st, unmappable: false };
        let r = printf::format::<u16, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, cfg);
        if out.unmappable {
            errno::set_in(st, EILSEQ);
            return -1;
        }
        let n = to_result(st, r);
        if n >= 0 && s.failed() && !failed { -1 } else { n }
    })
}

fn vsprintf_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u8>(st, &config(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf(unsigned __int64 options, char *buffer,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsprintf, _o___stdio_common_vsprintf =>
        vsprintf_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswprintf_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u16>(st, &config(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vswprintf(unsigned __int64 options, wchar_t *buffer,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf, _o___stdio_common_vswprintf =>
        vswprintf_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vsprintf_s_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_s::<u8>(st, &config(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf_s(unsigned __int64 options, char *buffer,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsprintf_s, _o___stdio_common_vsprintf_s =>
        vsprintf_s_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswprintf_s_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_s::<u16>(st, &config(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vswprintf_s(unsigned __int64 options, wchar_t *buffer,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf_s, _o___stdio_common_vswprintf_s =>
        vswprintf_s_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

// ------------------------------------------------ positional and secure forms (D182)

fn vfprintf_p_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfprintf_with(st, file, format, va, &config_p(options))
}

twin! {
    /// `int __stdio_common_vfprintf_p(options, FILE *stream, const char *format,
    /// _locale_t locale, va_list args)`: `%n$` and `*n$` positions.
    __stdio_common_vfprintf_p, _o___stdio_common_vfprintf_p =>
        vfprintf_p_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfwprintf_p_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfwprintf_with(st, file, format, va, &config_p(options))
}

twin! {
    /// `int __stdio_common_vfwprintf_p(options, FILE *stream, const wchar_t *format,
    /// _locale_t locale, va_list args)`
    __stdio_common_vfwprintf_p, _o___stdio_common_vfwprintf_p =>
        vfwprintf_p_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vsprintf_p_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u8>(st, &config_p(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf_p(options, char *buffer, size_t count,
    /// const char *format, _locale_t locale, va_list args)`: the buffer rules
    /// of `__stdio_common_vsprintf`, with positions.
    __stdio_common_vsprintf_p, _o___stdio_common_vsprintf_p =>
        vsprintf_p_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswprintf_p_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u16>(st, &config_p(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vswprintf_p(options, wchar_t *buffer, size_t count,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf_p, _o___stdio_common_vswprintf_p =>
        vswprintf_p_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

twin! {
    /// `int __stdio_common_vfprintf_s(options, FILE *stream, const char *format,
    /// _locale_t locale, va_list args)`: Learn's `fprintf_s` checks the format
    /// for valid specifications (handler, -1, `EINVAL`), which the engine
    /// already does for every UCRT printf; positions are not accepted.
    __stdio_common_vfprintf_s, _o___stdio_common_vfprintf_s =>
        vfprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

twin! {
    /// `int __stdio_common_vfwprintf_s(options, FILE *stream, const wchar_t *format,
    /// _locale_t locale, va_list args)`
    __stdio_common_vfwprintf_s, _o___stdio_common_vfwprintf_s =>
        vfwprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

#[allow(clippy::too_many_arguments)]
fn vsnprintf_s_in(st: State, options: u64, buf: u64, size: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsnprintf_s::<u8>(st, &config(options), buf, size, count, format, va)
}

twin! {
    /// `int __stdio_common_vsnprintf_s(options, char *buffer, size_t size,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsnprintf_s, _o___stdio_common_vsnprintf_s =>
        vsnprintf_s_in(options: u64, buf: Ptr, size: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

#[allow(clippy::too_many_arguments)]
fn vsnwprintf_s_in(
    st: State,
    options: u64,
    buf: u64,
    size: u64,
    count: u64,
    format: u64,
    _locale: u64,
    va: u64,
) -> i32 {
    common_vsnprintf_s::<u16>(st, &config(options), buf, size, count, format, va)
}

twin! {
    /// `int __stdio_common_vsnwprintf_s(options, wchar_t *buffer, size_t size,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vsnwprintf_s, _o___stdio_common_vsnwprintf_s =>
        vsnwprintf_s_in(options: u64, buf: Ptr, size: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}
