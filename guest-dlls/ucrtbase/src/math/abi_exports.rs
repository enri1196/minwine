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
pub extern "C" fn _dtest(value: Ptr) -> i16 {
    let value = nt_types::wide(value);
    crt::math::private_class::classify(crt::math::Format::Binary64, guest_common::ptr::read_u64(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn _ldtest(value: Ptr) -> i16 {
    _dtest(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn _fdtest(value: Ptr) -> i16 {
    let value = nt_types::wide(value);
    crt::math::private_class::classify(crt::math::Format::Binary32, u64::from(guest_common::ptr::read_u32(value)))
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

fn private_scale_pointer(format: Format, value: u64, exponent: i32, name: &[u8], state: State) -> i16 {
    let input = if format == Format::Binary64 { ptr::read_u64(value) } else { u64::from(ptr::read_u32(value)) };
    let outcome = crt::math::private_scale::scale(
        format,
        input,
        exponent,
        crt::math::Environment::from_mxcsr(intrinsics::mxcsr()),
    );
    let result = finish_outcome_in(format, Function::Scalbn, [input, 0, 0], exponent, name, outcome, state);
    if format == Format::Binary64 {
        ptr::write_u64(value, result)
    } else {
        ptr::write_u32(value, result as u32)
    };
    crt::math::private_class::classify(
        format,
        if format.magnitude(input) >= format.infinity() { input } else { result },
    )
}

fn private_unscale_pointer(format: Format, exponent: u64, value: u64) -> i16 {
    let input = if format == Format::Binary64 { ptr::read_u64(value) } else { u64::from(ptr::read_u32(value)) };
    let outcome = crt::math::private_scale::unscale(format, input);
    if format.magnitude(input) != 0 && format.magnitude(input) < format.infinity() {
        ptr::write_u16(exponent, outcome.integer as u16);
    }
    if format == Format::Binary64 {
        ptr::write_u64(value, outcome.bits)
    } else {
        ptr::write_u32(value, outcome.bits as u32)
    };
    crt::math::private_class::classify(format, outcome.bits)
}

macro_rules! private_scale_exports {
    ($scale:ident,$unscale:ident,$os_scale:ident,$format:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $scale(value: Ptr, exponent: i32) -> i16 {
            let value = nt_types::wide(value);
            private_scale_pointer(
                Format::$format,
                value,
                exponent,
                concat!(stringify!($scale), "\0").as_bytes(),
                State::App,
            )
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $unscale(exponent: Ptr, value: Ptr) -> i16 {
            let exponent = nt_types::wide(exponent);
            let value = nt_types::wide(value);
            private_unscale_pointer(Format::$format, exponent, value)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $os_scale(value: Ptr, exponent: i32) -> i16 {
            let value = nt_types::wide(value);
            private_scale_pointer(
                Format::$format,
                value,
                exponent,
                concat!(stringify!($scale), "\0").as_bytes(),
                State::Os,
            )
        }
    };
}
private_scale_exports!(_dscale, _dunscale, _o__dscale, Binary64);
private_scale_exports!(_ldscale, _ldunscale, _o__ldscale, Binary64);
private_scale_exports!(_fdscale, _fdunscale, _o__fdscale, Binary32);

#[unsafe(no_mangle)]
pub extern "C" fn _o__dunscale(exponent: Ptr, value: Ptr) -> i16 {
    let exponent = nt_types::wide(exponent);
    let value = nt_types::wide(value);
    private_unscale_pointer(Format::Binary64, exponent, value)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__ldunscale(exponent: Ptr, value: Ptr) -> i16 {
    let exponent = nt_types::wide(exponent);
    let value = nt_types::wide(value);
    private_unscale_pointer(Format::Binary64, exponent, value)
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

fn private_integer_pointer(format: Format, value: u64, exponent: i16) -> i16 {
    let input = if format == Format::Binary64 { ptr::read_u64(value) } else { u64::from(ptr::read_u32(value)) };
    let outcome = crt::math::private_scale::integer(format, input, exponent);
    if format == Format::Binary64 {
        ptr::write_u64(value, outcome.bits)
    } else {
        ptr::write_u32(value, outcome.bits as u32)
    };
    crt::math::private_class::classify(format, outcome.bits)
}

macro_rules! private_integer_exports {
    ($name:ident,$os:ident,$format:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(value: Ptr, exponent: i16) -> i16 {
            let value = nt_types::wide(value);
            private_integer_pointer(Format::$format, value, exponent)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $os(value: Ptr, exponent: i16) -> i16 {
            $name(value, exponent)
        }
    };
}
private_integer_exports!(_d_int, _o__d_int, Binary64);
private_integer_exports!(_ld_int, _o__ld_int, Binary64);
private_integer_exports!(_fd_int, _o__fd_int, Binary32);
