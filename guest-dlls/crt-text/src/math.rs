//! The mathematics functions' errors (D123, D1329): `crt::math` computes, and
//! the calling runtime's `_matherr` function and `errno` get what went wrong.

use crt::math::{Error, Format, Function, Outcome};
use guest_common::{intrinsics, ptr};

use crate::errno::{self, EDOM, ERANGE};
use crate::invalid;
use crate::runtime::Runtime;

/// `function` of `args` in `format`, an integer argument in `exponent`; a
/// report names `name`, which ends with a NUL.
pub fn run<R: Runtime>(st: R, format: Format, function: Function, args: [u64; 3], exponent: i32, name: &[u8]) -> u64 {
    let mut out = guest_common::math::evaluate(format, function, args, exponent);
    // Microsoft documents a domain report for sqrt of a quiet NaN too.
    if matches!(function, Function::Sqrt | Function::Logb | Function::Log | Function::Log10 | Function::Exp)
        && format.is_nan(args[0])
    {
        out.error = Error::Domain;
    }
    // msvcrt's `atan` and `tanh` do too, and its `exp` of an infinity reports
    // nothing (known only from Wine).
    if R::LEGACY && matches!(function, Function::Atan | Function::Tanh) && format.is_nan(args[0]) {
        out.error = Error::Domain;
    }
    if !R::LEGACY && function == Function::Exp && format.magnitude(args[0]) == format.infinity() {
        out.error = Error::Domain;
        out.flags |= crt::math::INVALID;
    }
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
        let handler = st.user_matherr();
        let mut handled = false;
        if handler != 0 && function != Function::Nextafter {
            let number = |bits| {
                f64::from_bits(crt::math::convert(format, Format::Binary64, bits, crt::math::Environment::NEAREST).bits)
            };
            let mut exception = guest_common::math::Exception {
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
            handled = ptr::cdecl::call1(handler, &mut exception as *mut _ as u64) as i32 != 0;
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

/// `modf` and `modff`: the fraction of `x`, its whole part at `output`. NULL
/// is an invalid parameter.
pub fn modf(st: impl Runtime, format: Format, x: u64, output: u64) -> u64 {
    if output == 0 {
        return invalid::fail_in(st, 0);
    }
    let out = guest_common::math::evaluate(format, Function::Modf, [x, 0, 0], 0);
    if format == Format::Binary64 {
        ptr::write_u64(output, out.extra);
    } else {
        ptr::write_u32(output, out.extra as u32);
    }
    intrinsics::publish(out.flags);
    out.bits
}

/// `frexp`: the mantissa of `x`, its exponent at `output`. NULL is an invalid
/// parameter.
pub fn frexp(st: impl Runtime, x: u64, output: u64) -> u64 {
    if output == 0 {
        return invalid::fail_in(st, 0);
    }
    let out = guest_common::math::evaluate(Format::Binary64, Function::Frexp, [x, 0, 0], 0);
    ptr::write_u32(output, out.integer as u32);
    intrinsics::publish(out.flags);
    out.bits
}
