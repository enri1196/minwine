//! `strtol`, `strtod`, `atoi`, `_itoa` and their wide forms, over
//! `crt::strto` (D106). `long` is 32 bits. Out-of-range values saturate
//! with `ERANGE`; a NULL string or a bad base is an invalid parameter.
//! Each `_o_` twin runs the same core on the OS CRT state (D154, D887);
//! the floating-point ones have none yet, as each state's decimal point
//! differs natively.

use crt::strto;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE, State};
use crate::invalid;

fn at8(s: u64) -> impl Fn(usize) -> u32 {
    move |i| u32::from(GuestPtr::<u8>::new(s).add(i).read())
}

fn at16(s: u64) -> impl Fn(usize) -> u32 {
    move |i| u32::from(GuestPtr::<u16>::new(s).add(i).read())
}

fn integer(st: State, s: u64, end: u64, base: i32, signed: bool, bits: u32, wide: bool) -> u64 {
    if end != 0 {
        ptr::write_u64(end, s);
    }
    if s == 0 || base == 1 || !(0..=36).contains(&base) {
        return invalid::fail_in(st, 0);
    }
    let r = if wide {
        strto::int(at16(s), base as u32, signed, bits)
    } else {
        strto::int(at8(s), base as u32, signed, bits)
    };
    if end != 0 && r.end > 0 {
        ptr::write_u64(end, s + r.end as u64 * if wide { 2 } else { 1 });
    }
    if r.overflow {
        errno::set_in(st, ERANGE);
    }
    r.value
}

/// The `strto*` exports; an entry with `/ _o_name` also gets its OS-mode
/// twin (D154, D887).
macro_rules! strtoi {
    ($($name:ident $(/ $o_name:ident)?: $ret:ty, $signed:expr, $bits:expr, $wide:expr;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: u64, end: u64, base: i32) -> $ret {
            integer(State::App, s, end, base, $signed, $bits, $wide) as $ret
        }
        $(
            #[doc = concat!("`", stringify!($name), "`'s OS-mode twin (D154, D887).")]
            #[unsafe(no_mangle)]
            pub extern "C" fn $o_name(s: u64, end: u64, base: i32) -> $ret {
                integer(State::Os, s, end, base, $signed, $bits, $wide) as $ret
            }
        )?
    )*};
}

strtoi! {
    strtol / _o_strtol: i32, true, 32, false;
    strtoul / _o_strtoul: u32, false, 32, false;
    strtoll / _o_strtoll: i64, true, 64, false;
    strtoull / _o_strtoull: u64, false, 64, false;
    _strtoi64 / _o__strtoi64: i64, true, 64, false;
    _strtoui64 / _o__strtoui64: u64, false, 64, false;
    strtoimax: i64, true, 64, false;
    strtoumax: u64, false, 64, false;
    wcstol / _o_wcstol: i32, true, 32, true;
    wcstoul / _o_wcstoul: u32, false, 32, true;
    wcstoll / _o_wcstoll: i64, true, 64, true;
    wcstoull / _o_wcstoull: u64, false, 64, true;
    _wcstoi64 / _o__wcstoi64: i64, true, 64, true;
    _wcstoui64 / _o__wcstoui64: u64, false, 64, true;
}

fn atoi_in(st: State, s: u64) -> i32 {
    integer(st, s, 0, 10, true, 32, false) as i32
}

fn atoll_in(st: State, s: u64) -> i64 {
    integer(st, s, 0, 10, true, 64, false) as i64
}

fn wtoi_in(st: State, s: u64) -> i32 {
    integer(st, s, 0, 10, true, 32, true) as i32
}

twin! {
    /// `int atoi(const char *s)`
    atoi, _o_atoi => atoi_in(s: u64) -> i32
}

twin! {
    /// `long atol(const char *s)`
    atol, _o_atol => atoi_in(s: u64) -> i32
}

twin! {
    /// `long long atoll(const char *s)`
    atoll, _o_atoll => atoll_in(s: u64) -> i64
}

twin! {
    /// `__int64 _atoi64(const char *s)`
    _atoi64, _o__atoi64 => atoll_in(s: u64) -> i64
}

twin! {
    /// `int _wtoi(const wchar_t *s)`
    _wtoi, _o__wtoi => wtoi_in(s: u64) -> i32
}

twin! {
    /// `long _wtol(const wchar_t *s)` (D865): `long` is 32 bits, so `_wtoi`.
    _wtol, _o__wtol => wtoi_in(s: u64) -> i32
}

