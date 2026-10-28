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
        let handler = USER_MATHERR.load(core::sync::atomic::Ordering::Relaxed);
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

static USER_MATHERR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[unsafe(no_mangle)]
pub extern "C" fn __setusermatherr(handler: u64) {
    USER_MATHERR.store(handler, core::sync::atomic::Ordering::Relaxed);
}

#[unsafe(no_mangle)]
pub extern "C" fn frexp(x: f64, output: u64) -> f64 {
    if output == 0 {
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
