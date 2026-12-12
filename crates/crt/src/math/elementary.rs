//! Independent scalar dependency families, D128. All intermediates are integers.
use super::elementary_constants::{HALF_PI, PI, QUARTER_PI};
use super::exponential::{exp_wide, finish};
use super::logarithm_constants::LN2;
use super::wide::{Q, Wide};
use super::{DIVZERO, Error, Format, Function, Outcome, Rounding, invalid};
use core::cmp::Ordering;

pub(super) fn log_wide(mut x: Wide) -> Wide {
    debug_assert!(!x.negative && x.mantissa != 0);
    let mut k = x.exponent;
    x.exponent = 0;
    if x.mantissa >= 3 * Q / 2 {
        x = x.scale(-1);
        k += 1;
    }
    let t = x.sub(Wide::ONE).div(x.add(Wide::ONE));
    let square = t.mul(t);
    let mut power = t;
    let mut sum = t;
    for j in 1..40 {
        power = power.mul(square);
        let next = sum.add(power.div_int(2 * j + 1));
        if next == sum {
            break;
        }
        sum = next;
    }
    sum.scale(1).add(Wide::fixed(LN2).mul(Wide::integer(k)))
}

fn odd_series(t: Wide, alternating: bool) -> Wide {
    let square = t.mul(t);
    let mut power = t;
    let mut sum = t;
    for j in 1..80 {
        power = power.mul(square);
        if alternating {
            power = power.negate();
        }
        let next = sum.add(power.div_int(2 * j + 1));
        if next == sum {
            break;
        }
        sum = next;
    }
    sum
}

pub(super) fn atan_wide(x: Wide) -> Wide {
    let negative = x.negative;
    let mut a = x.abs();
    let inverse = a.cmp_abs(Wide::ONE) == Ordering::Greater;
    if inverse {
        a = Wide::ONE.div(a);
    }
    let transformed = a.cmp_abs(Wide::ONE.scale(-1)) == Ordering::Greater;
    let t = if transformed { a.sub(Wide::ONE).div(a.add(Wide::ONE)) } else { a };
    let mut value = odd_series(t, true);
    if transformed {
        value = value.add(Wide::fixed(QUARTER_PI));
    }
    if inverse {
        value = Wide::fixed(HALF_PI).sub(value);
    }
    if negative { value.negate() } else { value }
}

pub(super) fn atan2_wide(y: Wide, x: Wide) -> Wide {
    let mut angle = if x.mantissa == 0 { Wide::fixed(HALF_PI) } else { atan_wide(y.abs().div(x.abs())) };
    if x.negative {
        angle = Wide::fixed(PI).sub(angle);
    }
    if y.negative { angle.negate() } else { angle }
}

fn hyperbolic(a: Wide) -> (Wide, Wide) {
    if a.cmp_abs(Wide::ONE) != Ordering::Greater {
        let square = a.mul(a);
        let mut odd = a;
        let mut even = Wide::ONE;
        let mut sinh = odd;
        let mut cosh = even;
        for j in 1..40 {
            odd = odd.mul(square).div_int((2 * j) * (2 * j + 1));
            even = even.mul(square).div_int((2 * j - 1) * (2 * j));
            sinh = sinh.add(odd);
            cosh = cosh.add(even);
        }
        (sinh, cosh)
    } else {
        let up = exp_wide(a);
        let down = exp_wide(a.negate());
        (up.sub(down).scale(-1), up.add(down).scale(-1))
    }
}

/// Exact finite integer/parity classification from the source significand.
/// None means nonintegral; Some(true) means odd, including negative odd values.
pub(super) fn integral_parity(f: Format, bits: u64) -> Option<bool> {
    let (m, e) = f.decode(bits);
    if m == 0 {
        return Some(false);
    }
    if e > 0 {
        return Some(false);
    }
    if e == 0 {
        return Some(m & 1 != 0);
    }
    let cut = (-e) as u32;
    if cut >= 64 || m & ((1u64 << cut) - 1) != 0 { None } else { Some((m >> cut) & 1 != 0) }
}

