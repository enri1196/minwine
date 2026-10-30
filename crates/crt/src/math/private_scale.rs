//! Exact documented numeric scaling/decomposition contracts, D156.
//! Private Windows state and unspecified secondary-output corners remain partial.
use super::{Environment, Error, Format, INEXACT, Outcome, UNDERFLOW};

pub fn scale(format: Format, bits: u64, exponent: i32, environment: Environment) -> Outcome {
    if let Some(outcome) = super::nan(format, &[bits]) {
        return outcome;
    }
    let input = environment.input(format, bits);
    if format.magnitude(input) == 0 || format.magnitude(input) == format.infinity() {
        return Outcome::exact(input);
    }
    let (mantissa, binary_exponent) = format.decode(input);
    let mut outcome = super::small(
        format,
        u128::from(mantissa),
        (i64::from(binary_exponent) + i64::from(exponent)).clamp(-8192, 8192) as i32,
        format.negative(input),
        environment.rounding,
    );
    if environment.ftz && format.is_subnormal(outcome.bits) {
        outcome.bits &= format.sign();
        outcome.flags |= UNDERFLOW | INEXACT;
        outcome.error = Error::Underflow;
    }
    outcome
}

pub fn unscale(format: Format, bits: u64) -> Outcome {
    if format.magnitude(bits) == 0 || format.magnitude(bits) >= format.infinity() {
        return Outcome::exact(bits);
    }
    super::decomposition(format, bits, false)
}

/// Candidate interpretation of "below binary exponent": truncate to2^exponent.
/// The Windows convention and effects remain partial evidence (D158).
pub fn integer(format: Format, bits: u64, exponent: i16) -> Outcome {
    if format.magnitude(bits) == 0 || format.magnitude(bits) >= format.infinity() {
        return Outcome::exact(bits);
    }
    let (mantissa, binary_exponent) = format.decode(bits);
    let cut = i32::from(exponent) - binary_exponent;
    if cut <= 0 {
        Outcome::exact(bits)
    } else if cut >= 64 {
        Outcome::exact(bits & format.sign())
    } else {
        super::small(
            format,
            u128::from((mantissa >> cut) << cut),
            binary_exponent,
            format.negative(bits),
            super::Rounding::NearestEven,
        )
    }
}
