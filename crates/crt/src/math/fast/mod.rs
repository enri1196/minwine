//! Fast exact-rounding paths for `log`, `log2`, `log10`, `pow`, `exp2`,
//! `sin`, `cos`, `tan`, `atan`, `atan2`, `asin` and `acos` (D829), after
//! D827's `exp_fast`.
//!
//! Each path evaluates in fixed point, integers only (the guest's MXCSR is
//! not involved), keeps a proven bound on its absolute error, and answers
//! only round-to-nearest-even and only when the value is more than that
//! bound plus 2^-[`WINDOW`] of itself away from a rounding boundary.
//! Everything else (other rounding modes, values near a boundary,
//! subnormal or overflowing results, arguments outside a path's range)
//! takes the existing correctly rounded path. The existing paths' own
//! error is far below 2^-100 relative, so where a fast path answers, both
//! round the same value the same way: the results are bit for bit the
//! existing ones, flags included (the tests compare both).
//!
//! Formats: values are `u128`/`i128` integers at a stated scale ("Q124":
//! units of 2^-124). Error bounds are counted in units of the value they
//! bound. The constants come from `tools/math/fast_tables.py`
//! (`fast_constants.rs`), each rounded to nearest.
//!
//! A binary32 argument tries [`single`]'s Q62 paths first (64-bit
//! multiplies); what they decline comes here. A binary64 argument tries
//! [`double`]'s first tier the same way (64-bit polynomials around exact
//! 128-bit parts, bounds near 2^-62 of the value).

use super::exp_fast::exp_q116;
use super::fast_constants::{
    ATAN_TABLE, COS_Q124, HALF_PI_HI_Q100, HALF_PI_LO_Q164, HALF_PI_Q124, INV_INT_Q124, INV_LN2_Q124, INV_LN10_Q124,
    INV_ODD_Q124, LN2_Q116, LN2_Q124, LOG_RECIP, LOG_RECIP_LN, PI_Q124, SIN_Q124, TWO_OVER_PI_Q62,
};
use super::{Format, Function};

mod double;
mod single;
#[cfg(test)]
mod tests;

pub(super) use double::exp_nearest as exp_double;
pub(super) use single::exp_nearest as exp_single;

/// Whether binary64 arguments try [`double`] first: always, except in the
/// tests that compare the Q124 paths' binary64 answers.
#[inline]
pub(super) fn double_on() -> bool {
    #[cfg(test)]
    return tests::double_on();
    #[cfg(not(test))]
    true
}

/// The window [`double`] is given: the caller's, except in the tests that
/// widen it to force its declines.
#[inline]
fn double_window(window: u32) -> u32 {
    #[cfg(test)]
    return tests::double_window(window);
    #[cfg(not(test))]
    window
}

/// Whether binary32 arguments try [`single`] first: always, except in the
/// tests that compare the Q124 paths' binary32 answers.
#[inline]
pub(super) fn single_on() -> bool {
    #[cfg(test)]
    return tests::single_on();
    #[cfg(not(test))]
    true
}

/// How far (as a power of two, relative) from a rounding boundary a value
/// must be, beyond the path's own error bound, for a path to answer.
pub(super) const WINDOW: u32 = 100;

// ------------------------------------------------------------ arithmetic

/// The full product `a * b` as `(high, low)` 128-bit halves.
#[inline]
fn wide(a: u128, b: u128) -> (u128, u128) {
    let (a1, a0) = (a >> 64, a as u64 as u128);
    let (b1, b0) = (b >> 64, b as u64 as u128);
    let low = a0 * b0;
    let (mid, carry_mid) = (a0 * b1).overflowing_add(a1 * b0);
    let (low, carry_low) = low.overflowing_add(mid << 64);
    let high = a1 * b1 + (mid >> 64) + (u128::from(carry_mid) << 64) + u128::from(carry_low);
    (high, low)
}

/// `floor(a * b / 2^s)` for `1 <= s <= 255`; the caller bounds it below 2^128.
#[inline]
fn mul_shr(a: u128, b: u128, s: u32) -> u128 {
    let (high, low) = wide(a, b);
    shr256(high, low, s)
}

