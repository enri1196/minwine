//! A fast exact-rounding path for `exp` (D827): fixed-point evaluation
//! with a proven error bound, used only when that bound decides the
//! rounding; every other input takes [`super::exponential`]'s series, so
//! results are bit for bit those of the series path.
//!
//! The argument is reduced as `x = k ln 2 + r` with `|r| <= ln 2 / 2` (plus
//! the reduction integer's slack), and `e^r` is a degree-27 Taylor
//! polynomial in Q116 fixed point, integers only (the guest's MXCSR is not
//! involved). Error budget, relative to `e^r` (which is at least 0.70):
//! - `x` is exact in Q116 (`|x| >= 2^-54`, at most 53 significant bits);
//! - `k ln 2` with `ln 2` rounded to Q116 and `|k| <= 1100`: below 2^-106;
//! - 27 Horner steps truncating at 2^-116 each, the operands below 2: below
//!   2^-110;
//! - the series' tail for `|r| < 0.35`: below 2^-118.
//!
//! The rounding is decided only when the value is at least 2^-100 times
//! itself away from a rounding boundary, far outside that budget (and
//! outside the series path's own error, so where this path answers, both
//! round the same exact value the same way).

use super::{Error, Format, INEXACT, Outcome};

/// ln 2 in Q116 (rounded to nearest).
const LN2_Q116: i128 = 0xb17217f7d1cf79abc9e3b39803f2f;
/// 1 / ln 2 in Q32, for the reduction's integer.
const INV_LN2_Q32: i128 = 0x171547653;
/// 1 / n! in Q116, n = 0..=27 (rounded to nearest).
const INV_FACTORIAL_Q116: [i128; 28] = [
    0x100000000000000000000000000000,
    0x100000000000000000000000000000,
    0x80000000000000000000000000000,
    0x2aaaaaaaaaaaaaaaaaaaaaaaaaaab,
    0xaaaaaaaaaaaaaaaaaaaaaaaaaaab,
    0x2222222222222222222222222222,
    0x5b05b05b05b05b05b05b05b05b0,
    0xd00d00d00d00d00d00d00d00d0,
    0x1a01a01a01a01a01a01a01a01a,
    0x2e3bc74aad8e671f5583911ca,
    0x49f93edde27d71cbbc05b4fb,
    0x6b99159fd5138e3f9d1f92e,
    0x8f76c77fc6c4bdaa26d4c4,
    0xb092309d43684be51c199,
    0xc9cba54603e4e905d6f9,
    0xd73f9f399dc0f88ec33,
    0xd73f9f399dc0f88ec3,
    0xca963b81856a53593,
    0xb413c31dcbecbbde,
    0x97a4da340a0ab92,
    0x7950ae90080894,
    0x5c6e3bdb73d5c,
    0x4338e5b6dfe1,
    0x2ec368262c7,
    0x1f2cf01973,
    0x13f3ccdd1,
    0xc4742fe,
    0x746ac7,
];

/// How far (as a power of two, relative) from a rounding boundary the
/// value must be for this path to answer.
pub(super) const WINDOW: u32 = 100;

/// `a * b / 2^116` for `|a|, |b| < 2^118`, truncated toward zero.
fn mul_q116(a: i128, b: i128) -> i128 {
    let negative = (a < 0) != (b < 0);
    let (a, b) = (a.unsigned_abs(), b.unsigned_abs());
    let (a1, a0) = (a >> 64, a & u128::from(u64::MAX));
    let (b1, b0) = (b >> 64, b & u128::from(u64::MAX));
    // The 256-bit product as hi * 2^128 + lo.
    let lo_lo = a0 * b0;
    let mid1 = a1 * b0;
    let mid2 = a0 * b1;
    let hi_hi = a1 * b1;
    let (mid, mid_carry) = mid1.overflowing_add(mid2);
    let (lo, lo_carry) = lo_lo.overflowing_add(mid << 64);
    let hi = hi_hi + (mid >> 64) + (u128::from(mid_carry) << 64) + u128::from(lo_carry);
    let q = (hi << 12) | (lo >> 116);
    let q = q as i128;
    if negative { -q } else { q }
}

/// `e^r` in Q116 for `|r| < 0.35` in Q116: the degree-27 Taylor polynomial
/// by Horner's rule, truncating at 2^-116 at each step (relative error below
/// 2^-110, the module's budget without the reduction). Also used by D829's
/// `pow` and `exp2` paths.
pub(super) fn exp_q116(r: i128) -> i128 {
    let mut p = INV_FACTORIAL_Q116[INV_FACTORIAL_Q116.len() - 1];
    for c in INV_FACTORIAL_Q116.iter().rev().skip(1) {
        p = c + mul_q116(p, r);
    }
    p
}

