//! Original erf/erfc series and positive continued fraction, D133.
use super::error_constants::INV_SQRT_PI;
use super::exponential::{exp_wide, finish};
use super::wide::Wide;
use super::{Error, Format, Function, INEXACT, Outcome, Rounding};

fn erf_small(x: Wide) -> Wide {
    let square = x.mul(x).negate();
    let mut term = x;
    let mut sum = x;
    for n in 1..48 {
        term = term.mul(square).div_int(n);
        let next = sum.add(term.div_int(2 * n + 1));
        if next == sum {
            break;
        }
        sum = next;
    }
    sum.mul(Wide::fixed(INV_SQRT_PI)).scale(1)
}

fn erfc_tail(x: Wide) -> Wide {
    let depth = match x.exponent {
        0 => 1024,
        1 => 320,
        2 => 128,
        3 => 64,
        _ => 48,
    };
    let mut denominator = x;
    for n in (1..=depth).rev() {
        denominator = x.add(Wide::integer(n).scale(-1).div(denominator));
    }
    exp_wide(x.mul(x).negate()).mul(Wide::fixed(INV_SQRT_PI)).div(denominator)
}

pub(super) fn error_function(f: Format, fun: Function, bits: u64, mode: Rounding) -> Outcome {
    let magnitude = f.magnitude(bits);
    let negative = f.negative(bits);
    let complement = fun == Function::Erfc;
    let one = (f.bias() as u64) << f.fraction();
    let two = one + (1 << f.fraction());
    if magnitude == 0 {
        return Outcome::exact(if complement { one } else { bits });
    }
    if magnitude == f.infinity() {
        return Outcome::exact(if complement { if negative { two } else { 0 } } else { f.signed(one, negative) });
    }
    let x = Wide::from_bits(f, magnitude);
    if x.exponent >= 3 && (!complement || negative) {
        // erfc(8) < exp(-64)/(8*sqrt(pi)) < 2^-96. Keep the strict side.
        let interior = if complement {
            matches!(mode, Rounding::Down | Rounding::TowardZero)
        } else if negative {
            matches!(mode, Rounding::Up | Rounding::TowardZero)
        } else {
            matches!(mode, Rounding::Down | Rounding::TowardZero)
        };
        let result = if complement { two } else { one } - u64::from(interior);
        return Outcome::flags(if complement { result } else { f.signed(result, negative) }, INEXACT, Error::None);
    }
    if complement && x.exponent >= 5 {
        // erfc(32) < exp(-1024)/(32*sqrt(pi)) < 2^-1480.
        return finish(f, Outcome::exact(u64::from(mode == Rounding::Up)));
    }
    if complement && x.exponent < -60 {
        let result = if negative {
            one + u64::from(mode == Rounding::Up)
        } else {
            one - u64::from(matches!(mode, Rounding::Down | Rounding::TowardZero))
        };
        return Outcome::flags(result, INEXACT, Error::None);
    }
    let result = if x.exponent < 0 {
        let erf = erf_small(x);
        if complement {
            if negative { Wide::ONE.add(erf) } else { Wide::ONE.sub(erf) }
        } else if negative {
            erf.negate()
        } else {
            erf
        }
    } else {
        let erfc = erfc_tail(x);
        if complement {
            if negative { Wide::integer(2).sub(erfc) } else { erfc }
        } else {
            let erf = Wide::ONE.sub(erfc);
            if negative { erf.negate() } else { erf }
        }
    };
    finish(f, result.pack(f, mode))
}
