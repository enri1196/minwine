//! Numbers from text and text from integers, over `crt::strto` (D106).
//! `long` is 32 bits. Out-of-range values saturate with `ERANGE`; a NULL
//! string or a bad base is an invalid parameter.

use crt::longdouble::{self, OldRange};
use crt::strto;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE};
use crate::{Crt, invalid};

pub fn at8(s: u64) -> impl Fn(usize) -> u32 {
    move |i| u32::from(GuestPtr::<u8>::new(s).add(i).read())
}

pub fn at16(s: u64) -> impl Fn(usize) -> u32 {
    move |i| u32::from(GuestPtr::<u16>::new(s).add(i).read())
}

pub fn integer<S: Crt>(st: S, s: u64, end: u64, base: i32, signed: bool, bits: u32, wide: bool) -> u64 {
    if end != 0 {
        ptr::write_ptr(end, s);
    }
    if s == 0 || base == 1 || !(0..=36).contains(&base) {
        return invalid::fail_in(st, 0);
    }
    let r = if wide {
        strto::int_in(wide_at::<S>(s), base as u32, signed, bits, S::LEGACY_TEXT)
    } else {
        strto::int_in(at8(s), base as u32, signed, bits, S::LEGACY_TEXT)
    };
    if end != 0 && r.end > 0 {
        ptr::write_ptr(end, s + r.end as u64 * if wide { 2 } else { 1 });
    }
    if r.overflow {
        errno::set_in(st, ERANGE);
    }
    r.value
}

/// [`at16`] with other scripts' digits and white space as ASCII's (D1418).
fn wide_at<S: Crt>(s: u64) -> impl Fn(usize) -> u32 {
    let at = at16(s);
    move |i| strto::wide_unit(at(i), S::LEGACY_TEXT)
}

/// [`at16`] with other scripts' white space as ASCII's (D1418).
fn wide_float_at<S: Crt>(s: u64) -> impl Fn(usize) -> u32 {
    let at = at16(s);
    move |i| strto::wide_space(at(i), S::LEGACY_TEXT)
}

/// `atoi` and its wide and `long` forms. msvcrt's take a value out of range
/// modulo 2^32 and a NULL string as 0, and leave `errno` alone (D1402).
fn atoi<S: Crt>(st: S, s: u64, wide: bool) -> i32 {
    if !S::LEGACY_TEXT {
        integer(st, s, 0, 10, true, 32, wide) as i32
    } else if s == 0 {
        0
    } else if wide {
        strto::old_atoi(wide_at::<S>(s))
    } else {
        strto::old_atoi(at8(s))
    }
}

pub fn atoi_in(st: impl Crt, s: u64) -> i32 {
    atoi(st, s, false)
}

pub fn atoll_in(st: impl Crt, s: u64) -> i64 {
    integer(st, s, 0, 10, true, 64, false) as i64
}

pub fn wtoi_in(st: impl Crt, s: u64) -> i32 {
    atoi(st, s, true)
}

pub fn wtoi64_in(st: impl Crt, s: u64) -> i64 {
    integer(st, s, 0, 10, true, 64, true) as i64
}

pub fn strtol_l_in(st: impl Crt, s: u64, end: u64, base: i32, _locale: u64) -> i32 {
    integer(st, s, end, base, true, 32, false) as i32
}

pub fn strtod_l_in(st: impl Crt, s: u64, end: u64, _locale: u64) -> f64 {
    floating(st, s, end, false)
}

pub fn strtof_l_in(st: impl Crt, s: u64, end: u64, _locale: u64) -> f32 {
    strtof_in(st, s, end)
}

/// What `st` reads as a floating-point number (D1322).
pub fn float_syntax<S: Crt>(_st: S) -> strto::Syntax {
    if S::LEGACY_FLOATS { strto::Syntax::Old { d_exponent: true } } else { strto::Syntax::C99 }
}

/// The floating conversions. The decimal point is '.' in every locale ours
/// has ("C" and English), so they read no locale (D889: r1
/// `locale-os-strtod-1,5-x10` 10 in the OS state's "C"); the twins report
/// through the OS state's errno and handler.
pub fn floating<T: strto::Real, S: Crt>(st: S, s: u64, end: u64, wide: bool) -> T {
    if end != 0 {
        ptr::write_ptr(end, s);
    }
    if s == 0 {
        return invalid::fail_in(st, T::ZERO);
    }
    let syntax = float_syntax(st);
    let r = if wide { strto::float_in(wide_float_at::<S>(s), syntax) } else { strto::float_in(at8(s), syntax) };
    if end != 0 && r.end > 0 {
        ptr::write_ptr(end, s + r.end as u64 * if wide { 2 } else { 1 });
    }
    if r.range {
        errno::set_in(st, ERANGE);
    }
    r.value
}

pub fn strtod_in(st: impl Crt, s: u64, end: u64) -> f64 {
    floating(st, s, end, false)
}

