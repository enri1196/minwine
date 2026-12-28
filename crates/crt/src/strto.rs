//! Number parsing behind `strtol`, `strtoul`, `strtod` and friends, and
//! scanf's conversions (D106). The text is read through `at(i)`, which
//! returns 0 past the end, so narrow and wide callers share the code.
//!
//! - Integers: white space, a sign, `0x`/`0X` for base 16 or 0, a leading
//!   `0` meaning octal for base 0, then digits. A value out of range
//!   saturates and reports [`Int::overflow`]; an unsigned conversion of a
//!   negative number negates in the unsigned type, as C says.
//! - Floats: white space, a sign, then `inf`, `infinity`, `nan`,
//!   `nan(chars)`, a hexadecimal float (`0x1.8p3`) or a decimal one.
//!   Decimal digits go to `core`'s correctly rounded parser; hexadecimal
//!   ones are rounded to nearest even here.

/// C's white space in the "C" locale.
pub fn is_space(c: u32) -> bool {
    c == 0x20 || (0x09..=0x0d).contains(&c)
}

fn digit(c: u32) -> Option<u32> {
    match c {
        0x30..=0x39 => Some(c - 0x30),
        0x41..=0x5a => Some(c - 0x41 + 10),
        0x61..=0x7a => Some(c - 0x61 + 10),
        _ => None,
    }
}

fn lower(c: u32) -> u32 {
    if (0x41..=0x5a).contains(&c) { c + 0x20 } else { c }
}

/// The unit `c` as the runtimes' wide conversions to integers read it: the
/// digits of [`crate::ntcrt::ZEROS`]'s scripts are digits, and what `iswspace`
/// has is white space, U+0085 in ucrtbase and not in msvcrt (`old`). Native run
/// 52106714478 tried every unit in both runtimes (D1418).
pub fn wide_unit(c: u32, old: bool) -> u32 {
    if c < 0x80 { c } else { crate::ntcrt::wide_digit(c).map_or_else(|| wide_space(c, old), |d| 0x30 + d) }
}

/// The unit `c` as the wide conversions to floating-point numbers read it: the
/// white space of [`wide_unit`], and only ASCII's digits (both inferred).
pub fn wide_space(c: u32, old: bool) -> u32 {
    /// `_SPACE`.
    const SPACE: u32 = 8;
    let space = c >= 0x80 && crate::classification::wide_class(c) & SPACE != 0 && !(old && c == 0x85);
    if space { 0x20 } else { c }
}

/// msvcrt's `atoi`: the digits' value modulo 2^32, whatever their number
/// (D1402).
pub fn old_atoi(at: impl Fn(usize) -> u32) -> i32 {
    let mut i = 0;
    while is_space(at(i)) {
        i += 1;
    }
    let neg = at(i) == u32::from(b'-');
    if neg || at(i) == u32::from(b'+') {
        i += 1;
    }
    let mut v = 0i32;
    while let Some(d) = digit(at(i)).filter(|&d| d < 10) {
        v = v.wrapping_mul(10).wrapping_add(d as i32);
        i += 1;
    }
    if neg { v.wrapping_neg() } else { v }
}

/// The result of an integer conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Int {
    /// The value, as the target type's bits (sign-extended for signed).
    pub value: u64,
    /// Units consumed; 0 if there was no number (the end pointer is the
    /// start of the text).
    pub end: usize,
    pub overflow: bool,
}

/// Parse an integer of `bits` bits (32 or 64), `signed` or not. `base` is
/// 0 or 2 to 36 (the caller rejects others). "0x" without a digit is no number
/// (run 52106714478, D1418).
pub fn int(at: impl Fn(usize) -> u32, base: u32, signed: bool, bits: u32) -> Int {
    int_in(at, base, signed, bits, false)
}

