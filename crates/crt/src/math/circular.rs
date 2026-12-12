//! Relative full-product circular reduction and independent Taylor kernels, D129.
use super::exponential::finish;
use super::wide::Wide;
use super::{Environment, Format, Function, Outcome, Rounding, convert, invalid};

pub(super) fn sincos_wide(r: Wide) -> (Wide, Wide) {
    let square = r.mul(r).negate();
    let mut sin = r;
    let mut cos = Wide::ONE;
    let mut odd = r;
    let mut even = Wide::ONE;
    for j in 1..32 {
        odd = odd.mul(square).div_int((2 * j) * (2 * j + 1));
        even = even.mul(square).div_int((2 * j - 1) * (2 * j));
        sin = sin.add(odd);
        cos = cos.add(even);
    }
    (sin, cos)
}

pub(super) fn circular(f: Format, fun: Function, x: u64, mode: Rounding) -> Outcome {
    circular_with(f, fun, x, mode, true)
}

/// [`circular`], with D829's fast path to nearest when `fast`.
pub(super) fn circular_with(f: Format, fun: Function, x: u64, mode: Rounding, fast: bool) -> Outcome {
    if f.magnitude(x) == f.infinity() {
        return invalid(f);
    }
    if f.magnitude(x) == 0 {
        return Outcome::exact(if fun == Function::Cos { (f.bias() as u64) << f.fraction() } else { x });
    }
    if f.magnitude(x) < ((f.bias() - ((f.fraction() as i32 + 6) / 2)) as u64) << f.fraction() {
        if fun == Function::Cos {
            let one = (f.bias() as u64) << f.fraction();
            let bits = one - u64::from(matches!(mode, Rounding::Down | Rounding::TowardZero));
            return Outcome::flags(bits, super::INEXACT, super::Error::None);
        }
        return super::exponential::tiny_odd(f, x, fun == Function::Tan, mode);
    }
    let bits = convert(f, Format::Binary64, x, Environment::NEAREST).bits;
    if fast
        && mode == Rounding::NearestEven
        && let Some(out) = super::fast::circular_nearest(f, fun, bits, super::fast::WINDOW)
    {
        return finish(f, Outcome::exact(out));
    }
    let Ok((quadrant, r)) = super::reduction::radians(bits) else {
        // Never guess a quadrant. The D129 interval/CF proof excludes this
        // structural failure for finite inputs; any occurrence fails sampling.
        return invalid(f);
    };
    let (s, c) = sincos_wide(r);
    let (sin, cos) = match quadrant {
        0 => (s, c),
        1 => (c, s.negate()),
        2 => (s.negate(), c.negate()),
        _ => (c.negate(), s),
    };
    let result = match fun {
        Function::Sin => sin,
        Function::Cos => cos,
        _ => sin.div(cos),
    };
    finish(f, result.pack(f, mode))
}
