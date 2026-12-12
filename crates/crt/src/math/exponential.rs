//! Independent exponential series and integer range reduction, D127.
use super::logarithm_constants::LN2;
use super::wide::Wide;
use super::{Error, Format, Function, INEXACT, Outcome, Rounding, UNDERFLOW};

/// For finite x. Range sentinels are packed by the existing directed packer.
pub(super) fn exp_wide(x: Wide) -> Wide {
    if x.mantissa == 0 {
        return Wide::ONE;
    }
    if x.exponent > 12 {
        return Wide::ONE.scale(if x.negative { -10000 } else { 10000 });
    }
    let ln2 = Wide::fixed(LN2);
    let mut k = x.div(ln2).to_scaled(0) as i32;
    let mut r = x.sub(ln2.mul(Wide::integer(k)));
    if r.cmp_abs(ln2.scale(-1)) == core::cmp::Ordering::Greater {
        k += if r.negative { -1 } else { 1 };
        r = x.sub(ln2.mul(Wide::integer(k)));
    }
    let mut term = Wide::ONE;
    let mut sum = Wide::ONE;
    for j in 1..=48 {
        term = term.mul(r).div_int(j);
        let next = sum.add(term);
        if next == sum {
            break;
        }
        sum = next;
    }
    sum.scale(k)
}

pub(super) fn exp2_wide(x: Wide) -> Wide {
    if x.mantissa == 0 {
        return Wide::ONE;
    }
    if x.exponent > 12 {
        return Wide::ONE.scale(if x.negative { -10000 } else { 10000 });
    }
    let k = x.to_scaled(0) as i32;
    let remainder = x.sub(Wide::integer(k));
    exp_wide(remainder.mul(Wide::fixed(LN2))).scale(k)
}

pub(super) fn finish(f: Format, mut out: Outcome) -> Outcome {
    out.flags |= INEXACT;
    if f.magnitude(out.bits) < 1 << f.fraction() {
        out.flags |= UNDERFLOW;
        out.error = Error::Underflow;
    }
    out
}

/// Directed rounding of a proven nonzero correction smaller than half an ULP.
pub(super) fn tiny_odd(f: Format, x: u64, increases: bool, mode: Rounding) -> Outcome {
    let negative = f.negative(x);
    let toward_larger_magnitude =
        matches!(mode, Rounding::Down) && negative || matches!(mode, Rounding::Up) && !negative;
    let toward_smaller_magnitude = matches!(mode, Rounding::TowardZero)
        || matches!(mode, Rounding::Down) && !negative
        || matches!(mode, Rounding::Up) && negative;
    let bits = if increases && toward_larger_magnitude {
        x + 1
    } else if !increases && toward_smaller_magnitude {
        x - 1
    } else {
        x
    };
    finish(f, Outcome::exact(bits))
}

pub(super) fn exponential(f: Format, fun: Function, x: u64, mode: Rounding) -> Outcome {
    // D829: `expf` to nearest from the Q62 path first.
    if fun == Function::Exp
        && mode == Rounding::NearestEven
        && matches!(f, Format::Binary32)
        && super::fast::single_on()
        && let Some(bits) = super::fast::exp_single(x, super::fast::WINDOW)
    {
        return finish(f, Outcome::exact(bits));
    }
    // Binary64 `exp` to nearest from the 64-bit first tier (`fast::double`).
    if fun == Function::Exp
        && mode == Rounding::NearestEven
        && matches!(f, Format::Binary64)
        && super::fast::double_on()
        && let Some(bits) = super::fast::exp_double(x, super::fast::WINDOW)
    {
        return super::exp_fast::outcome(bits);
    }
    // D827: `exp` to nearest from the fixed-point path when its error bound
    // decides the rounding; the same bits as the series below.
    if fun == Function::Exp
        && mode == Rounding::NearestEven
        && let Some(bits) = super::exp_fast::exp_nearest(f, x, super::exp_fast::WINDOW)
    {
        return super::exp_fast::outcome(bits);
    }
    // D829: `exp2` to nearest, not an integer, from the fixed-point path.
    if fun == Function::Exp2
        && mode == Rounding::NearestEven
        && let Some(bits) = super::fast::exp2_nearest(f, x, super::fast::WINDOW)
    {
        return finish(f, Outcome::exact(bits));
    }
    exponential_series(f, fun, x, mode)
}

/// [`exponential`] by the series, for every input.
pub(super) fn exponential_series(f: Format, fun: Function, x: u64, mode: Rounding) -> Outcome {
    let magnitude = f.magnitude(x);
    let negative = f.negative(x);
    let one = (f.bias() as u64) << f.fraction();
    let minus_one = one | f.sign();
    if magnitude == 0 {
        return Outcome::exact(if fun == Function::Expm1 { x } else { one });
    }
    if magnitude == f.infinity() {
        return Outcome::exact(if negative { if fun == Function::Expm1 { minus_one } else { 0 } } else { x });
    }
    if magnitude < ((f.bias() - 54) as u64) << f.fraction() {
        if fun == Function::Expm1 {
            let upward = mode == Rounding::Up || (mode == Rounding::TowardZero && negative);
            let result = if upward { if negative { x - 1 } else { x + 1 } } else { x };
            return finish(f, Outcome::exact(result));
        }
        let bits = if negative {
            if matches!(mode, Rounding::Down | Rounding::TowardZero) { one - 1 } else { one }
        } else if mode == Rounding::Up {
            one + 1
        } else {
            one
        };
        return Outcome::flags(bits, INEXACT, Error::None);
    }
    let value = Wide::from_bits(f, x);
    if fun == Function::Expm1 && negative && value.exponent >= 7 {
        let bits = if matches!(mode, Rounding::Up | Rounding::TowardZero) { minus_one - 1 } else { minus_one };
        return Outcome::flags(bits, INEXACT, Error::None);
    }
    if fun == Function::Exp2 {
        let out = exp2_wide(value).pack(f, mode);
        if value.exponent <= 12 && value.sub(Wide::integer(value.to_scaled(0) as i32)).mantissa == 0 {
            return out;
        }
        return finish(f, out);
    }
    let result = if fun == Function::Expm1 {
        if value.exponent < -1 {
            let mut sum = value;
            let mut term = value;
            for j in 2..=48 {
                term = term.mul(value).div_int(j);
                let next = sum.add(term);
                if next == sum {
                    break;
                }
                sum = next;
            }
            sum
        } else {
            exp_wide(value).sub(Wide::ONE)
        }
    } else {
        exp_wide(value)
    };
    finish(f, result.pack(f, mode))
}