/// [`int`], or as msvcrt does it if `old` (D1402): what is too small for an
/// unsigned type is its largest value negated, 1.
pub fn int_in(at: impl Fn(usize) -> u32, base: u32, signed: bool, bits: u32, old: bool) -> Int {
    let none = Int { value: 0, end: 0, overflow: false };
    let mut i = 0;
    while is_space(at(i)) {
        i += 1;
    }
    let mut neg = false;
    if at(i) == u32::from(b'-') || at(i) == u32::from(b'+') {
        neg = at(i) == u32::from(b'-');
        i += 1;
    }
    let mut base = base;
    if (base == 0 || base == 16) && at(i) == u32::from(b'0') && lower(at(i + 1)) == u32::from(b'x') {
        if digit(at(i + 2)).is_none_or(|d| d >= 16) {
            return none;
        }
        i += 2;
        base = 16;
    } else if base == 0 {
        base = if at(i) == u32::from(b'0') { 8 } else { 10 };
    }
    let start = i;
    let mut mag: u64 = 0;
    let mut wrapped = false;
    while let Some(d) = digit(at(i)).filter(|&d| d < base) {
        match mag.checked_mul(u64::from(base)).and_then(|m| m.checked_add(u64::from(d))) {
            Some(m) => mag = m,
            None => wrapped = true,
        }
        i += 1;
    }
    if i == start {
        return none;
    }
    let umax: u64 = if bits == 64 { u64::MAX } else { u64::from(u32::MAX) };
    if signed {
        let max = umax >> 1;
        let (limit, sat) = if neg { (max + 1, (max + 1).wrapping_neg()) } else { (max, max) };
        if wrapped || mag > limit {
            return Int { value: sext(sat, bits), end: i, overflow: true };
        }
        let v = if neg { mag.wrapping_neg() } else { mag };
        Int { value: sext(v & umax, bits), end: i, overflow: false }
    } else {
        if wrapped || mag > umax {
            return Int { value: if old && neg { 1 } else { umax }, end: i, overflow: true };
        }
        let v = if neg { mag.wrapping_neg() & umax } else { mag };
        Int { value: v, end: i, overflow: false }
    }
}

/// What msvcrt's scans make of an integer that [`int`] finds too large: its value
/// modulo 2^64 (native run C26).
pub fn wrapped(at: impl Fn(usize) -> u32, base: u32) -> u64 {
    let start = (0..).find(|&i| !is_space(at(i))).unwrap_or(0);
    let neg = at(start) == u32::from(b'-');
    let mut i = start + usize::from(neg || at(start) == u32::from(b'+'));
    let mut base = u64::from(base);
    if at(i) == u32::from(b'0') && lower(at(i + 1)) == u32::from(b'x') && matches!(base, 0 | 16) {
        i += 2;
        base = 16;
    } else if base == 0 {
        base = if at(i) == u32::from(b'0') { 8 } else { 10 };
    }
    let mut v = 0u64;
    while let Some(d) = digit(at(i)).map(u64::from).filter(|&d| d < base) {
        v = v.wrapping_mul(base).wrapping_add(d);
        i += 1;
    }
    if neg { v.wrapping_neg() } else { v }
}

fn sext(v: u64, bits: u32) -> u64 {
    if bits == 64 { v } else { v as u32 as i32 as i64 as u64 }
}

/// The result of a floating-point conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Float<T = f64> {
    pub value: T,
    /// Units consumed; 0 if there was no number.
    pub end: usize,
    /// The value overflowed to infinity or underflowed to zero.
    pub range: bool,
}

/// Significant decimal digits kept before the rest are summarized by one
/// sticky digit: more than enough to round any double correctly.
const KEEP: usize = 800;

/// The digits the old conversions read; those after them count as 0 (D1402).
/// The native run r1 shows the cut between 25 digits, which `"1.000000059
/// 604644775390625"` needs, and the 30th; that it is after the 25th is
/// inferred.
const OLD_KEEP: usize = 25;

/// How a floating-point number may be written (D1322).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Syntax {
    /// C99's: decimal and hexadecimal numbers, infinities and NaNs.
    C99,
    /// C99's, and a NaN has the bits ucrtbase gives it: every bit of the fraction, or
    /// those of `nan(ind)`, always negative, or of `nan(snan)` (native runs C24 and
    /// C26).
    Ucrt,
    /// The C runtimes' before Visual Studio 2015 (Learn, "Microsoft Visual C++
    /// change history 2003 - 2015"): decimal numbers only. A number in the
    /// middle of two goes to the one nearer 0, and only the first
    /// [`OLD_KEEP`] digits count (D1402).
    Old {
        /// `d` and `D` start an exponent as `e` and `E` do: `strtod`'s
        /// documented form, `[{d | D | e | E}[sign]digits]`; `scanf`'s has
        /// `e` and `E` only.
        d_exponent: bool,
    },
}

impl Syntax {
    fn old(self) -> bool {
        matches!(self, Syntax::Old { .. })
    }
}

/// `double` or `float`, as a conversion rounds to it.
pub trait Real: Copy + PartialEq + core::str::FromStr + core::ops::Neg<Output = Self> {
    const ZERO: Self;
    const INFINITY: Self;
    const NAN: Self;
    /// ucrtbase's `nan`, `-nan(ind)` and `nan(snan)`.
    const NANS: [Self; 3];
    /// The bits of the significand, the first one included, and the largest
    /// exponent.
    const DIGITS: u32;
    const MAX_EXP: i64;
    /// Not 0 and less than the smallest normal number.
    fn subnormal(self) -> bool;
    fn from_low_bits(bits: u64) -> Self;
}

