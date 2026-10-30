//! Exact private value classification established by UCRT's public header (D149).
use super::Format;

/// `fpclassify` codes from Microsoft's corecrt_math.h, including signaling NaNs.
/// Integer inspection leaves all floating-point state and payloads untouched.
pub fn classify(format: Format, bits: u64) -> i16 {
    let magnitude = format.magnitude(bits);
    if magnitude > format.infinity() {
        2
    } else if magnitude == format.infinity() {
        1
    } else if magnitude == 0 {
        0
    } else if magnitude < 1 << format.fraction() {
        -2
    } else {
        -1
    }
}

/// Documented ordering bits. Candidate policy preserves all state and raw
/// subnormal ordering; actual Windows sNaN/DAZ effects remain unverified (D152).
pub fn compare(format: Format, left: u64, right: u64) -> i32 {
    if format.is_nan(left) || format.is_nan(right) {
        0
    } else if format.less(left, right) {
        1
    } else if format.less(right, left) {
        4
    } else {
        2
    }
}

/// The documented contract specifies a predicate, not a fixed true encoding.
pub fn sign(format: Format, bits: u64) -> i32 {
    i32::from(bits & format.sign() != 0)
}
