//! Exact math export adapters (D123). Algorithms live in safe crt::math.

use crate::errno::{Ptd, State};
use crt::math::{Error, Format, Function};
use guest_common::{intrinsics, ptr};
use nt_types::Ptr;

#[unsafe(no_mangle)]
pub extern "C" fn scalbn(x: f64, exponent: i32) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Scalbn, [x.to_bits(), 0, 0], exponent, b"scalbn\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn scalbnf(x: f32, exponent: i32) -> f32 {
    f32::from_bits(
        run(Format::Binary32, Function::Scalbn, [u64::from(x.to_bits()), 0, 0], exponent, b"scalbnf\0") as u32
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn scalbln(x: f64, exponent: i32) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Scalbln, [x.to_bits(), 0, 0], exponent, b"scalbln\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn scalblnf(x: f32, exponent: i32) -> f32 {
    f32::from_bits(
        run(Format::Binary32, Function::Scalbln, [u64::from(x.to_bits()), 0, 0], exponent, b"scalblnf\0") as u32
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn _scalb(x: f64, exponent: i32) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Ldexp, [x.to_bits(), 0, 0], exponent, b"_scalb\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _scalbf(x: f32, exponent: i32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Ldexp, [u64::from(x.to_bits()), 0, 0], exponent, b"_scalbf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn logb(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Logb, [x.to_bits(), 0, 0], 0, b"logb\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn logbf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Logb, [u64::from(x.to_bits()), 0, 0], 0, b"logbf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn _logb(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Logb, [x.to_bits(), 0, 0], 0, b"_logb\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _logbf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Logb, [u64::from(x.to_bits()), 0, 0], 0, b"_logbf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn _chgsign(x: f64) -> f64 {
    f64::from_bits(crt::math::change_sign(Format::Binary64, x.to_bits()))
}

#[unsafe(no_mangle)]
pub extern "C" fn _chgsignf(x: f32) -> f32 {
    f32::from_bits(crt::math::change_sign(Format::Binary32, u64::from(x.to_bits())) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn _finite(x: f64) -> i32 {
    i32::from(crt::math::is_finite(Format::Binary64, x.to_bits()))
}

#[unsafe(no_mangle)]
pub extern "C" fn _finitef(x: f32) -> i32 {
    i32::from(crt::math::is_finite(Format::Binary32, u64::from(x.to_bits())))
}

#[unsafe(no_mangle)]
pub extern "C" fn _isnan(x: f64) -> i32 {
    i32::from(Format::Binary64.is_nan(x.to_bits()))
}

#[unsafe(no_mangle)]
pub extern "C" fn _isnanf(x: f32) -> i32 {
    i32::from(Format::Binary32.is_nan(u64::from(x.to_bits())))
}

fn run(format: Format, function: Function, args: [u64; 3], exponent: i32, name: &[u8]) -> u64 {
    run_in(format, function, args, exponent, name, State::App)
}

fn run_in(format: Format, function: Function, args: [u64; 3], exponent: i32, name: &[u8], state: State) -> u64 {
    let mut out = guest_common::math::evaluate(format, function, args, exponent);
    // Microsoft documents a domain report for sqrt of a quiet NaN too.
    if matches!(function, Function::Sqrt | Function::Logb | Function::Log | Function::Log10 | Function::Exp)
        && format.is_nan(args[0])
    {
        out.error = Error::Domain;
    }
    if function == Function::Exp && format.magnitude(args[0]) == format.infinity() {
        out.error = Error::Domain;
        out.flags |= crt::math::INVALID;
    }
    // Microsoft specifies no errno error return for erf, including tiny results.
    if function == Function::Erf {
        out.error = Error::None;
    }
    finish_outcome_in(format, function, args, exponent, name, out, state)
}

fn finish_outcome_in(
    format: Format,
    function: Function,
    args: [u64; 3],
    exponent: i32,
    name: &[u8],
    out: crt::math::Outcome,
    state: State,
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
    finish_outcome_for(format, function, args, name, out, arg2, state)
}

fn finish_outcome_with_arg2(
    format: Format,
    function: Function,
    args: [u64; 3],
    name: &[u8],
    out: crt::math::Outcome,
    arg2: f64,
) -> u64 {
    finish_outcome_for(format, function, args, name, out, arg2, State::App)
}

fn finish_outcome_for(
    format: Format,
    function: Function,
    args: [u64; 3],
    name: &[u8],
    mut out: crt::math::Outcome,
    arg2: f64,
    state: State,
) -> u64 {
    if out.error != Error::None {
        let handler = if state == State::App { crate::startup::user_matherr() } else { 0 };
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
            crate::errno::set_in(state, if out.error == Error::Domain { 33 } else { crate::errno::ERANGE });
        }
    }
    intrinsics::publish(out.flags);
    out.bits
}

#[unsafe(no_mangle)]
pub extern "C" fn sqrt(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Sqrt, [x.to_bits(), 0, 0], 0, b"sqrt\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn sqrtf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Sqrt, [u64::from(x.to_bits()), 0, 0], 0, b"sqrtf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn fma(x: f64, y: f64, z: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Fma, [x.to_bits(), y.to_bits(), z.to_bits()], 0, b"fma\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn fmaf(x: f32, y: f32, z: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Fma,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), u64::from(z.to_bits())],
        0,
        b"fmaf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn floor(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Floor, [x.to_bits(), 0, 0], 0, b"floor\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn floorf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Floor, [u64::from(x.to_bits()), 0, 0], 0, b"floorf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn ceil(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Ceil, [x.to_bits(), 0, 0], 0, b"ceil\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn ceilf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Ceil, [u64::from(x.to_bits()), 0, 0], 0, b"ceilf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn trunc(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Trunc, [x.to_bits(), 0, 0], 0, b"trunc\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn truncf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Trunc, [u64::from(x.to_bits()), 0, 0], 0, b"truncf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn round(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Round, [x.to_bits(), 0, 0], 0, b"round\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn roundf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Round, [u64::from(x.to_bits()), 0, 0], 0, b"roundf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn nearbyint(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Nearbyint, [x.to_bits(), 0, 0], 0, b"nearbyint\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn nearbyintf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Nearbyint, [u64::from(x.to_bits()), 0, 0], 0, b"nearbyintf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn rint(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Rint, [x.to_bits(), 0, 0], 0, b"rint\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn rintf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Rint, [u64::from(x.to_bits()), 0, 0], 0, b"rintf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn fmod(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Fmod, [x.to_bits(), y.to_bits(), 0], 0, b"fmod\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn fmodf(x: f32, y: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Fmod,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
        0,
        b"fmodf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn remainder(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Remainder, [x.to_bits(), y.to_bits(), 0], 0, b"remainder\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn remainderf(x: f32, y: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Remainder,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
        0,
        b"remainderf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn frexp(x: f64, output: Ptr) -> f64 {
    let output = nt_types::wide(output);
    if output == 0 {
        crate::invalid::parameter();
        crate::errno::set(crate::errno::EINVAL);
        return 0.0;
    }
    let out = guest_common::math::evaluate(Format::Binary64, Function::Frexp, [x.to_bits(), 0, 0], 0);
    ptr::write_u32(output, out.integer as u32);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn ldexp(x: f64, exponent: i32) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Ldexp, [x.to_bits(), 0, 0], exponent, b"ldexp\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn modf(x: f64, output: Ptr) -> f64 {
    let output = nt_types::wide(output);
    if output == 0 {
        crate::invalid::parameter();
        crate::errno::set(crate::errno::EINVAL);
        return 0.0;
    }
    let out = guest_common::math::evaluate(Format::Binary64, Function::Modf, [x.to_bits(), 0, 0], 0);
    ptr::write_u64(output, out.extra);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn modff(x: f32, output: Ptr) -> f32 {
    let output = nt_types::wide(output);
    if output == 0 {
        crate::invalid::parameter();
        crate::errno::set(crate::errno::EINVAL);
        return 0.0;
    }
    let out = guest_common::math::evaluate(Format::Binary32, Function::Modf, [u64::from(x.to_bits()), 0, 0], 0);
    ptr::write_u32(output, out.extra as u32);
    intrinsics::publish(out.flags);
    f32::from_bits(out.bits as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn fmin(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Fmin, [x.to_bits(), y.to_bits(), 0], 0, b"fmin\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn fminf(x: f32, y: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Fmin,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
        0,
        b"fminf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn fmax(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Fmax, [x.to_bits(), y.to_bits(), 0], 0, b"fmax\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn fmaxf(x: f32, y: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Fmax,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
        0,
        b"fmaxf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn fdim(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Fdim, [x.to_bits(), y.to_bits(), 0], 0, b"fdim\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn fdimf(x: f32, y: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Fdim,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
        0,
        b"fdimf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn copysign(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Copysign, [x.to_bits(), y.to_bits(), 0], 0, b"copysign\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn copysignf(x: f32, y: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Copysign,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
        0,
        b"copysignf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn nextafter(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Nextafter, [x.to_bits(), y.to_bits(), 0], 0, b"nextafter\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn nextafterf(x: f32, y: f32) -> f32 {
    f32::from_bits(run(
        Format::Binary32,
        Function::Nextafter,
        [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
        0,
        b"nextafterf\0",
    ) as u32)
}

/// `double nexttoward(double x, long double y)` (D913): MSVC's `long
/// double` is `double`, so this is `nextafter` (C17 7.12.11.4), under its
/// own name.
#[unsafe(no_mangle)]
pub extern "C" fn nexttoward(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Nextafter, [x.to_bits(), y.to_bits(), 0], 0, b"nexttoward\0"))
}

/// `float nexttowardf(float x, long double y)` (D913, C17 7.12.11.4): `y`
/// stays a `double`. `x` equal to `y` gives `y` as a `float` (exact then,
/// its sign of zero kept); a NaN gives `nextafterf`'s NaN; otherwise the
/// next `float` from `x` in `y`'s direction, compared in double precision,
/// is `nextafterf` toward that infinity, with its overflow and underflow.
#[unsafe(no_mangle)]
pub extern "C" fn nexttowardf(x: f32, y: f64) -> f32 {
    let wide = f64::from(x);
    let target = if x.is_nan() || y.is_nan() {
        y as f32
    } else if wide == y {
        return y as f32;
    } else if wide < y {
        f32::INFINITY
    } else {
        f32::NEG_INFINITY
    };
    f32::from_bits(run(
        Format::Binary32,
        Function::Nextafter,
        [u64::from(x.to_bits()), u64::from(target.to_bits()), 0],
        0,
        b"nexttowardf\0",
    ) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn fabs(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Fabs, [x.to_bits(), 0, 0], 0, b"fabs\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn log(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Log, [x.to_bits(), 0, 0], 0, b"log\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn logf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Log, [u64::from(x.to_bits()), 0, 0], 0, b"logf\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn log2(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Log2, [x.to_bits(), 0, 0], 0, b"log2\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn log2f(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Log2, [u64::from(x.to_bits()), 0, 0], 0, b"log2f\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn log10(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Log10, [x.to_bits(), 0, 0], 0, b"log10\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn log10f(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Log10, [u64::from(x.to_bits()), 0, 0], 0, b"log10f\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn log1p(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Log1p, [x.to_bits(), 0, 0], 0, b"log1p\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn log1pf(x: f32) -> f32 {
    f32::from_bits(run(Format::Binary32, Function::Log1p, [u64::from(x.to_bits()), 0, 0], 0, b"log1pf\0") as u32)
}

/// `long double lgammal(long double x)` (D1178): MSVC's `long double` is
/// `double`, so this is `lgamma` under its own name.
#[unsafe(no_mangle)]
pub extern "C" fn lgammal(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Lgamma, [x.to_bits(), 0, 0], 0, b"lgammal\0"))
}

// D127-D129: only ABI/state adaptation; algorithms remain in safe crt::math.
macro_rules! scalar_export {
    ($name:ident,$single:ident,$function:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64) -> f64 {
            f64::from_bits(run(
                Format::Binary64,
                Function::$function,
                [x.to_bits(), 0, 0],
                0,
                concat!(stringify!($name), "\0").as_bytes(),
            ))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $single(x: f32) -> f32 {
            f32::from_bits(run(
                Format::Binary32,
                Function::$function,
                [u64::from(x.to_bits()), 0, 0],
                0,
                concat!(stringify!($single), "\0").as_bytes(),
            ) as u32)
        }
    };
}
macro_rules! binary_export {
    ($name:ident,$single:ident,$function:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64, y: f64) -> f64 {
            f64::from_bits(run(
                Format::Binary64,
                Function::$function,
                [x.to_bits(), y.to_bits(), 0],
                0,
                concat!(stringify!($name), "\0").as_bytes(),
            ))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $single(x: f32, y: f32) -> f32 {
            f32::from_bits(run(
                Format::Binary32,
                Function::$function,
                [u64::from(x.to_bits()), u64::from(y.to_bits()), 0],
                0,
                concat!(stringify!($single), "\0").as_bytes(),
            ) as u32)
        }
    };
}
scalar_export!(exp, expf, Exp);
scalar_export!(exp2, exp2f, Exp2);
scalar_export!(expm1, expm1f, Expm1);
scalar_export!(erf, erff, Erf);
scalar_export!(erfc, erfcf, Erfc);
scalar_export!(tgamma, tgammaf, Tgamma);
scalar_export!(lgamma, lgammaf, Lgamma);
scalar_export!(atan, atanf, Atan);
scalar_export!(asin, asinf, Asin);
scalar_export!(acos, acosf, Acos);
scalar_export!(cbrt, cbrtf, Cbrt);
scalar_export!(sinh, sinhf, Sinh);
scalar_export!(cosh, coshf, Cosh);
scalar_export!(tanh, tanhf, Tanh);
scalar_export!(asinh, asinhf, Asinh);
scalar_export!(acosh, acoshf, Acosh);
scalar_export!(atanh, atanhf, Atanh);
scalar_export!(sin, sinf, Sin);
scalar_export!(cos, cosf, Cos);
scalar_export!(tan, tanf, Tan);
binary_export!(atan2, atan2f, Atan2);
binary_export!(pow, powf, Pow);
binary_export!(hypot, _hypotf, Hypot);

#[unsafe(no_mangle)]
pub extern "C" fn _hypot(x: f64, y: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Hypot, [x.to_bits(), y.to_bits(), 0], 0, b"_hypot\0"))
}

macro_rules! integer_export {
    ($name:ident,$single:ident,$function:ident,$result:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64) -> $result {
            run(
                Format::Binary64,
                Function::$function,
                [x.to_bits(), 0, 0],
                0,
                concat!(stringify!($name), "\0").as_bytes(),
            ) as $result
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $single(x: f32) -> $result {
            run(
                Format::Binary32,
                Function::$function,
                [u64::from(x.to_bits()), 0, 0],
                0,
                concat!(stringify!($single), "\0").as_bytes(),
            ) as $result
        }
    };
}
integer_export!(ilogb, ilogbf, Ilogb, i32);
integer_export!(lrint, lrintf, Lrint, i32);
integer_export!(llrint, llrintf, Llrint, i64);
integer_export!(lround, lroundf, Lround, i32);
integer_export!(llround, llroundf, Llround, i64);

#[unsafe(no_mangle)]
pub extern "C" fn _fpclass(x: f64) -> i32 {
    crt::math::fpclass(Format::Binary64, x.to_bits())
}
#[unsafe(no_mangle)]
pub extern "C" fn _fpclassf(x: f32) -> i32 {
    crt::math::fpclass(Format::Binary32, u64::from(x.to_bits()))
}

#[unsafe(no_mangle)]
pub extern "C" fn remquo(x: f64, y: f64, output: Ptr) -> f64 {
    let output = nt_types::wide(output);
    if output == 0 {
        crate::invalid::parameter();
        crate::errno::set(crate::errno::EINVAL);
        return 0.0;
    }
    let outcome = guest_common::math::evaluate(Format::Binary64, Function::Remquo, [x.to_bits(), y.to_bits(), 0], 0);
    ptr::write_u32(output, outcome.integer as u32);
    // Use the existing error/handler boundary for the scalar return.
    f64::from_bits(run(Format::Binary64, Function::Remquo, [x.to_bits(), y.to_bits(), 0], 0, b"remquo\0"))
}
#[unsafe(no_mangle)]
pub extern "C" fn remquof(x: f32, y: f32, output: Ptr) -> f32 {
    let output = nt_types::wide(output);
    if output == 0 {
        crate::invalid::parameter();
        crate::errno::set(crate::errno::EINVAL);
        return 0.0;
    }
    let args = [u64::from(x.to_bits()), u64::from(y.to_bits()), 0];
    let outcome = guest_common::math::evaluate(Format::Binary32, Function::Remquo, args, 0);
    ptr::write_u32(output, outcome.integer as u32);
    f32::from_bits(run(Format::Binary32, Function::Remquo, args, 0, b"remquof\0") as u32)
}

fn construct_nan(format: Format, tag: u64) -> u64 {
    let token = if tag == 0 { &[][..] } else { ptr::bytes(tag, ptr::strlen(tag)) };
    crt::math::nan_payload(format, token)
}
#[unsafe(no_mangle)]
pub extern "C" fn nan(tag: Ptr) -> f64 {
    let tag = nt_types::wide(tag);
    f64::from_bits(construct_nan(Format::Binary64, tag))
}
#[unsafe(no_mangle)]
pub extern "C" fn nanf(tag: Ptr) -> f32 {
    let tag = nt_types::wide(tag);
    f32::from_bits(construct_nan(Format::Binary32, tag) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn abs(x: i32) -> i32 {
    x.wrapping_abs()
}
#[unsafe(no_mangle)]
pub extern "C" fn labs(x: i32) -> i32 {
    x.wrapping_abs()
}
#[unsafe(no_mangle)]
pub extern "C" fn llabs(x: i64) -> i64 {
    x.wrapping_abs()
}
#[unsafe(no_mangle)]
pub extern "C" fn imaxabs(x: i64) -> i64 {
    x.wrapping_abs()
}
#[unsafe(no_mangle)]
pub extern "C" fn _abs64(x: i64) -> i64 {
    x.wrapping_abs()
}

#[repr(C)]
pub struct Div32 {
    quotient: i32,
    remainder: i32,
}
#[repr(C)]
pub struct Div64 {
    quotient: i64,
    remainder: i64,
}
fn quotient32(x: i32, y: i32) -> Div32 {
    let Some((quotient, remainder)) = crt::math::quotient32(x, y) else {
        intrinsics::integer_divide_fault(i64::from(x), i64::from(y), false)
    };
    Div32 { quotient, remainder }
}
fn quotient64(x: i64, y: i64) -> Div64 {
    let Some((quotient, remainder)) = crt::math::quotient64(x, y) else { intrinsics::integer_divide_fault(x, y, true) };
    Div64 { quotient, remainder }
}
#[unsafe(no_mangle)]
pub extern "C" fn div(x: i32, y: i32) -> Div32 {
    quotient32(x, y)
}
#[unsafe(no_mangle)]
pub extern "C" fn ldiv(x: i32, y: i32) -> Div32 {
    quotient32(x, y)
}
#[unsafe(no_mangle)]
pub extern "C" fn lldiv(x: i64, y: i64) -> Div64 {
    quotient64(x, y)
}
#[unsafe(no_mangle)]
pub extern "C" fn imaxdiv(x: i64, y: i64) -> Div64 {
    quotient64(x, y)
}

/// Microsoft complex aggregates; MSVC long double has the same binary64 layout.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Complex64 {
    pub components: [f64; 2],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Complex32 {
    pub components: [f32; 2],
}

fn complex_run(f: Format, fun: crt::math::ComplexFunction, a: [u64; 2], b: [u64; 2]) -> crt::math::Outcome {
    let out = crt::math::complex_evaluate(f, fun, a, b, crt::math::Environment::from_mxcsr(intrinsics::mxcsr()));
    if out.error != Error::None {
        crate::errno::set(if out.error == Error::Domain { 33 } else { crate::errno::ERANGE });
    }
    // Candidate component error policy; Windows complex handler ABI remains open (D131).
    intrinsics::publish(out.flags);
    out
}
impl Complex64 {
    fn bits(self) -> [u64; 2] {
        self.components.map(f64::to_bits)
    }
    fn result(out: crt::math::Outcome) -> Self {
        Self { components: [f64::from_bits(out.bits), f64::from_bits(out.extra)] }
    }
}
impl Complex32 {
    fn bits(self) -> [u64; 2] {
        self.components.map(|v| u64::from(v.to_bits()))
    }
    fn result(out: crt::math::Outcome) -> Self {
        Self { components: [f32::from_bits(out.bits as u32), f32::from_bits(out.extra as u32)] }
    }
}
macro_rules! complex_exports {
    ($ty:ident,$scalar:ty,$format:ident,$build:ident,$real:ident,$imag:ident,$conj:ident,$proj:ident,$norm:ident,$mul:ident,$mulreal:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $build(real: $scalar, imag: $scalar) -> $ty {
            $ty { components: [real, imag] }
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $real(value: $ty) -> $scalar {
            value.components[0]
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $imag(value: $ty) -> $scalar {
            value.components[1]
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $conj(value: $ty) -> $ty {
            $ty::result(complex_run(Format::$format, crt::math::ComplexFunction::Conjugate, value.bits(), [0; 2]))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $proj(value: $ty) -> $ty {
            $ty::result(complex_run(Format::$format, crt::math::ComplexFunction::Project, value.bits(), [0; 2]))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $norm(value: $ty) -> $scalar {
            let out = complex_run(Format::$format, crt::math::ComplexFunction::Norm, value.bits(), [0; 2]);
            <$scalar>::from_bits(out.bits as _)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $mul(a: $ty, b: $ty) -> $ty {
            $ty::result(complex_run(Format::$format, crt::math::ComplexFunction::Multiply, a.bits(), b.bits()))
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $mulreal(a: $ty, b: $scalar) -> $ty {
            $ty::result(complex_run(
                Format::$format,
                crt::math::ComplexFunction::MultiplyReal,
                a.bits(),
                [b.to_bits() as u64, 0],
            ))
        }
    };
}
complex_exports!(Complex64, f64, Binary64, _Cbuild, creal, cimag, conj, cproj, norm, _Cmulcc, _Cmulcr);
complex_exports!(Complex32, f32, Binary32, _FCbuild, crealf, cimagf, conjf, cprojf, normf, _FCmulcc, _FCmulcr);

include!("math/analytic_exports.rs");
include!("math/abi_exports.rs");
#[unsafe(no_mangle)]
pub extern "C" fn _LCbuild(real: f64, imag: f64) -> Complex64 {
    _Cbuild(real, imag)
}
#[unsafe(no_mangle)]
pub extern "C" fn norml(value: Complex64) -> f64 {
    norm(value)
}
#[unsafe(no_mangle)]
pub extern "C" fn _LCmulcc(a: Complex64, b: Complex64) -> Complex64 {
    _Cmulcc(a, b)
}
#[unsafe(no_mangle)]
pub extern "C" fn _LCmulcr(a: Complex64, b: f64) -> Complex64 {
    _Cmulcr(a, b)
}

include!("math/bessel_exports.rs");
include!("math/bessel_order_exports.rs");

include!("math/os_exports.rs");

include!("math/polynomial_exports.rs");

include!("math/primitive_exports.rs");