/// `floor((high 2^128 + low) / 2^s)` for `1 <= s <= 255`, bounded below 2^128.
#[inline]
fn shr256(high: u128, low: u128, s: u32) -> u128 {
    if s >= 128 { high >> (s - 128) } else { (high << (128 - s)) | (low >> s) }
}

/// The signed Q124 product, truncated toward zero (error below one unit).
#[inline]
fn mul124(a: i128, b: i128) -> i128 {
    let q = mul_shr(a.unsigned_abs(), b.unsigned_abs(), 124) as i128;
    if (a < 0) != (b < 0) { -q } else { q }
}

/// The signed Q116 product, truncated toward zero.
#[inline]
fn mul116(a: i128, b: i128) -> i128 {
    let q = mul_shr(a.unsigned_abs(), b.unsigned_abs(), 116) as i128;
    if (a < 0) != (b < 0) { -q } else { q }
}

/// Position of the leading bit of a nonzero value.
#[inline]
fn lead(v: u128) -> i32 {
    127 - v.leading_zeros() as i32
}

/// `n / d` for nonzero `n` and `d` at the same scale, as `(q, e)` with
/// `q` in `[2^125, 2^127)` and `n / d = q 2^e`; `q` is within 32 units of
/// the exact quotient.
///
/// `n = N 2^-sn`, `d = D 2^-sd` with `N`, `D` in `[2^127, 2^128)`. The
/// reciprocal of `delta = D / 2^128` (in `[1/2, 1)`) starts from one 128 by
/// 64-bit division (relative error below 2^-62) and takes one Newton step
/// (error below 2^-123 plus a few units of 2^-126, either side).
fn divide(n: u128, d: u128) -> (u128, i32) {
    let sn = n.leading_zeros();
    let sd = d.leading_zeros();
    let (nn, dd) = (n << sn, d << sd);
    let high = (dd >> 64) as u64;
    // floor((2^128 - 1) / (high + 1)) < 2^64 / delta: a Q64 underestimate of
    // 1 / delta, at most 2^65; Q126 after the shift.
    let rho0 = (u128::MAX / (u128::from(high) + 1)) << 62;
    // delta rho0 in Q126 is below 1: epsilon = 1 - delta rho0 >= 0.
    let product = mul_shr(dd, rho0, 128);
    let epsilon = (1u128 << 126) - product;
    let rho1 = rho0 + mul_shr(rho0, epsilon, 126);
    // nn / dd = (nu / delta) / 2 with nu = nn / 2^127 in [1, 2): q = nu
    // rho1 in Q125, in [2^125, 2^127).
    let q = mul_shr(nn, rho1, 128);
    (q, sd as i32 - sn as i32 - 126)
}

/// The square root of `v 2^e` (`v` nonzero) as `(s, se)`, `s` in
/// `[2^126 - 64, 2^127]` and within 24 units of the root `s 2^se`.
///
/// With `v` in `[2^126, 2^128)` and `e` even, `s` approximates `sqrt(v
/// 2^126)`: a 64-bit seed from the top 64 bits' integer root (relative
/// error below 2^-31), then two Newton steps `s = (s + V / s) / 2`, which
/// square the relative error (2^-62, then 2^-124) and add the division's
/// and the halving's truncation.
fn square_root(v: u128, e: i32) -> (u128, i32) {
    let shift = v.leading_zeros() as i32;
    let (mut v, mut e) = (v << shift, e - shift);
    if e.rem_euclid(2) != 0 {
        v >>= 1;
        e += 1;
    }
    let step = |s: u128| {
        let (q, qe) = divide(v, s);
        // V / s = (v / s) 2^126 = q 2^(qe + 126), below 2^128.
        let sh = qe + 126;
        let quotient = if sh >= 0 { q << sh } else { q >> -sh };
        (s >> 1) + (quotient >> 1) + (s & quotient & 1)
    };
    let s0 = u128::from(((v >> 64) as u64).isqrt()) << 95;
    (step(step(s0)), e / 2 - 63)
}

