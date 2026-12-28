//! Numbers from text and text from integers, over `crt::strto` (D106).
//! `long` is 32 bits. Out-of-range values saturate with `ERANGE`; a NULL
//! string or a bad base is an invalid parameter. Narrow and wide text are one
//! function each (D1461).

use crt::longdouble::{self, OldRange};
use crt::secure::{Outcome, int_text_s};
use crt::strto;
use guest_common::ptr::GuestPtr;

use crate::errno::{self, ERANGE};
use crate::locale::LocalePtr;
use crate::unit::{Unit, answer};
use crate::{Crt, invalid};

/// `_LDOUBLE` (`stdlib.h`): the ten bytes of an x87 number.
pub type LongDouble = [u8; 10];

/// The units of `s` as the conversions to integers read them: in wide text
/// other scripts' digits and white space are ASCII's (D1418).
fn digits<S: Crt, U: Unit>(s: GuestPtr<U>) -> impl Fn(usize) -> u32 {
    move |i| {
        let c = s.add(i).read().code().into();
        if U::WIDE { strto::wide_unit(c, S::LEGACY_TEXT) } else { c }
    }
}

/// [`digits`] for the conversions to floating-point numbers, which take other
/// scripts' white space only (D1418).
fn float_units<S: Crt, U: Unit>(s: GuestPtr<U>) -> impl Fn(usize) -> u32 {
    move |i| {
        let c = s.add(i).read().code().into();
        if U::WIDE { strto::wide_space(c, S::LEGACY_TEXT) } else { c }
    }
}

/// The `strto*` and `wcsto*` conversions to integers of `bits` bits.
pub fn integer<S: Crt, U: Unit>(
    st: S,
    s: GuestPtr<U>,
    end: GuestPtr<GuestPtr<U>>,
    base: i32,
    signed: bool,
    bits: u32,
) -> u64 {
    answer(end, s);
    if s.is_null() {
        return invalid::fail_in(st, 0);
    }
    if base == 1 || !(0..=36).contains(&base) {
        return invalid::fail_late(st, 0);
    }
    let r = strto::int_in(digits::<S, U>(s), base as u32, signed, bits, S::LEGACY_TEXT);
    // msvcrt's `long` ones clear it first (native run C33).
    if S::LEGACY_TEXT && bits == 32 {
        errno::set_in(st, 0);
    }
    if r.end > 0 {
        answer(end, s.add(r.end));
    }
    if r.overflow {
        errno::set_in(st, ERANGE);
    }
    r.value
}

/// `atoi` and its wide and `long` forms. msvcrt's take a value out of range
/// modulo 2^32 and a NULL string as 0; `errno` is 0 after them, but for NULL (D1402, native
/// run C33).
pub fn atoi_in<S: Crt, U: Unit>(st: S, s: GuestPtr<U>) -> i32 {
    if !S::LEGACY_TEXT {
        integer(st, s, GuestPtr::null(), 10, true, 32) as i32
    } else if s.is_null() {
        0
    } else {
        let value = strto::old_atoi(digits::<S, U>(s));
        errno::set_in(st, 0);
        value
    }
}

/// `_atoi_l` and its wide and `long` forms: the nearest value there is, with `ERANGE`, and
/// `EINVAL` for a NULL string, in msvcrt too (native runs C24 and C32).
pub fn atoi_l_in<U: Unit>(st: impl Crt, s: GuestPtr<U>) -> i32 {
    integer(st, s, GuestPtr::null(), 10, true, 32) as i32
}

/// `_atoi64` and `_wtoi64`; msvcrt's take a NULL string as 0 too (native run C2,
/// D1461).
pub fn atoll_in<S: Crt, U: Unit>(st: S, s: GuestPtr<U>) -> i64 {
    if S::LEGACY_TEXT && s.is_null() {
        return 0;
    }
    integer(st, s, GuestPtr::null(), 10, true, 64) as i64
}

/// `_atoi64_l` and its wide form, which take no NULL string (native run C33).
pub fn atoll_l_in<U: Unit>(st: impl Crt, s: GuestPtr<U>) -> i64 {
    integer(st, s, GuestPtr::null(), 10, true, 64) as i64
}

