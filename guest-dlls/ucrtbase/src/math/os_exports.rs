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

#[unsafe(no_mangle)]
pub extern "C" fn _o_frexp(x: f64, exponent: GuestPtr<i32>) -> f64 {
    crt_text::math::frexp(State::Os, x, exponent)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_modf(x: f64, whole: GuestPtr<f64>) -> f64 {
    crt_text::math::modf(State::Os, x, whole)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_modff(x: f32, whole: GuestPtr<f32>) -> f32 {
    crt_text::math::modf(State::Os, x, whole)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_remquo(x: f64, y: f64, quotient: GuestPtr<i32>) -> f64 {
    remquo_in(State::Os, x, y, quotient, b"remquo\0")
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_remquof(x: f32, y: f32, quotient: GuestPtr<i32>) -> f32 {
    remquo_in(State::Os, x, y, quotient, b"remquof\0")
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_nan(tag: GuestPtr<u8>) -> f64 {
    nan_in(tag)
}
#[unsafe(no_mangle)]
pub extern "C" fn _o_nanf(tag: GuestPtr<u8>) -> f32 {
    nan_in(tag)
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
            let name = concat!(stringify!($ordinary), "\0").as_bytes();
            <$ty>::from_bits(private_sin(Format::$format, x.to_bits() as u64, quadrant, name, State::Os) as _)
        }
    };
}
include!("os_descriptors.rs");
