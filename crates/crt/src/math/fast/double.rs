//! The binary64 first tier (after D829): `log`, `log2`, `log10`, `pow`,
//! `exp`, `exp2`, `sin`, `cos`, `tan`, `atan`, `atan2`, `asin` and `acos`
//! with their small parts in 64-bit integers (one hardware multiply per
//! step) and their large, exactly known parts (tables, `k ln 2`, the reduced
//! trigonometric argument, the arctangent's exact numerator and denominator)
//! kept at the parent's 128-bit scales. Each value carries a proven bound on
//! its absolute error, stated with the function, in units of the value it
//! bounds; it comes to between 2^-61 and 2^-67 of the value. A 53-bit result
//! is decided when the value is farther than that bound, plus the parent's
//! 2^-[`super::WINDOW`] margin, from a rounding boundary: all but about one
//! value in 2^8 to 2^14. Those, and every argument outside a path's range,
//! go on to the parent's Q124 paths and then the existing correctly rounded
//! ones. Only round-to-nearest-even reaches this module.
//!
//! Notation: a "QN" value is an integer in units of 2^-N; `U` is 2^-63, the
//! unit of a Q63 value. Polynomial coefficients are the parent's Q124
//! constants rounded again (within 0.51 units of their own scale). The ranges
//! are the parent's or narrower, so an answer here is one the parent's path
//! would give: the same bits, and the callers add the same flags.

use super::super::fast_constants::{
    ATAN_TABLE, COS_Q124, EXP2_Q124, HALF_PI_Q124, INV_INT_Q124, INV_LN2_Q124, INV_LN10_Q124, INV_ODD_Q124, LN2_Q116,
    LN2_Q124, LOG_RECIP, LOG_RECIP_LN, PI_Q124, RSQRT_SEED, SIN_Q124,
};
use super::super::{Format, Function};
use super::{divide, lead, mul_constant, mul124, nearest, nearest_signed, shr256, wide};

const F: Format = Format::Binary64;

/// The Q124 value `v` rounded to nearest at Q`s` (`s <= 123`), below 2^64.
const fn unsigned_at(v: i128, s: u32) -> u64 {
    ((v + (1 << (123 - s))) >> (124 - s)) as u64
}

/// `t[first..first + N]` at Q`s`.
const fn unsigned<const N: usize>(t: &[i128], first: usize, s: u32) -> [u64; N] {
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        out[i] = unsigned_at(t[first + i], s);
        i += 1;
    }
    out
}

/// `t[first..first + N]` at Q63, each below 2^63.
const fn signed63<const N: usize>(t: &[i128], first: usize) -> [i64; N] {
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        out[i] = unsigned_at(t[first + i], 63) as i64;
        i += 1;
    }
    out
}

/// `1 / (i + 2)!`, Q63, i = 0..=5, from the sine and cosine coefficients.
const fn exp_coefficients() -> [i64; 6] {
    let mut out = [0; 6];
    let mut i = 0;
    while i < 6 {
        // (i + 2)! is COS_Q124's (2n)! for even i, SIN_Q124's (2n + 1)! for odd.
        let v = if i % 2 == 0 { COS_Q124[i / 2 + 1] } else { SIN_Q124[i.div_ceil(2)] };
        out[i] = unsigned_at(v, 63) as i64;
        i += 1;
    }
    out
}

