//! D829's binary32 paths: the same methods as the parent module's, at
//! Q62 in 64-bit integers (one hardware multiply per step), for `logf`,
//! `log2f`, `log10f`, `powf`, `expf`, `exp2f`, `sinf`, `cosf`, `tanf`,
//! `atanf`, `atan2f`, `asinf` and `acosf`. A binary32 result has 24 bits,
//! so an error of 2^-50 or so still decides all but about one value in
//! 2^20; those, and every argument outside a path's range, go on to the
//! Q124 paths and then the existing ones. The constants are the Q124 ones
//! rounded again to Q62 (within one unit).

use super::super::fast_constants::{
    ATAN_TABLE, COS_Q124, HALF_PI_HI_Q100, HALF_PI_LO_Q164, HALF_PI_Q124, INV_INT_Q124, INV_LN2_Q124, INV_LN10_Q124,
    INV_ODD_Q124, LN2_Q124, LOG_RECIP, LOG_RECIP_LN, PI_Q124, SIN_Q124, TWO_OVER_PI_Q62,
};
use super::super::{Format, Function};
use super::{lead, mul_shr, nearest};

const F: Format = Format::Binary32;
const ONE: i64 = 1 << 62;

const fn q62(v: i128) -> i64 {
    ((v + (1 << 61)) >> 62) as i64
}

const fn table<const N: usize>(t: &[i128; N]) -> [i64; N] {
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        out[i] = q62(t[i]);
        i += 1;
    }
    out
}

/// `1 / n!`, n = 0..=15, from the sine and cosine coefficients.
const fn factorials() -> [i64; 16] {
    let mut out = [0; 16];
    let mut n = 0;
    while n < 16 {
        out[n] = q62(if n % 2 == 0 { COS_Q124[n / 2] } else { SIN_Q124[n / 2] });
        n += 1;
    }
    out
}

const LN2: i64 = q62(LN2_Q124);
const INV_LN2: i64 = q62(INV_LN2_Q124);
const INV_LN10: i64 = q62(INV_LN10_Q124);
const HALF_PI: i64 = q62(HALF_PI_Q124);
// pi 2^62 is above i64::MAX.
const PI: i128 = (PI_Q124 + (1 << 61)) >> 62;
const LOG_LN: [i64; 256] = table(&LOG_RECIP_LN);
const INV_INT: [i64; 20] = table(&INV_INT_Q124);
const INV_ODD: [i64; 12] = table(&INV_ODD_Q124);
const ATAN: [i64; 65] = table(&ATAN_TABLE);
const SIN: [i64; 17] = table(&SIN_Q124);
const COS: [i64; 18] = table(&COS_Q124);
const INV_FACTORIAL: [i64; 16] = factorials();

/// The Q62 product, rounded toward minus infinity (one unit).
#[inline]
fn m62(a: i64, b: i64) -> i64 {
    ((i128::from(a) * i128::from(b)) >> 62) as i64
}

/// `ln x = k ln 2 + s` for the positive finite nonzero binary32 `x`: `s` in
/// Q62, `|s| < 0.71`, within 4 units. As the parent's `ln_parts`, with the
/// series to `z^7` (tail below 2^-67).
fn ln_parts(x: u64) -> (i32, i64) {
    let (m, e) = F.normalized(F.magnitude(x));
    let k = e + 23;
    let j = ((m >> 15) & 255) as usize;
    let z = ((m * u64::from(LOG_RECIP[j])) as i64 - (1 << 33)) << 29;
    let mut p = INV_INT[6];
    for &c in INV_INT[..6].iter().rev() {
        p = c - m62(z, p);
    }
    (k, LOG_LN[j] + m62(z, p))
}

/// `logf`, `log2f`, `log10f` (as the parent's `log_nearest`).
pub(super) fn log_nearest(fun: Function, x: u64, window: u32) -> Option<u64> {
    let (k, s) = ln_parts(x);
    // v = k ln 2 + s in Q62 (|v| < 104), within |k| / 2 + 5 units.
    let v = i128::from(k) * i128::from(LN2) + i128::from(s);
    let err = u128::from(k.unsigned_abs()) / 2 + 5;
    // The constant's own rounding (half a unit, relative) costs |v| / 2
    // units, at most 52; the product's truncation one more.
    let constant = (v.unsigned_abs() >> 63) + 2;
    let (v, err) = match fun {
        Function::Log2 => (scale(v, INV_LN2), 2 * err + constant),
        Function::Log10 => (scale(v, INV_LN10), err + constant),
        _ => (v, err),
    };
    let p = v.unsigned_abs();
    let bits = nearest(F, p, -62, err + (p >> window))?;
    Some(if v < 0 { bits | F.sign() } else { bits })
}