pub fn strtol_l_in(st: impl Crt, s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, base: i32, _locale: LocalePtr) -> i32 {
    integer(st, s, end, base, true, 32) as i32
}

pub fn strtod_l_in(st: impl Crt, s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, _locale: LocalePtr) -> f64 {
    strtod_in(st, s, end)
}

pub fn strtof_l_in(st: impl Crt, s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, _locale: LocalePtr) -> f32 {
    strtof_in(st, s, end)
}

/// What `st` reads as a floating-point number (D1322).
pub fn float_syntax<S: Crt>(_st: S) -> strto::Syntax {
    if S::LEGACY_FLOATS { strto::Syntax::Old { d_exponent: true } } else { strto::Syntax::Ucrt }
}

/// The floating conversions. The decimal point is '.' in every locale ours
/// has ("C" and English), so they read no locale (D889: r1
/// `locale-os-strtod-1,5-x10` 10 in the OS state's "C"); the twins report
/// through the OS state's errno and handler.
fn floating<T: strto::Real, S: Crt, U: Unit>(st: S, s: GuestPtr<U>, end: GuestPtr<GuestPtr<U>>) -> T {
    answer(end, s);
    if s.is_null() {
        return invalid::fail_in(st, T::ZERO);
    }
    let r = strto::float_in(float_units::<S, U>(s), float_syntax(st));
    if r.end > 0 {
        answer(end, s.add(r.end));
    }
    // msvcrt's clear it first (native run C33).
    if S::LEGACY_TEXT && !r.range {
        errno::set_in(st, 0);
    }
    if r.range {
        errno::set_in(st, ERANGE);
        // msvcrt's has lost the sign of a number too small for it (native run C24).
        if S::LEGACY_FLOATS && r.value == T::ZERO {
            return T::ZERO;
        }
    }
    r.value
}

pub fn strtod_in<U: Unit>(st: impl Crt, s: GuestPtr<U>, end: GuestPtr<GuestPtr<U>>) -> f64 {
    floating(st, s, end)
}

pub fn strtof_in<U: Unit>(st: impl Crt, s: GuestPtr<U>, end: GuestPtr<GuestPtr<U>>) -> f32 {
    floating(st, s, end)
}

/// `atof` and `_wtof`, which leave `errno` alone when the number is out of
/// range: in msvcrt (D1402) and `atof` in ucrtbase (D1418; that its `_wtof`
/// does too is inferred).
pub fn atof_in<S: Crt, U: Unit>(st: S, s: GuestPtr<U>) -> f64 {
    if s.is_null() {
        return invalid::fail_in(st, 0.0);
    }
    strto::float_in(float_units::<S, U>(s), float_syntax(st)).value
}

/// Store `text`, which is ASCII, at `dst`, terminated.
fn put_ascii<U: Unit>(dst: GuestPtr<U>, text: &[u8]) {
    for (i, &c) in text.iter().enumerate() {
        dst.add(i).write(U::of(c.into()));
    }
    dst.add(text.len()).write(U::NUL);
}

/// An integer as `_itoa` and its relatives write it: its digits, and whether
/// a minus sign comes first, which is so in base 10 only.
#[derive(Clone, Copy)]
struct Digits {
    value: u64,
    minus: bool,
}

impl Digits {
    /// An `int`, whose 32 bits any other base shows.
    fn of32(v: i32, radix: i32) -> Digits {
        match radix == 10 && v < 0 {
            true => Digits { value: v.unsigned_abs().into(), minus: true },
            false => Digits { value: (v as u32).into(), minus: false },
        }
    }

    /// An `__int64`, likewise.
    fn of64(v: i64, radix: i32) -> Digits {
        match radix == 10 && v < 0 {
            true => Digits { value: v.unsigned_abs(), minus: true },
            false => Digits { value: v as u64, minus: false },
        }
    }

    fn unsigned(value: u64) -> Digits {
        Digits { value, minus: false }
    }

    /// The text in `radix`, 2 to 36.
    fn text(self, radix: i32) -> Text {
        let mut text = Text::EMPTY;
        let mut rest = self.value;
        // Most values have 32 bits, which divide sooner.
        while rest > u32::MAX.into() {
            text.before((rest % radix as u64) as u32);
            rest /= radix as u64;
        }
        let mut rest = rest as u32;
        loop {
            text.before(rest % radix as u32);
            rest /= radix as u32;
            if rest == 0 {
                break;
            }
        }
        if self.minus {
            text.sign();
        }
        text
    }
}