/// ln 2, Q64 (relative error below 2^-65).
const LN2_Q64: u64 = unsigned_at(LN2_Q124, 64);
/// 64 / ln 2, Q32 (`exp`'s reduction integer only).
const SIXTY_FOUR_OVER_LN2_Q32: i128 = (INV_LN2_Q124 + (1 << 85)) >> 86;
/// `1 / (i + 2)`, Q63, i = 0..=7: `ln(1 + z) = z - z^2 sum (-z)^i / (i + 2)`.
const LOG_S: [i64; 8] = signed63(&INV_INT_Q124, 1);
/// `1 / (i + 2)!`, Q63, i = 0..=5: `e^r = 1 + r + r^2 sum r^i / (i + 2)!`.
const EXP_P: [i64; 6] = exp_coefficients();
/// `1 / (2i + 3)!`, Q66, i = 0..=8: `sin r = r - r w sum (-w)^i / (2i + 3)!`.
const SIN_P: [u64; 9] = unsigned(&SIN_Q124, 1, 66);
/// `1 / (2i + 4)!`, Q68, i = 0..=8: `cos r = 1 - w / 2 + w^2 sum (-w)^i / (2i + 4)!`.
const COS_P: [u64; 9] = unsigned(&COS_Q124, 2, 68);
/// `1 / (2i + 3)`, Q65, i = 0..=3: `atan t = t - t w sum (-w)^i / (2i + 3)`.
const ATAN_P: [u64; 4] = unsigned(&INV_ODD_Q124, 1, 65);

/// The Q63 product, rounded toward minus infinity (within one unit).
#[inline]
fn m63(a: i64, b: i64) -> i64 {
    ((i128::from(a) * i128::from(b)) >> 63) as i64
}

/// `floor(a b / 2^s)` for unsigned `a`, `b`; the caller bounds it below 2^64.
#[inline]
fn mul_shr64(a: u64, b: u64, s: u32) -> u64 {
    ((u128::from(a) * u128::from(b)) >> s) as u64
}

/// `sum_i (-w)^i c_i` by Horner's rule, `w` at Q`ws`, the sum at `c`'s scale,
/// for a series whose terms fall fast enough that every partial sum lies in
/// `(0, c_i]` (no step underflows). Each step adds at most one unit (the
/// subtracted product is truncated) and the coefficient's 0.51; an earlier
/// step's error is multiplied by `w`.
#[inline]
fn alternating(c: &[u64], w: u64, ws: u32) -> u64 {
    let mut p = c[c.len() - 1];
    for &ci in c[..c.len() - 1].iter().rev() {
        p = ci - mul_shr64(w, p, ws);
    }
    p
}

// ------------------------------------------------------------ logarithms

/// `ln x = k ln 2 + s` for the positive finite nonzero binary64 `x`:
/// `(k, s, err)` with `s` in Q124, `|s| < 0.71`, within `err` units.
///
/// As the parent's `ln_parts`: `x = m 2^k`, `r = R[j] / 1024` from `m`'s top
/// eight fraction bits, `z = m r - 1 = Z 2^-62` exactly (`|Z| <= 2^54`, so
/// `|z| <= 2^-8`), `ln m = -ln r + ln(1 + z)`. Then `ln(1 + z) = z - z (z
/// S(z))` with `S(z) = sum_{i<=7} (-z)^i / (i + 2)` in Q63:
/// - `S`: seven Horner steps of 1.51 U each (coefficient and truncation),
///   multiplied by `|z| <= 2^-8` from step to step: 1.52 U; the series' tail
///   below `2^-64 / 10`: 0.05 U. Within 1.57 U.
/// - `u = z S` in Q63: one truncation plus `|z|` 1.57 U, within 1.007 U.
/// - `z u` is exact at 2^-125 (`|Z| < 2^55`, `|u| < 2^55`); `ln(1 + z)` in
///   Q124 is `Z 2^62 - (Z u) / 2`, within `|z|` 1.007 U plus one unit:
///   `0.5035 |Z| + 1` units.
/// - The table's `-ln r`: half a unit.
///
/// `err = |Z| / 2 + |Z| / 256 + 3` covers these: 2^-63 of `ln(1 + z)` next
/// to 1 (`k = 0` with `j = 0`, or `k = -1` with `j = 255`, where the table
/// and `k ln 2` cancel exactly), and below 2^-62 of `ln x` elsewhere (`|ln
/// x| >= 2^-9`).
pub(super) fn ln_parts(x: u64) -> (i32, i128, u128) {
    let (m, e) = F.normalized(F.magnitude(x));
    let j = ((m >> 44) & 255) as usize;
    // m 2^-52 R / 1024 = m R 2^-62, with m R < 2^63.
    let z = (m * u64::from(LOG_RECIP[j])) as i64 - (1 << 62);
    let z63 = z << 1;
    let t = -z63;
    let mut p = LOG_S[7];
    for &c in LOG_S[..7].iter().rev() {
        p = c + m63(t, p);
    }
    let u = m63(z63, p);
    let l = (i128::from(z) << 62) - ((i128::from(z) * i128::from(u)) >> 1);
    let za = u128::from(z.unsigned_abs());
    (e + 52, LOG_RECIP_LN[j] + l, (za >> 1) + (za >> 8) + 3)
}