macro_rules! real {
    ($t:ident, $bits:ident, $nans:expr) => {
        impl Real for $t {
            const ZERO: Self = 0.0;
            const INFINITY: Self = $t::INFINITY;
            const NAN: Self = $t::NAN;
            const NANS: [Self; 3] = {
                let [quiet, ind, signaling] = $nans;
                [$t::from_bits(quiet), $t::from_bits(ind), $t::from_bits(signaling)]
            };
            const DIGITS: u32 = $t::MANTISSA_DIGITS;
            const MAX_EXP: i64 = $t::MAX_EXP as i64 - 1;
            fn subnormal(self) -> bool {
                self.is_subnormal()
            }
            fn from_low_bits(bits: u64) -> Self {
                $t::from_bits(bits as $bits)
            }
        }
    };
}
real!(f64, u64, [0x7fff_ffff_ffff_ffff, 0xfff8_0000_0000_0000, 0x7ff0_0000_0000_0001]);
real!(f32, u32, [0x7fff_ffff, 0xffc0_0000, 0x7f80_0001]);

/// Parse a floating-point number.
pub fn float(at: impl Fn(usize) -> u32) -> Float {
    float_in(at, Syntax::C99)
}

/// [`float`] in the given syntax.
///
/// The text is rounded once, to `T`: by way of the `double` a number next to
/// the middle of two floats can become that middle and go to the wrong one.
pub fn float_in<T: Real>(at: impl Fn(usize) -> u32, syntax: Syntax) -> Float<T> {
    let none = Float { value: T::ZERO, end: 0, range: false };
    let mut i = 0;
    while is_space(at(i)) {
        i += 1;
    }
    let mut neg = false;
    if at(i) == u32::from(b'-') || at(i) == u32::from(b'+') {
        neg = at(i) == u32::from(b'-');
        i += 1;
    }
    let sign = |v: T| if neg { -v } else { v };
    let word = |w: &[u8], from: usize| w.iter().enumerate().all(|(k, &c)| lower(at(from + k)) == u32::from(c));
    let c99 = !syntax.old();
    if c99 && word(b"inf", i) {
        let end = if word(b"infinity", i) { i + 8 } else { i + 3 };
        return Float { value: sign(T::INFINITY), end, range: false };
    }
    if c99 && word(b"nan", i) {
        let mut end = i + 3;
        if at(end) == u32::from(b'(') {
            let mut k = end + 1;
            while digit(at(k)).is_some() || at(k) == u32::from(b'_') {
                k += 1;
            }
            if at(k) == u32::from(b')') {
                end = k + 1;
            }
        }
        let [quiet, ind, signaling] = T::NANS;
        let value = match syntax {
            Syntax::Ucrt if end > i + 3 && word(b"(ind)", i + 3) => ind,
            Syntax::Ucrt if end > i + 3 && word(b"(snan)", i + 3) => sign(signaling),
            Syntax::Ucrt => sign(quiet),
            _ => sign(T::NAN),
        };
        return Float { value, end, range: false };
    }
    if c99 && at(i) == u32::from(b'0') && lower(at(i + 1)) == u32::from(b'x') {
        if let Some(r) = hex::<T>(&at, i + 2) {
            return Float { value: sign(r.value), ..r };
        }
        // "0x" without hex digits: the "0" is the number.
        return Float { value: sign(T::ZERO), end: i + 1, range: false };
    }
    let Some(d) = decimal(&at, i, neg, syntax) else { return none };
    if d.n == 0 {
        return Float { value: sign(T::ZERO), end: d.end, range: false };
    }
    // Room for "e-" and the exponent, which is below 10^10.
    let mut buf = [0u8; KEEP + 32];
    buf[..d.n].copy_from_slice(d.digits());
    let mut n = d.n;
    let mut exp = d.exp;
    if !c99 {
        // Less by one part in 10^100, far under the distance of 25 digits from
        // any middle but one they hit, which goes down this way.
        for c in buf[..n].iter_mut().rev() {
            if *c != b'0' {
                *c -= 1;
                break;
            }
            *c = b'9';
        }
        buf[n..n + 100].fill(b'9');
        n += 100;
        exp -= 100;
    }
    buf[n] = b'e';
    n += 1;
    let mut e = [0u8; 24];
    let mut k = 0;
    let mut v = exp.unsigned_abs();
    loop {
        e[k] = b'0' + (v % 10) as u8;
        v /= 10;
        k += 1;
        if v == 0 {
            break;
        }
    }
    if exp < 0 {
        buf[n] = b'-';
        n += 1;
    }
    while k > 0 {
        k -= 1;
        buf[n] = e[k];
        n += 1;
    }
    let text = core::str::from_utf8(&buf[..n]).unwrap_or("0");
    let value: T = text.parse().unwrap_or(T::ZERO);
    let range = value == T::INFINITY || value == T::ZERO;
    Float { value: sign(value), end: d.end, range }
}

