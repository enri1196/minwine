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