/// `log`, `log2` or `log10` (as the parent's `log_nearest`): `v = k ln 2 +
/// s` in Q124 while `|k| <= 4` (`|v| < 3.5`; `ln 2`'s rounding costs `|k| /
/// 2` units), else in Q116 (`k ln 2` exact in Q124 before its shift: two
/// truncations, `ln 2`'s rounding below 2.1 units, `s`'s error over 256).
/// `log2` and `log10` multiply by a Q124 constant: `1.4427 err` or `0.4343
/// err`, plus the truncation and the constant's own rounding (below 1.75
/// units).
pub(super) fn log_nearest(fun: Function, x: u64, window: u32) -> Option<u64> {
    let (k, s, err_s) = ln_parts(x);
    let (v, q, err) = if k.unsigned_abs() <= 4 {
        (i128::from(k) * LN2_Q124 + s, 124, err_s + u128::from(k.unsigned_abs()))
    } else {
        let k = i128::from(k);
        (k * (LN2_Q124 >> 8) + ((k * (LN2_Q124 & 255)) >> 8) + (s >> 8), 116, (err_s >> 8) + 6)
    };
    let (v, err) = match fun {
        Function::Log2 => (mul_constant(v, INV_LN2_Q124), err + (err >> 1) + 4),
        Function::Log10 => (mul_constant(v, INV_LN10_Q124), err + 4),
        _ => (v, err),
    };
    nearest_signed(F, v, q, err, window)
}

// ------------------------------------------------------------ powers

/// The error bound of [`exp_core`], in units of its Q124 result.
pub(super) const ERR_CORE: u128 = 1 << 57;

/// `2^(j/64) e^r` in Q124 for `r = r134 2^-134`, `|r| < 0.00542`, given
/// within 2^-70 of the exact reduced argument: within [`ERR_CORE`] units
/// (2^-67 of the value, which is above 0.994).
///
/// `e^r - 1 = r + r^2 P(r)`, `P(r) = sum_{i<=5} r^i / (i + 2)!`, in Q63
/// with `r63` (`r` truncated, within 1 U): five Horner steps of 1.51 U and
/// the tail `r^6 / 8!` (5.8 U) make `P` within 7.4 U; `r P` within 1.04 U;
/// `r^2 P` is the exact product of `r63` and `r P` at 2^-126, within
/// `|r|` 1.04 U plus one unit of Q124; `r63` for `r` in it moves `r^2 P` by
/// `|e^r - 1|` U at most. So `q = e^r - 1` is within 0.0111 U plus two
/// units. `2^(j/64) q` takes the table's top 64 bits (`q` 1 U at most) and
/// two exact products, each truncated. With the table's half unit and the
/// argument's 2^-70 (doubled by the factor below 2.02), `|p - 2^(j/64)
/// e^r|` is below `0.0434 U + 7` units, about 2^56.5.
pub(super) fn exp_core(j: usize, r134: i128) -> u128 {
    let r = (r134 >> 71) as i64;
    let mut p = EXP_P[5];
    for &c in EXP_P[..5].iter().rev() {
        p = c + m63(r, p);
    }
    let rp = m63(r, p);
    let q = (r134 >> 10) + ((i128::from(r) * i128::from(rp)) >> 2);
    let t = EXP2_Q124[j];
    let th = t >> 61;
    let tq = ((th * (q >> 61)) >> 2) + ((th * (q & ((1 << 61) - 1))) >> 63);
    (t + tq) as u128
}

