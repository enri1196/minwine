//! Numbers from text and text from integers (D1322): `crt_text::convert`'s
//! cores for msvcrt. Floating-point text is read as the C runtimes before
//! Visual Studio 2015 read it ([`crt_text::Crt::LEGACY_FLOATS`]).

use crt_text::convert::*;
use crt_text::cvt::*;
use crt_text::locale::LocalePtr;
use guest_common::ptr::GuestPtr;

use super::Vc;

text! {
    _atodbl => atodbl_in(value: GuestPtr<f64>, s: GuestPtr<u8>) -> i32;
    _atoi64 => atoll_in(s: GuestPtr<u8>) -> i64;
    _atoldbl => atoldbl_in(value: GuestPtr<LongDouble>, s: GuestPtr<u8>) -> i32;
    _ecvt => ecvt_in(value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> GuestPtr<u8>;
    _ecvt_s => ecvt_s_in(buf: GuestPtr<u8>, size: usize, value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> i32;
    _fcvt => fcvt_in(value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> GuestPtr<u8>;
    _fcvt_s => fcvt_s_in(buf: GuestPtr<u8>, size: usize, value: f64, count: i32, pdec: GuestPtr<i32>, psign: GuestPtr<i32>) -> i32;
    _gcvt => gcvt_in(value: f64, digits: i32, buf: GuestPtr<u8>) -> GuestPtr<u8>;
    _gcvt_s => gcvt_s_in(buf: GuestPtr<u8>, size: usize, value: f64, digits: i32) -> i32;
    _i64toa => i64toa_in(value: i64, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>;
    _i64toa_s => i64toa_s_in(value: i64, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32;
    _i64tow => i64toa_in(value: i64, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>;
    _i64tow_s => i64toa_s_in(value: i64, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32;
    _itoa => itoa_in(value: i32, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>;
    _itoa_s => itoa_s_in(value: i32, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32;
    _itow => itoa_in(value: i32, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>;
    _itow_s => itoa_s_in(value: i32, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32;
    _ltoa => itoa_in(value: i32, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>;
    _ltoa_s => itoa_s_in(value: i32, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32;
    _ltow => itoa_in(value: i32, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>;
    _ltow_s => itoa_s_in(value: i32, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32;
    _strtod_l => strtod_l_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, locale: LocalePtr) -> f64;
    _strtol_l => strtol_l_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, base: i32, locale: LocalePtr) -> i32;
    _ui64toa => ui64toa_in(value: u64, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>;
    _ui64toa_s => ui64toa_s_in(value: u64, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32;
    _ui64tow => ui64toa_in(value: u64, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>;
    _ui64tow_s => ui64toa_s_in(value: u64, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32;
    _ultoa => ultoa_in(value: u32, buf: GuestPtr<u8>, radix: i32) -> GuestPtr<u8>;
    _ultoa_s => ultoa_s_in(value: u32, buf: GuestPtr<u8>, size: usize, radix: i32) -> i32;
    _ultow => ultoa_in(value: u32, buf: GuestPtr<u16>, radix: i32) -> GuestPtr<u16>;
    _ultow_s => ultoa_s_in(value: u32, buf: GuestPtr<u16>, size: usize, radix: i32) -> i32;
    _wtof => atof_in(s: GuestPtr<u16>) -> f64;
    _wtoi => atoi_in(s: GuestPtr<u16>) -> i32;
    _wtoi64 => atoll_in(s: GuestPtr<u16>) -> i64;
    _wtol => atoi_in(s: GuestPtr<u16>) -> i32;
    atol => atoi_in(s: GuestPtr<u8>) -> i32;
    strtod => strtod_in(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>) -> f64;
    wcstod => strtod_in(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>) -> f64;
}

// No locale ours has moves the decimal point or changes the digits.
text_l! {
    _atodbl_l => atodbl_in(value: GuestPtr<f64>, s: GuestPtr<u8>) -> i32;
    _atof_l => atof_in(s: GuestPtr<u8>) -> f64;
    _atoflt_l => atoflt_in(value: GuestPtr<f32>, s: GuestPtr<u8>) -> i32;
    _atoi64_l => atoll_l_in(s: GuestPtr<u8>) -> i64;
    _atoi_l => atoi_l_in(s: GuestPtr<u8>) -> i32;
    _atol_l => atoi_l_in(s: GuestPtr<u8>) -> i32;
    _atoldbl_l => atoldbl_in(value: GuestPtr<LongDouble>, s: GuestPtr<u8>) -> i32;
    _wcstod_l => strtod_in(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>) -> f64;
    _wtof_l => atof_in(s: GuestPtr<u16>) -> f64;
    _wtoi64_l => atoll_l_in(s: GuestPtr<u16>) -> i64;
    _wtoi_l => atoi_l_in(s: GuestPtr<u16>) -> i32;
    _wtol_l => atoi_l_in(s: GuestPtr<u16>) -> i32;
}

/// `strtol` and its relatives: the plain names and the `_l` ones.
macro_rules! integers {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr, $unit:ty;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: GuestPtr<$unit>, end: GuestPtr<GuestPtr<$unit>>, base: i32) -> $ret {
            integer(Vc, s, end, base, $signed, $bits) as $ret
        }
    )*};
}

/// [`integers`] with a `_locale_t`, which is not read.
macro_rules! integers_l {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr, $unit:ty;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base, locale)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: GuestPtr<$unit>, end: GuestPtr<GuestPtr<$unit>>, base: i32, _locale: LocalePtr) -> $ret {
            integer(Vc, s, end, base, $signed, $bits) as $ret
        }
    )*};
}

integers! {
    wcstol: i32, true, 32, u16;
    wcstoul: u32, false, 32, u16;
    _wcstoi64: i64, true, 64, u16;
    _wcstoui64: u64, false, 64, u16;
}

integers_l! {
    _strtoul_l: u32, false, 32, u8;
    _strtoi64_l: i64, true, 64, u8;
    _strtoui64_l: u64, false, 64, u8;
    _wcstol_l: i32, true, 32, u16;
    _wcstoul_l: u32, false, 32, u16;
    _wcstoi64_l: i64, true, 64, u16;
    _wcstoui64_l: u64, false, 64, u16;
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
