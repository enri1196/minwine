//! msvcrt's printf and scanf family over `crt::printf` and `crt::scanf`
//! (D103, D106, D119).
//!
//! The legacy options: three-digit exponents (`1.000000e+000`),
//! infinities and NaNs spelled `1.#INF`, `1.#QNAN`, `1.#IND` and `1.#SNAN`
//! (rounded as digits, so `%.2f` of infinity is `1.#J`), exact ties
//! rounded away from zero. `%n` is refused: -1 with `EINVAL`, the text before
//! it written (native run r1, 51923981536). The format language and the
//! number of digits are those before Visual Studio 2015
//! ([`printf::Config::msvcrt`], D1328). A `va_list` is a pointer to 8-byte slots on
//! Win64, 4-byte ones on x86. `fprintf`, `sprintf`, `_snprintf`
//! and `sscanf` are variadic:
//! their exports are the thunks in [`crate::ptr`], which call the `*_va`
//! functions here with the address of the first variadic slot. A stream
//! is locked for the whole call.
//!
//! A character that has no meaning as a conversion is copied (Learn, "Format
//! specification syntax"). Only the `_s` functions check the format (Learn,
//! "printf_s"), and here the `_p` functions too: a bad specification makes
//! them return -1 with `EINVAL`.

use crt::printf::{self, LEGACY_MSVCRT_COMPATIBILITY, LEGACY_THREE_DIGIT_EXPONENTS, LEGACY_WIDE_SPECIFIERS, Out, Unit};
use crt::scanf::{self, Config};
use crt_text::conio::vcprintf_with;
use crt_text::printf::{BufOut, GuestEnv, common_vsnprintf_s, common_vsprintf_s, common_vsprintf_with, to_result};
use crt_text::scanf::common_vsscanf;
use guest_common::ptr::{GuestPtr, Pod};
use nt_types::{Ptr, wide};

use crate::errno::{self, EINVAL};
use crate::stdio::{self, Stream, WideError, stdout};
use crate::text::format::{conforming, conforming_list};
use crate::text::{Msvcrt, Vc};

/// The options word of msvcrt's printf.
const OPTIONS: u64 = LEGACY_MSVCRT_COMPATIBILITY | LEGACY_THREE_DIGIT_EXPONENTS | LEGACY_WIDE_SPECIFIERS;

pub fn config() -> printf::Config {
    printf::Config { lenient: true, ..checked() }
}

/// The `_s` functions': a bad specification is an error.
pub fn checked() -> printf::Config {
    printf::Config {
        options: OPTIONS,
        mxcsr: crate::ptr::mxcsr(),
        count_output: false,
        msvcrt: true,
        lenient: false,
        positional: false,
        t_size: false,
    }
}

/// Narrow output to a locked stream.
struct StreamOut {
    s: Stream,
    /// Something was not written.
    failed: bool,
}

impl Out<u8> for StreamOut {
    fn put(&mut self, s: &[u8]) {
        let n = s.len() as u64;
        self.failed |= self.s.write(s.as_ptr() as u64, n) != n;
    }
}

/// Wide output to a locked stream ([`Stream::put_wide`]); nothing more after an
/// error. A character that has no bytes in the locale sets `EILSEQ` and does not
/// make the call fail (native run 52106714478, D1418); that the output goes on
/// without it is inferred.
struct WideOut {
    st: Msvcrt,
    s: Stream,
    failed: bool,
}

impl Out<u16> for WideOut {
    fn put(&mut self, s: &[u16]) {
        let mut rest = s;
        while !self.failed {
            match self.s.put_wide(self.st, rest.iter().copied()) {
                Ok(()) => return,
                Err(WideError::Unmappable) => {
                    let n = rest.iter().position(|&c| self.s.bytes_of(self.st, c).is_none());
                    rest = n.and_then(|n| rest.get(n + 1..)).unwrap_or(&[]);
                }
                Err(WideError::End) => self.failed = true,
            }
        }
    }
}