/// The text of an integer, which grows from its last digit to its first:
/// 64 digits and a sign at most.
struct Text {
    units: [u8; 65],
    from: usize,
}

impl Text {
    const EMPTY: Text = Text { units: [0; 65], from: 65 };

    /// Put `digit` before the others, in lowercase; those past 35 are the characters
    /// after `z`.
    fn before(&mut self, digit: u32) {
        self.put(if digit < 10 { b'0' + digit as u8 } else { (digit as u8).wrapping_add(b'a' - 10) });
    }

    fn sign(&mut self) {
        self.put(b'-');
    }

    fn put(&mut self, c: u8) {
        if let Some(from) = self.from.checked_sub(1) {
            self.units[from] = c;
            self.from = from;
        }
    }

    fn units(&self) -> &[u8] {
        &self.units[self.from..]
    }
}

/// Write `v` in `radix` to `buf` (D892): a bad buffer or radix is `st`'s
/// `EINVAL` and invalid parameter, an empty string left when there is a
/// buffer. A radix past 36 has digits past `z` (native run C13). Windows faults without a buffer
/// and with a radix below 2.
fn to_text<U: Unit>(st: impl Crt, v: Digits, buf: GuestPtr<U>, radix: i32) -> GuestPtr<U> {
    if buf.is_null() || radix < 2 {
        answer(buf, U::NUL);
        return invalid::fail_in(st, buf);
    }
    put_ascii(buf, v.text(radix).units());
    buf
}

pub fn itoa_in<U: Unit>(st: impl Crt, value: i32, buf: GuestPtr<U>, radix: i32) -> GuestPtr<U> {
    to_text(st, Digits::of32(value, radix), buf, radix)
}

pub fn ultoa_in<U: Unit>(st: impl Crt, value: u32, buf: GuestPtr<U>, radix: i32) -> GuestPtr<U> {
    to_text(st, Digits::unsigned(value.into()), buf, radix)
}

pub fn i64toa_in<U: Unit>(st: impl Crt, value: i64, buf: GuestPtr<U>, radix: i32) -> GuestPtr<U> {
    to_text(st, Digits::of64(value, radix), buf, radix)
}

pub fn ui64toa_in<U: Unit>(st: impl Crt, value: u64, buf: GuestPtr<U>, radix: i32) -> GuestPtr<U> {
    to_text(st, Digits::unsigned(value), buf, radix)
}

/// The `_s` forms of `_itoa` and friends (D796, D865): `errno_t` with a
/// buffer size, counted in the text's units.
/// A NULL buffer, a zero size or a radix outside 2 to 36 is `EINVAL`, a
/// buffer too small for the digits and terminator `ERANGE`; both report an
/// invalid parameter and leave an empty string when there is a buffer
/// ("_itoa_s, _itow_s functions", Microsoft Learn). After its terminator
/// msvcrt's leaves [`leftover`].
fn to_text_s<S: Crt, U: Unit>(st: S, v: Digits, buf: GuestPtr<U>, size: usize, radix: i32) -> i32 {
    let text = if (2..=36).contains(&radix) { v.text(radix) } else { Text::EMPTY };
    let text = text.units();
    // msvcrt looks at the size before the base (native run C24).
    let radix = if S::LEGACY_TEXT && size == 1 { 10 } else { radix };
    match int_text_s(!buf.is_null(), size as u64, radix, text.len().max(usize::from(size == 1)) as u64) {
        Outcome::Write { .. } => {
            put_ascii(buf, text);
            0
        }
        Outcome::Fail { errno: e, clear } => {
            if clear {
                buf.write(U::NUL);
                if S::LEGACY_TEXT && e == ERANGE && size > 1 + usize::from(v.minus) {
                    leftover(v.minus, text, buf, size);
                }
            }
            invalid::fail_with(st, e, e)
        }
    }
}

