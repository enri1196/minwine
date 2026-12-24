//! Safe adaptation of the exact CRT core to the permitted instruction module.

use crate::intrinsics;
use crt::math::{self, Environment, Format, Function, Operations, Outcome, Rounding};

struct Sse2;

impl Operations for Sse2 {
    fn sqrt(&self, format: Format, bits: u64, rounding: Rounding) -> Outcome {
        let mode = match rounding {
            Rounding::Down => 1,
            Rounding::Up => 2,
            Rounding::TowardZero => 3,
            _ => 0,
        };
        let (bits, flags) = intrinsics::sqrt(bits, format == Format::Binary32, mode);
        Outcome { flags, ..Outcome::exact(bits) }
    }
}

pub fn evaluate(format: Format, function: Function, args: [u64; 3], integer: i32) -> Outcome {
    math::evaluate(format, function, args, integer, Environment::from_mxcsr(intrinsics::mxcsr()), &Sse2)
}

/// The Windows `_exception` ABI. The pointer sent to a registered handler is
/// to the adapter's live local, not guest-controlled Rust memory.
#[repr(C)]
#[derive(Debug)]
pub struct Exception {
    pub kind: i32,
    pub name: nt_types::Ptr,
    pub arg1: f64,
    pub arg2: f64,
    pub retval: f64,
}

pub fn error_kind(error: math::Error) -> i32 {
    match error {
        math::Error::None => 0,
        math::Error::Domain => 1,
        math::Error::Pole => 2,
        math::Error::Overflow => 3,
        math::Error::Underflow => 4,
    }
}