/// `2^e` for `e` in Q116 with `|e| < 2^11`, as `(p, n)`: `p` in Q124 within
/// [`ERR_CORE`] units of `2^(e - n)` (plus `e`'s own error, which the caller
/// adds). `k = round(64 e)`, `n = floor(k / 64)`, `j = k mod 64`, `d = e - k
/// / 64` (`|d| <= 2^-7`) and `r = d ln 2`: `d` truncated to Q70 (2^-70 of
/// `ln 2`) times `ln 2` in Q64 (`|d|` 2^-65): within 2^-70.
pub(super) fn exp2_parts(e: i128) -> (u128, i32) {
    let k = (e + (1 << 109)) >> 110;
    let d = e - (k << 110);
    // d in [-2^109, 2^109): d >> 46 fits an i64.
    let r134 = i128::from((d >> 46) as i64) * i128::from(LN2_Q64);
    (exp_core((k & 63) as usize, r134), (k >> 6) as i32)
}

/// `pow(a, y)` (as the parent's `pow_nearest`): the magnitude's bits for the
/// positive finite `a` (not 1) and finite nonzero `y`, `|y| < 2^9`, `|y log2
/// a| < 2^10`, the exact cases already answered.
///
/// `log2 a = k + g` with `g = s / ln 2` in Q124 within `err_g = 1.4427
/// err_s + 1.36` units (below 2^-70.4 absolute); `y k` is exact in Q116 and
/// `y g` within `|y| err_g / 256 + 1` units of Q116. An error `err_e` in
/// the exponent moves `2^e` by `ln 2 err_e 2^-116` of itself: at most
/// `(p / 2^116 + 1) err_e` units of `p`. The total is below 2^-61.4 of the
/// value for `|y|` up to 2^9 and 2^-66 for `|y| < 4`.
pub(super) fn pow_nearest(a: u64, y: u64, window: u32) -> Option<u64> {
    let (my, ey) = F.normalized(F.magnitude(y));
    if 52 + ey >= 9 || ey < -116 {
        return None;
    }
    let (k, s, err_s) = ln_parts(a);
    let g = mul124(s, INV_LN2_Q124);
    let err_g = err_s + (err_s >> 1) + 4;
    let yk = i128::from(my) * i128::from(k);
    if yk != 0 && lead(yk.unsigned_abs()) + ey >= 10 {
        return None;
    }
    let yk = yk << (116 + ey);
    let (high, low) = wide(u128::from(my), g.unsigned_abs());
    let yg = shr256(high, low, (8 - ey) as u32) as i128;
    let mut e = yk + if g < 0 { -yg } else { yg };
    if F.negative(y) {
        e = -e;
    }
    let err_e = ((u128::from(my) * err_g) >> (8 - ey)) + 2;
    let (p, n) = exp2_parts(e);
    nearest(F, p, n - 124, ERR_CORE + ((p >> 116) + 1) * err_e + (p >> window))
}

/// `exp(x)` to nearest for `2^-54 <= |x| <= 708` (D827's range; the result
/// is normal and finite): the bits, inexact. `k = round(64 x / ln 2)` from a
/// Q36 `x` and a Q32 `64 / ln 2` (within `1/2 + 2^-23`, so `|r| < 0.00542`);
/// `r = x - (k / 64) ln 2` in Q116 with `ln 2` rounded there (within
/// 2^-106); then [`exp_core`].
pub(in super::super) fn exp_nearest(x: u64, window: u32) -> Option<u64> {
    let magnitude = F.magnitude(x);
    let biased = (magnitude >> 52) as i32;
    if biased == 0 {
        return None;
    }
    // x = m 2^e with m in [2^52, 2^53): 2^-54 <= |x| < 2^10.
    let e = biased - 1075;
    if !(-106..=-43).contains(&e) {
        return None;
    }
    let m = i128::from((magnitude & F.fraction_mask()) | (1 << 52));
    let mut xq = m << (116 + e);
    if xq > 708 << 116 {
        return None;
    }
    if F.negative(x) {
        xq = -xq;
    }
    let k = ((xq >> 80) * SIXTY_FOUR_OVER_LN2_Q32 + (1 << 67)) >> 68;
    let (n, j) = (k >> 6, k & 63);
    let r = xq - n * LN2_Q116 - ((j * LN2_Q116) >> 6);
    let p = exp_core(j as usize, r << 18);
    nearest(F, p, n as i32 - 124, ERR_CORE + (p >> window))
}