/// `v c` for a Q62 constant `c`, truncated toward zero.
fn scale(v: i128, c: i64) -> i128 {
    let q = mul_shr(v.unsigned_abs(), c as u128, 62) as i128;
    if v < 0 { -q } else { q }
}

/// `2^e` for `e` in Q62 with `|e| < 2^11`: `(p, n)`, `p` in Q62 in `(0.70,
/// 1.42)`, the value `p 2^n`. `p` is within `2 err_e + 8` units for `e`
/// within `err_e` (`ln 2 < 1`, `p < 1.42`; the degree-15 Taylor series of
/// `e^v`, `|v| < 0.35`, has a tail below 2^-68 and 15 truncations).
fn exp2(e: i128) -> (u128, i32) {
    let n = (e + (1 << 61)) >> 62;
    let u = (e - (n << 62)) as i64;
    let v = m62(u, LN2);
    let mut p = INV_FACTORIAL[15];
    for &c in INV_FACTORIAL[..15].iter().rev() {
        p = c + m62(p, v);
    }
    (p as u128, n as i32)
}

/// `powf(a, y)` (as the parent's `pow_nearest`): `|y| < 2^9`, `|y log2 a|
/// < 2^10`. `g = s / ln 2` is within 8 units, so `y g` within `|y| 8 + 1`.
pub(super) fn pow_nearest(a: u64, y: u64, window: u32) -> Option<u64> {
    let (my, ey) = F.normalized(F.magnitude(y));
    if 23 + ey >= 9 || ey < -62 {
        return None;
    }
    let (k, s) = ln_parts(a);
    let g = m62(s, INV_LN2);
    let yk = i128::from(my) * i128::from(k);
    if yk != 0 && lead(yk.unsigned_abs()) + ey >= 10 {
        return None;
    }
    let mut e = (yk << (62 + ey)) + ((i128::from(my) * i128::from(g)) >> -ey);
    if F.negative(y) {
        e = -e;
    }
    // |y| < 2^(24 + ey), so |y| 8 < 8 << max(24 + ey, 0).
    let err_e = (8u128 << (24 + ey).max(0)) + 2;
    let (p, n) = exp2(e);
    nearest(F, p, n - 62, 2 * err_e + 8 + (p >> window))
}

/// `expf(x)` for `2^-54 <= |x| <= 87`: `2^(x / ln 2)`.
pub(in super::super) fn exp_nearest(x: u64, window: u32) -> Option<u64> {
    let magnitude = F.magnitude(x);
    // 2^-54 and 87.0.
    if !(73 << 23..=0x42ae_0000).contains(&magnitude) {
        return None;
    }
    let (m, e) = F.normalized(magnitude);
    // m 2^e / ln 2 in Q62 (e <= -17): within |x / ln 2| / 2 units for the
    // constant (below 63) and one for the truncation.
    let mut v = (i128::from(m) * i128::from(INV_LN2)) >> -e;
    if F.negative(x) {
        v = -v;
    }
    let (p, n) = exp2(v);
    nearest(F, p, n - 62, 2 * 64 + 8 + (p >> window))
}

/// `exp2f(x)` for `2^-54 <= |x| < 2^11`, not an integer.
pub(super) fn exp2_nearest(x: u64, window: u32) -> Option<u64> {
    let magnitude = F.magnitude(x);
    if magnitude == 0 || magnitude >= F.infinity() {
        return None;
    }
    let (m, e) = F.normalized(magnitude);
    if 23 + e < -54 || 23 + e >= 11 {
        return None;
    }
    // An integer when no fraction bit is set.
    if e >= 0 || u128::from(m) & ((1u128 << -e) - 1) == 0 {
        return None;
    }
    let m = i128::from(m);
    let mut v = if 62 + e >= 0 { m << (62 + e) } else { m >> -(62 + e) };
    if F.negative(x) {
        v = -v;
    }
    let (p, n) = exp2(v);
    nearest(F, p, n - 62, 2 + 8 + (p >> window))
}

