//! `strtol`, `strtod`, `atoi`, `_itoa` and their wide forms, over
//! `crt::strto` (D106). `long` is 32 bits. Out-of-range values saturate
//! with `ERANGE`; a NULL string or a bad base is an invalid parameter.
//! Each `_o_` twin runs the same core on the OS CRT state (D154, D887);
//! the floating-point ones have none yet, as each state's decimal point
//! differs natively.

// The cores this DLL shares with msvcrt.dll (D1322).
pub(crate) use crt_text::convert::*;
use crt_text::cvt::*;
use crt_text::locale::LocalePtr;
use guest_common::ptr::GuestPtr;

use crate::errno::State;

/// The `strto*` exports; an entry with `/ _o_name` also gets its OS-mode
/// twin (D154, D887).
macro_rules! strtoi {
    ($($name:ident $(/ $o_name:ident)?: $ret:ty, $signed:expr, $bits:expr, $unit:ty;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: GuestPtr<$unit>, end: GuestPtr<GuestPtr<$unit>>, base: i32) -> $ret {
            integer(State::App, s, end, base, $signed, $bits) as $ret
        }
        $(
            #[doc = concat!("`", stringify!($name), "`'s OS-mode twin (D154, D887).")]
            #[unsafe(no_mangle)]
            pub extern "C" fn $o_name(s: GuestPtr<$unit>, end: GuestPtr<GuestPtr<$unit>>, base: i32) -> $ret {
                integer(State::Os, s, end, base, $signed, $bits) as $ret
            }
        )?
    )*};
}

strtoi! {
    strtol / _o_strtol: i32, true, 32, u8;
    strtoul / _o_strtoul: u32, false, 32, u8;
    strtoll / _o_strtoll: i64, true, 64, u8;
    strtoull / _o_strtoull: u64, false, 64, u8;
    _strtoi64 / _o__strtoi64: i64, true, 64, u8;
    _strtoui64 / _o__strtoui64: u64, false, 64, u8;
    strtoimax: i64, true, 64, u8;
    strtoumax: u64, false, 64, u8;
    wcstoimax: i64, true, 64, u16;
    wcstoumax: u64, false, 64, u16;
    wcstol / _o_wcstol: i32, true, 32, u16;
    wcstoul / _o_wcstoul: u32, false, 32, u16;
    wcstoll / _o_wcstoll: i64, true, 64, u16;
    wcstoull / _o_wcstoull: u64, false, 64, u16;
    _wcstoi64 / _o__wcstoi64: i64, true, 64, u16;
    _wcstoui64 / _o__wcstoui64: u64, false, 64, u16;
}

twin! {
    /// `int atoi(const char *s)`
    atoi, _o_atoi => atoi_in(s: GuestPtr<u8>) -> i32
}

twin! {
    /// `long atol(const char *s)`
    atol, _o_atol => atoi_in(s: GuestPtr<u8>) -> i32
}

twin! {
    /// `long long atoll(const char *s)`
    atoll, _o_atoll => atoll_in(s: GuestPtr<u8>) -> i64
}

twin! {
    /// `__int64 _atoi64(const char *s)`
    _atoi64, _o__atoi64 => atoll_in(s: GuestPtr<u8>) -> i64
}

twin! {
    /// `int _wtoi(const wchar_t *s)`
    _wtoi, _o__wtoi => atoi_in(s: GuestPtr<u16>) -> i32
}

twin! {
    /// `long _wtol(const wchar_t *s)` (D865): `long` is 32 bits, so `_wtoi`.
    _wtol, _o__wtol => atoi_in(s: GuestPtr<u16>) -> i32
}

twin! {
    /// `__int64 _wtoi64(const wchar_t *s)` (D892): `_atoi64` in UTF-16
    /// units; saturated with `ERANGE`, NULL an invalid parameter (0).
    _wtoi64, _o__wtoi64 => atoll_in(s: GuestPtr<u16>) -> i64
}

