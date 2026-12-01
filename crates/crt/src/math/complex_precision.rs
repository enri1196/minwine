//! Original defining-series complex intermediates, D148.
use super::{analytic_constants as constants, high_precision::High};

pub(super) fn log_one_plus<const N: usize>(delta: High<N>) -> High<N> {
    let t = delta.div(High::integer(2).add(delta));
    let square = t.mul(t);
    let mut power = t;
    let mut sum = t;
    for k in 1..(N * 16 + 48) {
        power = power.mul(square);
        let next = sum.add(power.div_int((2 * k + 1) as u32));
        if next == sum {
            break;
        }
        sum = next;
    }
    sum.scale(1)
}

pub(super) fn logarithm<const N: usize>(x: High<N>) -> High<N> {
    assert!(!x.negative && !x.is_zero());
    let m = x.scale(-x.exponent);
    let index = ((m.limbs[N - 1] >> 56) & 127) as usize;
    let c = High::integer(128 + index as i32).scale(-7);
    let t = m.sub(c).div(m.add(c));
    let square = t.mul(t);
    let mut power = t;
    let mut sum = t;
    for k in 1..(N * 4 + 32) {
        power = power.mul(square);
        let next = sum.add(power.div_int((2 * k + 1) as u32));
        if next == sum {
            break;
        }
        sum = next;
    }
    sum.scale(1).add(constants::logarithm(index)).add(constants::constant::<N>(0).mul(High::integer(x.exponent)))
}

pub(super) fn exponential<const N: usize>(x: High<N>) -> High<N> {
    if x.is_zero() {
        return High::one();
    }
    if x.exponent > 12 {
        return High::one().scale(if x.negative { -10000 } else { 10000 });
    }
    let ln2 = constants::constant::<N>(0);
    let mut k = x.div(ln2).to_wide().to_scaled(0) as i32;
    let mut r = x.sub(ln2.mul(High::integer(k)));
    if r.abs().cmp_abs(ln2.scale(-1)).is_gt() {
        k += if r.negative { -1 } else { 1 };
        r = x.sub(ln2.mul(High::integer(k)));
    }
    let mut sum = High::one();
    let mut term = High::one();
    for k in 1..(N * 12 + 64) {
        term = term.mul(r).div_int(k as u32);
        let next = sum.add(term);
        if next == sum {
            break;
        }
        sum = next;
    }
    sum.scale(k)
}

pub(super) fn sincos<const N: usize>(x: High<N>) -> (High<N>, High<N>) {
    if x.is_zero() {
        return (x, High::one());
    }
    let half_pi = constants::constant::<N>(2).scale(-1);
    let quotient = x.abs().div(half_pi);
    sincos_quotient(quotient, x.negative)
}

pub(super) fn sincos_pi<const N: usize>(x: High<N>) -> (High<N>, High<N>) {
    sincos_quotient(x.abs().scale(1), x.negative)
}

fn sincos_quotient<const N: usize>(quotient: High<N>, negative: bool) -> (High<N>, High<N>) {
    let half_pi = constants::constant::<N>(2).scale(-1);
    let point = (N * 64 - 1) as i32 - quotient.exponent;
    assert!(point > 1, "complex phase exceeds certified precision");
    let bit = |position: i32| -> u64 {
        if position < 0 || position >= (N * 64) as i32 {
            0
        } else {
            (quotient.limbs[position as usize / 64] >> (position as usize % 64)) & 1
        }
    };
    let mut quadrant = bit(point) | (bit(point + 1) << 1);
    let mut fraction = quotient;
    for (i, limb) in fraction.limbs.iter_mut().enumerate() {
        let offset = (i * 64) as i32;
        if offset >= point {
            *limb = 0;
        } else if offset + 64 > point {
            *limb &= (1u64 << (point - offset)) - 1;
        }
    }
    // Re-normalize through addition: the integer part was masked out.
    fraction = fraction.normalized();
    if fraction.cmp_abs(High::one().scale(-1)).is_gt() {
        fraction = fraction.sub(High::one());
        quadrant = (quadrant + 1) & 3;
    }
    let r = fraction.mul(half_pi);
    let square = r.mul(r).negate();
    let mut sine = r;
    let mut cosine = High::one();
    let mut st = r;
    let mut ct = High::one();
    for k in 1..(N * 8 + 32) {
        st = st.mul(square).div_int((2 * k * (2 * k + 1)) as u32);
        ct = ct.mul(square).div_int((2 * k * (2 * k - 1)) as u32);
        let ns = sine.add(st);
        let nc = cosine.add(ct);
        if ns == sine && nc == cosine {
            break;
        }
        sine = ns;
        cosine = nc;
    }
    let (mut sine, cosine) = match quadrant {
        0 => (sine, cosine),
        1 => (cosine, sine.negate()),
        2 => (sine.negate(), cosine.negate()),
        _ => (cosine.negate(), sine),
    };
    sine.negative ^= negative;
    if sine.is_zero() {
        sine.negative = cosine.negative;
    }
    if cosine.is_zero() {
        return (sine, High::ZERO);
    }
    (sine, cosine)
}