/// A decimal number as it was written: its digits as an integer, times
/// 10^`exp`.
#[derive(Clone, Debug)]
pub struct Decimal {
    buf: [u8; KEEP + 1],
    n: usize,
    pub exp: i64,
    pub neg: bool,
    /// In the middle of two values it goes to the one nearer 0.
    pub half_down: bool,
    /// Units consumed.
    pub end: usize,
}

impl Decimal {
    /// The significant digits, the first one not 0; none for zero.
    pub fn digits(&self) -> &[u8] {
        &self.buf[..self.n]
    }
}

/// The decimal number [`float_in`] would read, or `None` if it reads another
/// kind or nothing.
pub fn decimal_in(at: &impl Fn(usize) -> u32, syntax: Syntax) -> Option<Decimal> {
    let mut i = 0;
    while is_space(at(i)) {
        i += 1;
    }
    let neg = at(i) == u32::from(b'-');
    if neg || at(i) == u32::from(b'+') {
        i += 1;
    }
    if !syntax.old() && at(i) == u32::from(b'0') && lower(at(i + 1)) == u32::from(b'x') {
        return None;
    }
    decimal(at, i, neg, syntax)
}

/// The decimal number at `i`, after its sign: the significant digits (up to
/// [`KEEP`], then one sticky digit) as an integer, and the power of ten that
/// scales it.
fn decimal(at: &impl Fn(usize) -> u32, mut i: usize, neg: bool, syntax: Syntax) -> Option<Decimal> {
    let old = syntax.old();
    let keep = if old { OLD_KEEP } else { KEEP };
    let mut buf = [0u8; KEEP + 1];
    let mut n = 0;
    let mut dexp: i64 = 0;
    let mut sticky = false;
    let mut any = false;
    let mut seen_point = false;
    loop {
        let c = at(i);
        if let Some(d) = digit(c).filter(|&d| d < 10) {
            any = true;
            if n == 0 && d == 0 {
                if seen_point {
                    dexp -= 1;
                }
            } else if n < keep {
                buf[n] = b'0' + d as u8;
                n += 1;
                if seen_point {
                    dexp -= 1;
                }
            } else {
                sticky |= d != 0;
                if !seen_point {
                    dexp += 1;
                }
            }
            i += 1;
        } else if c == u32::from(b'.') && !seen_point {
            seen_point = true;
            i += 1;
        } else {
            break;
        }
    }
    if !any {
        return None;
    }
    if sticky && !old {
        // Past the kept digits only "nonzero or not" matters.
        buf[n] = b'1';
        n += 1;
        dexp -= 1;
    }
    let mut exp: i64 = 0;
    let mark = lower(at(i));
    if mark == u32::from(b'e') || (mark == u32::from(b'd') && syntax == (Syntax::Old { d_exponent: true })) {
        let mut k = i + 1;
        let mut eneg = false;
        if at(k) == u32::from(b'-') || at(k) == u32::from(b'+') {
            eneg = at(k) == u32::from(b'-');
            k += 1;
        }
        if digit(at(k)).is_some_and(|d| d < 10) {
            let mut e: i64 = 0;
            while let Some(d) = digit(at(k)).filter(|&d| d < 10) {
                e = (e * 10 + i64::from(d)).min(1_000_000_000);
                k += 1;
            }
            exp = if eneg { -e } else { e };
            i = k;
        }
    }
    Some(Decimal { buf, n, exp: exp + dexp, neg, half_down: old, end: i })
}

/// A hexadecimal float after the "0x" at `i`, or `None` without digits.
fn hex<T: Real>(at: &impl Fn(usize) -> u32, mut i: usize) -> Option<Float<T>> {
    let mut mant: u64 = 0;
    let mut exp: i64 = 0;
    let mut sticky = false;
    let mut any = false;
    let mut seen_point = false;
    loop {
        let c = at(i);
        if let Some(d) = digit(c).filter(|&d| d < 16) {
            any = true;
            if mant >> 60 == 0 {
                mant = (mant << 4) | u64::from(d);
                if seen_point {
                    exp -= 4;
                }
            } else {
                sticky |= d != 0;
                if !seen_point {
                    exp += 4;
                }
            }
            i += 1;
        } else if c == u32::from(b'.') && !seen_point {
            seen_point = true;
            i += 1;
        } else {
            break;
        }
    }
    if !any {
        return None;
    }
    if lower(at(i)) == u32::from(b'p') {
        let mut k = i + 1;
        let mut eneg = false;
        if at(k) == u32::from(b'-') || at(k) == u32::from(b'+') {
            eneg = at(k) == u32::from(b'-');
            k += 1;
        }
        if digit(at(k)).is_some_and(|d| d < 10) {
            let mut e: i64 = 0;
            while let Some(d) = digit(at(k)).filter(|&d| d < 10) {
                e = (e * 10 + i64::from(d)).min(1_000_000);
                k += 1;
            }
            exp += if eneg { -e } else { e };
            i = k;
        }
    }
    let (value, range) = compose(mant, exp, sticky);
    Some(Float { value, end: i, range })
}

