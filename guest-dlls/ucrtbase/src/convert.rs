//! `strtol`, `strtod`, `atoi`, `_itoa` and their wide forms, over
//! `crt::strto` (D106). `long` is 32 bits. Out-of-range values saturate
//! with `ERANGE`; a NULL string or a bad base is an invalid parameter.

use crt::strto;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE};
use crate::invalid;

fn at8(s: u64) -> impl Fn(usize) -> u32 {
    move |i| u32::from(GuestPtr::<u8>::new(s).add(i).read())
}

fn at16(s: u64) -> impl Fn(usize) -> u32 {
    move |i| u32::from(GuestPtr::<u16>::new(s).add(i).read())
}

fn integer(s: u64, end: u64, base: i32, signed: bool, bits: u32, wide: bool) -> u64 {
    if end != 0 {
        ptr::write_u64(end, s);
    }
    if s == 0 || base == 1 || !(0..=36).contains(&base) {
        return invalid::fail(0);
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
        errno::set(ERANGE);
    }
    r.value
}

macro_rules! strtoi {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr, $wide:expr;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: u64, end: u64, base: i32) -> $ret {
            integer(s, end, base, $signed, $bits, $wide) as $ret
        }
    )*};
}

strtoi! {
    strtol: i32, true, 32, false;
    strtoul: u32, false, 32, false;
    strtoll: i64, true, 64, false;
    strtoull: u64, false, 64, false;
    _strtoi64: i64, true, 64, false;
    _strtoui64: u64, false, 64, false;
    strtoimax: i64, true, 64, false;
    strtoumax: u64, false, 64, false;
    wcstol: i32, true, 32, true;
    wcstoul: u32, false, 32, true;
    wcstoll: i64, true, 64, true;
    wcstoull: u64, false, 64, true;
    _wcstoi64: i64, true, 64, true;
    _wcstoui64: u64, false, 64, true;
}

/// `int atoi(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atoi(s: u64) -> i32 {
    integer(s, 0, 10, true, 32, false) as i32
}

/// `long atol(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atol(s: u64) -> i32 {
    atoi(s)
}

/// `long long atoll(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atoll(s: u64) -> i64 {
    integer(s, 0, 10, true, 64, false) as i64
}

/// `__int64 _atoi64(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn _atoi64(s: u64) -> i64 {
    atoll(s)
}

/// `int _wtoi(const wchar_t *s)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtoi(s: u64) -> i32 {
    integer(s, 0, 10, true, 32, true) as i32
}

/// `long _wtol(const wchar_t *s)` (D865): `long` is 32 bits, so `_wtoi`.
#[unsafe(no_mangle)]
pub extern "C" fn _wtol(s: u64) -> i32 {
    _wtoi(s)
}

fn floating(s: u64, end: u64, wide: bool) -> f64 {
    if end != 0 {
        ptr::write_u64(end, s);
    }
    if s == 0 {
        return invalid::fail(0.0);
    }
    let r = if wide { strto::float(at16(s)) } else { strto::float(at8(s)) };
    if end != 0 && r.end > 0 {
        ptr::write_u64(end, s + r.end as u64 * if wide { 2 } else { 1 });
    }
    if r.range {
        errno::set(ERANGE);
    }
    r.value
}

/// `double strtod(const char *s, char **end)`
#[unsafe(no_mangle)]
pub extern "C" fn strtod(s: u64, end: u64) -> f64 {
    floating(s, end, false)
}

/// `float strtof(const char *s, char **end)`: through `double` (partial:
/// a value close to a `float` tie can round twice).
#[unsafe(no_mangle)]
pub extern "C" fn strtof(s: u64, end: u64) -> f32 {
    let d = floating(s, end, false);
    let f = d as f32;
    if f.is_infinite() && d.is_finite() {
        errno::set(ERANGE);
    }
    f
}

/// `double atof(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atof(s: u64) -> f64 {
    floating(s, 0, false)
}

/// `double wcstod(const wchar_t *s, wchar_t **end)`
#[unsafe(no_mangle)]
pub extern "C" fn wcstod(s: u64, end: u64) -> f64 {
    floating(s, end, true)
}

/// `double _wtof(const wchar_t *s)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtof(s: u64) -> f64 {
    floating(s, 0, true)
}

/// Write `v` in `radix` to `buf`, with a minus sign when `neg`.
fn to_text(mut v: u64, neg: bool, buf: u64, radix: i32) -> u64 {
    if buf == 0 || !(2..=36).contains(&radix) {
        if buf != 0 {
            ptr::write_u8(buf, 0);
        }
        errno::set(EINVAL);
        invalid::parameter();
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

/// `char *_itoa(int value, char *buf, int radix)`: negative only in base 10.
#[unsafe(no_mangle)]
pub extern "C" fn _itoa(value: i32, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_text(u64::from(value.unsigned_abs()), true, buf, radix)
    } else {
        to_text(u64::from(value as u32), false, buf, radix)
    }
}

/// `char *_ltoa(long value, char *buf, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltoa(value: i32, buf: u64, radix: i32) -> u64 {
    _itoa(value, buf, radix)
}