fn wtoi64_in(st: State, s: u64) -> i64 {
    integer(st, s, 0, 10, true, 64, true) as i64
}

twin! {
    /// `__int64 _wtoi64(const wchar_t *s)` (D892): `_atoi64` in UTF-16
    /// units; saturated with `ERANGE`, NULL an invalid parameter (0).
    _wtoi64, _o__wtoi64 => wtoi64_in(s: u64) -> i64
}

// The `_l` forms (D892): the `_locale_t`, or the calling state's locale when
// it is NULL, gives the decimal point and the spaces. Every locale minwine
// has uses '.' and the "C" spaces (D889), so the locale is not read and each
// is its plain function; the twins report in the OS state.

fn strtol_l_in(st: State, s: u64, end: u64, base: i32, _locale: u64) -> i32 {
    integer(st, s, end, base, true, 32, false) as i32
}

twin! {
    /// `long _strtol_l(const char *s, char **end, int base, _locale_t locale)`
    _strtol_l, _o__strtol_l => strtol_l_in(s: u64, end: u64, base: i32, locale: u64) -> i32
}

fn strtod_l_in(st: State, s: u64, end: u64, _locale: u64) -> f64 {
    floating(st, s, end, false)
}

twin! {
    /// `double _strtod_l(const char *s, char **end, _locale_t locale)`
    _strtod_l, _o__strtod_l => strtod_l_in(s: u64, end: u64, locale: u64) -> f64
}

fn strtof_l_in(st: State, s: u64, end: u64, _locale: u64) -> f32 {
    strtof_in(st, s, end)
}

twin! {
    /// `float _strtof_l(const char *s, char **end, _locale_t locale)`: as
    /// `strtof`, through `double`.
    _strtof_l, _o__strtof_l => strtof_l_in(s: u64, end: u64, locale: u64) -> f32
}

/// The floating conversions. The decimal point is '.' in every locale ours
/// has ("C" and English), so they read no locale (D889: r1
/// `locale-os-strtod-1,5-x10` 10 in the OS state's "C"); the twins report
/// through the OS state's errno and handler.
fn floating(st: State, s: u64, end: u64, wide: bool) -> f64 {
    if end != 0 {
        ptr::write_u64(end, s);
    }
    if s == 0 {
        return invalid::fail_in(st, 0.0);
    }
    let r = if wide { strto::float(at16(s)) } else { strto::float(at8(s)) };
    if end != 0 && r.end > 0 {
        ptr::write_u64(end, s + r.end as u64 * if wide { 2 } else { 1 });
    }
    if r.range {
        errno::set_in(st, ERANGE);
    }
    r.value
}

twin! {
    /// `double strtod(const char *s, char **end)`
    strtod, _o_strtod => strtod_in(s: u64, end: u64) -> f64
}

fn strtod_in(st: State, s: u64, end: u64) -> f64 {
    floating(st, s, end, false)
}

twin! {
    /// `float strtof(const char *s, char **end)`: through `double` (partial:
    /// a value close to a `float` tie can round twice).
    strtof, _o_strtof => strtof_in(s: u64, end: u64) -> f32
}

fn strtof_in(st: State, s: u64, end: u64) -> f32 {
    let d = floating(st, s, end, false);
    let f = d as f32;
    if f.is_infinite() && d.is_finite() {
        errno::set_in(st, ERANGE);
    }
    f
}

twin! {
    /// `double atof(const char *s)`
    atof, _o_atof => atof_in(s: u64) -> f64
}

fn atof_in(st: State, s: u64) -> f64 {
    floating(st, s, 0, false)
}

twin! {
    /// `double wcstod(const wchar_t *s, wchar_t **end)`
    wcstod, _o_wcstod => wcstod_in(s: u64, end: u64) -> f64
}

fn wcstod_in(st: State, s: u64, end: u64) -> f64 {
    floating(st, s, end, true)
}

twin! {
    /// `double _wtof(const wchar_t *s)`
    _wtof, _o__wtof => wtof_in(s: u64) -> f64
}

fn wtof_in(st: State, s: u64) -> f64 {
    floating(st, s, 0, true)
}