/// `exp2(x)` (as the parent's `exp2_nearest`) for `2^-54 <= |x| < 2^10`,
/// not an integer: `x` is exact in Q116, so [`exp2_parts`]' bound is the
/// whole error. (From 2^10 on the result overflows or is subnormal.)
pub(super) fn exp2_nearest(x: u64, window: u32) -> Option<u64> {
    let magnitude = F.magnitude(x);
    if magnitude == 0 || magnitude >= F.infinity() {
        return None;
    }
    let (m, e) = F.normalized(magnitude);
    if 52 + e < -54 || 52 + e >= 10 || 116 + e < 0 {
        return None;
    }
    let mut v = i128::from(m) << (116 + e);
    if v & ((1i128 << 116) - 1) == 0 {
        return None;
    }
    if F.negative(x) {
        v = -v;
    }
    let (p, n) = exp2_parts(v);
    nearest(F, p, n - 124, ERR_CORE + (p >> window))
}

// ------------------------------------------------------------ circular

/// `sin`, `cos` or `tan` of the parent's reduced argument: `r` in Q124
/// (`|r| < 0.786`) within `err_r` units, `quadrant`, and the sign to apply
/// (as the parent's `circular_nearest`).
///
/// `w = r^2`: `r^2` in Q124 from `r`'s top 64 bits and the rest (two exact
/// products, truncated: within 3 units), then Q64 (within 1.01 units).
/// - `sin r = r - r w S(w)`, `S` with nine coefficients in Q66: eight
///   Horner steps of 1.51 units of Q66 multiplied by `w <= 0.618` (3.95
///   units), `w`'s error (0.04) and the tail (`w^9 / 21!`, 0.02): within
///   4.05 units; `w S` within 4.17 units of Q66; `r w S` with `r`'s top
///   64 bits (`w S <= r^2 / 6` of 2^-64 more) and one truncation. Within
///   `|r| 4.7 2^-66 + 2` units of Q124 (2^-63.3 of the value), plus
///   `err_r`.
/// - `cos r = 1 - r^2 / 2 + w^2 C(w)`, `C` with nine coefficients in Q68:
///   `r^2 / 2` within 2.5 units of Q124; `C` within 3.98 units of Q68
///   (same steps, tail `w^9 / 22!`); `w^2` within 2.25 units of Q64; the
///   product within 4.02 units of Q68. Within `2^58 + 2^55 + 3` units
///   (2^-65.3 of the value), plus `err_r`.
/// - `tan` divides with the parent's `divide` and its bound.
pub(super) fn circular_nearest(
    fun: Function,
    quadrant: u8,
    r: i128,
    err_r: u128,
    negative: bool,
    window: u32,
) -> Option<u64> {
    let ra = r.unsigned_abs();
    let rh = (ra >> 60) as u64;
    let rl = (ra & ((1 << 60) - 1)) as u64;
    let square = ((u128::from(rh) * u128::from(rh)) >> 4) + ((u128::from(rh) * u128::from(rl)) >> 63);
    let w = (square >> 60) as u64;
    let sine = || {
        let ws = mul_shr64(w, alternating(&SIN_P, w, 64), 64);
        let s = ra as i128 - ((u128::from(rh) * u128::from(ws)) >> 6) as i128;
        (if r < 0 { -s } else { s }, err_r + (ra >> 64) + (ra >> 65) + 3)
    };
    let cosine = || {
        let w2 = mul_shr64(w, w, 64);
        let c =
            (1i128 << 124) - (square >> 1) as i128 + (i128::from(mul_shr64(w2, alternating(&COS_P, w, 64), 64)) << 56);
        (c, err_r + (1 << 58) + (1 << 55) + 3)
    };
    let flip = |v: i128, minus: bool| if minus != negative { -v } else { v };
    match fun {
        Function::Sin => {
            let (v, err) = if quadrant & 1 == 0 { sine() } else { cosine() };
            nearest_signed(F, flip(v, quadrant & 2 != 0), 124, err, window)
        }
        Function::Cos => {
            let (v, err) = if quadrant & 1 == 0 { cosine() } else { sine() };
            let minus = matches!(quadrant, 1 | 2);
            nearest_signed(F, if minus { -v } else { v }, 124, err, window)
        }
        _ => {
            let (s, c) = (sine(), cosine());
            let ((n, err_n), (d, err_d)) = if quadrant & 1 == 0 { (s, c) } else { (c, s) };
            if n == 0 || d == 0 {
                return None;
            }
            let minus = (quadrant & 1 != 0) != ((n < 0) != (d < 0));
            let (n, d) = (n.unsigned_abs(), d.unsigned_abs());
            let (q, qe) = divide(n, d);
            let err_q = ((q >> lead(n)) + 1) * err_n + ((q >> lead(d)) + 1) * err_d + 32;
            let bits = nearest(F, q, qe, err_q + (q >> window))?;
            Some(if minus != negative { bits | F.sign() } else { bits })
        }
    }
}

