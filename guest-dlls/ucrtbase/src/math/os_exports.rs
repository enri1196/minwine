// D154 documented OS-mode twins. All state selection is explicit.
macro_rules! os_scalar {
    ($name:ident, $ordinary:ident, $ty:ty, $format:ident, $function:ident, $result:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty) -> $result {
            let bits = run_in(Format::$format, Function::$function, [x.to_bits() as u64, 0, 0], 0,
                concat!(stringify!($ordinary), "\0").as_bytes(), State::Os);
            os_scalar!(@result bits, $result)
        }
    };
    (@result $bits:ident, f64) => { f64::from_bits($bits) };
    (@result $bits:ident, f32) => { f32::from_bits($bits as u32) };
    (@result $bits:ident, $integer:ty) => { $bits as $integer };
}
macro_rules! os_binary {
    ($name:ident, $ordinary:ident, $ty:ty, $format:ident, $function:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty, y: $ty) -> $ty {
            <$ty>::from_bits(run_in(Format::$format, Function::$function, [x.to_bits() as u64, y.to_bits() as u64, 0], 0,
                concat!(stringify!($ordinary), "\0").as_bytes(), State::Os) as _)
        }
    };
}
macro_rules! os_scale {
    ($name:ident, $ordinary:ident, $ty:ty, $format:ident, $function:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty, exponent: i32) -> $ty {
            <$ty>::from_bits(run_in(Format::$format, Function::$function, [x.to_bits() as u64, 0, 0], exponent,
                concat!(stringify!($ordinary), "\0").as_bytes(), State::Os) as _)
        }
    };
}
macro_rules! os_fma {
    ($name:ident, $ordinary:ident, $ty:ty, $format:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty, y: $ty, z: $ty) -> $ty {
            <$ty>::from_bits(run_in(Format::$format, Function::Fma, [x.to_bits() as u64, y.to_bits() as u64, z.to_bits() as u64], 0,
                concat!(stringify!($ordinary), "\0").as_bytes(), State::Os) as _)
        }
    };
}

fn os_pointer(format: Format, function: Function, args: [u64; 3], output: u64, name: &[u8]) -> u64 {
    if output == 0 {
        crate::invalid::parameter_for(State::Os);
        crate::errno::set_in(State::Os, crate::errno::EINVAL);
        return 0;
    }
    let out = guest_common::math::evaluate(format, function, args, 0);
    if matches!(function, Function::Frexp | Function::Remquo) {
        ptr::write_u32(output, out.integer as u32);
    } else if format == Format::Binary32 {
        ptr::write_u32(output, out.extra as u32);
    } else {
        ptr::write_u64(output, out.extra);
    }
    finish_outcome_in(format, function, args, 0, name, out, State::Os)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_frexp(x: f64, output: Ptr) -> f64 {
    let output = nt_types::wide(output);
    f64::from_bits(os_pointer(Format::Binary64, Function::Frexp, [x.to_bits(), 0, 0], output, b"frexp\0"))
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_modf(x: f64, output: Ptr) -> f64 {
    let output = nt_types::wide(output);
    f64::from_bits(os_pointer(Format::Binary64, Function::Modf, [x.to_bits(), 0, 0], output, b"modf\0"))
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_modff(x: f32, output: Ptr) -> f32 {
    let output = nt_types::wide(output);
    f32::from_bits(os_pointer(Format::Binary32, Function::Modf, [u64::from(x.to_bits()), 0, 0], output, b"modff\0") as u32)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_remquo(x: f64, y: f64, output: Ptr) -> f64 {
    let output = nt_types::wide(output);
    f64::from_bits(os_pointer(Format::Binary64, Function::Remquo, [x.to_bits(), y.to_bits(), 0], output, b"remquo\0"))
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_remquof(x: f32, y: f32, output: Ptr) -> f32 {
    let output = nt_types::wide(output);
    f32::from_bits(os_pointer(Format::Binary32, Function::Remquo, [u64::from(x.to_bits()), u64::from(y.to_bits()), 0], output, b"remquof\0") as u32)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_nan(tag: Ptr) -> f64 {
    let tag = nt_types::wide(tag);
    f64::from_bits(construct_nan(Format::Binary64, tag))
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_nanf(tag: Ptr) -> f32 {
    let tag = nt_types::wide(tag);
    f32::from_bits(construct_nan(Format::Binary32, tag) as u32)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o__cabs(value: Complex64) -> f64 {
    f64::from_bits(run_in(Format::Binary64, Function::Hypot, [value.bits()[0], value.bits()[1], 0], 0, b"_cabs\0", State::Os))
}
macro_rules! os_private {
    ($name:ident, $ordinary:ident, $ty:ty, $format:ident, log) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty, base: i32) -> $ty {
            let f = Format::$format;
            let bits = x.to_bits() as u64;
            let out = crt::math::private_transcendental::logarithm(f, bits, base,
                crt::math::Environment::from_mxcsr(intrinsics::mxcsr()));
            <$ty>::from_bits(finish_outcome_for(f, if base == 0 { Function::Log } else { Function::Log10 },
                [bits, 0, 0], concat!(stringify!($ordinary), "\0").as_bytes(), out, f64::from(base), State::Os) as _)
        }
    };
    ($name:ident, $ordinary:ident, $ty:ty, $format:ident, sin) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $ty, quadrant: u32) -> $ty {
            let f = Format::$format;
            let bits = x.to_bits() as u64;
            let out = crt::math::private_transcendental::sine(f, bits, quadrant,
                crt::math::Environment::from_mxcsr(intrinsics::mxcsr()));
            <$ty>::from_bits(finish_outcome_for(f, if quadrant & 1 == 0 { Function::Sin } else { Function::Cos },
                [bits, 0, 0], concat!(stringify!($ordinary), "\0").as_bytes(), out, f64::from(quadrant), State::Os) as _)
        }
    };
}
include!("os_descriptors.rs");