/// The binary `f` encoding nearest to `p 2^e` (`p > 0`), when that
/// rounding holds for every value within `err` units of `p`: a normal,
/// finite result above the smallest normal binade. `None` otherwise.
pub(super) fn nearest(f: Format, p: u128, e: i32, err: u128) -> Option<u64> {
    if p == 0 {
        return None;
    }
    let lead = lead(p);
    let drop = lead - f.fraction() as i32;
    if drop < 8 {
        return None;
    }
    let drop = drop as u32;
    let mut mantissa = p >> drop;
    let rest = p & ((1u128 << drop) - 1);
    let half = 1u128 << (drop - 1);
    if rest.abs_diff(half) <= err {
        return None;
    }
    let mut exponent = e + lead;
    if rest > half {
        mantissa += 1;
        if mantissa >> (f.fraction() + 1) != 0 {
            mantissa >>= 1;
            exponent += 1;
        }
    }
    let biased = exponent + f.bias();
    if biased < 2 || biased > 2 * f.bias() {
        return None;
    }
    Some(((biased as u64) << f.fraction()) | (mantissa as u64 & f.fraction_mask()))
}

/// [`nearest`] for a signed fixed-point value `v` at scale 2^-`q`.
fn nearest_signed(f: Format, v: i128, q: i32, err: u128, window: u32) -> Option<u64> {
    let p = v.unsigned_abs();
    let bits = nearest(f, p, -q, err + (p >> window))?;
    Some(if v < 0 { bits | f.sign() } else { bits })
}

// ------------------------------------------------------------ logarithms

/// `ln x = k ln 2 + s` for a positive finite nonzero `x` of format `f`:
/// `(k, s)` with `s` in Q124, `|s| < 0.71`, within 2 units of the exact
/// value.
///
/// `x = m 2^k` with `m` in `[1, 2)`; `j` is `m`'s top eight fraction bits
/// and `r = R[j] / 1024` a 10-bit reciprocal of `m` (`r = 1` for `j = 0`,
/// `1/2` for `j = 255`), so `z = m r - 1` is exact, `|z| < 2^-8`, and `ln m
/// = -ln r + ln(1 + z)`. `ln(1 + z) = z sum_{i<=15} (-z)^i / (i + 1)`,
/// whose tail is below 2^-132.
fn ln_parts(f: Format, x: u64) -> (i32, i128) {
    let fraction = f.fraction();
    let (m, e) = f.normalized(f.magnitude(x));
    let k = e + fraction as i32;
    let j = ((m >> (fraction - 8)) & 255) as usize;
    // m r 2^(F + 10) - 2^(F + 10), exact: |.| < 2^(F + 2).
    let z = i128::from(m) * i128::from(LOG_RECIP[j]) - (1i128 << (fraction + 10));
    let z = z << (114 - fraction);
    let mut p = INV_INT_Q124[15];
    for c in INV_INT_Q124[..15].iter().rev() {
        p = c - mul124(z, p);
    }
    (k, LOG_RECIP_LN[j] + mul124(z, p))
}

/// `log`, `log2` or `log10` of the positive finite `x` (not 1, and for
/// `log2` not a power of two, whose results are exact), rounded to
/// nearest: the result's bits, inexact and normal.
pub(super) fn log_nearest(f: Format, fun: Function, x: u64, window: u32) -> Option<u64> {
    if matches!(f, Format::Binary32)
        && single_on()
        && let Some(bits) = single::log_nearest(fun, x, window)
    {
        return Some(bits);
    }
    if matches!(f, Format::Binary64)
        && double_on()
        && let Some(bits) = double::log_nearest(fun, x, double_window(window))
    {
        return Some(bits);
    }
    let (k, s) = ln_parts(f, x);
    // v = k ln 2 + s: Q124 while |k| <= 4 (|v| < 3.5, and log2's 5.1), else
    // Q116 (|v| < 746, log2's 1075).
    let (v, q, err) = if k.unsigned_abs() <= 4 {
        (i128::from(k) * LN2_Q124 + s, 124, 2 + u128::from(k.unsigned_abs()))
    } else {
        let k = i128::from(k);
        let v = k * (LN2_Q124 >> 8) + ((k * (LN2_Q124 & 255)) >> 8) + (s >> 8);
        (v, 116, 8)
    };
    let (v, err) = match fun {
        Function::Log2 => (mul_constant(v, INV_LN2_Q124), 2 * err + 4),
        Function::Log10 => (mul_constant(v, INV_LN10_Q124), err + 4),
        _ => (v, err),
    };
    nearest_signed(f, v, q, err, window)
}