// ------------------------------------------------------------ arctangents

/// A positive value `m 2^e` with `m` in `[2^63, 2^64)`.
#[derive(Clone, Copy)]
pub(super) struct Real {
    pub(super) m: u64,
    pub(super) e: i32,
}

impl Real {
    fn of(bits: u64) -> Self {
        let (m, e) = F.normalized(F.magnitude(bits));
        Self { m: m << 11, e: e - 11 }
    }
}

/// `n / d` for nonzero `n`, `d` as `(q, e)`: `q` in `[2^63, 2^64)` within 3
/// units of `(n / d) 2^-e`. One 128 by 64-bit division of `n`'s normalized
/// bits by `d`'s top 64 (`d`'s truncation: 2^-63 of the quotient, below 2
/// units; the division's: one).
pub(super) fn quotient(n: u128, d: u128) -> (u64, i32) {
    let ld = d.leading_zeros() as i32;
    let d64 = ((d << ld) >> 64) as u64;
    let mut ln = n.leading_zeros() as i32;
    let mut nn = n << ln;
    if (nn >> 64) as u64 >= d64 {
        nn >>= 1;
        ln -= 1;
    }
    ((nn / u128::from(d64)) as u64, ld - ln - 64)
}

/// `(q 2^e)^2` in Q77 for `q 2^e < 2^-7 (1 + 2^-21)` (below 2^64).
fn square77(q: u64, e: i32) -> u64 {
    let s = -(2 * e + 77);
    if s >= 128 { 0 } else { ((u128::from(q) * u128::from(q)) >> s) as u64 }
}

/// `atan(q 2^e)` for `q` in `[2^63, 2^64)`, `q 2^e < 2^-7 (1 + 2^-21)`, as
/// `v 2^e`: `t - t w A(w)`, `A = sum_{i<=3} (-w)^i / (2i + 3)` in Q65
/// (`w = t^2 <= 2^-14`: tail below 2^-59.4, 46.5 units, times `w`), `w A`
/// within 1.003 units of Q65 and `t w A` within half a unit of `q` before
/// its truncation: `v` within 1.6 units of `atan(q 2^e) 2^-e`.
fn atan_small(q: u64, e: i32) -> u64 {
    let w = square77(q, e);
    let wa = mul_shr64(w, alternating(&ATAN_P, w, 77), 77);
    q - mul_shr64(q, wa, 65)
}

