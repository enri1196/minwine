//! Numbers as `_LDOUBLE`, the x87 80-bit extended format: what `_atoldbl`
//! reads (D1323). MSVC's `long double` is a `double`, so nothing else here
//! needs it.

use crate::strto::{self, Decimal, Syntax};

/// The format's bias, and the exponent of its smallest normal number.
const BIAS: i32 = 16383;
const MIN_EXP: i32 = 1 - BIAS;

/// The 64-bit significand with its explicit first bit, and the sign and
/// 15-bit exponent: the two parts of an `_LDOUBLE` in memory order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extended {
    pub mantissa: u64,
    pub exponent: u16,
}

impl Extended {
    fn new(neg: bool, exponent: u16, mantissa: u64) -> Self {
        Self { mantissa, exponent: u16::from(neg) << 15 | exponent }
    }

    fn infinity(neg: bool) -> Self {
        Self::new(neg, 0x7fff, 1 << 63)
    }

    pub fn is_infinite(self) -> bool {
        self.exponent & 0x7fff == 0x7fff && self.mantissa == 1 << 63
    }
}

impl From<f64> for Extended {
    /// Exactly: every double is one.
    fn from(d: f64) -> Self {
        let bits = d.to_bits();
        let neg = d.is_sign_negative();
        let exp = ((bits >> 52) & 0x7ff) as i32;
        let frac = bits & ((1u64 << 52) - 1);
        let (e, m) = match exp {
            0 if frac == 0 => (0, 0),
            0 => {
                // A subnormal double: normalize it.
                let shift = frac.leading_zeros() as i32;
                (-1022 - (shift - 11) + BIAS, frac << shift)
            }
            0x7ff => (0x7fff, (1u64 << 63) | (frac << 11)),
            _ => (exp - 1023 + BIAS, (1u64 << 63) | (frac << 11)),
        };
        Self::new(neg, e as u16, m)
    }
}

/// Parse a number as `strtod` in `syntax` does, for its [`Extended`] value;
/// `true` if it is out of range, the value then infinite or 0. Decimal numbers
/// are rounded to nearest, in the middle to even or as [`Syntax::Old`] says; the hexadecimal ones of [`Syntax::C99`] are
/// [`strto::float_in`]'s, so they have a double's precision.
pub fn parse(at: impl Fn(usize) -> u32, syntax: Syntax) -> (Extended, bool) {
    match strto::decimal_in(&at, syntax) {
        Some(d) => from_decimal(&d),
        None => {
            let r = strto::float_in::<f64>(at, syntax);
            (r.value.into(), r.range)
        }
    }
}

/// What msvcrt's `_atodbl` and `_atoflt` read (D1332), and what they return.
/// The value goes through the 80-bit format: too small for it is 0 and no
/// underflow, and text without a number is 0 with the sign it has. A float
/// below the normal numbers is an underflow (r1's "1e-40"); that a double is
/// too is inferred.
pub fn old_real<T: strto::Real>(at: impl Fn(usize) -> u32) -> (T, OldRange) {
    let old = Syntax::Old { d_exponent: true };
    let (x, _) = old_extended(&at);
    let r = strto::float_in::<T>(&at, old);
    if x.mantissa == 0 {
        return (if x.exponent == 0 { T::ZERO } else { -T::ZERO }, OldRange::In);
    }
    let range = if r.value == T::INFINITY || r.value == -T::INFINITY {
        OldRange::Over
    } else if r.value == T::ZERO || r.value.subnormal() {
        OldRange::Under
    } else {
        OldRange::In
    };
    (r.value, range)
}

/// What msvcrt's `_atoldbl` reads; see [`old_real`].
pub fn old_extended(at: impl Fn(usize) -> u32) -> (Extended, OldRange) {
    let old = Syntax::Old { d_exponent: true };
    let Some(d) = strto::decimal_in(&at, old) else {
        let mut i = 0;
        while strto::is_space(at(i)) {
            i += 1;
        }
        return (Extended::new(at(i) == u32::from(b'-'), 0, 0), OldRange::In);
    };
    let (x, _) = from_decimal(&d);
    (x, if x.is_infinite() { OldRange::Over } else { OldRange::In })
}