/// `v c` for a Q124 constant `c` below 2, at `v`'s own scale.
fn mul_constant(v: i128, c: i128) -> i128 {
    mul124(v, c)
}

// ------------------------------------------------------------ powers

/// `2^e` for `e` in Q116 with `|e| < 2^11`, as `(p, n)`: `p` in Q116 in
/// `(0.70, 1.42)` and the value `p 2^n`. With `e`'s own error `err_e`
/// (units of 2^-116), `p` is within `err_e + 100` units (`p`'s relative
/// error is `ln 2 err_e` plus one unit, the reduction's `ln 2` rounding,
/// and `exp_q116`'s 2^-110).
fn exp2_q116(e: i128) -> (u128, i32) {
    let n = (e + (1 << 115)) >> 116;
    let u = e - (n << 116);
    let v = mul116(u, LN2_Q116);
    (exp_q116(v) as u128, n as i32)
}

/// `pow(a, y)` for the positive finite `a` (not 1) and finite nonzero `y`,
/// rounded to nearest: the magnitude's bits (the caller gives the sign),
/// inexact and normal. `|y| < 2^9` and `|y log2 a| < 2^10`; the caller has
/// already answered the exact cases.
///
/// `log2 a = k + g` with `g = s / ln 2` (Q124, within 5 units). `y = my
/// 2^ey`; `y k` is exact in Q116 and `y g` within `|y| 5 / 256 + 1` units
/// of Q116, at most 11.
pub(super) fn pow_nearest(f: Format, a: u64, y: u64, window: u32) -> Option<u64> {
    if matches!(f, Format::Binary32)
        && single_on()
        && let Some(bits) = single::pow_nearest(a, y, window)
    {
        return Some(bits);
    }
    if matches!(f, Format::Binary64)
        && double_on()
        && let Some(bits) = double::pow_nearest(a, y, double_window(window))
    {
        return Some(bits);
    }
    let fraction = f.fraction() as i32;
    let (my, ey) = f.normalized(f.magnitude(y));
    if fraction + ey >= 9 || ey < -116 {
        return None;
    }
    let (k, s) = ln_parts(f, a);
    let g = mul124(s, INV_LN2_Q124);
    let yk = i128::from(my) * i128::from(k);
    if yk != 0 && lead(yk.unsigned_abs()) + ey >= 10 {
        return None;
    }
    let yk = yk << (116 + ey);
    let (high, low) = wide(u128::from(my), g.unsigned_abs());
    let yg = shr256(high, low, (8 - ey) as u32) as i128;
    let mut e = yk + if g < 0 { -yg } else { yg };
    if f.negative(y) {
        e = -e;
    }
    let (p, n) = exp2_q116(e);
    nearest(f, p, n - 116, 128 + (p >> window))
}

/// `exp2(x)` for the finite `x` with `2^-54 <= |x| < 2^10`, not an
/// integer (those are exact), rounded to nearest: the bits, inexact and
/// normal. (From 2^10 on the result overflows or is subnormal, which this
/// path declines anyway; `|x|` near 2^11 would overflow `exp2_q116`'s
/// rounding addition.)
pub(super) fn exp2_nearest(f: Format, x: u64, window: u32) -> Option<u64> {
    if matches!(f, Format::Binary32)
        && single_on()
        && let Some(bits) = single::exp2_nearest(x, window)
    {
        return Some(bits);
    }
    if matches!(f, Format::Binary64)
        && double_on()
        && let Some(bits) = double::exp2_nearest(x, double_window(window))
    {
        return Some(bits);
    }
    let fraction = f.fraction() as i32;
    if f.magnitude(x) == 0 || f.magnitude(x) >= f.infinity() {
        return None;
    }
    let (m, e) = f.normalized(f.magnitude(x));
    if fraction + e < -54 || fraction + e >= 10 || 116 + e < 0 {
        return None;
    }
    let mut v = i128::from(m) << (116 + e);
    if v & ((1i128 << 116) - 1) == 0 {
        return None;
    }
    if f.negative(x) {
        v = -v;
    }
    let (p, n) = exp2_q116(v);
    nearest(f, p, n - 116, 100 + (p >> window))
}