pub(super) fn arctangent<const N: usize>(x: High<N>) -> High<N> {
    if x.is_zero() {
        return x;
    }
    let reciprocal = x.exponent >= 0 && x.cmp_abs(High::one()).is_gt();
    let mut z = if reciprocal { High::one().div(x.abs()) } else { x.abs() };
    // Large exponent gaps already give a rapidly convergent argument.
    let halves = if z.exponent < -4 { 0 } else { 4 };
    for _ in 0..halves {
        z = z.div(High::one().add(High::one().add(z.mul(z)).sqrt()));
    }
    let square = z.mul(z).negate();
    let mut power = z;
    let mut sum = z;
    for k in 1..(N * 8 + 32) {
        power = power.mul(square);
        let next = sum.add(power.div_int((2 * k + 1) as u32));
        if next == sum {
            break;
        }
        sum = next;
    }
    sum = sum.scale(halves);
    if reciprocal {
        sum = constants::constant::<N>(2).scale(-1).sub(sum);
    }
    sum.with_sign(x.negative)
}

pub(super) fn argument<const N: usize>(y: High<N>, x: High<N>) -> High<N> {
    let pi = constants::constant::<N>(2);
    if y.is_zero() {
        return if x.negative { pi.with_sign(y.negative) } else { y };
    }
    if x.is_zero() {
        return pi.scale(-1).with_sign(y.negative);
    }
    let mut angle = arctangent(y.abs().div(x.abs()));
    if x.negative {
        angle = pi.sub(angle);
    }
    angle.with_sign(y.negative)
}

#[derive(Clone, Copy)]
pub(super) struct Complex<const N: usize>(pub High<N>, pub High<N>);

impl<const N: usize> Complex<N> {
    pub fn inverse_angles(self) -> (Self, Self) {
        // Confocal ellipses: A=(|z+1|+|z-1|)/2, asin real angle
        // atan2(x,sqrt(A²-x²)), imaginary acosh(A). Rationalized
        // distance differences preserve y² even when A rounds to |x| or1.
        let x = self.0.abs();
        let y = self.1.abs();
        let one = High::one();
        let plus = x.add(one);
        let minus = x.sub(one);
        let yy = y.mul(y);
        let r = plus.mul(plus).add(yy).sqrt();
        let s = minus.mul(minus).add(yy).sqrt();
        let a = r.add(s).scale(-1);
        let (root, am1) = if x.cmp_abs(one).is_ge() {
            if y.is_zero() {
                (High::ZERO, x.sub(one))
            } else {
                let amx = yy.mul(one.div(r.add(plus)).add(one.div(s.add(minus)))).scale(-1);
                (amx.mul(a.add(x)).sqrt(), x.sub(one).add(amx))
            }
        } else {
            let am1 = if y.is_zero() {
                High::ZERO
            } else {
                yy.mul(one.div(r.add(plus)).add(one.div(s.add(minus.negate())))).scale(-1)
            };
            (one.sub(x).add(am1).mul(a.add(x)).sqrt(), am1)
        };
        let angle = argument(x, root).with_sign(self.0.negative);
        let acosh = if am1.is_zero() {
            High::ZERO
        } else {
            let t = am1.add(am1.mul(a.add(one)).sqrt());
            if t.exponent < -1 { log_one_plus(t) } else { logarithm(one.add(t)) }
        };
        let sine = Self(angle, acosh.with_sign(self.1.negative));
        let cosine = Self(argument(root, self.0), acosh.with_sign(!self.1.negative));
        (sine, cosine)
    }

    pub fn inverse_tangent(self) -> Self {
        let x = self.0;
        let y = self.1;
        let one = High::one();
        let radius = x.mul(x).add(y.mul(y));
        let real = argument(x.scale(1), one.sub(radius)).scale(-1);
        let difference = y.abs().sub(one);
        let denominator = x.mul(x).add(difference.mul(difference));
        let delta = y.abs().scale(2).div(denominator);
        let imag =
            if delta.exponent < -1 { log_one_plus(delta).scale(-2) } else { logarithm(one.add(delta)).scale(-2) }
                .with_sign(y.negative);
        Self(real, imag)
    }
    pub fn mul(self, b: Self) -> Self {
        Self(self.0.mul(b.0).sub(self.1.mul(b.1)), self.0.mul(b.1).add(self.1.mul(b.0)))
    }

    pub fn div(self, b: Self) -> Self {
        let denominator = b.0.mul(b.0).add(b.1.mul(b.1));
        Self(
            self.0.mul(b.0).add(self.1.mul(b.1)).div(denominator),
            self.1.mul(b.0).sub(self.0.mul(b.1)).div(denominator),
        )
    }

    pub fn log(self) -> Self {
        let (a, b) =
            if self.0.cmp_abs(self.1).is_lt() { (self.1.abs(), self.0.abs()) } else { (self.0.abs(), self.1.abs()) };
        let delta = a.sub(High::one()).mul(a.add(High::one())).add(b.mul(b));
        let modulus = if delta.abs().exponent < -4 {
            // log(1+d) via 2*atanh(d/(2+d)), retaining a tiny signed delta.
            let t = delta.div(High::integer(2).add(delta));
            let square = t.mul(t);
            let mut power = t;
            let mut sum = t;
            for k in 1..(N * 8 + 32) {
                power = power.mul(square);
                let next = sum.add(power.div_int((2 * k + 1) as u32));
                if next == sum {
                    break;
                }
                sum = next;
            }
            sum
        } else {
            logarithm(a.mul(a).add(b.mul(b))).scale(-1)
        };
        Self(modulus, argument(self.1, self.0))
    }

    pub fn exp(self) -> Self {
        let scale = exponential(self.0);
        let (s, c) = sincos(self.1);
        Self(scale.mul(c), scale.mul(s))
    }
}