/// How [`old_real`] and [`old_extended`] fared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldRange {
    In,
    Over,
    Under,
}

/// Decimal exponents, of the first digit, beyond the format's range.
const TOO_BIG: i64 = 4940;
const TOO_SMALL: i64 = -4960;
/// Room for the largest number [`from_decimal`] makes, 5^(4960 + digits) with
/// at most 801 digits, or the digits shifted to its length.
const LIMBS: usize = 430;

/// A whole number, its low 32 bits first.
struct Big {
    limb: [u32; LIMBS],
    len: usize,
}

impl Big {
    fn new(v: u32) -> Self {
        let mut limb = [0; LIMBS];
        limb[0] = v;
        Self { limb, len: 1 }
    }

    /// `self * by + add`.
    fn scale(&mut self, by: u32, add: u32) {
        let mut carry = u64::from(add);
        for l in &mut self.limb[..self.len] {
            carry += u64::from(*l) * u64::from(by);
            *l = carry as u32;
            carry >>= 32;
        }
        if carry != 0 {
            self.limb[self.len] = carry as u32;
            self.len += 1;
        }
    }

    fn times_5_to(&mut self, mut n: u32) {
        while n >= 13 {
            self.scale(5u32.pow(13), 0);
            n -= 13;
        }
        self.scale(5u32.pow(n), 0);
    }

    /// The bits up to the highest set one; `self` is not 0.
    fn bits(&self) -> i32 {
        32 * self.len as i32 - self.limb[self.len - 1].leading_zeros() as i32
    }

    fn shl(&mut self, n: u32) {
        let (whole, part) = ((n / 32) as usize, n % 32);
        self.limb.copy_within(..self.len, whole);
        self.limb[..whole].fill(0);
        self.len += whole;
        self.scale(1 << part, 0);
    }

    /// Take `other` off if it is not the larger one.
    fn take(&mut self, other: &Self) -> bool {
        let n = self.len.max(other.len);
        if self.limb[..n].iter().rev().lt(other.limb[..n].iter().rev()) {
            return false;
        }
        let mut borrow = false;
        for (a, &b) in self.limb[..n].iter_mut().zip(&other.limb[..n]) {
            let (v, x) = a.overflowing_sub(b);
            let (v, y) = v.overflowing_sub(u32::from(borrow));
            (*a, borrow) = (v, x || y);
        }
        true
    }

    fn is_zero(&self) -> bool {
        self.limb[..self.len].iter().all(|&l| l == 0)
    }
}

fn from_decimal(d: &Decimal) -> (Extended, bool) {
    let digits = d.digits();
    let magnitude = d.exp + digits.len() as i64;
    if digits.is_empty() {
        return (Extended::new(d.neg, 0, 0), false);
    }
    if magnitude > TOO_BIG {
        return (Extended::infinity(d.neg), true);
    }
    if magnitude < TOO_SMALL {
        return (Extended::new(d.neg, 0, 0), true);
    }
    // The number is num * 2^exp / den, by 10 = 2 * 5.
    let exp = d.exp as i32;
    let (mut num, mut den) = (Big::new(0), Big::new(1));
    for &c in digits {
        num.scale(10, u32::from(c - b'0'));
    }
    if exp >= 0 { &mut num } else { &mut den }.times_5_to(exp.unsigned_abs());
    // Scaled to the same length num / den is between 1/2 and 2, so 66 steps
    // of the division give 65 bits or more: 64 and one to round by.
    let shift = den.bits() - num.bits();
    if shift >= 0 { &mut num } else { &mut den }.shl(shift.unsigned_abs());
    let mut q = 0u128;
    for _ in 0..66 {
        q = q << 1 | u128::from(num.take(&den));
        num.scale(2, 0);
    }
    round(d, q, exp - shift - 65, !num.is_zero())
}

