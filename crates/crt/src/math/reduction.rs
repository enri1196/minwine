//! Integer reciprocal multiplication prerequisite; derivation and bounds: D124.

use super::reduction_constants::TWO_OVER_PI;

/// A signed fixed-point fraction of pi/2 after removing the nearest quadrant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reduction {
    /// Nearest multiple of pi/2, modulo four.
    pub quadrant: u8,
    /// Sign of the fraction (including zero).
    pub negative: bool,
    /// Little-endian limbs with scale 2^-256; absolute error < 2^-255.
    pub fraction: [u64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReductionError {
    NonFinite,
    /// The reciprocal interval cannot certify the quadrant or residual sign.
    Ambiguous,
}

// 54 limbs cover the largest denominator shift (3378) and its complement.
fn window(words: &[u64; 54], at: usize) -> u64 {
    let word = at / 64;
    let offset = at % 64;
    if offset == 0 { words[word] } else { (words[word] >> offset) | (words[word + 1] << (64 - offset)) }
}

fn add(words: &mut [u64; 54], mut value: u64) {
    for word in words {
        let (sum, carry) = word.overflowing_add(value);
        *word = sum;
        value = u64::from(carry);
        if value == 0 {
            break;
        }
    }
}

/// Reduce a binary64 encoding without touching floating-point state.
///
/// The result is in quarter-turn units, not radians. A caller must handle
/// errors and supply its own kernel, tiny-input path and relative error bound.
fn reduced_product(bits: u64) -> Result<([u64; 54], usize, u8, bool), ReductionError> {
    let field = ((bits >> 52) & 2047) as i32;
    if field == 2047 {
        return Err(ReductionError::NonFinite);
    }
    let sign = bits >> 63 != 0;
    let mantissa = (bits & ((1 << 52) - 1)) | if field == 0 { 0 } else { 1 << 52 };
    let exponent = if field == 0 { -1074 } else { field - 1075 };
    let shift = (2304 - exponent) as usize;
    let mut product = [0u64; 54];
    let mut carry = 0u128;
    for (i, &constant) in TWO_OVER_PI.iter().enumerate() {
        let value = u128::from(constant) * u128::from(mantissa) + carry;
        product[i] = value as u64;
        carry = value >> 64;
    }
    product[36] = carry as u64;
    let mut upper = product;
    add(&mut upper, mantissa);
    let up = window(&product, shift - 1) & 1 != 0;
    let quadrant = (window(&product, shift).wrapping_add(u64::from(up)) & 3) as u8;
    let upper_q = (window(&upper, shift).wrapping_add(window(&upper, shift - 1) & 1) & 3) as u8;
    if quadrant != upper_q || (window(&product, shift) & 3) != (window(&upper, shift) & 3) {
        return Err(ReductionError::Ambiguous);
    }
    if up {
        // Modulo 2^shift, -product is the positive distance to the next
        // integer. Only bits below shift are extracted, so no mask is needed.
        for word in &mut product {
            *word = !*word;
        }
        add(&mut product, 1);
    }
    Ok((product, shift, if sign { (4 - quadrant) & 3 } else { quadrant }, sign ^ up))
}

pub fn reduce_pi_2(bits: u64) -> Result<Reduction, ReductionError> {
    let (product, shift, quadrant, negative) = reduced_product(bits)?;
    let fraction = core::array::from_fn(|i| window(&product, shift - 256 + 64 * i));
    Ok(Reduction { quadrant, negative, fraction })
}

/// D129: retain normalized relative precision from the complete product.
/// The committed continued-fraction certificate excludes boundary ambiguity
/// for |x|>=1/4. Tiny exact arguments bypass reciprocal multiplication.
pub(super) fn radians(bits: u64) -> Result<(u8, super::wide::Wide), ReductionError> {
    use super::wide::Wide;
    if bits & 0x7fff_ffff_ffff_ffff < 0x3fd0_0000_0000_0000 {
        return Ok((0, Wide::from_bits(super::Format::Binary64, bits)));
    }
    let (mut product, shift, quadrant, negative) = reduced_product(bits)?;
    let last = shift / 64;
    if shift.is_multiple_of(64) {
        product[last] = 0;
    } else {
        product[last] &= (1u64 << (shift % 64)) - 1;
    }
    let top = (0..=last).rev().find(|&i| product[i] != 0).ok_or(ReductionError::Ambiguous)?;
    let bit = 64 * top + 63 - product[top].leading_zeros() as usize;
    if bit < 120 {
        return Err(ReductionError::Ambiguous);
    }
    let cut = bit - 120;
    let mantissa =
        ((u128::from(window(&product, cut + 64)) << 64) | u128::from(window(&product, cut))) & ((1u128 << 121) - 1);
    let fraction = Wide::new(mantissa, bit as i32 - shift as i32, negative);
    Ok((quadrant, fraction.mul(Wide::fixed(super::elementary_constants::HALF_PI))))
}