/// Write `v` in `radix` to `buf`, with a minus sign when `neg`; a bad
/// buffer or radix is `st`'s `EINVAL` and invalid parameter.
fn to_text(st: State, mut v: u64, neg: bool, buf: u64, radix: i32) -> u64 {
    if buf == 0 || !(2..=36).contains(&radix) {
        if buf != 0 {
            ptr::write_u8(buf, 0);
        }
        errno::set_in(st, EINVAL);
        invalid::parameter_for(st);
        return buf;
    }
    let mut tmp = [0u8; 66];
    let mut n = 0;
    loop {
        let d = (v % radix as u64) as u8;
        tmp[n] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
        n += 1;
        v /= radix as u64;
        if v == 0 {
            break;
        }
    }
    let mut p = buf;
    if neg {
        ptr::write_u8(p, b'-');
        p += 1;
    }
    while n > 0 {
        n -= 1;
        ptr::write_u8(p, tmp[n]);
        p += 1;
    }
    ptr::write_u8(p, 0);
    buf
}

fn itoa_in(st: State, value: i32, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_text(st, u64::from(value.unsigned_abs()), true, buf, radix)
    } else {
        to_text(st, u64::from(value as u32), false, buf, radix)
    }
}

fn ultoa_in(st: State, value: u32, buf: u64, radix: i32) -> u64 {
    to_text(st, u64::from(value), false, buf, radix)
}

fn i64toa_in(st: State, value: i64, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_text(st, value.unsigned_abs(), true, buf, radix)
    } else {
        to_text(st, value as u64, false, buf, radix)
    }
}

fn ui64toa_in(st: State, value: u64, buf: u64, radix: i32) -> u64 {
    to_text(st, value, false, buf, radix)
}

twin! {
    /// `char *_itoa(int value, char *buf, int radix)`: negative only in base 10.
    _itoa, _o__itoa => itoa_in(value: i32, buf: u64, radix: i32) -> u64
}

twin! {
    /// `char *_ltoa(long value, char *buf, int radix)`
    _ltoa, _o__ltoa => itoa_in(value: i32, buf: u64, radix: i32) -> u64
}

twin! {
    /// `char *_ultoa(unsigned long value, char *buf, int radix)`
    _ultoa, _o__ultoa => ultoa_in(value: u32, buf: u64, radix: i32) -> u64
}

twin! {
    /// `char *_i64toa(__int64 value, char *buf, int radix)`
    _i64toa, _o__i64toa => i64toa_in(value: i64, buf: u64, radix: i32) -> u64
}

twin! {
    /// `char *_ui64toa(unsigned __int64 value, char *buf, int radix)`
    _ui64toa, _o__ui64toa => ui64toa_in(value: u64, buf: u64, radix: i32) -> u64
}

/// [`to_text`] in UTF-16 units (D892): a bad buffer or radix is `st`'s
/// `EINVAL` and invalid parameter, an empty string left when there is a
/// buffer.
fn to_wide_text(st: State, v: u64, neg: bool, buf: u64, radix: i32) -> u64 {
    let out = GuestPtr::<u16>::new(buf);
    if buf == 0 || !(2..=36).contains(&radix) {
        if buf != 0 {
            out.write(0);
        }
        errno::set_in(st, EINVAL);
        invalid::parameter_for(st);
        return buf;
    }
    let mut text = [0u8; 66];
    let n = crt::secure::int_text(v, neg, radix as u32, &mut text);
    for (i, &c) in text[..n].iter().enumerate() {
        out.add(i).write(u16::from(c));
    }
    out.add(n).write(0);
    buf
}

fn itow_in(st: State, value: i32, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_wide_text(st, u64::from(value.unsigned_abs()), true, buf, radix)
    } else {
        to_wide_text(st, u64::from(value as u32), false, buf, radix)
    }
}

twin! {
    /// `wchar_t *_itow(int value, wchar_t *buffer, int radix)` (D892):
    /// `_itoa` in UTF-16 units, negative only in base 10.
    _itow, _o__itow => itow_in(value: i32, buf: u64, radix: i32) -> u64
}

/// The `_s` forms of `_itoa` and friends: `errno_t` with a buffer size.
/// A NULL buffer, a zero size or a radix outside 2 to 36 is `EINVAL`, a
/// buffer too small for the digits and terminator `ERANGE`; both report an
/// invalid parameter and leave an empty string when there is a buffer
/// ("_itoa_s, _itow_s functions", Microsoft Learn).
fn to_text_s(st: State, v: u64, neg: bool, buf: u64, size: u64, radix: i32) -> i32 {
    if buf == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_u8(buf, 0);
    if !(2..=36).contains(&radix) {
        return invalid::fail_in(st, EINVAL);
    }
    let mut digits = 1u64;
    let mut x = v / radix as u64;
    while x > 0 {
        digits += 1;
        x /= radix as u64;
    }
    if digits + u64::from(neg) + 1 > size {
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    to_text(st, v, neg, buf, radix);
    0
}

fn itoa_s_in(st: State, value: i32, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_text_s(st, u64::from(value.unsigned_abs()), true, buf, size, radix)
    } else {
        to_text_s(st, u64::from(value as u32), false, buf, size, radix)
    }
}

