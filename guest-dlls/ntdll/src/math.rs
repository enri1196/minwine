//! ntdll's exact math subset, with no CRT state or DLL imports (D123).
use crt::math::{Format, Function};
use guest_common::intrinsics;

#[unsafe(no_mangle)]
pub extern "C" fn sqrt(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Sqrt, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn floor(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Floor, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn ceil(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Ceil, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn fabs(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Fabs, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn log(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Log, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn atan(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Atan, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn atan2(x: f64, y: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Atan2, [x.to_bits(), y.to_bits(), 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn pow(x: f64, y: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Pow, [x.to_bits(), y.to_bits(), 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn sin(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Sin, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn cos(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Cos, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn tan(x: f64) -> f64 {
    let out = guest_common::math::evaluate(Format::Binary64, Function::Tan, [x.to_bits(), 0, 0], 0);
    intrinsics::publish(out.flags);
    f64::from_bits(out.bits)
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
pub static mut _fltused: i32 = 0x9875;