// ------------------------------------------------------------ circular

/// The reduced argument of the finite binary64 value `b` (not tiny):
/// `(quadrant, r, err_r, negative)`, `r` in Q124 within `err_r` units, and
/// whether the result's sign flips (as [`circular_nearest`] applies it).
///
/// `|x| < 1/2` needs none (`r = x`, exact in Q124). Up to 2^24, `k =
/// round(x 2/pi)` and `r = x - k pi/2` with pi/2 in two parts (`HI` at
/// Q100, exact products; `LO` at Q164): `r` is within 2 units of Q124, `|r|
/// < 0.786`. Beyond, D129's exact reduction (`radians`), whose residual is
/// within 2^-118 relative: 64 units.
fn reduce(b: u64) -> Option<(u8, i128, u128, bool)> {
    let negative = b >> 63 != 0;
    let (m, e) = Format::Binary64.normalized(b & !(1 << 63));
    let exponent = e + 52;
    Some(if exponent < -1 {
        (0u8, i128::from(m) << (124 + e), 0u128, negative)
    } else if exponent < 24 {
        let x = i128::from(m) << (100 + e);
        let k = (((x >> 60) * TWO_OVER_PI_Q62) + (1 << 101)) >> 102;
        let r = ((x - k * HALF_PI_HI_Q100) << 24) - ((k * HALF_PI_LO_Q164) >> 40);
        ((k & 3) as u8, r, 2, negative)
    } else {
        let (quadrant, r) = super::reduction::radians(b).ok()?;
        (quadrant, r.to_scaled(124), 64, false)
    })
}

/// `sin`, `cos` or `tan` of the binary64 value `b` (finite, not tiny for
/// format `f`; a binary32 argument is converted exactly), rounded to
/// nearest in `f`: the bits, inexact and normal.
///
/// The reduction is [`reduce`]'s, shared with [`double`]'s first tier.
pub(super) fn circular_nearest(f: Format, fun: Function, b: u64, window: u32) -> Option<u64> {
    if matches!(f, Format::Binary32)
        && single_on()
        && let Some(bits) = single::circular_nearest(fun, b, window)
    {
        return Some(bits);
    }
    let (quadrant, r, err_r, negative) = reduce(b)?;
    if matches!(f, Format::Binary64)
        && double_on()
        && let Some(bits) = double::circular_nearest(fun, quadrant, r, err_r, negative, double_window(window))
    {
        return Some(bits);
    }
    let square = mul124(r, r);
    let sine = |w: i128| {
        let mut p = SIN_Q124[15];
        for c in SIN_Q124[..15].iter().rev() {
            p = c - mul124(w, p);
        }
        mul124(r, p)
    };
    let cosine = |w: i128| {
        let mut p = COS_Q124[16];
        for c in COS_Q124[..16].iter().rev() {
            p = c - mul124(w, p);
        }
        p
    };
    // Errors: s and c within err_r + 6 units.
    let err = err_r + 6;
    let flip = |v: i128, minus: bool| if minus != negative { -v } else { v };
    match fun {
        Function::Sin => {
            let v = if quadrant & 1 == 0 { sine(square) } else { cosine(square) };
            nearest_signed(f, flip(v, quadrant & 2 != 0), 124, err, window)
        }
        Function::Cos => {
            // cos is even: the sign of x does not matter.
            let v = if quadrant & 1 == 0 { cosine(square) } else { sine(square) };
            let minus = matches!(quadrant, 1 | 2);
            nearest_signed(f, if minus { -v } else { v }, 124, err, window)
        }
        _ => {
            let (s, c) = (sine(square), cosine(square));
            // tan = s / c (even quadrant) or -c / s (odd).
            let (n, d) = if quadrant & 1 == 0 { (s, c) } else { (c, s) };
            if n == 0 || d == 0 {
                return None;
            }
            let minus = (quadrant & 1 != 0) != ((n < 0) != (d < 0));
            let (n, d) = (n.unsigned_abs(), d.unsigned_abs());
            let (q, qe) = divide(n, d);
            let err_q = ((q >> lead(n)) + 1) * err + ((q >> lead(d)) + 1) * err + 32;
            let bits = nearest(f, q, qe, err_q + (q >> window))?;
            Some(if minus != negative { bits | f.sign() } else { bits })
        }
    }
}