/// The options of the `_p` forms: `%n$` and `*n$` name arguments by position.
fn positional() -> printf::Config {
    printf::Config { positional: true, ..checked() }
}

/// Format to `file`, locked for the whole call.
fn narrow_to(st: Msvcrt, cfg: &printf::Config, file: u64, format: u64, va: u64) -> i32 {
    if format == 0 {
        errno::set(EINVAL);
        return -1;
    }
    stdio::with(file, -1, |s| {
        let mut out = StreamOut { s, failed: false };
        let r = printf::format::<u8, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, cfg);
        let n = to_result(st, r);
        if out.failed { -1 } else { n }
    })
}

/// [`narrow_to`] for the wide functions: a text stream gets the characters in
/// the locale's code page, a binary one the UTF-16 units (Learn, "Unicode
/// stream I/O in text and binary modes").
fn wide_to(st: Msvcrt, cfg: &printf::Config, file: u64, format: u64, va: u64) -> i32 {
    if format == 0 {
        errno::set(EINVAL);
        return -1;
    }
    stdio::with(file, -1, |s| {
        let mut out = WideOut { st, s, failed: false };
        let r = printf::format::<u16, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, cfg);
        let n = to_result(st, r);
        if out.failed { -1 } else { n }
    })
}

/// `int vfprintf(FILE *stream, const char *format, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn vfprintf(file: Ptr, format: Ptr, va: Ptr) -> i32 {
    narrow_to(Vc, &config(), wide(file), wide(format), wide(va))
}

/// `fprintf`'s body: `int fprintf(FILE *stream, const char *format, ...)`.
pub extern "C" fn fprintf_va(file: Ptr, format: Ptr, va: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vfprintf(nt_types::narrow(file), nt_types::narrow(format), nt_types::narrow(va))
}

/// Format into `count` units at `buf`: the length of the whole output, or
/// the error's -1.
fn format_into<C: Unit>(
    st: Msvcrt,
    cfg: &printf::Config,
    buf: u64,
    count: u64,
    format: u64,
    va: u64,
) -> Result<u64, i32> {
    let mut out = BufOut { buf, cap: count, n: 0, unit: size_of::<C>() as u64 };
    match printf::format::<C, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, cfg) {
        Ok(n) => Ok(n as u64),
        Err(e) => Err(to_result(st, Err(e))),
    }
}

/// `_snprintf` and its forms, as Microsoft documents them: the output is
/// terminated only if there is room; the result is its length, or -1 if it did
/// not fit. A NULL buffer with `count` 0 gives the length the output needs.
fn bounded<C: Unit + Pod>(st: Msvcrt, buf: u64, count: u64, format: u64, va: u64) -> i32 {
    if format == 0 || (buf == 0 && count != 0) {
        errno::set(EINVAL);
        return -1;
    }
    let len = match format_into::<C>(st, &config(), buf, count, format, va) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if buf == 0 || len == count {
        len.min(i32::MAX as u64) as i32
    } else if len < count {
        GuestPtr::<C>::new(buf).add(len as usize).write(C::default());
        len as i32
    } else {
        -1
    }
}

/// `_scprintf` and its forms: the length of the output, without the
/// terminating NUL.
fn length<C: Unit>(st: Msvcrt, cfg: &printf::Config, format: u64, va: u64) -> i32 {
    if format == 0 {
        errno::set(EINVAL);
        return -1;
    }
    match format_into::<C>(st, cfg, 0, 0, format, va) {
        Ok(n) => n.min(i32::MAX as u64) as i32,
        Err(e) => e,
    }
}

/// `int _vsnprintf(char *buffer, size_t count, const char *format, va_list
/// args)`: see [`bounded`].
#[unsafe(no_mangle)]
pub extern "C" fn _vsnprintf(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) -> i32 {
    bounded::<u8>(Vc, wide(buf), wide(count), wide(format), wide(va))
}

