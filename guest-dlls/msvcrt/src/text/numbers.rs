//! Numbers from text and text from integers (D1322): `crt_text::convert`'s
//! cores for msvcrt. Floating-point text is read as the C runtimes before
//! Visual Studio 2015 read it ([`crt_text::Crt::LEGACY_FLOATS`]).

use crt_text::convert::*;
use crt_text::cvt::*;
use nt_types::Ptr;

use super::Vc;

text! {
    _atodbl => atodbl_in(value: Ptr, s: Ptr) -> i32;
    _atoi64 => atoll_in(s: Ptr) -> i64;
    _atoldbl => atoldbl_in(value: Ptr, s: Ptr) -> i32;
    _ecvt => ecvt_in(value: f64, count: i32, pdec: Ptr, psign: Ptr) -> u64;
    _ecvt_s => ecvt_s_in(buf: Ptr, size: Ptr, value: f64, count: i32, pdec: Ptr, psign: Ptr) -> i32;
    _fcvt => fcvt_in(value: f64, count: i32, pdec: Ptr, psign: Ptr) -> u64;
    _fcvt_s => fcvt_s_in(buf: Ptr, size: Ptr, value: f64, count: i32, pdec: Ptr, psign: Ptr) -> i32;
    _gcvt => gcvt_in(value: f64, digits: i32, buf: Ptr) -> u64;
    _gcvt_s => gcvt_s_in(buf: Ptr, size: Ptr, value: f64, digits: i32) -> i32;
    _i64toa => i64toa_in(value: i64, buf: Ptr, radix: i32) -> u64;
    _i64toa_s => i64toa_s_in(value: i64, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _i64tow => i64tow_in(value: i64, buf: Ptr, radix: i32) -> u64;
    _i64tow_s => i64tow_s_in(value: i64, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _itoa => itoa_in(value: i32, buf: Ptr, radix: i32) -> u64;
    _itoa_s => itoa_s_in(value: i32, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _itow => itow_in(value: i32, buf: Ptr, radix: i32) -> u64;
    _itow_s => itow_s_in(value: i32, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _ltoa => itoa_in(value: i32, buf: Ptr, radix: i32) -> u64;
    _ltoa_s => itoa_s_in(value: i32, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _ltow => itow_in(value: i32, buf: Ptr, radix: i32) -> u64;
    _ltow_s => itow_s_in(value: i32, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _strtod_l => strtod_l_in(s: Ptr, end: Ptr, locale: Ptr) -> f64;
    _strtol_l => strtol_l_in(s: Ptr, end: Ptr, base: i32, locale: Ptr) -> i32;
    _ui64toa => ui64toa_in(value: u64, buf: Ptr, radix: i32) -> u64;
    _ui64toa_s => ui64toa_s_in(value: u64, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _ui64tow => ui64tow_in(value: u64, buf: Ptr, radix: i32) -> u64;
    _ui64tow_s => ui64tow_s_in(value: u64, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _ultoa => ultoa_in(value: u32, buf: Ptr, radix: i32) -> u64;
    _ultoa_s => ultoa_s_in(value: u32, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _ultow => ultow_in(value: u32, buf: Ptr, radix: i32) -> u64;
    _ultow_s => ultow_s_in(value: u32, buf: Ptr, size: Ptr, radix: i32) -> i32;
    _wtof => wtof_in(s: Ptr) -> f64;
    _wtoi => wtoi_in(s: Ptr) -> i32;
    _wtoi64 => wtoi64_in(s: Ptr) -> i64;
    _wtol => wtoi_in(s: Ptr) -> i32;
    atol => atoi_in(s: Ptr) -> i32;
    strtod => strtod_in(s: Ptr, end: Ptr) -> f64;
    wcstod => wcstod_in(s: Ptr, end: Ptr) -> f64;
}

// No locale ours has moves the decimal point or changes the digits.
text_l! {
    _atodbl_l => atodbl_in(value: Ptr, s: Ptr) -> i32;
    _atof_l => atof_in(s: Ptr) -> f64;
    _atoflt_l => atoflt_in(value: Ptr, s: Ptr) -> i32;
    _atoi64_l => atoll_in(s: Ptr) -> i64;
    _atoi_l => atoi_in(s: Ptr) -> i32;
    _atol_l => atoi_in(s: Ptr) -> i32;
    _atoldbl_l => atoldbl_in(value: Ptr, s: Ptr) -> i32;
    _wcstod_l => wcstod_in(s: Ptr, end: Ptr) -> f64;
    _wtof_l => wtof_in(s: Ptr) -> f64;
    _wtoi64_l => wtoi64_in(s: Ptr) -> i64;
    _wtoi_l => wtoi_in(s: Ptr) -> i32;
    _wtol_l => wtoi_in(s: Ptr) -> i32;
}

/// `strtol` and its relatives: the plain names and the `_l` ones.
macro_rules! integers {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr, $wide:expr;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: Ptr, end: Ptr, base: i32) -> $ret {
            integer(Vc, nt_types::wide(s), nt_types::wide(end), base, $signed, $bits, $wide) as $ret
        }
    )*};
}

/// [`integers`] with a `_locale_t`, which is not read.
macro_rules! integers_l {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr, $wide:expr;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base, locale)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: Ptr, end: Ptr, base: i32, _locale: Ptr) -> $ret {
            integer(Vc, nt_types::wide(s), nt_types::wide(end), base, $signed, $bits, $wide) as $ret
        }
    )*};
}

integers! {
    wcstol: i32, true, 32, true;
    wcstoul: u32, false, 32, true;
    _wcstoi64: i64, true, 64, true;
    _wcstoui64: u64, false, 64, true;
}

integers_l! {
    _strtoul_l: u32, false, 32, false;
    _strtoi64_l: i64, true, 64, false;
    _strtoui64_l: u64, false, 64, false;
    _wcstol_l: i32, true, 32, true;
    _wcstoul_l: u32, false, 32, true;
    _wcstoi64_l: i64, true, 64, true;
    _wcstoui64_l: u64, false, 64, true;
}

/// `int _isnan(double x)`: 1 for a NaN, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn _isnan(x: f64) -> i32 {
    i32::from(x.is_nan())
}

/// `int _isnanf(float x)`, on x64 only (Learn, "isnan, _isnan, _isnanf").
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "C" fn _isnanf(x: f32) -> i32 {
    i32::from(x.is_nan())
}