pub fn strtof_in(st: impl Crt, s: u64, end: u64) -> f32 {
    floating(st, s, end, false)
}

pub fn atof_in(st: impl Crt, s: u64) -> f64 {
    atof(st, s, false)
}

/// `atof` and `_wtof`, which leave `errno` alone when the number is out of
/// range: in msvcrt (D1402) and `atof` in ucrtbase (D1418; that its `_wtof`
/// does too is inferred).
fn atof<S: Crt>(st: S, s: u64, wide: bool) -> f64 {
    if s == 0 {
        invalid::fail_in(st, 0.0)
    } else if wide {
        strto::float_in(wide_float_at::<S>(s), float_syntax(st)).value
    } else {
        strto::float_in(at8(s), float_syntax(st)).value
    }
}

pub fn wcstod_in(st: impl Crt, s: u64, end: u64) -> f64 {
    floating(st, s, end, true)
}

pub fn wtof_in(st: impl Crt, s: u64) -> f64 {
    atof(st, s, true)
}

/// Write `v` in `radix` to `buf`, with a minus sign when `neg`; a bad
/// buffer or radix is `st`'s `EINVAL` and invalid parameter.
pub fn to_text(st: impl Crt, mut v: u64, neg: bool, buf: u64, radix: i32) -> u64 {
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

pub fn itoa_in(st: impl Crt, value: i32, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_text(st, u64::from(value.unsigned_abs()), true, buf, radix)
    } else {
        to_text(st, u64::from(value as u32), false, buf, radix)
    }
}

pub fn ultoa_in(st: impl Crt, value: u32, buf: u64, radix: i32) -> u64 {
    to_text(st, u64::from(value), false, buf, radix)
}

pub fn i64toa_in(st: impl Crt, value: i64, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_text(st, value.unsigned_abs(), true, buf, radix)
    } else {
        to_text(st, value as u64, false, buf, radix)
    }
}

pub fn ui64toa_in(st: impl Crt, value: u64, buf: u64, radix: i32) -> u64 {
    to_text(st, value, false, buf, radix)
}

/// [`to_text`] in UTF-16 units (D892): a bad buffer or radix is `st`'s
/// `EINVAL` and invalid parameter, an empty string left when there is a
/// buffer.
pub fn to_wide_text(st: impl Crt, v: u64, neg: bool, buf: u64, radix: i32) -> u64 {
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

pub fn itow_in(st: impl Crt, value: i32, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_wide_text(st, u64::from(value.unsigned_abs()), true, buf, radix)
    } else {
        to_wide_text(st, u64::from(value as u32), false, buf, radix)
    }
}

/// The `_s` forms of `_itoa` and friends: `errno_t` with a buffer size.
/// A NULL buffer, a zero size or a radix outside 2 to 36 is `EINVAL`, a
/// buffer too small for the digits and terminator `ERANGE`; both report an
/// invalid parameter and leave an empty string when there is a buffer
/// ("_itoa_s, _itow_s functions", Microsoft Learn). After its terminator
/// msvcrt's leaves [`leftover`].
pub fn to_text_s<S: Crt>(st: S, v: u64, neg: bool, buf: u64, size: u64, radix: i32) -> i32 {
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
        if S::LEGACY_TEXT {
            leftover(v, neg, radix as u32, size, |i, c| GuestPtr::<u8>::new(buf).add(i).write(c));
        }
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    to_text(st, v, neg, buf, radix);
    0
}

/// What msvcrt's `_itoa_s` forms leave in a buffer too small (D1402, r1's
/// "<0>543" of 12345 in 4): the sign and the digits, the last one first, up
/// to the buffer's end, the first unit 0. That the wide forms do too is
/// inferred.
fn leftover(v: u64, neg: bool, radix: u32, size: u64, mut put: impl FnMut(usize, u8)) {
    let mut text = [0u8; 66];
    let n = crt::secure::int_text(v, neg, radix, &mut text);
    text[usize::from(neg)..n].reverse();
    for (i, &c) in text[..n].iter().enumerate().take(size as usize).skip(1) {
        put(i, c);
    }
}

pub fn itoa_s_in(st: impl Crt, value: i32, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_text_s(st, u64::from(value.unsigned_abs()), true, buf, size, radix)
    } else {
        to_text_s(st, u64::from(value as u32), false, buf, size, radix)
    }
}

pub fn i64toa_s_in(st: impl Crt, value: i64, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_text_s(st, value.unsigned_abs(), true, buf, size, radix)
    } else {
        to_text_s(st, value as u64, false, buf, size, radix)
    }
}

pub fn ui64toa_s_in(st: impl Crt, value: u64, buf: u64, size: u64, radix: i32) -> i32 {
    to_text_s(st, value, false, buf, size, radix)
}

pub fn ui64tow_s_in(st: impl Crt, value: u64, buf: u64, size: u64, radix: i32) -> i32 {
    to_wide_text_s(st, value, false, buf, size, radix)
}

