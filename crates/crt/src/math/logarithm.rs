//! Independently derived integer logarithms (D126). See tools/math/README.md.
use super::fixed::{divide, multiply};
use super::logarithm_constants::{INV_LN2, INV_LN10, LN2, LOG10_2};
use super::{Big, DIVZERO, Error, Format, Function, INEXACT, Outcome, Rounding, UNDERFLOW, invalid, small};

const Q: i128 = 1 << 120;

fn kernel(m: i128) -> i128 {
    let t = divide(m - Q, m + Q);
    let square = multiply(t, t);
    let mut term = t;
    let mut sum = t;
    for j in 1..40 {
        term = multiply(term, square);
        if term == 0 {
            break;
        }
        sum += term / (2 * j + 1);
    }
    2 * sum
}

fn inexact(f: Format, mut out: Outcome) -> Outcome {
    out.flags |= INEXACT;
    if f.magnitude(out.bits) < 1 << f.fraction() {
        out.flags |= UNDERFLOW;
        out.error = Error::Underflow;
    }
    out
}

fn rounded(f: Format, value: i128, fractional: i32, mode: Rounding) -> Outcome {
    inexact(f, small(f, value.unsigned_abs(), -fractional, value < 0, mode))
}

/// Normalize an exact positive integer times 2^exponent without discarding
/// cancellation bits. The only truncated bits are below the 120-bit kernel.
fn normalized(value: &Big, exponent: i32) -> (i128, i32) {
    let bits = value.bits();
    let mut k = bits as i32 - 1 + exponent;
    let mut m = if bits <= 121 {
        ((u128::from(value.shifted(64)) << 64) | u128::from(value.shifted(0))) << (121 - bits)
    } else {
        let cut = bits - 121;
        (u128::from(value.shifted(cut + 64)) << 64) | u128::from(value.shifted(cut))
    } as i128;
    if m >= 3 * Q / 2 {
        m >>= 1;
        k += 1;
    }
    (m, k)
}

pub(super) fn logarithm(f: Format, fun: Function, x: u64, mode: Rounding) -> Outcome {
    logarithm_with(f, fun, x, mode, true)
}

/// [`logarithm`], with D829's fast path for `log`, `log2` and `log10` to
/// nearest when `fast` (the tests compare both).
pub(super) fn logarithm_with(f: Format, fun: Function, x: u64, mode: Rounding, fast: bool) -> Outcome {
    let one = (f.bias() as u64) << f.fraction();
    let magnitude = f.magnitude(x);
    let neg = f.negative(x);
    let plus_one = fun == Function::Log1p;
    if plus_one && magnitude == 0 {
        return Outcome::exact(x);
    }
    if (!plus_one && magnitude == 0) || (plus_one && x == (f.sign() | one)) {
        return Outcome::flags(f.sign() | f.infinity(), DIVZERO, Error::Pole);
    }
    if neg && (!plus_one || magnitude > one) {
        return invalid(f);
    }
    if magnitude == f.infinity() {
        return Outcome::exact(x);
    }
    if !plus_one && x == one {
        return Outcome::exact(0);
    }
    // Microsoft's public log1p table specifies identity on denormals with
    // underflow, and no errno report (D126). This precedes normal arithmetic.
    if plus_one && f.is_subnormal(x) {
        return Outcome::flags(x, UNDERFLOW | INEXACT, Error::None);
    }
    // For tiny nonzero x, -x^2/2 bounds the sign of log1p(x)-x;
    // its magnitude is strictly below half an ULP. Preserve sign at zero.
    if plus_one && magnitude < ((f.bias() - 54) as u64) << f.fraction() {
        let predecessor = mode == Rounding::Down || (mode == Rounding::TowardZero && !neg);
        let bits = if predecessor { if neg { x + 1 } else { x - 1 } } else { x };
        return inexact(f, Outcome::exact(bits));
    }
    // D829: the fixed-point path, except log2's exact powers of two.
    if fast
        && mode == Rounding::NearestEven
        && !plus_one
        && !(fun == Function::Log2 && f.normalized(x).0 == 1 << f.fraction())
        && let Some(bits) = super::fast::log_nearest(f, fun, x, super::fast::WINDOW)
    {
        return inexact(f, Outcome::exact(bits));
    }
    let (m, e) = f.decode(x);
    let (value, exponent) = if plus_one {
        let exponent = e.min(0);
        let mut value = Big::new(1, (-exponent) as usize);
        let input = Big::new(u128::from(m), (e - exponent) as usize);
        if neg {
            value.sub(&input);
        } else {
            value.add(&input);
        }
        (value, exponent)
    } else {
        (Big::new(u128::from(m), 0), e)
    };
    let (mantissa, k) = normalized(&value, exponent);
    if fun == Function::Log2 && mantissa == Q {
        return small(f, u128::from(k.unsigned_abs()), 0, k < 0, mode);
    }
    let log_m = kernel(mantissa);
    let converted = match fun {
        Function::Log2 => multiply(log_m, INV_LN2),
        Function::Log10 => multiply(log_m, INV_LN10),
        _ => log_m,
    };
    if k == 0 {
        return rounded(f, converted, 120, mode);
    }
    // A nonzero k implies |log(x)| >= log(4/3). Reducing the
    // accumulator to Q108 leaves ample room for the entire exponent range.
    let constant = match fun {
        Function::Log2 => Q,
        Function::Log10 => LOG10_2,
        _ => LN2,
    };
    rounded(f, (converted >> 12) + i128::from(k) * (constant >> 12), 108, mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_products_and_quotients_have_independent_integer_checks() {
        assert_eq!(multiply(Q / 2, Q / 2), Q / 4);
        assert_eq!(multiply(-Q / 2, Q / 2), -Q / 4);
        assert_eq!(multiply(Q - 1, Q - 1), Q - 2);
        assert_eq!(divide(Q / 2, Q), Q / 2);
        assert_eq!(divide(-Q / 2, Q), -Q / 2);
        assert_eq!(divide(1, Q), 1);
        assert_eq!(kernel(Q), 0);
    }
}