fn exact_dyadic_power(f: Format, x: u64, y: u64, mode: Rounding, negative: bool) -> Option<Outcome> {
    if f.negative(y) {
        return None;
    }
    let (xm, xe) = f.decode(x);
    let (ym, ye) = f.decode(y);
    if ym == 0 {
        return Some(Wide::ONE.pack(f, mode));
    }
    let xzeros = xm.trailing_zeros();
    let yzeros = ym.trailing_zeros();
    let mut odd = xm >> xzeros;
    let numerator = ym >> yzeros;
    let shift = ye + yzeros as i32;
    let exponent = xe + xzeros as i32;
    let (power, result_exponent) = if shift < 0 {
        if shift < -5 {
            return None;
        }
        for _ in 0..-shift {
            let root = odd.isqrt();
            if root * root != odd {
                return None;
            }
            odd = root;
        }
        let product = i128::from(exponent) * i128::from(numerator);
        let denominator = 1i128 << -shift;
        if product % denominator != 0 {
            return None;
        }
        (numerator, product / denominator)
    } else {
        if shift > 5 {
            return None;
        }
        let power = numerator.checked_shl(shift as u32)?;
        (power, i128::from(exponent) * i128::from(power))
    };
    if power > u64::from(f.fraction() + 1) {
        return None;
    }
    let limit = (1u64 << (f.fraction() + 1)) - 1;
    let mut result = 1u64;
    for _ in 0..power {
        result = result.checked_mul(odd)?;
        if result > limit {
            return None;
        }
    }
    Some(Wide::new(u128::from(result), result_exponent as i32 + 120, negative).pack(f, mode))
}

/// `pow`, with D829's fast path to nearest when `fast`.
pub(super) fn power_with(f: Format, x: u64, y: u64, mode: Rounding, fast: bool) -> Outcome {
    if y == (f.bias() as u64) << f.fraction() {
        return Outcome::exact(x);
    }
    let ax = f.magnitude(x);
    let ay = f.magnitude(y);
    let one = (f.bias() as u64) << f.fraction();
    if ay == f.infinity() {
        if ax == one {
            return Outcome::exact(one);
        }
        return Outcome::exact(if (ax > one) != f.negative(y) { f.infinity() } else { 0 });
    }
    let odd = integral_parity(f, y);
    let negative = f.negative(x) && odd == Some(true);
    if ax == 0 {
        if f.negative(y) {
            return Outcome::flags(f.signed(f.infinity(), negative), DIVZERO, Error::Pole);
        }
        return Outcome::exact(f.signed(0, negative));
    }
    if ax == f.infinity() {
        return Outcome::exact(f.signed(if f.negative(y) { 0 } else { f.infinity() }, negative));
    }
    if f.negative(x) && odd.is_none() {
        return invalid(f);
    }
    let a = Wide::from_bits(f, ax);
    let b = Wide::from_bits(f, y);
    if ax == one {
        return Outcome::exact(f.signed(one, negative));
    }
    if a.mantissa == Q {
        let exponent = Wide::integer(a.exponent).mul(b);
        if exponent.exponent >= 14 {
            let result = Wide::ONE.scale(if exponent.negative { -10000 } else { 10000 });
            return result.pack_signed(f, mode, negative);
        }
        let n = exponent.to_scaled(0) as i32;
        if exponent.sub(Wide::integer(n)).mantissa == 0 {
            return Wide::ONE.scale(n).pack_signed(f, mode, negative);
        }
    }
    if let Some(out) = exact_dyadic_power(f, ax, y, mode, negative) {
        return out;
    }
    if fast
        && mode == Rounding::NearestEven
        && let Some(bits) = super::fast::pow_nearest(f, ax, y, super::fast::WINDOW)
    {
        return finish(f, Outcome::exact(f.signed(bits, negative)));
    }
    let mut result = if odd.is_some() && b.exponent <= 6 {
        let n = b.to_scaled(0) as i32;
        let mut remaining = n.unsigned_abs();
        let mut base = a;
        let mut accumulator = Wide::ONE;
        while remaining != 0 {
            if remaining & 1 != 0 {
                accumulator = accumulator.mul(base);
            }
            remaining >>= 1;
            if remaining != 0 {
                base = base.mul(base);
            }
        }
        if n < 0 { Wide::ONE.div(accumulator) } else { accumulator }
    } else {
        exp_wide(log_wide(a).mul(b))
    };
    if negative {
        result = result.negate();
    }
    let out = result.pack(f, mode);
    finish(f, out)
}

