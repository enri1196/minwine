//! Original bounded integer-order Bessel expansions, D147.
use super::super::{
    Environment, Format, analytic_constants, circular::sincos_wide, convert, elementary::log_wide,
    exponential::exp_wide, high_precision::High, wide::Wide,
};
type H = High<6>;
include!("bessel_order_constants.rs");

fn integer(n: u32) -> H {
    H::from_wide(Wide::new(n as u128, 120, false))
}

fn polynomial(x: H, terms: &[(usize, H)]) -> H {
    let Some(&(mut previous, mut value)) = terms.first() else {
        return H::ZERO;
    };
    for &(degree, c) in &terms[1..] {
        for _ in degree..previous {
            value = value.mul(x);
        }
        value = value.add(c);
        previous = degree;
    }
    for _ in 0..previous {
        value = value.mul(x);
    }
    value
}

fn cube_root(x: H) -> H {
    let mut value = H::one().scale(x.exponent.div_euclid(3));
    for _ in 0..14 {
        value = value.scale(1).add(x.div(value.mul(value))).div_int(3);
    }
    value
}

fn airy(z: H) -> (H, H, H, H) {
    if z.is_zero() {
        return (AI_ZERO, NEG_AI_PRIME_ZERO.negate(), AI_ZERO.mul(SQRT_THREE), NEG_AI_PRIME_ZERO.mul(SQRT_THREE));
    }
    let cube = z.mul(z).mul(z);
    let mut t0 = AI_ZERO;
    let mut t1 = NEG_AI_PRIME_ZERO.negate().mul(z);
    let mut a = t0;
    let mut b = t1;
    let mut da = H::ZERO;
    let mut db = t1;
    for k in 1..256u32 {
        t0 = t0.mul(cube).div_int((3 * k) * (3 * k - 1));
        t1 = t1.mul(cube).div_int((3 * k) * (3 * k + 1));
        a = a.add(t0);
        b = b.add(t1);
        da = da.add(t0.mul(integer(3 * k)));
        db = db.add(t1.mul(integer(3 * k + 1)));
        if k >= 64 && t0.exponent < -400 && t1.exponent < -400 {
            break;
        }
    }
    (a.add(b), da.add(db).div(z), a.sub(b).mul(SQRT_THREE), da.sub(db).div(z).mul(SQRT_THREE))
}

fn turning(h: H, v: H, second: bool) -> Wide {
    let epsilon = h.mul(h);
    let mut power = H::one();
    let mut p = H::ZERO;
    let mut q = H::ZERO;
    for (a, b) in TURNING {
        p = p.add(polynomial(v, a).mul(power));
        q = q.add(polynomial(v, b).mul(power));
        power = power.mul(epsilon);
    }
    let (ai, aip, bi, bip) = airy(v.negate());
    let result = if second { bi.mul(p).add(bip.mul(q)).negate() } else { ai.mul(p).add(aip.mul(q)) };
    result.mul(h).to_wide()
}

fn atan(mut x: H) -> H {
    let mut doubles = 0;
    while x.exponent >= -1 {
        x = x.div(H::one().add(H::one().add(x.mul(x)).sqrt()));
        doubles += 1;
    }
    let square = x.mul(x).negate();
    let mut term = x;
    let mut sum = x;
    for k in 1..400u32 {
        term = term.mul(square);
        sum = sum.add(term.div_int(2 * k + 1));
        if term.exponent < -410 {
            break;
        }
    }
    sum.scale(doubles)
}

/// Reduce a bounded (|delta|<2^32) independently computed phase correction.
fn reduce_delta(delta: H) -> (i32, H) {
    let half_pi = analytic_constants::constant::<6>(2).scale(-1);
    let mut quotient = delta.div(half_pi).to_wide().to_scaled(0) as i64;
    let mut remainder =
        delta.sub(H::from_wide(Wide::new(quotient.unsigned_abs() as u128, 120, quotient < 0)).mul(half_pi));
    if remainder.abs().cmp_abs(half_pi.scale(-1)).is_gt() {
        let step = if remainder.negative { -1 } else { 1 };
        quotient += step;
        remainder = remainder.sub(half_pi.with_sign(step < 0));
    }
    (quotient.rem_euclid(4) as i32, remainder)
}

