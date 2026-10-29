//! Shared integer fixed-point operations derived in D126/D127.

/// Full unsigned 128x128 product, truncated at Q120. Callers bound the
/// returned magnitude below 2^127. Four 64x64 products never overflow u128.
pub(super) fn multiply(a: i128, b: i128) -> i128 {
    let x = a.unsigned_abs();
    let y = b.unsigned_abs();
    let x0 = x as u64 as u128;
    let x1 = x >> 64;
    let y0 = y as u64 as u128;
    let y1 = y >> 64;
    let low = x0 * y0;
    let middle = (low >> 64) + (x0 * y1) as u64 as u128 + (x1 * y0) as u64 as u128;
    let high = x1 * y1 + ((x0 * y1) >> 64) + ((x1 * y0) >> 64) + (middle >> 64);
    let result = (high << 8) | ((middle as u64 as u128) >> 56);
    if (a < 0) != (b < 0) { -(result as i128) } else { result as i128 }
}

/// Q120 quotient for |a|<b, b<2^126. The remainder stays below b;
/// no intermediate 256-bit numerator or floating division is needed.
pub(super) fn divide(a: i128, b: i128) -> i128 {
    let mut remainder = a.unsigned_abs();
    debug_assert!(b > 0 && remainder < b as u128);
    let mut result = 0;
    for _ in 0..120 {
        remainder <<= 1;
        result <<= 1;
        if remainder >= b as u128 {
            remainder -= b as u128;
            result |= 1;
        }
    }
    if a < 0 { -result } else { result }
}