fn i64toa_s_in(st: State, value: i64, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_text_s(st, value.unsigned_abs(), true, buf, size, radix)
    } else {
        to_text_s(st, value as u64, false, buf, size, radix)
    }
}

fn ui64toa_s_in(st: State, value: u64, buf: u64, size: u64, radix: i32) -> i32 {
    to_text_s(st, value, false, buf, size, radix)
}

fn ui64tow_s_in(st: State, value: u64, buf: u64, size: u64, radix: i32) -> i32 {
    to_wide_text_s(st, value, false, buf, size, radix)
}

twin! {
    /// `errno_t _itoa_s(int value, char *buffer, size_t size, int radix)`
    _itoa_s, _o__itoa_s => itoa_s_in(value: i32, buf: u64, size: u64, radix: i32) -> i32
}

twin! {
    /// `errno_t _i64toa_s(__int64 value, char *buffer, size_t size, int radix)`
    _i64toa_s, _o__i64toa_s => i64toa_s_in(value: i64, buf: u64, size: u64, radix: i32) -> i32
}

twin! {
    /// `errno_t _ui64toa_s(unsigned __int64 value, char *buffer, size_t size, int radix)`
    _ui64toa_s, _o__ui64toa_s => ui64toa_s_in(value: u64, buf: u64, size: u64, radix: i32) -> i32
}

twin! {
    /// `errno_t _ui64tow_s(unsigned __int64 value, wchar_t *buffer, size_t
    /// size, int radix)` (D796): `_ui64toa_s` in UTF-16 units, `size` counted
    /// in them ("_itoa_s, _itow_s functions", Microsoft Learn).
    _ui64tow_s, _o__ui64tow_s => ui64tow_s_in(value: u64, buf: u64, size: u64, radix: i32) -> i32
}

/// The wide `_s` forms (D796, D865): `crt::secure::int_text_s`'s checks and
/// `crt::secure::int_text`'s digits, in UTF-16 units, `size` counted in
/// them ("_itoa_s, _itow_s functions", Microsoft Learn).
fn to_wide_text_s(st: State, v: u64, neg: bool, buf: u64, size: u64, radix: i32) -> i32 {
    let mut text = [0u8; 66];
    let len = if (2..=36).contains(&radix) { crt::secure::int_text(v, neg, radix as u32, &mut text) } else { 0 };
    let out = GuestPtr::<u16>::new(buf);
    match crt::secure::int_text_s(buf != 0, size, radix, len as u64) {
        crt::secure::Outcome::Write { n, .. } => {
            for (i, &c) in text[..n as usize].iter().enumerate() {
                out.add(i).write(u16::from(c));
            }
            out.add(n as usize).write(0);
            0
        }
        crt::secure::Outcome::Fail { errno: e, clear } => {
            if clear {
                out.write(0);
            }
            invalid::parameter_for(st);
            errno::set_in(st, e);
            e
        }
    }
}

fn itow_s_in(st: State, value: i32, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_wide_text_s(st, u64::from(value.unsigned_abs()), true, buf, size, radix)
    } else {
        to_wide_text_s(st, u64::from(value as u32), false, buf, size, radix)
    }
}

fn ultow_s_in(st: State, value: u32, buf: u64, size: u64, radix: i32) -> i32 {
    to_wide_text_s(st, u64::from(value), false, buf, size, radix)
}

twin! {
    /// `errno_t _itow_s(int value, wchar_t *buffer, size_t size, int radix)`
    /// (D865): as `_itoa_s`, negative only in base 10, in UTF-16 units.
    _itow_s, _o__itow_s => itow_s_in(value: i32, buf: u64, size: u64, radix: i32) -> i32
}

twin! {
    /// `errno_t _ltow_s(long value, wchar_t *buffer, size_t size, int radix)`
    /// (D865): `long` is 32 bits, so `_itow_s`.
    _ltow_s, _o__ltow_s => itow_s_in(value: i32, buf: u64, size: u64, radix: i32) -> i32
}

twin! {
    /// `errno_t _ultow_s(unsigned long value, wchar_t *buffer, size_t size, int
    /// radix)` (D865)
    _ultow_s, _o__ultow_s => ultow_s_in(value: u32, buf: u64, size: u64, radix: i32) -> i32
}