/// `atan2(y, x)` for positive `y`, `x` (each within `err_in` units of 2^-64
/// of itself, in total) and the sign of `x`, as an angle in `[0, pi]`:
/// `Some((p, e, err))` for `p 2^e` within `err` units of `p`. `None` for a
/// ratio below 2^-60 (as the parent).
///
/// `t = a / b <= 1` (swapped as the parent). An input error moves the angle
/// by `err_in 2^-64 t / (1 + t^2) <= err_in 2^-64 atan t`.
/// - `t < 2^-7`: `t` from [`quotient`] (3 units), then [`atan_small`]
///   (1.6 units): within `err_in + 5` units of `t`'s scale.
/// - Else `j = round(64 t)` from the top 32 bits of both (`|t - j/64| <=
///   1/128 + 2^-30`) and `d = (t - j/64) / (1 + t j/64) = (64 a - j b) /
///   (64 b + j a)`, numerator and denominator exact in 128 bits, `|d| <=
///   2^-7 (1 + 2^-22)`: `d` from [`quotient`] and `atan d` from
///   [`atan_small`], within 4.6 units of its 64-bit scale (2^-60.8 of
///   itself), then Q124 (one truncation); `atan(j/64)` from the table, half
///   a unit. Within `|atan d| 2^-60 + 3` units of Q124, plus the input
///   term.
fn angle(y: Real, x: Real, x_negative: bool, err_in: u128) -> Option<(u128, i32, u128)> {
    let swap = (y.e, y.m) > (x.e, x.m);
    let (a, b) = if swap { (x, y) } else { (y, x) };
    if a.e - b.e < -60 {
        return None;
    }
    let g = (b.e - a.e) as u32;
    let (value, err) = if g >= 8 {
        let (q, qe) = quotient(u128::from(a.m), u128::from(b.m));
        let te = qe + a.e - b.e;
        let v = atan_small(q, te);
        let err = err_in + 5;
        if !swap && !x_negative {
            return Some((u128::from(v), te, err));
        }
        // To Q124 for the subtraction below: te >= -124, and te <= -71.
        let s = (124 + te) as u32;
        (i128::from(v) << s, err << s)
    } else {
        let (am, bs) = (u128::from(a.m), u128::from(b.m) << g);
        let b32 = (bs >> 32) as u64;
        let j = ((a.m >> 32) * 128 + b32) / (2 * b32);
        let numerator = (am << 6) as i128 - i128::from(j) * bs as i128;
        let denominator = (bs << 6) + u128::from(j) * am;
        let (d, err_d) = if numerator == 0 {
            (0, 0)
        } else {
            let (q, qe) = quotient(numerator.unsigned_abs(), denominator);
            let v = u128::from(atan_small(q, qe));
            // qe <= -70: s <= 54; s >= -18 (|d| >= 2^-78).
            let s = 124 + qe;
            let d = (if s >= 0 { v << s } else { v >> -s }) as i128;
            (if numerator < 0 { -d } else { d }, (d.unsigned_abs() >> 60) + 2)
        };
        let v = ATAN_TABLE[j as usize] + d;
        (v, err_d + 1 + ((v as u128 >> 64) + 1) * err_in)
    };
    let (mut v, mut err) = (value, err);
    if swap {
        v = HALF_PI_Q124 - v;
        err += 1;
    }
    if x_negative {
        v = PI_Q124 - v;
        err += 1;
    }
    Some((v as u128, -124, err))
}

/// `atan2(y, x)` (as the parent's `atan2_nearest`).
pub(super) fn atan2_nearest(y: u64, x: u64, window: u32) -> Option<u64> {
    let (p, e, err) = angle(Real::of(y), Real::of(x), F.negative(x), 0)?;
    let bits = nearest(F, p, e, err + (p >> window))?;
    Some(if F.negative(y) { bits | F.sign() } else { bits })
}