fn debye(f: Format, bits: u64, x: H, n: u32, second: bool) -> Wide {
    let order = integer(n);
    let below = x.cmp_abs(order).is_lt();
    let square = if below { order.sub(x).mul(order.add(x)) } else { x.sub(order).mul(x.add(order)) };
    let s = square.sqrt();
    let t = order.div(s);
    let mut sum = H::ZERO;
    let mut p = H::ZERO;
    let mut q = H::ZERO;
    let inverse = H::one().div(order);
    let mut power = H::one();
    for (k, poly) in DEBYE.iter().enumerate() {
        let coefficient = if below {
            let value = polynomial(t, poly);
            if second && k & 1 != 0 { value.negate() } else { value }
        } else {
            let mut value = H::ZERO;
            for &(degree, c) in *poly {
                let mut term = c;
                for _ in 0..degree {
                    term = term.mul(t);
                }
                if ((degree - k) / 2) & 1 != 0 {
                    term = term.negate();
                }
                value = value.add(term);
            }
            if (k / 2) & 1 != 0 { value.negate() } else { value }
        }
        .mul(power);
        if below {
            sum = sum.add(coefficient)
        } else if k & 1 == 0 {
            p = p.add(coefficient)
        } else {
            q = q.add(coefficient)
        }
        power = power.mul(inverse);
    }
    let two_over_pi = H::one().scale(1).div(analytic_constants::constant::<6>(2));
    let amplitude = two_over_pi.div(s).sqrt();
    if below {
        let chi = log_wide(order.add(s).div(x).to_wide()).mul(order.to_wide()).sub(s.to_wide());
        let exponential = exp_wide(if second { chi } else { chi.negate() });
        let result = amplitude.mul(sum).to_wide().mul(exponential);
        return if second { result.negate() } else { result.scale(-1) };
    }
    let (quadrant, remainder) = if s.cmp_abs(order).is_lt() {
        let phase = s.sub(order.mul(atan(s.div(order)))).sub(analytic_constants::constant::<6>(2).scale(-2));
        reduce_delta(phase)
    } else {
        let delta = order.mul(atan(order.div(s))).sub(order.mul(order).div(x.add(s)));
        let (q, r) = reduce_delta(delta);
        let native = convert(f, Format::Binary64, bits, Environment::NEAREST).bits;
        let (native_q, native_r) =
            super::super::reduction::radians_quarter(native).expect("D150 finite quarter reduction");
        (q + i32::from(native_q) - (n & 3) as i32, r.add(H::from_wide(native_r)))
    };
    let (sine, cosine) = sincos_wide(remainder.to_wide());
    let (sine, cosine) = match quadrant.rem_euclid(4) {
        0 => (sine, cosine),
        1 => (cosine, sine.negate()),
        2 => (sine.negate(), cosine.negate()),
        _ => (cosine.negate(), sine),
    };
    let p = p.to_wide();
    let q = q.to_wide();
    let result = if second { sine.mul(p).sub(cosine.mul(q)) } else { cosine.mul(p).add(sine.mul(q)) };
    amplitude.to_wide().mul(result)
}

pub(super) fn large(f: Format, bits: u64, n: u32, second: bool) -> Wide {
    let x = H::from_wide(Wide::from_bits(f, bits));
    let h = cube_root(H::one().scale(1).div(integer(n)));
    let v = x.sub(integer(n)).mul(h);
    if v.abs().cmp_abs(H::integer(16)).is_le() { turning(h, v, second) } else { debye(f, bits, x, n, second) }
}
