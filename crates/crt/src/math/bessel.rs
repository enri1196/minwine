//! Independently derived integer-order Bessel kernels, D147.
use super::{
    DIVZERO, Environment, Error, Format, Function, INEXACT, Outcome, Rounding, circular::sincos_wide, convert,
    elementary::log_wide, exponential::finish, high_precision::High, invalid, wide::Wide,
};

#[path = "bessel_constants.rs"]
mod constants;
use constants::{EULER_GAMMA, TWO_OVER_PI};
#[path = "bessel_order.rs"]
mod ordered;

type Sum = High<6>;

/// Both first-kind series and the harmonic sums needed by the second kind.
/// The exact recurrence has absolute sum bounded by exp(64)<2^93. Six limbs
/// retain more than 250 guard bits after the largest cancellation (D147).
fn power_series(x: Wide, second: bool) -> (Wide, Wide, Wide, Wide) {
    let z = Sum::from_wide(x);
    let square = z.mul(z).scale(-2).negate();
    let mut t0 = Sum::one();
    let mut t1 = z.scale(-1);
    let mut j0 = t0;
    let mut j1 = t1;
    let mut harmonic = Sum::ZERO;
    let mut h0 = Sum::ZERO;
    let mut h1 = Sum::ZERO;
    for k in 1..256u32 {
        t0 = t0.mul(square).div_int(k * k);
        t1 = t1.mul(square).div_int(k * (k + 1));
        j0 = j0.add(t0);
        j1 = j1.add(t1);
        if second {
            harmonic = harmonic.add(Sum::one().div_int(k));
            let weighted = harmonic.mul(t0);
            h0 = h0.add(weighted);
            h1 = h1.add(weighted.mul(Sum::from_wide(Wide::integer(k as i32))));
        }
        // Once k>=x both ratios are <=1/4 and decrease. The remaining
        // geometric tail, including its harmonic/k weights, is <2^-258.
        if Wide::integer(k as i32).cmp_abs(x).is_ge() && t0.exponent < -270 && t1.exponent < -270 {
            break;
        }
    }
    (j0.to_wide(), j1.to_wide(), h0.to_wide(), h1.to_wide())
}

/// DLMF 10.17's first-neglected-term bounds, independently regenerated in
/// bessel-certificate.json, are each <2^-130 for orders zero/one and x>=64.
fn hankel(f: Format, bits: u64, x: Wide, order: u32) -> (Wide, Wide) {
    let native = convert(f, Format::Binary64, bits, Environment::NEAREST).bits;
    let (quadrant, remainder) =
        super::reduction::radians_quarter(native).expect("D150 excludes ambiguous finite Bessel quarter reduction");
    let (s, c) = sincos_wide(remainder);
    let (s, c) = match (quadrant.wrapping_sub(order as u8)) & 3 {
        0 => (s, c),
        1 => (c, s.negate()),
        2 => (s.negate(), c.negate()),
        _ => (c.negate(), s),
    };
    let inverse = Wide::ONE.div(x);
    let mut term = Wide::ONE;
    let mut p = Wide::ONE;
    let mut q = Wide::ZERO;
    for k in 1..48i32 {
        let odd = 2 * k - 1;
        term = term.mul(Wide::integer(4 * (order as i32) * (order as i32) - odd * odd)).mul(inverse).div_int(8 * k);
        let signed = if (k / 2) & 1 != 0 { term.negate() } else { term };
        if k & 1 == 0 {
            p = p.add(signed);
        } else {
            q = q.add(signed);
        }
    }
    let amplitude = Wide::fixed(TWO_OVER_PI).mul(inverse).sqrt();
    (amplitude.mul(c.mul(p).sub(s.mul(q))), amplitude.mul(s.mul(p).add(c.mul(q))))
}

fn base(f: Format, bits: u64, order: u32, second: bool) -> Wide {
    let x = Wide::from_bits(f, bits);
    if x.exponent >= 6 {
        let (j, y) = hankel(f, bits, x, order);
        return if second { y } else { j };
    }
    let (j0, j1, h0, h1) = power_series(x, second);
    if !second {
        return if order == 0 { j0 } else { j1 };
    }
    let l = log_wide(x.scale(-1)).add(Wide::fixed(EULER_GAMMA));
    let result = if order == 0 { l.mul(j0).sub(h0) } else { l.mul(j1).sub(j0.div(x)).add(h1.scale(1).div(x)) };
    result.mul(Wide::fixed(TWO_OVER_PI))
}