/// What msvcrt's `_itoa_s` forms leave in a buffer too small (D1402, r1's
/// "<0>543" of 12345 in 4): the sign and the digits, the last one first, up
/// to the buffer's end, the first unit 0. That the wide forms do too is
/// inferred.
fn leftover<U: Unit>(minus: bool, text: &[u8], buf: GuestPtr<U>, size: usize) {
    let (sign, digits) = text.split_at(usize::from(minus));
    for (i, &c) in sign.iter().chain(digits.iter().rev()).enumerate().take(size).skip(1) {
        buf.add(i).write(U::of(c.into()));
    }
}

pub fn itoa_s_in<U: Unit>(st: impl Crt, value: i32, buf: GuestPtr<U>, size: usize, radix: i32) -> i32 {
    to_text_s(st, Digits::of32(value, radix), buf, size, radix)
}

pub fn ultoa_s_in<U: Unit>(st: impl Crt, value: u32, buf: GuestPtr<U>, size: usize, radix: i32) -> i32 {
    to_text_s(st, Digits::unsigned(value.into()), buf, size, radix)
}

pub fn i64toa_s_in<U: Unit>(st: impl Crt, value: i64, buf: GuestPtr<U>, size: usize, radix: i32) -> i32 {
    to_text_s(st, Digits::of64(value, radix), buf, size, radix)
}

pub fn ui64toa_s_in<U: Unit>(st: impl Crt, value: u64, buf: GuestPtr<U>, size: usize, radix: i32) -> i32 {
    to_text_s(st, Digits::unsigned(value), buf, size, radix)
}

/// `_OVERFLOW` and `_UNDERFLOW` (`math.h`), what `_atodbl` and its relatives
/// return for a number out of range.
const OVERFLOW: i32 = 3;
const UNDERFLOW: i32 = 4;
/// What they return for a NULL argument (native run C2, D1461).
const NO_ARGUMENT: i32 = 1;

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

/// `value` is an `_CRT_DOUBLE`, a structure of one `double`.
pub fn atodbl_in<S: Crt>(st: S, value: GuestPtr<f64>, s: GuestPtr<u8>) -> i32 {
    if value.is_null() || s.is_null() {
        return invalid::fail_in(st, NO_ARGUMENT);
    }
    let (v, code) = if S::LEGACY_FLOATS {
        let (v, range) = longdouble::old_real::<f64>(float_units::<S, u8>(s));
        (v, old_code(range))
    } else {
        let r = strto::float_in::<f64>(float_units::<S, u8>(s), float_syntax(st));
        (r.value, range_code(&r))
    };
    value.write(v);
    code
}

/// `value` is an `_CRT_FLOAT`, a structure of one `float`.
pub fn atoflt_in<S: Crt>(st: S, value: GuestPtr<f32>, s: GuestPtr<u8>) -> i32 {
    if value.is_null() || s.is_null() {
        return invalid::fail_in(st, NO_ARGUMENT);
    }
    let (v, code) = if S::LEGACY_FLOATS {
        let (v, range) = longdouble::old_real::<f32>(float_units::<S, u8>(s));
        (v, old_code(range))
    } else {
        let r = strto::float_in::<f32>(float_units::<S, u8>(s), float_syntax(st));
        (r.value, range_code(&r))
    };
    value.write(v);
    code
}

pub fn atoldbl_in<S: Crt>(st: S, value: GuestPtr<LongDouble>, s: GuestPtr<u8>) -> i32 {
    if value.is_null() || s.is_null() {
        return invalid::fail_in(st, NO_ARGUMENT);
    }
    let (d, code) = if S::LEGACY_FLOATS {
        let (d, range) = longdouble::old_extended(float_units::<S, u8>(s));
        (d, old_code(range))
    } else {
        // What Windows' writes for `nan` and `inf` is no such value in the 64-bit runtime
        // (native run C27); this one's are.
        match longdouble::parse(float_units::<S, u8>(s), strto::Syntax::C99) {
            (d, false) => (d, 0),
            (d, true) => (d, if d.is_infinite() { OVERFLOW } else { UNDERFLOW }),
        }
    };
    let mantissa = value.cast::<u64>();
    mantissa.write(d.mantissa);
    mantissa.add(1).cast::<u16>().write(d.exponent);
    code
}