// ------------------------------------------------------------ arctangents

/// `t A(t^2)` with `A(w) = sum_{n<=8} (-w)^n / (2n + 1)`, for `|t| <=
/// 2^-7` in Q124 and `w = t^2 <= 2^-14` (tail below 2^-136): within 2
/// units of `atan(t)` plus `t`'s own error.
fn atan_small(t: i128, w: i128) -> i128 {
    let mut p = INV_ODD_Q124[8];
    for c in INV_ODD_Q124[..8].iter().rev() {
        p = c - mul124(w, p);
    }
    mul124(t, p)
}

/// A positive value `m 2^e` given as its mantissa and exponent.
#[derive(Clone, Copy)]
struct Real {
    m: u128,
    e: i32,
}

impl Real {
    fn of(f: Format, bits: u64) -> Self {
        let (m, e) = f.normalized(f.magnitude(bits));
        Self { m: u128::from(m), e }
    }

    /// `floor(log2)` of the value.
    fn log2(self) -> i32 {
        lead(self.m) + self.e
    }
}

/// `atan2(y, x)` for finite nonzero `|y|` and `|x|` given as [`Real`]s and
/// the sign of `x`, as an angle in `[0, pi]`: `Ok((p, e, err))` for `p 2^e`
/// within `err` units of `p`. `None` when the ratio is below 2^-60.
fn angle(y: Real, x: Real, x_negative: bool) -> Option<(u128, i32, u128)> {
    // t = min / max <= 1.
    let swap =
        y.log2() > x.log2() || (y.log2() == x.log2() && (y.m << y.m.leading_zeros()) > (x.m << x.m.leading_zeros()));
    let (a, b) = if swap { (x, y) } else { (y, x) };
    if a.log2() - b.log2() < -60 {
        return None;
    }
    let (tq, te) = divide(a.m, b.m);
    let te = te + a.e - b.e;
    // t = tq 2^te with tq in [2^125, 2^127), within 32 units; t <= 1.
    // t in Q124 is tq >> shift; t <= 1 and tq >= 2^125 give shift >= 1.
    let shift = -te - 124;
    if shift < 1 {
        return None;
    }
    let (value, scale, err) = if shift >= 10 {
        // t < 2^-7: atan t = t A(t^2), relative to tq.
        let t = (tq >> shift) as i128;
        let w = mul124(t, t);
        let mut p = INV_ODD_Q124[8];
        for c in INV_ODD_Q124[..8].iter().rev() {
            p = c - mul124(w, p);
        }
        let value = mul_shr(tq, p as u128, 124);
        if !swap && !x_negative {
            return Some((value, te, 40));
        }
        // Otherwise to Q124 for the subtraction below.
        let s = -te - 124;
        ((value >> s) as i128, 124, 2u128)
    } else {
        let t = (tq >> shift) as i128;
        let err_t = (32 >> shift) + 1;
        // j = round(64 t), c = j / 64, atan t = atan c + atan(d), d = (t - c)
        // / (1 + t c), |d| <= 2^-7.
        let j = (t + (1 << 117)) >> 118;
        let numerator = t - (j << 118);
        let denominator = (1i128 << 124) + (t >> 6) * j + (((t & 63) * j) >> 6);
        let d = if numerator == 0 {
            0
        } else {
            let (dq, de) = divide(numerator.unsigned_abs(), denominator as u128);
            let s = -de - 124;
            let d = (dq >> s) as i128;
            if numerator < 0 { -d } else { d }
        };
        let w = mul124(d, d);
        (ATAN_TABLE[j as usize] + atan_small(d, w), 124, err_t + 8)
    };
    let mut v = value;
    let mut err = err;
    if swap {
        v = HALF_PI_Q124 - v;
        err += 1;
    }
    if x_negative {
        v = PI_Q124 - v;
        err += 1;
    }
    Some((v as u128, -scale, err))
}