/// The wide `_s` forms (D796, D865): `crt::secure::int_text_s`'s checks and
/// `crt::secure::int_text`'s digits, in UTF-16 units, `size` counted in
/// them ("_itoa_s, _itow_s functions", Microsoft Learn).
pub fn to_wide_text_s<S: Crt>(st: S, v: u64, neg: bool, buf: u64, size: u64, radix: i32) -> i32 {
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
                if S::LEGACY_TEXT && e == ERANGE {
                    leftover(v, neg, radix as u32, size, |i, c| out.add(i).write(c.into()));
                }
            }
            invalid::parameter_for(st);
            errno::set_in(st, e);
            e
        }
    }
}

pub fn itow_s_in(st: impl Crt, value: i32, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_wide_text_s(st, u64::from(value.unsigned_abs()), true, buf, size, radix)
    } else {
        to_wide_text_s(st, u64::from(value as u32), false, buf, size, radix)
    }
}

pub fn ultow_s_in(st: impl Crt, value: u32, buf: u64, size: u64, radix: i32) -> i32 {
    to_wide_text_s(st, u64::from(value), false, buf, size, radix)
}

pub fn ultoa_s_in(st: impl Crt, value: u32, buf: u64, size: u64, radix: i32) -> i32 {
    to_text_s(st, u64::from(value), false, buf, size, radix)
}

pub fn ultow_in(st: impl Crt, value: u32, buf: u64, radix: i32) -> u64 {
    to_wide_text(st, u64::from(value), false, buf, radix)
}

pub fn i64tow_in(st: impl Crt, value: i64, buf: u64, radix: i32) -> u64 {
    if radix == 10 && value < 0 {
        to_wide_text(st, value.unsigned_abs(), true, buf, radix)
    } else {
        to_wide_text(st, value as u64, false, buf, radix)
    }
}

pub fn ui64tow_in(st: impl Crt, value: u64, buf: u64, radix: i32) -> u64 {
    to_wide_text(st, value, false, buf, radix)
}

pub fn i64tow_s_in(st: impl Crt, value: i64, buf: u64, size: u64, radix: i32) -> i32 {
    if radix == 10 && value < 0 {
        to_wide_text_s(st, value.unsigned_abs(), true, buf, size, radix)
    } else {
        to_wide_text_s(st, value as u64, false, buf, size, radix)
    }
}

pub fn wcstof_in(st: impl Crt, s: u64, end: u64) -> f32 {
    floating(st, s, end, true)
}

pub const OVERFLOW: i32 = 3;

pub const UNDERFLOW: i32 = 4;

/// What `_atodbl` and `_atoflt` return for a result `r`.
fn range_code<T: strto::Real>(r: &strto::Float<T>) -> i32 {
    match r.range {
        false => 0,
        true if r.value == T::ZERO => UNDERFLOW,
        true => OVERFLOW,
    }
}

/// [`range_code`] of what msvcrt's read.
fn old_code(range: OldRange) -> i32 {
    match range {
        OldRange::In => 0,
        OldRange::Over => OVERFLOW,
        OldRange::Under => UNDERFLOW,
    }
}

pub fn atodbl_in<S: Crt>(st: S, value: u64, s: u64) -> i32 {
    if value == 0 || s == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if S::LEGACY_FLOATS {
        let (v, range) = longdouble::old_real::<f64>(at8(s));
        ptr::write_u64(value, v.to_bits());
        return old_code(range);
    }
    let r = strto::float_in::<f64>(at8(s), float_syntax(st));
    ptr::write_u64(value, r.value.to_bits());
    range_code(&r)
}

pub fn atoflt_in<S: Crt>(st: S, value: u64, s: u64) -> i32 {
    if value == 0 || s == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if S::LEGACY_FLOATS {
        let (v, range) = longdouble::old_real::<f32>(at8(s));
        ptr::write_u32(value, v.to_bits());
        return old_code(range);
    }
    let r = strto::float_in::<f32>(at8(s), float_syntax(st));
    ptr::write_u32(value, r.value.to_bits());
    range_code(&r)
}

pub fn atoldbl_in<S: Crt>(st: S, value: u64, s: u64) -> i32 {
    if value == 0 || s == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let (d, code) = if S::LEGACY_FLOATS {
        let (d, range) = longdouble::old_extended(at8(s));
        (d, old_code(range))
    } else {
        match longdouble::parse(at8(s), float_syntax(st)) {
            (d, false) => (d, 0),
            (d, true) => (d, if d.is_infinite() { OVERFLOW } else { UNDERFLOW }),
        }
    };
    // `_LDOUBLE` is ten bytes, so its two parts go in as its bytes.
    let out = GuestPtr::<u8>::new(value);
    for (i, b) in d.mantissa.to_le_bytes().into_iter().chain(d.exponent.to_le_bytes()).enumerate() {
        out.add(i).write(b);
    }
    code
}