/// `q * 2^exp`, and a bit more if `more`, rounded to nearest, in the middle to
/// even or as `d` says.
fn round(d: &Decimal, q: u128, exp: i32, more: bool) -> (Extended, bool) {
    let neg = d.neg;
    let zeros = q.leading_zeros();
    let (q, e) = (q << zeros, exp + 127 - zeros as i32);
    // 64 bits, fewer below the normal numbers.
    let keep = if e >= MIN_EXP { 64 } else { 64 - (MIN_EXP - e) };
    let (kept, rest) = match keep {
        1.. => (q >> (128 - keep), q << keep),
        0 => (0, q),
        _ => (0, 1),
    };
    const HALF: u128 = 1 << 127;
    let up = rest > HALF || rest == HALF && (more || !d.half_down && kept & 1 == 1);
    let kept = kept + u128::from(up);
    // One more bit than there were: 2^64, or the smallest normal number.
    let (mantissa, e) = if kept >> 64 != 0 { (1 << 63, e + 1) } else { (kept as u64, e) };
    if e > BIAS {
        return (Extended::infinity(neg), true);
    }
    let biased = if mantissa >> 63 == 0 { 0 } else { (e.max(MIN_EXP) + BIAS) as u16 };
    (Extended::new(neg, biased, mantissa), mantissa == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_syntax(s: &str, syntax: Syntax) -> (u16, u64, bool) {
        let (v, range) = parse(|i| s.as_bytes().get(i).copied().map_or(0, u32::from), syntax);
        (v.exponent, v.mantissa, range)
    }

    fn of(s: &str) -> (u16, u64, bool) {
        in_syntax(s, Syntax::C99)
    }

    #[test]
    fn doubles_are_exact() {
        for (s, v) in [
            ("0", 0.0f64),
            ("-0", -0.0),
            ("1", 1.0),
            ("-2.5", -2.5),
            ("65536e0", 65536.0),
            ("0.0009765625", 1.0 / 1024.0),
        ] {
            let v = Extended::from(v);
            assert_eq!(of(s), (v.exponent, v.mantissa, false), "{s}");
        }
        assert_eq!(Extended::from(f64::INFINITY), Extended::infinity(false));
        // The smallest subnormal double, 2^-1074.
        assert_eq!(Extended::from(f64::from_bits(1)), Extended::new(false, (BIAS - 1074) as u16, 1 << 63));
    }

    /// The native run r1's `_atodbl`, `_atoflt_l` and `_atoldbl` rows (D1332).
    #[test]
    fn as_msvcrt() {
        use OldRange::*;
        let at = |s: &'static str| move |i: usize| s.as_bytes().get(i).copied().map_or(0, u32::from);
        for (s, d, dr, f, fr, x, xr) in [
            ("1d3", 0x408f_4000_0000_0000, In, 0x447a_0000, In, (0x4008, 0xfa00_0000_0000_0000), In),
            ("1e39", 0x4807_8287_f49c_4a1d, In, 0x7f80_0000, Over, (0x4080, 0xbc14_3fa4_e250_eb31), In),
            ("1e-40", 0x37a1_6c26_2777_579c, In, 0x0001_16c2, Under, (0x3f7a, 0x8b61_313b_babc_e2c6), In),
            ("1e400", 0x7ff0_0000_0000_0000, Over, 0x7f80_0000, Over, (0x452f, 0xda76_3fc8_cb9f_f9e6), In),
            ("1e5000", 0x7ff0_0000_0000_0000, Over, 0x7f80_0000, Over, (0x7fff, 1 << 63), Over),
            ("1e-400", 0, Under, 0, Under, (0x3ace, 0x95fe_7e07_c91e_fafa), In),
            ("1e-5000", 0, In, 0, In, (0, 0), In),
            ("x", 0, In, 0, In, (0, 0), In),
            ("-.", 1 << 63, In, 1 << 31, In, (0x8000, 0), In),
            ("- 1", 1 << 63, In, 1 << 31, In, (0x8000, 0), In),
            (
                "3.14159265358979323846264338327950288",
                0x4009_21fb_5444_2d18,
                In,
                0x4049_0fdb,
                In,
                (0x4000, 0xc90f_daa2_2168_c235),
                In,
            ),
        ] {
            let (v, r) = old_real::<f64>(at(s));
            assert_eq!((v.to_bits(), r), (d, dr), "{s}");
            let (v, r) = old_real::<f32>(at(s));
            assert_eq!((v.to_bits(), r), (f, fr), "{s}");
            let (v, r) = old_extended(at(s));
            assert_eq!(((v.exponent, v.mantissa), r), (x, xr), "{s}");
        }
    }

    /// 1/10 and 10^27 by hand: 0.1 is 0xCCCC...CCCD after rounding, and
    /// 10^27 = 5^27 * 2^27, whose 63 bits fit; 2^64 + 1 is a tie.
    #[test]
    fn sixty_four_bits() {
        assert_eq!(of("0.1"), (0x3ffb, 0xcccc_cccc_cccc_cccd, false));
        assert_eq!(of("1e27"), ((BIAS + 89) as u16, 5u64.pow(27) << 1, false));
        let e = (BIAS + 64) as u16;
        assert_eq!(of("18446744073709551616"), (e, 1 << 63, false));
        assert_eq!(of("18446744073709551617"), (e, 1 << 63, false));
        assert_eq!(of("18446744073709551617.00001"), (e, (1 << 63) + 1, false));
        assert_eq!(of("18446744073709551619"), (e, (1 << 63) + 2, false));
        assert_eq!(of("18446744073709551615.5"), (e, 1 << 63, false));
        let old = Syntax::Old { d_exponent: true };
        assert_eq!(in_syntax("18446744073709551619", old), (e, (1 << 63) + 1, false));
    }

    /// float.h's x87 limits: LDBL_MAX, LDBL_MIN and LDBL_TRUE_MIN.
    #[test]
    fn limits() {
        assert_eq!(of("1.18973149535723176502e4932"), (0x7ffe, u64::MAX, false));
        assert_eq!(of("-1.18973149535723176509e4932"), (0xffff, 1 << 63, true));
        assert_eq!(of("1e4933"), (0x7fff, 1 << 63, true));
        assert_eq!(of("1e999999999"), (0x7fff, 1 << 63, true));
        assert_eq!(of("3.36210314311209350626e-4932"), (1, 1 << 63, false));
        assert_eq!(of("1.68105157155604675313e-4932"), (0, 1 << 62, false));
        assert_eq!(of("3.6451995318824746e-4951"), (0, 1, false));
        assert_eq!(of("1.9e-4951"), (0, 1, false));
        assert_eq!(of("1.8e-4951"), (0, 0, true));
        assert_eq!(of("1e-9999"), (0, 0, true));
    }

    /// The most digits kept, at both ends of the range.
    #[test]
    fn long_numbers_fit() {
        extern crate std;
        let nines = "9".repeat(2000);
        assert_eq!(of(&nines), of("1e2000"));
        assert_eq!(of(&std::format!("{nines}e2932")), of("1e4932"));
        assert_eq!(of(&std::format!("0.{nines}e-4950")), of("1e-4950"));
    }

    #[test]
    fn what_is_no_number() {
        for s in ["", "+", ".", "x", "0x"] {
            assert_eq!(of(s), (0, 0, false), "{s}");
        }
        let hex = parse(|i| b"-0x1.8p1\0"[i].into(), Syntax::C99);
        assert_eq!(hex, (Extended::from(-3.0), false));
    }
}