/// `atan2(y, x)` (first argument `y`) for finite nonzero `y` and `x` whose
/// ratio is not below 2^-60 when `x` is positive (D140's tiny-ratio rule
/// stays with the existing path): the bits, inexact and normal.
pub(super) fn atan2_nearest(f: Format, y: u64, x: u64, window: u32) -> Option<u64> {
    if matches!(f, Format::Binary32)
        && single_on()
        && let Some(bits) = single::atan2_nearest(y, x, window)
    {
        return Some(bits);
    }
    if matches!(f, Format::Binary64)
        && double_on()
        && let Some(bits) = double::atan2_nearest(y, x, double_window(window))
    {
        return Some(bits);
    }
    let (p, e, err) = angle(Real::of(f, y), Real::of(f, x), f.negative(x))?;
    let bits = nearest(f, p, e, err + (p >> window))?;
    Some(if f.negative(y) { bits | f.sign() } else { bits })
}

/// `atan(x)` for the finite nonzero `x` beyond the tiny range: the bits,
/// inexact and normal.
pub(super) fn atan_nearest(f: Format, x: u64, window: u32) -> Option<u64> {
    if matches!(f, Format::Binary32)
        && single_on()
        && let Some(bits) = single::atan_nearest(x, window)
    {
        return Some(bits);
    }
    if matches!(f, Format::Binary64)
        && double_on()
        && let Some(bits) = double::atan_nearest(x, double_window(window))
    {
        return Some(bits);
    }
    let one = Real { m: 1, e: 0 };
    let (p, e, err) = angle(Real::of(f, x), one, false)?;
    let bits = nearest(f, p, e, err + (p >> window))?;
    Some(if f.negative(x) { bits | f.sign() } else { bits })
}

/// `asin(x)` or `acos(x)` for finite `0 < |x| < 1` beyond the tiny range:
/// `asin x = atan2(x, sqrt(1 - x^2))`, `acos x = atan2(sqrt(1 - x^2), x)`,
/// as the existing path computes them. `1 - x^2 = (1 - |x|)(1 + |x|)` is
/// exact in 256 bits; its root is within 2^-120 relative.
pub(super) fn inverse_sine_nearest(f: Format, fun: Function, x: u64, window: u32) -> Option<u64> {
    if matches!(f, Format::Binary32)
        && single_on()
        && let Some(bits) = single::inverse_sine_nearest(fun, x, window)
    {
        return Some(bits);
    }
    if matches!(f, Format::Binary64)
        && double_on()
        && let Some(bits) = double::inverse_sine_nearest(fun, x, double_window(window))
    {
        return Some(bits);
    }
    let a = Real::of(f, x);
    // |x| = m 2^e < 1 with m < 2^53: in units of 2^-L, L = -e, 1 - |x| and
    // 1 + |x| are integers below 2^(L+1).
    let l = -a.e;
    if l > 126 || l <= 0 {
        return None;
    }
    let one = 1u128 << l;
    let (high, low) = wide(one - a.m, one + a.m);
    if high == 0 && low == 0 {
        return None;
    }
    // (1 - x^2) 2^(2L) = high 2^128 + low: keep the top 128 bits.
    let (v, ve) = if high == 0 {
        (low, -2 * l)
    } else {
        let s = 128 - high.leading_zeros();
        (shr256(high, low, s), s as i32 - 2 * l)
    };
    let (root, re) = square_root(v, ve);
    let root = Real { m: root, e: re };
    let (p, e, err) = if fun == Function::Asin {
        let (p, e, err) = angle(a, root, false)?;
        (p, e, err + 64)
    } else {
        let (p, e, err) = angle(root, a, f.negative(x))?;
        (p, e, err + 64)
    };
    let bits = nearest(f, p, e, err + (p >> window))?;
    Some(if fun == Function::Asin && f.negative(x) { bits | f.sign() } else { bits })
}