fn recurrence(f: Format, bits: u64, n: u32, second: bool) -> Wide {
    let x = Wide::from_bits(f, bits);
    let twice_inverse = Wide::ONE.scale(1).div(x);
    let mut a = base(f, bits, 0, second);
    let mut b = base(f, bits, 1, second);
    if second || x.cmp_abs(Wide::integer(n as i32)).is_ge() {
        for k in 1..n {
            let next = Wide::integer(k as i32).mul(twice_inverse).mul(b).sub(a);
            a = b;
            b = next;
        }
        return b;
    }
    // Miller's recessive solution. The bounded overshoot is greater than
    // 32*sqrt(n)+256, beyond the turning region for every n<=4096.
    let root = (1..=64u32).find(|r| r * r >= n).unwrap();
    let m = n + 32 * root + 256;
    let mut upper = Wide::ZERO;
    let mut lower = Wide::ONE;
    let mut target = Wide::ZERO;
    let mut first = Wide::ZERO;
    for k in (1..=m).rev() {
        let next = Wide::integer(k as i32).mul(twice_inverse).mul(lower).sub(upper);
        upper = lower;
        lower = next;
        if k - 1 == n {
            target = next;
        }
        if k == 2 {
            first = next;
        }
    }
    if a.cmp_abs(b).is_ge() { target.div(lower).mul(a) } else { target.div(first).mul(b) }
}

pub(super) fn bessel(f: Format, fun: Function, bits: u64, n: i32, mode: Rounding) -> Outcome {
    let magnitude = f.magnitude(bits);
    let second = matches!(fun, Function::Y0 | Function::Y1 | Function::Yn);
    let order = match fun {
        Function::J0 | Function::Y0 => 0,
        Function::J1 | Function::Y1 => 1,
        _ => n.unsigned_abs(),
    };
    let negative =
        ((n < 0 && matches!(fun, Function::Jn | Function::Yn)) ^ (f.negative(bits) && !second)) && order & 1 != 0;
    if second && magnitude == 0 {
        return Outcome::flags(f.signed(f.infinity(), !negative), DIVZERO, Error::Pole);
    }
    if second && f.negative(bits) {
        return invalid(f);
    }
    if magnitude == f.infinity() {
        // D142's mathematical Bessel extension returns positive zero at both
        // infinities, including odd and negative orders.
        return Outcome::exact(0);
    }
    if magnitude == 0 {
        return Outcome::exact(if order == 0 { (f.bias() as u64) << f.fraction() } else { f.signed(0, negative) });
    }
    let x = Wide::from_bits(f, magnitude);
    if !second && x.exponent < -64 && order <= 1 {
        if order == 0 {
            let one = (f.bias() as u64) << f.fraction();
            return Outcome::flags(
                one - u64::from(matches!(mode, Rounding::Down | Rounding::TowardZero)),
                INEXACT,
                Error::None,
            );
        }
        // J1(x) is strictly less in magnitude than exact x/2. Preserve the
        // strict side of every zero/subnormal/minnormal halfway boundary.
        let half = x.scale(-1);
        let below = Wide::new(half.mantissa - 1, half.exponent, false);
        return finish(f, below.pack_signed(f, mode, negative));
    }
    let mut result = if order <= 1 {
        base(f, magnitude, order, second)
    } else {
        let tiny_limit = if f == Format::Binary64 { -1076 } else { -151 };
        let huge_limit = if f == Format::Binary64 { 1028 } else { 132 };
        let exponent_product = i64::from(x.exponent) * i64::from(order);
        if x.exponent < -64 && (!second && exponent_product < tiny_limit || second && -exponent_product > huge_limit) {
            return finish(
                f,
                Wide::ONE.scale(if second { 10000 } else { -10000 }).pack_signed(f, mode, negative ^ second),
            );
        }
        if order >= 4096 && x.cmp_abs(Wide::new(order as u128, 119, false)).is_le() {
            return finish(
                f,
                Wide::ONE.scale(if second { 10000 } else { -10000 }).pack_signed(f, mode, negative ^ second),
            );
        }
        if order <= 4096 {
            recurrence(f, magnitude, order, second)
        } else {
            ordered::large(f, magnitude, order, second)
        }
    };
    result.negative ^= negative;
    finish(f, result.pack(f, mode))
}