/// `int _vsnwprintf(wchar_t *buffer, size_t count, const wchar_t *format,
/// va_list args)`: [`_vsnprintf`]'s rules in UTF-16 units. Microsoft's
/// XAudio2_7.dll imports it, in either width (D1187, D1189).
#[unsafe(no_mangle)]
pub extern "C" fn _vsnwprintf(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) -> i32 {
    bounded::<u16>(Vc, wide(buf), wide(count), wide(format), wide(va))
}

/// `int _vscprintf(const char *format, va_list args)`: see [`length`].
#[unsafe(no_mangle)]
pub extern "C" fn _vscprintf(format: Ptr, va: Ptr) -> i32 {
    length::<u8>(Vc, &config(), wide(format), wide(va))
}

/// `sprintf`'s body: `int sprintf(char *buffer, const char *format, ...)`,
/// with no bound on the buffer.
pub extern "C" fn sprintf_va(buf: Ptr, format: Ptr, va: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if buf == 0 || format == 0 {
        errno::set(EINVAL);
        return -1;
    }
    match format_into::<u8>(Vc, &config(), buf, u64::MAX, format, va) {
        Ok(n) => {
            GuestPtr::<u8>::new(buf).add(n as usize).write(0);
            n.min(i32::MAX as u64) as i32
        }
        Err(e) => e,
    }
}

/// `int vsprintf(char *buffer, const char *format, va_list args)`:
/// `sprintf` with a `va_list`.
#[unsafe(no_mangle)]
pub extern "C" fn vsprintf(buf: Ptr, format: Ptr, va: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    sprintf_va(nt_types::narrow(buf), nt_types::narrow(format), nt_types::narrow(va))
}

/// `sscanf`'s body: `int sscanf(const char *input, const char *format,
/// ...)`: the number of fields assigned, or `EOF` if the input ended
/// before the first conversion.
pub extern "C" fn sscanf_va(input: Ptr, format: Ptr, va: Ptr) -> i32 {
    let input = nt_types::wide(input);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if input == 0 || format == 0 {
        errno::set(EINVAL);
        return scanf::EOF;
    }
    common_vsscanf(Vc, Config::default(), input, u64::MAX, format, va)
}

// ------------------------------------------------- the other forms (D1328)
//
// `_l` takes a locale, `_p` positional arguments, `_s` the size of the buffer,
// `_c` is ISO C's. The variadic forms are thunks in [`crate::ptr`] that call
// the `v` forms here. Learn has each family on one page ("_vsnprintf_s,
// _vsnprintf_s_l, ...").