pub(super) fn elementary(f: Format, fun: Function, x: u64, y: u64, mode: Rounding) -> Outcome {
    elementary_with(f, fun, x, y, mode, true)
}

/// [`elementary`], with D829's fast paths to nearest when `fast`.
pub(super) fn elementary_with(f: Format, fun: Function, x: u64, y: u64, mode: Rounding, fast: bool) -> Outcome {
    let ax = f.magnitude(x);
    let ay = f.magnitude(y);
    let one = (f.bias() as u64) << f.fraction();
    let negative = f.negative(x);
    if fun == Function::Pow {
        return power_with(f, x, y, mode, fast);
    }
    if fun == Function::Hypot {
        if ax == 0 {
            return Outcome::exact(ay);
        }
        if ay == 0 {
            return Outcome::exact(ax);
        }
        let a = Wide::from_bits(f, ax);
        let b = Wide::from_bits(f, ay);
        // Both inputs are exact native values. Below half a native ULP the
        // strict positive correction still matters to upward overflow (D140).
        if (a.exponent - b.exponent).unsigned_abs() > (f.fraction() + 3) / 2 {
            let larger = ax.max(ay);
            let bits = larger + u64::from(mode == Rounding::Up);
            if bits == f.infinity() {
                return Outcome::flags(bits, super::OVERFLOW | super::INEXACT, Error::Overflow);
            }
            return finish(f, Outcome::exact(bits));
        }
        let out = a.mul(a).add(b.mul(b)).sqrt().pack(f, mode);
        let normal = 1 << f.fraction();
        if ax < normal && ay < normal && out.bits < normal {
            let x = u128::from(ax);
            let y = u128::from(ay);
            let result = u128::from(out.bits);
            if x * x + y * y == result * result {
                return Outcome::exact(out.bits);
            }
        }
        return finish(f, out);
    }
    if fun == Function::Atan2 {
        let sign = x & f.sign(); // first argument is y in atan2(y,x)
        if ax == 0 {
            if f.negative(y) {
                return finish(f, Wide::fixed(PI).scale(0).pack_signed(f, mode, negative));
            }
            return Outcome::exact(sign);
        }
        if ay == f.infinity() {
            if ax == f.infinity() {
                let angle =
                    if f.negative(y) { Wide::fixed(QUARTER_PI).mul(Wide::integer(3)) } else { Wide::fixed(QUARTER_PI) };
                return finish(f, angle.pack_signed(f, mode, negative));
            }
            if f.negative(y) {
                return finish(f, Wide::fixed(PI).pack_signed(f, mode, negative));
            }
            return Outcome::exact(sign);
        }
        if ay == 0 || ax == f.infinity() {
            return finish(f, Wide::fixed(HALF_PI).pack_signed(f, mode, negative));
        }
        // D829: the fixed-point path declines the ratios below 2^-60, which
        // include the tiny-ratio rule below.
        if fast
            && mode == Rounding::NearestEven
            && let Some(bits) = super::fast::atan2_nearest(f, x, y, super::fast::WINDOW)
        {
            return finish(f, Outcome::exact(bits));
        }
        let numerator = Wide::from_bits(f, x);
        let denominator = Wide::from_bits(f, y);
        let mut ratio = numerator.div(denominator);
        if !f.negative(y) && ratio.exponent < -64 {
            let (mx, _) = f.decode(x);
            let (my, _) = f.decode(y);
            let odd = my >> my.trailing_zeros();
            if mx % odd == 0 {
                ratio = Wide::new(ratio.mantissa - 1, ratio.exponent, ratio.negative);
            }
            return finish(f, ratio.pack(f, mode));
        }
        return finish(f, atan2_wide(numerator, denominator).pack(f, mode));
    }
    if matches!(fun, Function::Asin | Function::Acos | Function::Atanh) {
        if ax > one {
            return invalid(f);
        }
        if fun == Function::Atanh && ax == one {
            return Outcome::flags(f.signed(f.infinity(), negative), DIVZERO, Error::Pole);
        }
    }
    if fun == Function::Acosh && (negative || ax < one) {
        return invalid(f);
    }
    if ax == 0 {
        return match fun {
            Function::Acos => finish(f, Wide::fixed(HALF_PI).pack(f, mode)),
            Function::Cosh => Outcome::exact(one),
            _ => Outcome::exact(x),
        };
    }
    if ax == f.infinity() {
        return match fun {
            Function::Atan => finish(f, Wide::fixed(HALF_PI).pack_signed(f, mode, negative)),
            Function::Tanh => Outcome::exact(f.signed(one, negative)),
            Function::Cosh => Outcome::exact(ax),
            _ => Outcome::exact(x),
        };
    }
    if ax < ((f.bias() - ((f.fraction() as i32 + 6) / 2)) as u64) << f.fraction() {
        match fun {
            Function::Atan | Function::Asinh | Function::Tanh => {
                return super::exponential::tiny_odd(f, x, false, mode);
            }
            Function::Asin | Function::Sinh | Function::Atanh => return super::exponential::tiny_odd(f, x, true, mode),
            _ => {}
        }
    }
    if fast && mode == Rounding::NearestEven {
        let bits = match fun {
            Function::Atan => super::fast::atan_nearest(f, x, super::fast::WINDOW),
            Function::Asin | Function::Acos => super::fast::inverse_sine_nearest(f, fun, x, super::fast::WINDOW),
            _ => None,
        };
        if let Some(bits) = bits {
            return finish(f, Outcome::exact(bits));
        }
    }
    let a = Wide::from_bits(f, ax);
    let result = match fun {
        Function::Atan => atan_wide(a),
        Function::Asin | Function::Acos => {
            if fun == Function::Acos && x == one {
                return Outcome::exact(0);
            }
            let root = Wide::ONE.sub(a).mul(Wide::ONE.add(a)).sqrt();
            if fun == Function::Asin { atan2_wide(a, root) } else { atan2_wide(root, Wide::from_bits(f, x)) }
        }
        Function::Cbrt => {
            let exponent = a.exponent.div_euclid(3);
            let part = Wide { exponent: a.exponent.rem_euclid(3), ..a };
            let mut root = Wide::ONE;
            for _ in 0..16 {
                root = root.scale(1).add(part.div(root.mul(root))).div_int(3);
            }
            root.scale(exponent)
        }
        Function::Sinh | Function::Cosh | Function::Tanh => {
            if fun == Function::Tanh && a.exponent >= 6 {
                let inside = if negative {
                    matches!(mode, Rounding::Up | Rounding::TowardZero)
                } else {
                    matches!(mode, Rounding::Down | Rounding::TowardZero)
                };
                return Outcome::flags(f.signed(one - u64::from(inside), negative), super::INEXACT, Error::None);
            }
            let (sinh, cosh) = hyperbolic(a);
            match fun {
                Function::Sinh => sinh,
                Function::Cosh => cosh,
                _ => sinh.div(cosh),
            }
        }
        Function::Asinh => {
            if a.exponent < -1 {
                odd_series(a.div(Wide::ONE.add(a.mul(a)).sqrt()), false)
            } else {
                log_wide(a.add(Wide::ONE.add(a.mul(a)).sqrt()))
            }
        }
        Function::Acosh => {
            if x == one {
                return Outcome::exact(0);
            }
            log_wide(a.add(a.sub(Wide::ONE).mul(a.add(Wide::ONE)).sqrt()))
        }
        Function::Atanh => {
            if a.exponent < -1 {
                odd_series(a, false)
            } else {
                log_wide(Wide::ONE.add(a).div(Wide::ONE.sub(a))).scale(-1)
            }
        }
        _ => unreachable!(),
    };
    let signed = if negative && !matches!(fun, Function::Acos | Function::Acosh | Function::Cosh) {
        result.negate()
    } else {
        result
    };
    finish(f, signed.pack(f, mode))
}