/// `char *_ultoa(unsigned long value, char *buf, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultoa(value: u32, buf: u64, radix: i32) -> u64 {
    to_text(u64::from(value), false, buf, radix)
}

/// `char *_i64toa(__int64 value, char *buf, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64toa(value: i64, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_text(value.unsigned_abs(), true, buf, radix)
    } else {
        to_text(value as u64, false, buf, radix)
    }
}

/// `char *_ui64toa(unsigned __int64 value, char *buf, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64toa(value: u64, buf: u64, radix: i32) -> u64 {
    to_text(value, false, buf, radix)
}

/// The `_s` forms of `_itoa` and friends: `errno_t` with a buffer size.
/// A NULL buffer, a zero size or a radix outside 2 to 36 is `EINVAL`, a
/// buffer too small for the digits and terminator `ERANGE`; both report an
/// invalid parameter and leave an empty string when there is a buffer
/// ("_itoa_s, _itow_s functions", Microsoft Learn).
fn to_text_s(v: u64, neg: bool, buf: u64, size: u64, radix: i32) -> i32 {
    if buf == 0 || size == 0 {
        return invalid::fail(EINVAL);
    }
    ptr::write_u8(buf, 0);
    if !(2..=36).contains(&radix) {
        return invalid::fail(EINVAL);
    }
    let mut digits = 1u64;
    let mut x = v / radix as u64;
    while x > 0 {
        digits += 1;
        x /= radix as u64;
    }
    if digits + u64::from(neg) + 1 > size {
        invalid::parameter();
        errno::set(ERANGE);
        return ERANGE;
    }
    to_text(v, neg, buf, radix);
    0
}

/// `errno_t _itoa_s(int value, char *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itoa_s(value: i32, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_text_s(u64::from(value.unsigned_abs()), true, buf, size, radix)
    } else {
        to_text_s(u64::from(value as u32), false, buf, size, radix)
    }
}

/// `errno_t _i64toa_s(__int64 value, char *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64toa_s(value: i64, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_text_s(value.unsigned_abs(), true, buf, size, radix)
    } else {
        to_text_s(value as u64, false, buf, size, radix)
    }
}

/// `errno_t _ui64toa_s(unsigned __int64 value, char *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64toa_s(value: u64, buf: u64, size: u64, radix: i32) -> i32 {
    to_text_s(value, false, buf, size, radix)
}

/// `errno_t _ui64tow_s(unsigned __int64 value, wchar_t *buffer, size_t
/// size, int radix)` (D796): `_ui64toa_s` in UTF-16 units, `size` counted
/// in them ("_itoa_s, _itow_s functions", Microsoft Learn).
#[unsafe(no_mangle)]
pub extern "C" fn _ui64tow_s(value: u64, buf: u64, size: u64, radix: i32) -> i32 {
    to_wide_text_s(value, false, buf, size, radix)
}

/// The wide `_s` forms (D796, D865): `crt::secure::int_text_s`'s checks and
/// `crt::secure::int_text`'s digits, in UTF-16 units, `size` counted in
/// them ("_itoa_s, _itow_s functions", Microsoft Learn).
fn to_wide_text_s(v: u64, neg: bool, buf: u64, size: u64, radix: i32) -> i32 {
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
            invalid::parameter();
            errno::set(e);
            e
        }
    }
}

/// `errno_t _itow_s(int value, wchar_t *buffer, size_t size, int radix)`
/// (D865): as `_itoa_s`, negative only in base 10, in UTF-16 units.
#[unsafe(no_mangle)]
pub extern "C" fn _itow_s(value: i32, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_wide_text_s(u64::from(value.unsigned_abs()), true, buf, size, radix)
    } else {
        to_wide_text_s(u64::from(value as u32), false, buf, size, radix)
    }
}

/// `errno_t _ltow_s(long value, wchar_t *buffer, size_t size, int radix)`
/// (D865): `long` is 32 bits, so `_itow_s`.
#[unsafe(no_mangle)]
pub extern "C" fn _ltow_s(value: i32, buf: u64, size: u64, radix: i32) -> i32 {
    _itow_s(value, buf, size, radix)
}

/// `errno_t _ultow_s(unsigned long value, wchar_t *buffer, size_t size, int
/// radix)` (D865)
#[unsafe(no_mangle)]
pub extern "C" fn _ultow_s(value: u32, buf: u64, size: u64, radix: i32) -> i32 {
    to_wide_text_s(u64::from(value), false, buf, size, radix)
}