/// `sinf`, `cosf`, `tanf` of the binary64 encoding `b` of a binary32
/// argument (not tiny), `|x| < 2^24`: the parent's reduction (`r` within 2
/// units of Q62), then degree-17 and degree-18 series (tails below
/// 2^-63).
pub(super) fn circular_nearest(fun: Function, b: u64, window: u32) -> Option<u64> {
    let negative = b >> 63 != 0;
    let (m, e) = Format::Binary64.normalized(b & !(1 << 63));
    let exponent = e + 52;
    let m = i128::from(m);
    let (quadrant, r) = if exponent < -1 {
        (0u8, if 62 + e >= 0 { m << (62 + e) } else { m >> -(62 + e) })
    } else if exponent < 24 {
        let x = m << (100 + e);
        let k = (((x >> 60) * TWO_OVER_PI_Q62) + (1 << 101)) >> 102;
        let r = ((x - k * HALF_PI_HI_Q100) >> 38) - ((k * HALF_PI_LO_Q164) >> 102);
        ((k & 3) as u8, r)
    } else {
        return None;
    };
    let r = r as i64;
    let w = m62(r, r);
    let sine = || {
        let mut p = SIN[8];
        for &c in SIN[..8].iter().rev() {
            p = c - m62(w, p);
        }
        m62(r, p)
    };
    let cosine = || {
        let mut p = COS[9];
        for &c in COS[..9].iter().rev() {
            p = c - m62(w, p);
        }
        p
    };
    let err: u128 = 10;
    let signed = |v: i64, minus: bool| -> Option<u64> {
        let p = u128::from(v.unsigned_abs());
        let bits = nearest(F, p, -62, err + (p >> window))?;
        Some(if (v < 0) != minus { bits | F.sign() } else { bits })
    };
    match fun {
        Function::Sin => {
            let v = if quadrant & 1 == 0 { sine() } else { cosine() };
            signed(v, (quadrant & 2 != 0) != negative)
        }
        Function::Cos => {
            let v = if quadrant & 1 == 0 { cosine() } else { sine() };
            signed(v, matches!(quadrant, 1 | 2))
        }
        _ => {
            let (s, c) = (sine(), cosine());
            let (n, d) = if quadrant & 1 == 0 { (s, c) } else { (c, s) };
            if n == 0 || d == 0 {
                return None;
            }
            let minus = ((quadrant & 1 != 0) != ((n < 0) != (d < 0))) != negative;
            let (n, d) = (u128::from(n.unsigned_abs()), u128::from(d.unsigned_abs()));
            // q = n / d in Q62 (n, d < 2^63, so n 2^62 < 2^125).
            let q = (n << 62) / d;
            let err_q = ((q >> lead(n)) + 1) * err + ((q >> lead(d)) + 1) * err + 1;
            let bits = nearest(F, q, -62, err_q + (q >> window))?;
            Some(if minus { bits | F.sign() } else { bits })
        }
    }
}

/// `atan(d)` for `|d| <= 2^-7` in Q62: `d (1 - d^2/3 + d^4/5 - d^6/7)`,
/// tail below 2^-66, within 3 units plus `d`'s error.
fn atan_small(d: i64) -> i64 {
    let w = m62(d, d);
    let mut p = INV_ODD[3];
    for &c in INV_ODD[..3].iter().rev() {
        p = c - m62(w, p);
    }
    m62(d, p)
}

/// A positive value `m 2^e`, `m` nonzero.
#[derive(Clone, Copy)]
struct Real {
    m: u128,
    e: i32,
}

impl Real {
    /// The value with its mantissa in `[2^63, 2^64)`.
    fn normal(self) -> Self {
        let s = 63 - lead(self.m);
        if s >= 0 { Self { m: self.m << s, e: self.e - s } } else { Self { m: self.m >> -s, e: self.e - s } }
    }

    fn of(x: u64) -> Self {
        let (m, e) = F.normalized(F.magnitude(x));
        Self { m: u128::from(m), e }.normal()
    }
}

