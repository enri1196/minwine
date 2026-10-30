// D147 typed Microsoft integer-order Bessel adapters. Included in math.rs.
#[unsafe(no_mangle)]
pub extern "C" fn _j0(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::J0, [x.to_bits(), 0, 0], 0, b"_j0\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _j1(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::J1, [x.to_bits(), 0, 0], 0, b"_j1\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _y0(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Y0, [x.to_bits(), 0, 0], 0, b"_y0\0"))
}

#[unsafe(no_mangle)]
pub extern "C" fn _y1(x: f64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Y1, [x.to_bits(), 0, 0], 0, b"_y1\0"))
}