/// `exp(x)` for the finite `x` (bits of format `f`) rounded to nearest
/// even, when this path decides it within `window` (normally
/// [`WINDOW`]): the result's bits, always inexact and normal. `None` sends
/// the input to the series path: an argument outside the range where the
/// result is normal and the reduction exact, or a value too close to a
/// rounding boundary.
pub(super) fn exp_nearest(f: Format, x: u64, window: u32) -> Option<u64> {
    let negative = f.negative(x);
    let magnitude = f.magnitude(x);
    let biased = (magnitude >> f.fraction()) as i32;
    if biased == 0 {
        return None;
    }
    let e = biased - f.bias();
    let m = i128::from((magnitude & f.fraction_mask()) | (1 << f.fraction()));
    // |x| < 2^-54 has its own exact rule; the result stays normal and
    // finite for |x| <= 708 (binary64) or 87 (binary32).
    let limit: i128 = match f {
        Format::Binary64 => 708,
        Format::Binary32 => 87,
    };
    if !(-54..=9).contains(&e) {
        return None;
    }
    let shift = 116 + e - f.fraction() as i32;
    let mut xq = if shift >= 0 { m << shift } else { return None };
    if xq > limit << 116 {
        return None;
    }
    if negative {
        xq = -xq;
    }
    let k = (((xq >> 84) * INV_LN2_Q32) + (1 << 63)) >> 64;
    let r = xq - k * LN2_Q116;
    // p is e^r in Q116, in (0.70, 1.42): its leading bit is 115 or 116.
    let p = exp_q116(r) as u128;
    let lead = 127 - p.leading_zeros() as i32;
    let exponent = k as i32 + lead - 116;
    let drop = (lead - f.fraction() as i32) as u32;
    let mantissa = p >> drop;
    let rest = p & ((1u128 << drop) - 1);
    let half = 1u128 << (drop - 1);
    let err = (p >> window) + 4;
    if rest.abs_diff(half) <= err {
        return None;
    }
    let mut mantissa = mantissa + u128::from(rest > half);
    let mut exponent = exponent;
    if mantissa >> (f.fraction() + 1) != 0 {
        mantissa >>= 1;
        exponent += 1;
    }
    let biased = exponent + f.bias();
    if biased < 1 || biased > 2 * f.bias() {
        return None;
    }
    Some(((biased as u64) << f.fraction()) | (mantissa as u64 & f.fraction_mask()))
}

/// The outcome of a decided `exp`: inexact, never underflowing here.
pub(super) fn outcome(bits: u64) -> Outcome {
    Outcome::flags(bits, INEXACT, Error::None)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::super::exponential::{exponential, exponential_series};
    use super::super::{Function, Rounding};
    use super::*;

    /// xorshift64*, deterministic.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
    }

    /// Inputs across the whole range the path takes and around it: every
    /// exponent from 2^-56 to 2^10, both signs, random fractions.
    fn inputs(f: Format, n: usize, seed: u64) -> Vec<u64> {
        let mut rng = Rng(seed);
        (0..n)
            .map(|i| {
                let e = -56 + (i as i32 % 67);
                let sign = match (f, i % 2 == 1) {
                    (_, false) => 0,
                    (Format::Binary64, true) => 1 << 63,
                    (Format::Binary32, true) => 1 << 31,
                };
                sign | (((e + f.bias()) as u64) << f.fraction()) | (rng.next() & f.fraction_mask())
            })
            .collect()
    }

    /// Where the path answers, it answers the series path's outcome; it
    /// answers almost everywhere in its range.
    #[test]
    fn agrees_with_the_series() {
        for f in [Format::Binary64, Format::Binary32] {
            let mut answered = 0;
            let xs = inputs(f, 20_000, 0x9E37_79B9_7F4A_7C15);
            for &x in &xs {
                let series = exponential_series(f, Function::Exp, x, Rounding::NearestEven);
                if let Some(bits) = exp_nearest(f, x, WINDOW) {
                    answered += 1;
                    assert_eq!(outcome(bits), series, "{f:?} {x:#x}");
                }
                assert_eq!(exponential(f, Function::Exp, x, Rounding::NearestEven), series, "{f:?} {x:#x}");
            }
            assert!(answered > xs.len() * 3 / 4, "{f:?}: {answered} of {}", xs.len());
        }
    }

    /// The ambiguous-rounding fallback: with a window as wide as 2^-58
    /// (binary64) or 2^-29 (binary32) many values sit inside it; those go
    /// to the series path, and `exponential` still answers the series'
    /// bits for them, as it does for the ones decided.
    #[test]
    fn close_calls_take_the_series() {
        for (f, window) in [(Format::Binary64, 58), (Format::Binary32, 29)] {
            let (mut declined, mut decided) = (0, 0);
            for x in inputs(f, 4_000, 0xD1B5_4A32_D192_ED03) {
                let series = exponential_series(f, Function::Exp, x, Rounding::NearestEven);
                match exp_nearest(f, x, window) {
                    Some(bits) => {
                        decided += 1;
                        assert_eq!(outcome(bits), series, "{f:?} {x:#x}");
                    }
                    // 127, not more: `p >> window` with `p` below 2^118 is
                    // then 0, and the shift stays in range in debug builds.
                    None if exp_nearest(f, x, 127).is_some() || exp_nearest(f, x, WINDOW).is_some() => {
                        declined += 1;
                        assert_eq!(exponential(f, Function::Exp, x, Rounding::NearestEven), series, "{f:?} {x:#x}");
                    }
                    None => {}
                }
            }
            assert!(declined > 20 && decided > 1_000, "{f:?}: {declined} declined, {decided} decided");
        }
    }

    /// Out of the path's range, other rounding modes and the other
    /// exponentials: always the series.
    #[test]
    fn edges_take_the_series() {
        let f = Format::Binary64;
        for x in [0.0f64, 1e-20, 709.0, -709.0, 710.0, f64::MAX, f64::INFINITY, f64::NAN, 5e-324] {
            assert_eq!(exp_nearest(f, x.to_bits(), WINDOW), None, "{x}");
        }
        assert_eq!(exp_nearest(f, 1.0f64.to_bits(), WINDOW), Some(core::f64::consts::E.to_bits()));
        assert_eq!(exp_nearest(Format::Binary32, 88.0f32.to_bits().into(), WINDOW), None);
        for mode in [Rounding::Up, Rounding::Down, Rounding::TowardZero] {
            let x = 0.5f64.to_bits();
            assert_eq!(exponential(f, Function::Exp, x, mode), exponential_series(f, Function::Exp, x, mode));
        }
    }
}
