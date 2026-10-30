//! Original real gamma/log-gamma kernels and rational Stirling coefficients, D137.
use super::{
    DIVZERO, Error, Format, Function, INEXACT, Outcome, Rounding,
    circular::sincos_wide,
    elementary::log_wide,
    elementary_constants::PI,
    exponential::{exp_wide, finish},
    gamma_constants::{HALF_LN_TWO_PI, LN_PI, STIRLING},
    invalid,
    wide::Wide,
};

fn positive_log(mut x: Wide) -> Wide {
    let mut product = Wide::ONE;
    let mut shifted = false;
    while x.exponent < 4 {
        product = product.mul(x);
        shifted = true;
        x = x.add(Wide::ONE);
    }
    let correction = if shifted { log_wide(product) } else { Wide::ZERO };
    let inverse = Wide::ONE.div(x);
    let square = inverse.mul(inverse);
    let mut power = inverse;
    let mut series = Wide::ZERO;
    for (mantissa, exponent, negative) in STIRLING {
        series = series.add(Wide::new(mantissa, exponent, negative).mul(power));
        power = power.mul(square);
    }
    x.sub(Wide::ONE.scale(-1)).mul(log_wide(x)).sub(x).add(Wide::fixed(HALF_LN_TWO_PI)).add(series).sub(correction)
}

fn fraction_and_odd(x: Wide) -> (Wide, bool) {
    if x.exponent >= 52 {
        return (Wide::ZERO, false);
    }
    let integer = x.to_scaled(0);
    (x.sub(Wide::new(integer as u128, 120, false)), integer & 1 != 0)
}

fn sine_pi_fraction(mut fraction: Wide) -> Wide {
    let half = Wide::ONE.scale(-1);
    if fraction.cmp_abs(half).is_gt() {
        fraction = Wide::ONE.sub(fraction);
    }
    if fraction.cmp_abs(half.scale(-1)).is_gt() {
        sincos_wide(half.sub(fraction).mul(Wide::fixed(PI))).1
    } else {
        sincos_wide(fraction.mul(Wide::fixed(PI))).0
    }
}

pub(super) fn gamma(f: Format, fun: Function, bits: u64, mode: Rounding) -> Outcome {
    let magnitude = f.magnitude(bits);
    let logarithm = fun == Function::Lgamma;
    let negative = f.negative(bits);
    if magnitude == 0 {
        return Outcome::flags(f.signed(f.infinity(), negative && !logarithm), DIVZERO, Error::Pole);
    }
    if magnitude == f.infinity() {
        return if negative && !logarithm { invalid(f) } else { Outcome::exact(f.infinity()) };
    }
    let x = Wide::from_bits(f, magnitude);
    let (fraction, odd) = fraction_and_odd(x);
    if negative && fraction.mantissa == 0 {
        return if logarithm { Outcome::flags(f.infinity(), DIVZERO, Error::Pole) } else { invalid(f) };
    }
    let one = (f.bias() as u64) << f.fraction();
    if !negative && logarithm && (bits == one || bits == one + (1 << f.fraction())) {
        return Outcome::exact(0);
    }
    if !negative && !logarithm && fraction.mantissa == 0 {
        if x.exponent >= 8 || x.to_scaled(0) >= 172 {
            return Wide::ONE.scale(10000).pack(f, mode);
        }
        let n = x.to_scaled(0) as i32;
        let mut product = Wide::ONE;
        for k in 2..n {
            product = product.mul(Wide::integer(k));
        }
        let mut out = product.pack(f, mode);
        if n > if f == Format::Binary64 { 23 } else { 14 } {
            out.flags |= INEXACT;
        }
        return out;
    }
    if x.exponent < -64 {
        let value = if logarithm { log_wide(x).negate() } else { Wide::ONE.div(x) };
        return finish(f, value.pack_signed(f, mode, negative && !logarithm));
    }
    let positive = positive_log(x);
    let log_value = if negative {
        Wide::fixed(LN_PI).sub(log_wide(x)).sub(log_wide(sine_pi_fraction(fraction))).sub(positive)
    } else {
        positive
    };
    if logarithm {
        finish(f, log_value.pack(f, mode))
    } else {
        finish(f, exp_wide(log_value).pack_signed(f, mode, negative && !odd))
    }
}