/// The angle `atan2(y, x)` in `[0, pi]` for positive `y`, `x` and the sign
/// of `x`: `(p, e, err)`, the value `p 2^e` within `err` units of `p`.
/// `y`, `x` are normal [`Real`]s within `err_in` units each (of 2^64).
fn angle(y: Real, x: Real, x_negative: bool, err_in: u128) -> Option<(u128, i32, u128)> {
    let swap = (y.e, y.m) > (x.e, x.m);
    let (a, b) = if swap { (x, y) } else { (y, x) };
    if a.e - b.e < -60 {
        return None;
    }
    // t = a / b = q 2^te, q in (2^63, 2^65): each input's error moves q
    // by at most 2 err_in units (q / a.m, q / b.m < 2), the division 1.
    let q = (a.m << 64) / b.m;
    let te = a.e - b.e - 64;
    let shift = -te - 62;
    if shift < 1 {
        return None;
    }
    let err_t = 4 * err_in + 1;
    let (value, err) = if shift >= 10 {
        // t < 2^-7: t (1 - t^2/3 + ... + t^8/9), relative tail below
        // 2^-70; the polynomial within 3 units of 2^-62, which is 24 of q.
        let t = (q >> shift) as i64;
        let w = m62(t, t);
        let mut p = INV_ODD[4];
        for &c in INV_ODD[..4].iter().rev() {
            p = c - m62(w, p);
        }
        let value = (q * p as u128) >> 62;
        let err = err_t + 26;
        if !swap && !x_negative {
            return Some((value, te, err));
        }
        ((value >> shift) as i64, (err >> shift) + 2)
    } else {
        // atan t = atan(j/64) + atan d, d = (t - j/64) / (1 + t j/64);
        // d moves by at most twice t's error.
        let t = (q >> shift) as i64;
        let err_t = (err_t >> shift) + 1;
        let j = (t + (1 << 55)) >> 56;
        let numerator = t - (j << 56);
        // Up to 2^63 (t = 1, j = 64): unsigned.
        let denominator = ONE as u64 + ((i128::from(t) * i128::from(j)) >> 6) as u64;
        let d = (u128::from(numerator.unsigned_abs()) << 62) / u128::from(denominator);
        let d = if numerator < 0 { -(d as i64) } else { d as i64 };
        (ATAN[j as usize] + atan_small(d), 2 * err_t + 8)
    };
    let (mut v, mut err) = (i128::from(value), err);
    if swap {
        v = i128::from(HALF_PI) - v;
        err += 1;
    }
    if x_negative {
        v = PI - v;
        err += 1;
    }
    Some((v as u128, -62, err))
}

fn signed(p: u128, e: i32, err: u128, window: u32, negative: bool) -> Option<u64> {
    let bits = nearest(F, p, e, err + (p >> window))?;
    Some(if negative { bits | F.sign() } else { bits })
}

/// `atan2f(y, x)` (as the parent's `atan2_nearest`).
pub(super) fn atan2_nearest(y: u64, x: u64, window: u32) -> Option<u64> {
    let (p, e, err) = angle(Real::of(y), Real::of(x), F.negative(x), 0)?;
    signed(p, e, err, window, F.negative(y))
}

/// `atanf(x)`.
pub(super) fn atan_nearest(x: u64, window: u32) -> Option<u64> {
    let (p, e, err) = angle(Real::of(x), Real { m: 1 << 63, e: -63 }, false, 0)?;
    signed(p, e, err, window, F.negative(x))
}

/// `asinf(x)`, `acosf(x)` for `0 < |x| < 1` (as the parent's): `(1 -
/// |x|)(1 + |x|)` exact in 128 bits, its root by two Newton steps from a
/// 32-bit seed (within 2 units of 2^64).
pub(super) fn inverse_sine_nearest(fun: Function, x: u64, window: u32) -> Option<u64> {
    let (m, e) = F.normalized(F.magnitude(x));
    let l = -e;
    if l <= 0 || l > 60 {
        return None;
    }
    let one = 1u128 << l;
    let v = (one - u128::from(m)) * (one + u128::from(m));
    if v == 0 {
        return None;
    }
    let shift = v.leading_zeros() & !1;
    let vn = v << shift;
    let s0 = u128::from(((vn >> 64) as u64).isqrt()) << 32;
    let s1 = (s0 + vn / s0) >> 1;
    let s2 = (s1 + vn / s1) >> 1;
    // sqrt(v 2^-2l) = s2 2^(-shift/2 - l).
    let root = Real { m: s2, e: -(shift as i32) / 2 - l }.normal();
    let a = Real { m: u128::from(m), e }.normal();
    let (p, pe, err) =
        if fun == Function::Asin { angle(a, root, false, 4)? } else { angle(root, a, F.negative(x), 4)? };
    signed(p, pe, err, window, fun == Function::Asin && F.negative(x))
}