// The `_l` forms (D892): the `_locale_t`, or the calling state's locale when
// it is NULL, gives the decimal point and the spaces. Every locale minwine
// has uses '.' and the "C" spaces (D889), so the locale is not read and each
// is its plain function; the twins report in the OS state.

twin! {
    /// `long _strtol_l(const char *s, char **end, int base, _locale_t locale)`
    _strtol_l, _o__strtol_l => strtol_l_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, base: i32, locale: LocalePtr) -> i32
}

twin! {
    /// `double _strtod_l(const char *s, char **end, _locale_t locale)`
    _strtod_l, _o__strtod_l => strtod_l_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, locale: LocalePtr) -> f64
}

twin! {
    /// `float _strtof_l(const char *s, char **end, _locale_t locale)`: as
    /// `strtof`, through `double`.
    _strtof_l, _o__strtof_l => strtof_l_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, locale: LocalePtr) -> f32
}

// The other `_l` forms (D895), by D892's rule: each is its plain function's
// core with the `_locale_t` not read, as every locale minwine has uses '.'
// and the "C" spaces (D889); the twins report in the OS state.

/// The integer `strto*` and `wcsto*` `_l` exports; an entry with `/ _o_name`
/// also gets its OS-mode twin.
macro_rules! strtoi_l {
    ($($name:ident $(/ $o_name:ident)?: $ret:ty, $signed:expr, $bits:expr, $unit:ty;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base, locale)` (D895)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: GuestPtr<$unit>, end: GuestPtr<GuestPtr<$unit>>, base: i32, _locale: LocalePtr) -> $ret {
            integer(State::App, s, end, base, $signed, $bits) as $ret
        }

        $(
            #[doc = concat!("`", stringify!($name), "`'s OS-mode twin (D154, D895).")]
            #[unsafe(no_mangle)]
            pub extern "C" fn $o_name(s: GuestPtr<$unit>, end: GuestPtr<GuestPtr<$unit>>, base: i32, _locale: LocalePtr) -> $ret {
                integer(State::Os, s, end, base, $signed, $bits) as $ret
            }
        )?
    )*};
}

strtoi_l! {
    _strtoul_l / _o__strtoul_l: u32, false, 32, u8;
    _strtoll_l / _o__strtoll_l: i64, true, 64, u8;
    _strtoull_l / _o__strtoull_l: u64, false, 64, u8;
    _strtoi64_l / _o__strtoi64_l: i64, true, 64, u8;
    _strtoui64_l / _o__strtoui64_l: u64, false, 64, u8;
    _wcstol_l / _o__wcstol_l: i32, true, 32, u16;
    _wcstoul_l / _o__wcstoul_l: u32, false, 32, u16;
    _wcstoll_l / _o__wcstoll_l: i64, true, 64, u16;
    _wcstoull_l / _o__wcstoull_l: u64, false, 64, u16;
    _wcstoi64_l / _o__wcstoi64_l: i64, true, 64, u16;
    _wcstoui64_l / _o__wcstoui64_l: u64, false, 64, u16;
    _strtoimax_l: i64, true, 64, u8;
    _strtoumax_l: u64, false, 64, u8;
    _wcstoimax_l: i64, true, 64, u16;
    _wcstoumax_l: u64, false, 64, u16;
}

twin_l! {
    /// `int _atoi_l(const char *s, _locale_t locale)`
    _atoi_l, _o__atoi_l => atoi_in(s: GuestPtr<u8>) -> i32
}

twin_l! {
    /// `long _atol_l(const char *s, _locale_t locale)`
    _atol_l, _o__atol_l => atoi_in(s: GuestPtr<u8>) -> i32
}

twin_l! {
    /// `long long _atoll_l(const char *s, _locale_t locale)`
    _atoll_l, _o__atoll_l => atoll_in(s: GuestPtr<u8>) -> i64
}

twin_l! {
    /// `__int64 _atoi64_l(const char *s, _locale_t locale)`
    _atoi64_l, _o__atoi64_l => atoll_in(s: GuestPtr<u8>) -> i64
}

twin_l! {
    /// `int _wtoi_l(const wchar_t *s, _locale_t locale)`
    _wtoi_l, _o__wtoi_l => atoi_in(s: GuestPtr<u16>) -> i32
}

twin_l! {
    /// `long _wtol_l(const wchar_t *s, _locale_t locale)`
    _wtol_l, _o__wtol_l => atoi_in(s: GuestPtr<u16>) -> i32
}

twin_l! {
    /// `__int64 _wtoi64_l(const wchar_t *s, _locale_t locale)`
    _wtoi64_l, _o__wtoi64_l => atoll_in(s: GuestPtr<u16>) -> i64
}

twin_l! {
    /// `long long _wtoll_l(const wchar_t *s, _locale_t locale)`
    _wtoll_l, _o__wtoll_l => atoll_in(s: GuestPtr<u16>) -> i64
}

twin_l! {
    /// `double _atof_l(const char *s, _locale_t locale)`
    _atof_l, _o__atof_l => atof_in(s: GuestPtr<u8>) -> f64
}

twin_l! {
    /// `double _wtof_l(const wchar_t *s, _locale_t locale)`
    _wtof_l, _o__wtof_l => atof_in(s: GuestPtr<u16>) -> f64
}

twin_l! {
    /// `double _wcstod_l(const wchar_t *s, wchar_t **end, _locale_t locale)`
    _wcstod_l, _o__wcstod_l => strtod_in(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>) -> f64
}

twin_l! {
    /// `float _wcstof_l(const wchar_t *s, wchar_t **end, _locale_t locale)`
    _wcstof_l, _o__wcstof_l => strtof_in(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>) -> f32
}

twin_l! {
    /// `int _atodbl_l(_CRT_DOUBLE *value, char *s, _locale_t locale)`
    _atodbl_l, _o__atodbl_l => atodbl_in(value: GuestPtr<f64>, s: GuestPtr<u8>) -> i32
}

twin_l! {
    /// `int _atoflt_l(_CRT_FLOAT *value, const char *s, _locale_t locale)`
    _atoflt_l, _o__atoflt_l => atoflt_in(value: GuestPtr<f32>, s: GuestPtr<u8>) -> i32
}

twin_l! {
    /// `int _atoldbl_l(_LDOUBLE *value, char *s, _locale_t locale)`
    _atoldbl_l, _o__atoldbl_l => atoldbl_in(value: GuestPtr<LongDouble>, s: GuestPtr<u8>) -> i32
}

twin! {
    /// `double strtod(const char *s, char **end)`
    strtod, _o_strtod => strtod_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>) -> f64
}

twin! {
    /// `float strtof(const char *s, char **end)`: through `double` (partial:
    /// a value close to a `float` tie can round twice).
    strtof, _o_strtof => strtof_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>) -> f32
}

twin! {
    /// `double atof(const char *s)`
    atof, _o_atof => atof_in(s: GuestPtr<u8>) -> f64
}

twin! {
    /// `double wcstod(const wchar_t *s, wchar_t **end)`
    wcstod, _o_wcstod => strtod_in(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>) -> f64
}

twin! {
    /// `double _wtof(const wchar_t *s)`
    _wtof, _o__wtof => atof_in(s: GuestPtr<u16>) -> f64
}

twin! {
    /// `char *_itoa(int value, char *buf, int radix)`: negative only in base 10.
    _itoa, _o__itoa => itoa_in(value: i32, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>
}

twin! {
    /// `char *_ltoa(long value, char *buf, int radix)`
    _ltoa, _o__ltoa => itoa_in(value: i32, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>
}

twin! {
    /// `char *_ultoa(unsigned long value, char *buf, int radix)`
    _ultoa, _o__ultoa => ultoa_in(value: u32, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>
}

twin! {
    /// `char *_i64toa(__int64 value, char *buf, int radix)`
    _i64toa, _o__i64toa => i64toa_in(value: i64, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>
}

twin! {
    /// `char *_ui64toa(unsigned __int64 value, char *buf, int radix)`
    _ui64toa, _o__ui64toa => ui64toa_in(value: u64, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_itow(int value, wchar_t *buffer, int radix)` (D892):
    /// `_itoa` in UTF-16 units, negative only in base 10.
    _itow, _o__itow => itoa_in(value: i32, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>
}

twin! {
    /// `errno_t _itoa_s(int value, char *buffer, size_t size, int radix)`
    _itoa_s, _o__itoa_s => itoa_s_in(value: i32, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32
}

twin! {
    /// `errno_t _i64toa_s(__int64 value, char *buffer, size_t size, int radix)`
    _i64toa_s, _o__i64toa_s => i64toa_s_in(value: i64, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32
}

twin! {
    /// `errno_t _ui64toa_s(unsigned __int64 value, char *buffer, size_t size, int radix)`
    _ui64toa_s, _o__ui64toa_s => ui64toa_s_in(value: u64, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32
}

twin! {
    /// `errno_t _ui64tow_s(unsigned __int64 value, wchar_t *buffer, size_t
    /// size, int radix)` (D796): `_ui64toa_s` in UTF-16 units, `size` counted
    /// in them ("_itoa_s, _itow_s functions", Microsoft Learn).
    _ui64tow_s, _o__ui64tow_s => ui64toa_s_in(value: u64, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32
}

twin! {
    /// `errno_t _itow_s(int value, wchar_t *buffer, size_t size, int radix)`
    /// (D865): as `_itoa_s`, negative only in base 10, in UTF-16 units.
    _itow_s, _o__itow_s => itoa_s_in(value: i32, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32
}

twin! {
    /// `errno_t _ltow_s(long value, wchar_t *buffer, size_t size, int radix)`
    /// (D865): `long` is 32 bits, so `_itow_s`.
    _ltow_s, _o__ltow_s => itoa_s_in(value: i32, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32
}

twin! {
    /// `errno_t _ultow_s(unsigned long value, wchar_t *buffer, size_t size, int
    /// radix)` (D865)
    _ultow_s, _o__ultow_s => ultoa_s_in(value: u32, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32
}

// D894: the rest of the integer-to-text family, each over its sibling's
// core.

twin! {
    /// `errno_t _ltoa_s(long value, char *buffer, size_t size, int radix)`
    /// (D894): `long` is 32 bits, so `_itoa_s`.
    _ltoa_s, _o__ltoa_s => itoa_s_in(value: i32, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32
}

twin! {
    /// `errno_t _ultoa_s(unsigned long value, char *buffer, size_t size, int
    /// radix)` (D894)
    _ultoa_s, _o__ultoa_s => ultoa_s_in(value: u32, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32
}

twin! {
    /// `wchar_t *_ltow(long value, wchar_t *buffer, int radix)` (D894):
    /// `long` is 32 bits, so `_itow`.
    _ltow, _o__ltow => itoa_in(value: i32, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>
}

twin! {
    /// `wchar_t *_ultow(unsigned long value, wchar_t *buffer, int radix)` (D894)
    _ultow, _o__ultow => ultoa_in(value: u32, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>
}

twin! {
    /// `wchar_t *_i64tow(__int64 value, wchar_t *buffer, int radix)` (D894):
    /// `_i64toa` in UTF-16 units, negative only in base 10.
    _i64tow, _o__i64tow => i64toa_in(value: i64, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>
}

twin! {
    /// `wchar_t *_ui64tow(unsigned __int64 value, wchar_t *buffer, int radix)`
    /// (D894)
    _ui64tow, _o__ui64tow => ui64toa_in(value: u64, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>
}

twin! {
    /// `errno_t _i64tow_s(__int64 value, wchar_t *buffer, size_t size, int
    /// radix)` (D894): `_i64toa_s` in UTF-16 units.
    _i64tow_s, _o__i64tow_s => i64toa_s_in(value: i64, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32
}

twin! {
    /// `long long _wtoll(const wchar_t *s)` (D894): `_wtoi64`.
    _wtoll, _o__wtoll => atoll_in(s: GuestPtr<u16>) -> i64
}

twin! {
    /// `float wcstof(const wchar_t *s, wchar_t **end)` (D894): `strtof` in
    /// UTF-16 units, through `double` (partial, as `strtof`).
    wcstof, _o_wcstof => strtof_in(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>) -> f32
}

// `_atodbl`, `_atoflt` and `_atoldbl` (D894, Learn "_atodbl, ..."): the
// value through `strtod`'s parser into the caller's structure; 0, or
// `_OVERFLOW` (3, the infinity stored, as Learn's example shows) or
// `_UNDERFLOW` (4, inferred: zero stored). Text that is not a number stores 0
// and returns 0. They report through their return value, not `errno`
// (inferred). A NULL pointer is an invalid parameter, `EINVAL` (inferred).

twin! {
    /// `int _atodbl(_CRT_DOUBLE *value, char *str)` (D894)
    _atodbl, _o__atodbl => atodbl_in(value: GuestPtr<f64>, s: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _atoflt(_CRT_FLOAT *value, const char *str)` (D894)
    _atoflt, _o__atoflt => atoflt_in(value: GuestPtr<f32>, s: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _atoldbl(_LDOUBLE *value, char *str)` (D894): the 10-byte x87
    /// value of the parsed double (partial: the double's range and
    /// precision, not the 80-bit format's).
    _atoldbl, _o__atoldbl => atoldbl_in(value: GuestPtr<LongDouble>, s: GuestPtr<u8>) -> i32
}

// `_ecvt`, `_fcvt`, `_gcvt` and their `_s` forms (D894): `crt_text::cvt`.

twin! {
    /// `char *_ecvt(double value, int count, int *dec, int *sign)` (D894):
    /// `count` significant digits in the state's own buffer, which each
    /// call overwrites. A NULL `dec` or `sign`, or a count of 0, is an
    /// invalid parameter: NULL and `EINVAL` (Learn).
    _ecvt, _o__ecvt => ecvt_in(value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> GuestPtr<u8>
}

twin! {
    /// `char *_fcvt(double value, int count, int *dec, int *sign)` (D894):
    /// `count` digits after the point, in `_ecvt`'s buffer.
    _fcvt, _o__fcvt => fcvt_in(value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> GuestPtr<u8>
}

twin! {
    /// `errno_t _ecvt_s(char *buffer, size_t sizeInBytes, double value, int
    /// count, int *dec, int *sign)` (D894, Learn's error table: a NULL
    /// buffer, `dec` or `sign`, or a size of 0, is `EINVAL`, the buffer
    /// untouched).
    _ecvt_s, _o__ecvt_s => ecvt_s_in(buf: GuestPtr<u8>, size: usize, value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> i32
}

twin! {
    /// `errno_t _fcvt_s(char *buffer, size_t sizeInBytes, double value, int
    /// count, int *dec, int *sign)` (D894): `_ecvt_s`'s checks.
    _fcvt_s, _o__fcvt_s => fcvt_s_in(buf: GuestPtr<u8>, size: usize, value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> i32
}

twin! {
    /// `char *_gcvt(double value, int digits, char *buffer)` (D894, Learn
    /// "_gcvt" and its example): `digits` significant digits, fixed when the
    /// exponent is from -1 to `digits - 1`, otherwise with a three-digit
    /// exponent. A NULL buffer is an invalid parameter: NULL and `EINVAL`.
    _gcvt, _o__gcvt => gcvt_in(value: f64, digits: i32, buf: GuestPtr<u8>) -> GuestPtr<u8>
}

twin! {
    /// `errno_t _gcvt_s(char *buffer, size_t sizeInBytes, double value, int
    /// digits)` (D894, Learn "_gcvt_s"'s error table): a NULL buffer, a size
    /// of 0 or a `digits` not below the size is `EINVAL`, the buffer
    /// untouched; text that does not fit `ERANGE` with an empty buffer
    /// (inferred; a negative `digits` is taken as `EINVAL`, inferred).
    _gcvt_s, _o__gcvt_s => gcvt_s_in(buf: GuestPtr<u8>, size: usize, value: f64, digits: i32) -> i32
}
