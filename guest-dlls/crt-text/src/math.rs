//! The mathematics functions' errors (D123, D1329): `crt::math` computes, and
//! the calling runtime's `_matherr` function and `errno` get what went wrong.

use crt::math::{Error, Format, Function, Outcome, report};
use guest_common::intrinsics;
use guest_common::math::Exception;
use guest_common::ptr::{GuestPtr, Pod};

use crate::errno::{self, EDOM, ERANGE};
use crate::invalid;
use crate::runtime::Runtime;

/// The program's `_matherr` ("_matherr", Microsoft Learn): not 0 when it has
/// dealt with the error, with the result in the record.
pub type MathErr = extern "C" fn(GuestPtr<Exception>) -> i32;

/// `function` of `args` in `format`, an integer argument in `exponent`; a
/// report names `name`, which ends with a NUL.
pub fn run<R: Runtime>(st: R, format: Format, function: Function, args: [u64; 3], exponent: i32, name: &[u8]) -> u64 {
    let mut out = guest_common::math::evaluate(format, function, args, exponent);
    if function == Function::Logb && format.is_nan(args[0]) {
        out.error = Error::Domain;
    }
    // Learn, "exp": an infinity raises the invalid flag; the native run shows
    // that it sets no errno.
    if !R::LEGACY && function == Function::Exp && format.magnitude(args[0]) == format.infinity() {
        out.flags |= crt::math::INVALID;
    }
    let runtime = report::Runtime { msvcrt: R::LEGACY, x86: cfg!(target_arch = "x86") };
    report::settle(runtime, format, function, args, &mut out);
    // Microsoft specifies no errno error return for erf, including tiny results.
    if function == Function::Erf {
        out.error = Error::None;
    }
    finish(st, format, function, args, exponent, name, out)
}

/// Report the error of `out`, if it has one, and give the function's result.
pub fn finish(
    st: impl Runtime,
    format: Format,
    function: Function,
    args: [u64; 3],
    exponent: i32,
    name: &[u8],
    out: Outcome,
) -> u64 {
    // D829: the second argument is only for a `_matherr` report; no
    // conversion when there is none.
    let arg2 = if out.error == Error::None {
        0.0
    } else if function.takes_exponent() || function.takes_order() {
        f64::from(exponent)
    } else {
        f64::from_bits(crt::math::convert(format, Format::Binary64, args[1], crt::math::Environment::NEAREST).bits)
    };
    finish_with_arg2(st, format, function, args, name, out, arg2)
}

/// [`finish`] with the report's second argument.
pub fn finish_with_arg2(
    st: impl Runtime,
    format: Format,
    function: Function,
    args: [u64; 3],
    name: &[u8],
    mut out: Outcome,
    arg2: f64,
) -> u64 {
    if out.error != Error::None {
        let mut handled = false;
        if function != Function::Nextafter
            && let Some(handler) = st.user_matherr().get()
        {
            let number = |bits| {
                f64::from_bits(crt::math::convert(format, Format::Binary64, bits, crt::math::Environment::NEAREST).bits)
            };
            let mut exception = Exception {
                kind: guest_common::math::error_kind(out.error),
                name: nt_types::narrow(name.as_ptr() as u64),
                arg1: number(args[0]),
                arg2,
                retval: if function.integer_width().is_some() {
                    f64::from_bits(crt::math::integer_as_double(out.bits))
                } else {
                    number(out.bits)
                },
            };
            handled = handler.call((GuestPtr::of(&mut exception),)) != 0;
            if handled {
                out.bits = if let Some(width) = function.integer_width() {
                    let converted = crt::math::integer_from_double(
                        exception.retval.to_bits(),
                        width,
                        crt::math::Environment::from_mxcsr(intrinsics::mxcsr()),
                    );
                    out.flags |= converted.flags;
                    converted.bits
                } else if format == Format::Binary32 {
                    let converted = crt::math::convert(
                        Format::Binary64,
                        Format::Binary32,
                        exception.retval.to_bits(),
                        crt::math::Environment::from_mxcsr(intrinsics::mxcsr()),
                    );
                    out.flags |= converted.flags;
                    converted.bits
                } else {
                    exception.retval.to_bits()
                };
            }
        }
        if !handled {
            errno::set_in(st, if out.error == Error::Domain { EDOM } else { ERANGE });
        }
    }
    intrinsics::publish(out.flags);
    out.bits
}

/// `double` or `float`.
pub trait Float: Pod {
    const FORMAT: Format;
    fn bits(self) -> u64;
    fn of(bits: u64) -> Self;
}

impl Float for f64 {
    const FORMAT: Format = Format::Binary64;

    fn bits(self) -> u64 {
        self.to_bits()
    }

    fn of(bits: u64) -> f64 {
        f64::from_bits(bits)
    }
}

impl Float for f32 {
    const FORMAT: Format = Format::Binary32;

    fn bits(self) -> u64 {
        self.to_bits().into()
    }

    fn of(bits: u64) -> f32 {
        f32::from_bits(bits as u32)
    }
}

/// `modf` and `modff`: the fraction of `x`, its whole part at `output`. NULL
/// is an invalid parameter.
pub fn modf<T: Float>(st: impl Runtime, x: T, output: GuestPtr<T>) -> T {
    if output.is_null() {
        return invalid::fail_in(st, T::of(0));
    }
    let out = guest_common::math::evaluate(T::FORMAT, Function::Modf, [x.bits(), 0, 0], 0);
    output.write(T::of(out.extra));
    intrinsics::publish(out.flags);
    T::of(out.bits)
}

/// `frexp`: the mantissa of `x`, its exponent at `output`. NULL is an invalid
/// parameter.
pub fn frexp(st: impl Runtime, x: f64, output: GuestPtr<i32>) -> f64 {
    if output.is_null() {
        return invalid::fail_in(st, 0.0);
    }
    let out = guest_common::math::evaluate(Format::Binary64, Function::Frexp, [x.to_bits(), 0, 0], 0);
    output.write(out.integer as i32);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}
