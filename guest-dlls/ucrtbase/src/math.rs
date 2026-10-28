//! Exact math export adapters (D123). Algorithms live in safe crt::math.

use crt::math::{Error, Format, Function};
use guest_common::{intrinsics, ptr};

fn run(format: Format, function: Function, args: [u64; 3], exponent: i32, name: &[u8]) -> u64 {
    let mut out = guest_common::math::evaluate(format, function, args, exponent);
    // Microsoft documents a domain report for sqrt of a quiet NaN too.
    if function == Function::Sqrt && format.is_nan(args[0]) {
        out.error = Error::Domain;
    }
    if out.error != Error::None {
        let handler = crate::startup::user_matherr();
        let mut handled = false;
        if handler != 0 && function != Function::Nextafter {
            let number = |bits| {
                f64::from_bits(crt::math::convert(format, Format::Binary64, bits, crt::math::Environment::NEAREST).bits)
            };
            let mut exception = guest_common::math::Exception {
                kind: guest_common::math::error_kind(out.error),
                name: name.as_ptr() as u64,
                arg1: number(args[0]),
                arg2: if function == Function::Ldexp { f64::from(exponent) } else { number(args[1]) },
                retval: number(out.bits),
            };
            handled = ptr::call1(handler, &mut exception as *mut _ as u64) as i32 != 0;
            if handled {
                out.bits = if format == Format::Binary32 {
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
            crate::errno::set(if out.error == Error::Domain { 33 } else { crate::errno::ERANGE });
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
pub extern "C" fn frexp(x: f64, output: u64) -> f64 {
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
pub extern "C" fn modf(x: f64, output: u64) -> f64 {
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
pub extern "C" fn modff(x: f32, output: u64) -> f32 {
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

#[unsafe(no_mangle)]
pub extern "C" fn fabs(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Fabs, [x.to_bits(), 0, 0], 0, b"fabs\0"))
}