/// `mant * 2^exp` (plus a sticky bit below `mant`), rounded to nearest
/// even, with subnormals and overflow; `true` if it is out of range.
///
/// What is less than the smallest normal number and rounds to it is 0, and in
/// range, as ucrtbase has it (D1402: r1's "0x0.ffffffp-126" as a `float`; that
/// a `double` does the same is inferred).
fn compose<T: Real>(mant: u64, exp: i64, sticky: bool) -> (T, bool) {
    if mant == 0 {
        return (T::ZERO, false);
    }
    let digits = i64::from(T::DIGITS);
    let min_exp = 1 - T::MAX_EXP;
    // Normalize so bit 63 is set.
    let shift = mant.leading_zeros();
    let m = mant << shift;
    // Value = m * 2^(e - 63).
    let e = exp + 63 - i64::from(shift);
    if e > T::MAX_EXP {
        return (T::INFINITY, true);
    }
    // Bits to keep: all the digits for normals, fewer for subnormals.
    let keep = if e >= min_exp { digits } else { digits - (min_exp - e) };
    if keep <= 0 {
        // Below half the smallest subnormal, or exactly half: rounds to 0
        // unless above half.
        let half = keep == 0 && (m > 1 << 63 || (m == 1 << 63 && sticky));
        return (T::from_low_bits(half.into()), !half);
    }
    let drop = 64 - keep as u32;
    let kept = m >> drop;
    let rem = m & ((1u64 << drop) - 1);
    let halfway = 1u64 << (drop - 1);
    let up = rem > halfway || (rem == halfway && (sticky || kept & 1 == 1));
    let mut k = kept + u64::from(up);
    if keep < digits {
        // A subnormal's bits are its value in units of the smallest one.
        if k >> (digits - 1) != 0 {
            return (T::ZERO, false);
        }
        return (T::from_low_bits(k), k == 0);
    }
    let mut e = e;
    if k >> digits != 0 {
        k >>= 1;
        e += 1;
        if e > T::MAX_EXP {
            return (T::INFINITY, true);
        }
    }
    (T::from_low_bits(((e + T::MAX_EXP) as u64) << (digits - 1) | (k & ((1u64 << (digits - 1)) - 1))), false)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    const HEX_LONG: f64 = 5.373003642731685e21;

    fn at(s: &str) -> impl Fn(usize) -> u32 + '_ {
        move |i| s.as_bytes().get(i).copied().map_or(0, u32::from)
    }

    fn l(s: &str, base: u32) -> (i64, usize, bool) {
        let r = int(at(s), base, true, 32);
        (r.value as i64, r.end, r.overflow)
    }

    fn ul(s: &str, base: u32) -> (u64, usize, bool) {
        let r = int(at(s), base, false, 32);
        (r.value, r.end, r.overflow)
    }

    #[test]
    fn ucrt_gives_a_nan_its_bits() {
        // Native run C26, `%lf` and `%f`; that a minus sign before `nan(ind)` changes
        // nothing is inferred.
        let bits = |s: &str| {
            let at = |i: usize| s.as_bytes().get(i).map_or(0, |&b| b.into());
            let (d, f) = (float_in::<f64>(at, Syntax::Ucrt), float_in::<f32>(at, Syntax::Ucrt));
            assert_eq!((d.end, f.end), (s.len(), s.len()));
            (d.value.to_bits(), f.value.to_bits())
        };
        for (text, double, single) in [
            ("nan", 0x7fff_ffff_ffff_ffff, 0x7fff_ffff),
            ("-nan", 0xffff_ffff_ffff_ffff, 0xffff_ffff),
            ("nan(ind)", 0xfff8_0000_0000_0000, 0xffc0_0000),
            ("-NAN(IND)", 0xfff8_0000_0000_0000, 0xffc0_0000),
            ("nan(snan)", 0x7ff0_0000_0000_0001, 0x7f80_0001),
            ("nan(7)", 0x7fff_ffff_ffff_ffff, 0x7fff_ffff),
        ] {
            assert_eq!(bits(text), (double, single), "{text}");
        }
    }

    #[test]
    fn integers_wrap_in_msvcrts_scans() {
        // Native run C26.
        let get = |s: &str, base| wrapped(|i| s.as_bytes().get(i).map_or(0, |&b| b.into()), base);
        assert_eq!(get("9223372036854775808", 10), 1 << 63);
        assert_eq!(get(" -9223372036854775809", 10), 0x7fff_ffff_ffff_ffff);
        assert_eq!(get("123456789012345678901234567890", 0), 0xc373_e0ee_4e3f_0ad2);
        assert_eq!(get("123456789012345678901234567890", 16), 0x5678_9012_3456_7890);
        assert_eq!(get("-0x9223372036854775809", 0), 0xcc8d_fc97_ab88_a7f7);
    }

    #[test]
    fn integers() {
        assert_eq!(l("  42abc", 10), (42, 4, false));
        assert_eq!(l("-17", 10), (-17, 3, false));
        assert_eq!(l("0x1F", 0), (31, 4, false));
        assert_eq!(l("0x1F", 16), (31, 4, false));
        assert_eq!(l("017", 0), (15, 3, false));
        assert_eq!(l("0xg", 0), (0, 0, false));
        assert_eq!(l("0x", 16), (0, 0, false));
        assert_eq!(l("0x", 10), (0, 1, false));
        assert_eq!(l("zz", 36), (1295, 2, false));
        assert_eq!(l("  +", 10), (0, 0, false));
        assert_eq!(l("abc", 10), (0, 0, false));
        assert_eq!(l("2147483647", 10), (2147483647, 10, false));
        assert_eq!(l("2147483648", 10), (2147483647, 10, true));
        assert_eq!(l("-2147483648", 10), (-2147483648, 11, false));
        assert_eq!(l("-2147483649", 10), (-2147483648, 11, true));
        assert_eq!(l("99999999999999999999999", 10), (2147483647, 23, true));
        assert_eq!(ul("4294967295", 10), (4294967295, 10, false));
        assert_eq!(ul("4294967296", 10), (4294967295, 10, true));
        assert_eq!(ul("-1", 10), (4294967295, 2, false));
        let r = int(at("-9223372036854775808"), 10, true, 64);
        assert_eq!((r.value as i64, r.overflow), (i64::MIN, false));
        let r = int(at("18446744073709551616"), 10, false, 64);
        assert_eq!((r.value, r.overflow), (u64::MAX, true));
    }

    fn d(s: &str) -> (f64, usize, bool) {
        let r = float(at(s));
        (r.value, r.end, r.range)
    }

    /// The old grammar (Learn's `strtod` page before Visual Studio 2015):
    /// decimal numbers, `d` an exponent mark where asked for.
    /// Halfway cases of my own: a float has 24 bits, so 2^24 + 1 is the middle
    /// of two, 1 + 2^-24 too, and 2^-150 is half the smallest one.
    #[test]
    fn floats_round_once() {
        let bits = |s: &str| {
            let r = float_in::<f32>(at(s), Syntax::C99);
            assert_eq!(r.end, s.len(), "{s}");
            (r.value.to_bits(), r.range)
        };
        for (s, want) in [
            // Exactly the middle goes to the even one, a little more goes up.
            ("16777217", 0x4b80_0000),
            ("16777217.000000000000000000001", 0x4b80_0001),
            ("16777219", 0x4b80_0002),
            ("16777218.999999999999999999999", 0x4b80_0001),
            ("1.000000059604644775390625", 0x3f80_0000),
            ("1.0000000596046447753906250000000001", 0x3f80_0001),
            ("1.00000017881393432617187499", 0x3f80_0001),
            ("1.000000178813934326171875", 0x3f80_0002),
            ("0x1.000001p0", 0x3f80_0000),
            ("0x1.00000100000000001p0", 0x3f80_0001),
            ("0x1.000003p0", 0x3f80_0002),
            ("-0x1.000002fffffffffffp0", 0xbf80_0001),
            // The largest float is (2 - 2^-23) 2^127; the middle to 2^128 is out.
            ("0x1.fffffefffffffffp127", 0x7f7f_ffff),
            ("340282356779733661637539395458142568447", 0x7f7f_ffff),
            // Subnormal: 2^-149, 2^-126 less one unit, and the middle above 2^-149.
            ("0x1p-149", 1),
            ("0x1.8p-149", 2),
            ("0x1.7fffffffffffffffp-149", 1),
            ("0x1.000000000000001p-150", 1),
            ("1.4e-45", 1),
            ("0x0.fffffep-126", 0x007f_ffff),
            // Rounds up to 2^-126; natively 0 (run r1, D1402).
            ("0x0.ffffffp-126", 0),
        ] {
            assert_eq!(bits(s), (want, false), "{s}");
        }
        for (s, want) in [
            ("0x1.ffffffp127", 0x7f80_0000),
            ("340282356779733661637539395458142568448", 0x7f80_0000),
            ("-1e39", 0xff80_0000),
            ("0x1p-150", 0),
            ("-7e-46", 0x8000_0000),
        ] {
            assert_eq!(bits(s), (want, true), "{s}");
        }
    }

    #[test]
    fn old_floats() {
        let old = |s: &str, d_exponent| {
            let r = float_in(at(s), Syntax::Old { d_exponent });
            (r.value, r.end, r.range)
        };
        assert_eq!(old(" -12.75E-1;", true), (-1.275, 10, false));
        assert_eq!(old("3d2", true), (300.0, 3, false));
        assert_eq!(old("3D+2", true), (300.0, 4, false));
        assert_eq!(old("3d2", false), (3.0, 1, false));
        assert_eq!(old("3d", true), (3.0, 1, false));
        assert_eq!(d("3d2"), (3.0, 1, false));
        assert_eq!(old("0x20", true), (0.0, 1, false));
        assert_eq!(old("infinity", true), (0.0, 0, false));
        assert_eq!(old("+nan", true), (0.0, 0, false));
        assert_eq!(old("8e400", true), (f64::INFINITY, 5, true));
        assert_eq!(old("-8e400", true), (f64::NEG_INFINITY, 6, true));
        assert_eq!(old("8e-400", true), (0.0, 6, true));
    }

    /// msvcrt in the native run r1 (D1402): `strtod`'s and `_atoflt_l`'s rows.
    #[test]
    fn old_floats_round_down_in_the_middle() {
        let old = Syntax::Old { d_exponent: true };
        for (s, want) in [
            ("9007199254740993", 0x4340_0000_0000_0000),
            ("9007199254740995", 0x4340_0000_0000_0001),
            ("9007199254740993.00000000000001", 0x4340_0000_0000_0000),
            ("1.00000000000000011102230246251565404236316680908203125", 0x3ff0_0000_0000_0000),
            ("0.1000000000000000055511151231257827021181583404541015625", 0x3fb9_9999_9999_999a),
            ("2.2250738585072011e-308", 0x000f_ffff_ffff_ffff),
            ("4.9e-324", 1),
            ("2e-324", 0),
            ("1000", 0x408f_4000_0000_0000),
            ("1e23", 0x44b5_2d02_c7e1_4af6),
        ] {
            assert_eq!(float_in::<f64>(at(s), old).value.to_bits(), want, "{s}");
        }
        for (s, want) in [
            ("1.0000000596046447753906250000000001", 0x3f80_0000),
            ("1.00000005960464477540", 0x3f80_0001),
            ("16777217", 0x4b80_0000),
            ("16777219", 0x4b80_0001),
        ] {
            assert_eq!(float_in::<f32>(at(s), old).value.to_bits(), want, "{s}");
        }
    }

    /// The same run's `strtol` and `atoi` rows.
    #[test]
    fn old_integers() {
        let r = |s: &str, base, signed, bits| {
            let r = int_in(at(s), base, signed, bits, true);
            (r.value, r.end, r.overflow)
        };
        assert_eq!(r("0x", 0, true, 32), (0, 0, false));
        assert_eq!(r("0xg", 16, true, 64), (0, 0, false));
        assert_eq!(r("0x", 10, true, 32), (0, 1, false));
        assert_eq!(r("0x1F", 0, false, 32), (31, 4, false));
        assert_eq!(r("08", 0, false, 32), (0, 1, false));
        assert_eq!(r("4294967296", 0, false, 32), (0xffff_ffff, 10, true));
        assert_eq!(r("-4294967296", 0, false, 32), (1, 11, true));
        assert_eq!(r("-18446744073709551615", 16, false, 64), (1, 21, true));
        assert_eq!(r("-2147483649", 10, false, 32), (0x7fff_ffff, 11, false));
        for (s, want) in [
            (" \t\r\n5", 5),
            ("+-1", 0),
            ("2147483648", i32::MIN),
            ("-2147483649", i32::MAX),
            ("4294967296", 0),
            ("9223372036854775808", 0),
            ("-18446744073709551615", 1),
            ("12z", 12),
        ] {
            assert_eq!(old_atoi(at(s)), want, "{s}");
        }
        for (s, want) in [("\u{664}\u{665}", 45), ("\u{ff15}", 5), ("\u{a0}5", 5), ("\u{3000}5", 5), ("\u{ff0d}5", 0)] {
            let units: std::vec::Vec<u16> = s.encode_utf16().collect();
            let wide = |i: usize| wide_unit(units.get(i).copied().unwrap_or(0).into(), true);
            assert_eq!(int_in(wide, 10, true, 32, true).value, want);
        }
    }

    /// Run 52106714478's section `digits`: every unit but NUL.
    #[test]
    fn wide_digits_and_spaces_as_windows() {
        let run = include_str!("../../../docs/m11-evidence/base-api-waves/r2/probes/m11_waves_open_probe-stdout.txt");
        let hex =
            |s: &str| s.split_whitespace().map(|x| u32::from_str_radix(x, 16).unwrap()).collect::<std::vec::Vec<_>>();
        for (name, old) in [("ucrtbase", false), ("msvcrt", true)] {
            let line = |what: &str| run.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(what)).unwrap();
            let zeros = hex(line(", the first of ten:").strip_suffix("; others 0").unwrap());
            let spaces = hex(line(" skips:"));
            for c in 1..0x10000u32 {
                let u = wide_unit(c, old);
                let digit = zeros.iter().find(|&&z| (z..z + 10).contains(&c)).map(|z| c - z + 0x30);
                assert_eq!((0x30..0x3a).contains(&u).then_some(u), digit, "{name} {c:#x}");
                assert_eq!(is_space(u), spaces.contains(&c), "{name} {c:#x}");
                assert_eq!(is_space(wide_space(c, old)), spaces.contains(&c), "{name} {c:#x}");
            }
        }
    }

    #[test]
    fn decimal_floats() {
        assert_eq!(d("1.5"), (1.5, 3, false));
        assert_eq!(d("  -2.5e3x"), (-2500.0, 8, false));
        assert_eq!(d(".5"), (0.5, 2, false));
        assert_eq!(d("5."), (5.0, 2, false));
        assert_eq!(d("1e"), (1.0, 1, false));
        assert_eq!(d("1e+"), (1.0, 1, false));
        assert_eq!(d("."), (0.0, 0, false));
        assert_eq!(d("0.1"), (0.1, 3, false));
        assert_eq!(d("1e400"), (f64::INFINITY, 5, true));
        assert_eq!(d("1e-400"), (0.0, 6, true));
        assert_eq!(d("0e-400"), (0.0, 6, false));
        assert_eq!(d("4.9406564584124654e-324"), (5e-324, 23, false));
        assert_eq!(d("000000000000000000000000000001"), (1.0, 30, false));
        // Long input: the 1 far past the kept digits still rounds up.
        // 1 + 2^-53 exactly is a tie and rounds to even; a 1 far past
        // the kept digits makes it round up.
        let tie = "1.00000000000000011102230246251565404236316680908203125";
        assert_eq!(d(tie).0, 1.0);
        let mut s = std::string::String::from(tie);
        s.push_str(&"0".repeat(900));
        s.push('1');
        assert_eq!(d(&s).0, 1.0000000000000002);
        // Leading zeros after the point do not use up the kept digits.
        let small = std::format!("0.{}1234", "0".repeat(900));
        assert_eq!(d(&small), (0.0, 906, true));
        let small = std::format!("0.{}1234", "0".repeat(290));
        assert_eq!(d(&small).0, 1.234e-291);
        let big = "1".repeat(1000);
        assert_eq!(d(&big).0, big.parse::<f64>().unwrap());
    }

    #[test]
    fn special_and_hex_floats() {
        assert_eq!(d("inf"), (f64::INFINITY, 3, false));
        assert_eq!(d("-Infinity!"), (f64::NEG_INFINITY, 9, false));
        assert!(d("nan").0.is_nan());
        assert_eq!(d("nan(123)x").1, 8);
        assert_eq!(d("nan(").1, 3);
        assert_eq!(d("0x1.8p3"), (12.0, 7, false));
        assert_eq!(d("0x.8"), (0.5, 4, false));
        assert_eq!(d("0xp1"), (0.0, 1, false));
        assert_eq!(d("0x1p-1074"), (5e-324, 9, false));
        assert_eq!(d("0x1p-1075").0, 0.0);
        assert_eq!(d("0x1.8p-1074").0, 1e-323);
        assert_eq!(d("0x1p1024"), (f64::INFINITY, 8, true));
        assert_eq!(d("0x1.fffffffffffff8p0").0, 2.0);
        assert_eq!(d("0x1.fffffffffffff7p0").0, f64::from_bits(0x3fff_ffff_ffff_ffff));
        assert_eq!(d("0x123456789abcdef0123p0").0, HEX_LONG);
    }
}