/// `atan(x)` (as the parent's `atan_nearest`).
pub(super) fn atan_nearest(x: u64, window: u32) -> Option<u64> {
    let (p, e, err) = angle(Real::of(x), Real { m: 1 << 63, e: -63 }, false, 0)?;
    let bits = nearest(F, p, e, err + (p >> window))?;
    Some(if F.negative(x) { bits | F.sign() } else { bits })
}

/// `sqrt(v 2^ve)` for nonzero `v`, within `2.25 2^-64` of itself.
///
/// `v` is shifted to `[2^126, 2^128)` (an even exponent): `V` in `[1/4, 1)`.
/// A Q15 seed of `1 / sqrt(V)` from `V`'s top nine bits (within 2^-9 +
/// 2^-12) and two Newton steps `y += y (1 - V y^2) / 2` in Q61 (each
/// squares the relative error times 1.5, then adds about 2^-60 of
/// truncation: below 2^-33.8). `s = V y` in Q63; the residual `V - s^2` is
/// exact in Q126, and `s + (V - s^2) y / 2` leaves `1.5 a^2 + a b` of the
/// root for `s`'s and `y`'s errors `a`, `b` (below 2^-66 with the
/// truncations). The root's top 64 bits lose under 2^-63 more.
pub(super) fn root(v: u128, ve: i32) -> Real {
    let mut sh = v.leading_zeros() as i32;
    if (ve - sh) & 1 != 0 {
        sh -= 1;
    }
    let (vn, e2) = if sh >= 0 { (v << sh, ve - sh) } else { (v >> 1, ve + 1) };
    let v64 = (vn >> 64) as u64;
    let mut y = u64::from(RSQRT_SEED[(vn >> 119) as usize - 128]) << 46;
    for _ in 0..2 {
        let y2 = mul_shr64(y, y, 61);
        let h = (1i64 << 61) - mul_shr64(v64, y2, 64) as i64;
        y = (i128::from(y) + ((i128::from(y) * i128::from(h)) >> 62)) as u64;
    }
    let s = mul_shr64(v64, y, 62);
    let residual = (vn >> 2) as i128 - (u128::from(s) * u128::from(s)) as i128;
    let root = ((i128::from(s) << 63) + (((residual >> 32) * i128::from(y)) >> 30)) as u128;
    let lz = root.leading_zeros() as i32;
    Real { m: ((root << lz) >> 64) as u64, e: (e2 + 128) / 2 + 64 - lz - 126 }
}

/// `asin(x)` or `acos(x)` (as the parent's `inverse_sine_nearest`) for
/// finite `0 < |x| < 1` beyond the tiny range: `1 - x^2 = (1 - |x|)(1 +
/// |x|)` exact in 128 bits for `|x| >= 2^-11`, else `1 - x^2` with `x^2`
/// truncated at 2^-127; [`root`] (2.25 2^-64, so 3 units of input error);
/// then [`angle`].
pub(super) fn inverse_sine_nearest(fun: Function, x: u64, window: u32) -> Option<u64> {
    let (m, e) = F.normalized(F.magnitude(x));
    let l = -e;
    if l > 126 || l <= 0 {
        return None;
    }
    let m = u128::from(m);
    let (v, ve) = if l <= 63 {
        let one = 1u128 << l;
        ((one - m) * (one + m), -2 * l)
    } else {
        ((1u128 << 127) - ((m * m) >> (2 * l - 127)), -127)
    };
    if v == 0 {
        return None;
    }
    let (a, root) = (Real::of(x), root(v, ve));
    let (p, pe, err) =
        if fun == Function::Asin { angle(a, root, false, 3)? } else { angle(root, a, F.negative(x), 3)? };
    let bits = nearest(F, p, pe, err + (p >> window))?;
    Some(if fun == Function::Asin && F.negative(x) { bits | F.sign() } else { bits })
}
