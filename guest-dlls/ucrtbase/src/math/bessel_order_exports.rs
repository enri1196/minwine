// D147 typed integer-order adapters. Partial: reference acceptance still has open diagnostics.
#[unsafe(no_mangle)]
pub extern "C" fn _jn(n: i32, x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Jn, [x.to_bits(), 0, 0], n, b"_jn\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _yn(n: i32, x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Yn, [x.to_bits(), 0, 0], n, b"_yn\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__jn(n: i32, x: f64) -> f64 {
    f64::from_bits(run_in(Format::Binary64, Function::Jn, [x.to_bits(), 0, 0], n, b"_jn\0", State::Os))
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__yn(n: i32, x: f64) -> f64 {
    f64::from_bits(run_in(Format::Binary64, Function::Yn, [x.to_bits(), 0, 0], n, b"_yn\0", State::Os))
}
