// Header-established private value classification only (D149).
#[unsafe(no_mangle)]
pub extern "C" fn _dclass(value: f64) -> i16 {
    crt::math::private_class::classify(crt::math::Format::Binary64, value.to_bits())
}

#[unsafe(no_mangle)]
pub extern "C" fn _ldclass(value: f64) -> i16 {
    _dclass(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn _fdclass(value: f32) -> i16 {
    crt::math::private_class::classify(crt::math::Format::Binary32, u64::from(value.to_bits()))
}

#[unsafe(no_mangle)]
pub extern "C" fn _dtest(value: GuestPtr<f64>) -> i16 {
    _dclass(value.read())
}

#[unsafe(no_mangle)]
pub extern "C" fn _ldtest(value: GuestPtr<f64>) -> i16 {
    _dtest(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn _fdtest(value: GuestPtr<f32>) -> i16 {
    _fdclass(value.read())
}

#[unsafe(no_mangle)]
pub extern "C" fn _dpcomp(left: f64, right: f64) -> i32 {
    crt::math::private_class::compare(crt::math::Format::Binary64, left.to_bits(), right.to_bits())
}

#[unsafe(no_mangle)]
pub extern "C" fn _ldpcomp(left: f64, right: f64) -> i32 {
    _dpcomp(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn _fdpcomp(left: f32, right: f32) -> i32 {
    crt::math::private_class::compare(
        crt::math::Format::Binary32,
        u64::from(left.to_bits()),
        u64::from(right.to_bits()),
    )
}

fn private_log(format: Format, bits: u64, base: i32, name: &[u8]) -> u64 {
    let outcome = crt::math::private_transcendental::logarithm(
        format,
        bits,
        base,
        crt::math::Environment::from_mxcsr(intrinsics::mxcsr()),
    );
    finish_outcome_with_arg2(
        format,
        if base == 0 { Function::Log } else { Function::Log10 },
        [bits, 0, 0],
        name,
        outcome,
        f64::from(base),
    )
}

fn private_sin(format: Format, bits: u64, quadrant: u32, name: &[u8], state: State) -> u64 {
    let mut outcome = crt::math::private_transcendental::sine(
        format,
        bits,
        quadrant,
        crt::math::Environment::from_mxcsr(intrinsics::mxcsr()),
    );
    let function = if quadrant & 1 == 0 { Function::Sin } else { Function::Cos };
    // As `sin` and `cos` report (inferred).
    let runtime = crt::math::report::Runtime { msvcrt: false, x86: cfg!(target_arch = "x86") };
    crt::math::report::settle(runtime, format, function, [bits, 0, 0], &mut outcome);
    finish_outcome_for(
        format,
        function,
        [bits, 0, 0],
        name,
        outcome,
        f64::from(quadrant),
        state,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn _dlog(value: f64, base: i32) -> f64 {
    f64::from_bits(private_log(Format::Binary64, value.to_bits(), base, b"_dlog\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _ldlog(value: f64, base: i32) -> f64 {
    f64::from_bits(private_log(Format::Binary64, value.to_bits(), base, b"_ldlog\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _fdlog(value: f32, base: i32) -> f32 {
    f32::from_bits(private_log(Format::Binary32, u64::from(value.to_bits()), base, b"_fdlog\0") as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn _dsin(value: f64, quadrant: u32) -> f64 {
    f64::from_bits(private_sin(Format::Binary64, value.to_bits(), quadrant, b"_dsin\0", State::App))
}

#[unsafe(no_mangle)]
pub extern "C" fn _ldsin(value: f64, quadrant: u32) -> f64 {
    f64::from_bits(private_sin(Format::Binary64, value.to_bits(), quadrant, b"_ldsin\0", State::App))
}

#[unsafe(no_mangle)]
pub extern "C" fn _fdsin(value: f32, quadrant: u32) -> f32 {
    f32::from_bits(private_sin(Format::Binary32, u64::from(value.to_bits()), quadrant, b"_fdsin\0", State::App) as u32)
}

/// `_dscale`: `value` times two to the `exponent`, in place.
fn scale_in_place<T: Float>(value: GuestPtr<T>, exponent: i32, name: &[u8], state: State) -> i16 {
    let input = value.read().bits();
    let environment = crt::math::Environment::from_mxcsr(intrinsics::mxcsr());
    let outcome = crt::math::private_scale::scale(T::FORMAT, input, exponent, environment);
    let result = finish_outcome_in(T::FORMAT, Function::Scalbn, [input, 0, 0], exponent, name, outcome, state);
    value.write(T::of(result));
    let special = T::FORMAT.magnitude(input) >= T::FORMAT.infinity();
    crt::math::private_class::classify(T::FORMAT, if special { input } else { result })
}

/// `_dunscale`: `value`'s mantissa in place, its exponent at `exponent` when it
/// has one.
fn unscale_in_place<T: Float>(exponent: GuestPtr<i16>, value: GuestPtr<T>) -> i16 {
    let input = value.read().bits();
    let outcome = crt::math::private_scale::unscale(T::FORMAT, input);
    let magnitude = T::FORMAT.magnitude(input);
    if magnitude != 0 && magnitude < T::FORMAT.infinity() {
        exponent.write(outcome.integer as i16);
    }
    value.write(T::of(outcome.bits));
    crt::math::private_class::classify(T::FORMAT, outcome.bits)
}

macro_rules! private_scale_exports {
    ($scale:ident, $os_scale:ident, $unscale:ident, $type:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $scale(value: GuestPtr<$type>, exponent: i32) -> i16 {
            scale_in_place(value, exponent, concat!(stringify!($scale), "\0").as_bytes(), State::App)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $os_scale(value: GuestPtr<$type>, exponent: i32) -> i16 {
            scale_in_place(value, exponent, concat!(stringify!($scale), "\0").as_bytes(), State::Os)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $unscale(exponent: GuestPtr<i16>, value: GuestPtr<$type>) -> i16 {
            unscale_in_place(exponent, value)
        }
    };
}
private_scale_exports!(_dscale, _o__dscale, _dunscale, f64);
private_scale_exports!(_ldscale, _o__ldscale, _ldunscale, f64);
private_scale_exports!(_fdscale, _o__fdscale, _fdunscale, f32);

#[unsafe(no_mangle)]
pub extern "C" fn _o__dunscale(exponent: GuestPtr<i16>, value: GuestPtr<f64>) -> i16 {
    unscale_in_place(exponent, value)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__ldunscale(exponent: GuestPtr<i16>, value: GuestPtr<f64>) -> i16 {
    unscale_in_place(exponent, value)
}

macro_rules! private_sign_exports {
    ($name:ident,$os:ident,$type:ty,$format:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(value: $type) -> i32 {
            crt::math::private_class::sign(Format::$format, value.to_bits() as u64)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $os(value: $type) -> i32 {
            $name(value)
        }
    };
}
private_sign_exports!(_dsign, _o__dsign, f64, Binary64);
private_sign_exports!(_ldsign, _o__ldsign, f64, Binary64);
private_sign_exports!(_fdsign, _o__fdsign, f32, Binary32);

/// `_d_int`: `value` without the bits below two to the `exponent`, in place.
fn integer_in_place<T: Float>(value: GuestPtr<T>, exponent: i16) -> i16 {
    let outcome = crt::math::private_scale::integer(T::FORMAT, value.read().bits(), exponent);
    value.write(T::of(outcome.bits));
    crt::math::private_class::classify(T::FORMAT, outcome.bits)
}

macro_rules! private_integer_exports {
    ($name:ident, $os:ident, $type:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(value: GuestPtr<$type>, exponent: i16) -> i16 {
            integer_in_place(value, exponent)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $os(value: GuestPtr<$type>, exponent: i16) -> i16 {
            integer_in_place(value, exponent)
        }
    };
}
private_integer_exports!(_d_int, _o__d_int, f64);
private_integer_exports!(_ld_int, _o__ld_int, f64);
private_integer_exports!(_fd_int, _o__fd_int, f32);
