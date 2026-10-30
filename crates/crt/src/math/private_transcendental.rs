//! Documented private base/quadrant numeric contracts, D153.
//! Windows-specific private error/handler corners remain partial evidence.
use super::{Environment, Error, Format, Function, INEXACT, Outcome, Rounding, UNDERFLOW};

fn finish(format: Format, mut outcome: Outcome, environment: Environment) -> Outcome {
    if environment.ftz && format.is_subnormal(outcome.bits) {
        outcome.bits &= format.sign();
        outcome.flags |= UNDERFLOW | INEXACT;
        outcome.error = Error::Underflow;
    }
    outcome
}

pub fn logarithm(format: Format, bits: u64, base: i32, environment: Environment) -> Outcome {
    if let Some(outcome) = super::nan(format, &[bits]) {
        return outcome;
    }
    let function = if base == 0 { Function::Log } else { Function::Log10 };
    finish(
        format,
        super::logarithm::logarithm(format, function, environment.input(format, bits), environment.rounding),
        environment,
    )
}

pub fn sine(format: Format, bits: u64, quadrant: u32, environment: Environment) -> Outcome {
    if let Some(outcome) = super::nan(format, &[bits]) {
        return outcome;
    }
    let negative = quadrant & 2 != 0;
    let function = if quadrant & 1 == 0 { Function::Sin } else { Function::Cos };
    let rounding = if negative {
        match environment.rounding {
            Rounding::Down => Rounding::Up,
            Rounding::Up => Rounding::Down,
            other => other,
        }
    } else {
        environment.rounding
    };
    let mut outcome = super::circular::circular(format, function, environment.input(format, bits), rounding);
    // Preserve generated/propagated NaN policy independently of quadrant sign.
    if negative && !format.is_nan(outcome.bits) {
        outcome.bits ^= format.sign();
    }
    finish(format, outcome, environment)
}