/// Exports that convert their arguments (`crt_text::arg!`) and give `$body`.
macro_rules! forms {
    ($($name:ident($($a:ident: $t:tt),*) => $body:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(", $(stringify!($a), " ",)* ")`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t),*) -> i32 {
            $(let $a = crt_text::arg!($t, $a);)*
            $body
        }
    )*};
}

// Into the caller's buffer. The `_p` forms, `vswprintf` and `_vswprintf_l` go
// by the bounded functions' rules; the last two have no count here, as
// `swprintf`. The header's `_vswprintf_l` has one, msvcrt.dll's export has not
// (native run r1, 51923981536).
forms! {
    _vsnprintf_l(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        bounded::<u8>(Msvcrt(locale), buf, count, format, va);
    _vsnwprintf_l(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        bounded::<u16>(Msvcrt(locale), buf, count, format, va);
    _vsnprintf_c(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) => conforming::<u8>(Vc, buf, count, format, va);
    _vsnprintf_c_l(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        conforming::<u8>(Msvcrt(locale), buf, count, format, va);
    _vswprintf_c(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) => conforming_list(Vc, buf, count, format, va);
    _vswprintf_c_l(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        conforming_list(Msvcrt(locale), buf, count, format, va);
    _vsnprintf_s(buf: Ptr, size: Ptr, count: Ptr, format: Ptr, va: Ptr) =>
        common_vsnprintf_s::<u8>(Vc, &checked(), buf, size, count, format, va);
    _vsnprintf_s_l(buf: Ptr, size: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsnprintf_s::<u8>(Msvcrt(locale), &checked(), buf, size, count, format, va);
    _vsnwprintf_s(buf: Ptr, size: Ptr, count: Ptr, format: Ptr, va: Ptr) =>
        common_vsnprintf_s::<u16>(Vc, &checked(), buf, size, count, format, va);
    _vsnwprintf_s_l(buf: Ptr, size: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsnprintf_s::<u16>(Msvcrt(locale), &checked(), buf, size, count, format, va);
    _vsprintf_l(buf: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsprintf_with::<u8>(Msvcrt(locale), &config(), buf, u64::MAX, format, va);
    vswprintf(buf: Ptr, format: Ptr, va: Ptr) =>
        common_vsprintf_with::<u16>(Vc, &config(), buf, u64::MAX, format, va);
    _vswprintf_l(buf: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsprintf_with::<u16>(Msvcrt(locale), &config(), buf, u64::MAX, format, va);
    _vsprintf_p(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) =>
        common_vsprintf_with::<u8>(Vc, &positional(), buf, count, format, va);
    _vsprintf_p_l(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsprintf_with::<u8>(Msvcrt(locale), &positional(), buf, count, format, va);
    _vswprintf_p_l(buf: Ptr, count: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsprintf_with::<u16>(Msvcrt(locale), &positional(), buf, count, format, va);
    _vsprintf_s_l(buf: Ptr, size: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsprintf_s::<u8>(Msvcrt(locale), &checked(), buf, size, format, va);
    vswprintf_s(buf: Ptr, size: Ptr, format: Ptr, va: Ptr) =>
        common_vsprintf_s::<u16>(Vc, &checked(), buf, size, format, va);
    _vswprintf_s_l(buf: Ptr, size: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        common_vsprintf_s::<u16>(Msvcrt(locale), &checked(), buf, size, format, va);
}

// The length only.
forms! {
    _vscprintf_l(format: Ptr, locale: Ptr, va: Ptr) => length::<u8>(Msvcrt(locale), &config(), format, va);
    _vscprintf_p_l(format: Ptr, locale: Ptr, va: Ptr) => length::<u8>(Msvcrt(locale), &positional(), format, va);
    _vscwprintf(format: Ptr, va: Ptr) => length::<u16>(Vc, &config(), format, va);
    _vscwprintf_l(format: Ptr, locale: Ptr, va: Ptr) => length::<u16>(Msvcrt(locale), &config(), format, va);
    _vscwprintf_p_l(format: Ptr, locale: Ptr, va: Ptr) => length::<u16>(Msvcrt(locale), &positional(), format, va);
}

// To a stream, and to stdout.
forms! {
    _vfprintf_l(file: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        narrow_to(Msvcrt(locale), &config(), file, format, va);
    _vfprintf_p(file: Ptr, format: Ptr, va: Ptr) => narrow_to(Vc, &positional(), file, format, va);
    _vfprintf_p_l(file: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        narrow_to(Msvcrt(locale), &positional(), file, format, va);
    vfprintf_s(file: Ptr, format: Ptr, va: Ptr) => narrow_to(Vc, &checked(), file, format, va);
    _vfprintf_s_l(file: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        narrow_to(Msvcrt(locale), &checked(), file, format, va);
    vfwprintf(file: Ptr, format: Ptr, va: Ptr) => wide_to(Vc, &config(), file, format, va);
    _vfwprintf_l(file: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        wide_to(Msvcrt(locale), &config(), file, format, va);
    _vfwprintf_p(file: Ptr, format: Ptr, va: Ptr) => wide_to(Vc, &positional(), file, format, va);
    _vfwprintf_p_l(file: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        wide_to(Msvcrt(locale), &positional(), file, format, va);
    vfwprintf_s(file: Ptr, format: Ptr, va: Ptr) => wide_to(Vc, &checked(), file, format, va);
    _vfwprintf_s_l(file: Ptr, format: Ptr, locale: Ptr, va: Ptr) =>
        wide_to(Msvcrt(locale), &checked(), file, format, va);
    vprintf(format: Ptr, va: Ptr) => narrow_to(Vc, &config(), stdout(), format, va);
    _vprintf_l(format: Ptr, locale: Ptr, va: Ptr) => narrow_to(Msvcrt(locale), &config(), stdout(), format, va);
    _vprintf_p(format: Ptr, va: Ptr) => narrow_to(Vc, &positional(), stdout(), format, va);
    _vprintf_p_l(format: Ptr, locale: Ptr, va: Ptr) =>
        narrow_to(Msvcrt(locale), &positional(), stdout(), format, va);
    vprintf_s(format: Ptr, va: Ptr) => narrow_to(Vc, &checked(), stdout(), format, va);
    _vprintf_s_l(format: Ptr, locale: Ptr, va: Ptr) => narrow_to(Msvcrt(locale), &checked(), stdout(), format, va);
    vwprintf(format: Ptr, va: Ptr) => wide_to(Vc, &config(), stdout(), format, va);
    _vwprintf_l(format: Ptr, locale: Ptr, va: Ptr) => wide_to(Msvcrt(locale), &config(), stdout(), format, va);
    _vwprintf_p(format: Ptr, va: Ptr) => wide_to(Vc, &positional(), stdout(), format, va);
    _vwprintf_p_l(format: Ptr, locale: Ptr, va: Ptr) =>
        wide_to(Msvcrt(locale), &positional(), stdout(), format, va);
    vwprintf_s(format: Ptr, va: Ptr) => wide_to(Vc, &checked(), stdout(), format, va);
    _vwprintf_s_l(format: Ptr, locale: Ptr, va: Ptr) => wide_to(Msvcrt(locale), &checked(), stdout(), format, va);
}

/// To the console, never through stdout (`crt_text::conio`).
fn console<C: Unit>(st: Msvcrt, cfg: &printf::Config, format: u64, va: u64) -> i32 {
    vcprintf_with::<C>(st, st, format, va, cfg)
}

forms! {
    _vcprintf(format: Ptr, va: Ptr) => console::<u8>(Vc, &config(), format, va);
    _vcprintf_l(format: Ptr, locale: Ptr, va: Ptr) => console::<u8>(Msvcrt(locale), &config(), format, va);
    _vcprintf_p(format: Ptr, va: Ptr) => console::<u8>(Vc, &positional(), format, va);
    _vcprintf_p_l(format: Ptr, locale: Ptr, va: Ptr) => console::<u8>(Msvcrt(locale), &positional(), format, va);
    _vcwprintf(format: Ptr, va: Ptr) => console::<u16>(Vc, &config(), format, va);
    _vcwprintf_l(format: Ptr, locale: Ptr, va: Ptr) => console::<u16>(Msvcrt(locale), &config(), format, va);
    _vcwprintf_p(format: Ptr, va: Ptr) => console::<u16>(Vc, &positional(), format, va);
    _vcwprintf_p_l(format: Ptr, locale: Ptr, va: Ptr) =>
        console::<u16>(Msvcrt(locale), &positional(), format, va);
}

/// `sprintf_s`'s body: `int sprintf_s(char *buffer, size_t size, const char
/// *format, ...)`.
pub extern "C" fn sprintf_s_va(buf: Ptr, size: Ptr, format: Ptr, va: Ptr) -> i32 {
    common_vsprintf_s::<u8>(Vc, &checked(), wide(buf), wide(size), wide(format), wide(va))
}
