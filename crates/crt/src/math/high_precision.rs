//! Original fixed-capacity normalized integer arithmetic, D148.
//!
//! A nonzero value is (-1)^negative * significand * 2^(exponent-(64*N-1)).
//! Every significand has its leading bit at 64*N-1. Operations truncate toward
//! zero at the working precision. No native floating-point operation is used.
use super::{Format, Outcome, Rounding, wide::Wide};
use core::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct High<const N: usize> {
    pub negative: bool,
    pub exponent: i32,
    pub limbs: [u64; N],
}

impl<const N: usize> High<N> {
    pub const ZERO: Self = Self { negative: false, exponent: 0, limbs: [0; N] };

    pub fn one() -> Self {
        let mut value = Self::ZERO;
        value.limbs[N - 1] = 1 << 63;
        value
    }

    pub fn is_zero(self) -> bool {
        self.limbs[N - 1] == 0
    }

    pub fn from_wide(value: Wide) -> Self {
        assert!(N >= 2);
        let mut result = Self { negative: value.negative, exponent: value.exponent, ..Self::ZERO };
        result.limbs[N - 1] = (value.mantissa >> 57) as u64;
        result.limbs[N - 2] = (value.mantissa << 7) as u64;
        result
    }

    pub fn integer(value: i32) -> Self {
        Self::from_wide(Wide::integer(value))
    }

    pub fn to_wide(self) -> Wide {
        let mantissa = (u128::from(self.limbs[N - 1]) << 57) | (u128::from(self.limbs[N - 2]) >> 7);
        Wide::new(mantissa, self.exponent, self.negative)
    }

    pub fn pack(self, format: Format, rounding: Rounding) -> Outcome {
        let mut value = self.to_wide();
        let discarded = self.limbs[N - 2] & 127 != 0 || self.limbs[..N - 2].iter().any(|&word| word != 0);
        if discarded {
            value.mantissa |= 1;
        }
        value.pack(format, rounding)
    }

    pub fn negate(mut self) -> Self {
        self.negative = !self.negative;
        self
    }

    pub fn abs(mut self) -> Self {
        self.negative = false;
        self
    }

    pub fn scale(mut self, exponent: i32) -> Self {
        self.exponent += exponent;
        self
    }

    pub fn cmp_abs(self, rhs: Self) -> Ordering {
        if self.is_zero() || rhs.is_zero() {
            return (!self.is_zero()).cmp(&!rhs.is_zero());
        }
        self.exponent.cmp(&rhs.exponent).then_with(|| self.limbs.iter().rev().cmp(rhs.limbs.iter().rev()))
    }

    fn normalize(mut self) -> Self {
        let Some(top) = self.limbs.iter().rposition(|&word| word != 0) else {
            self.exponent = 0;
            return self;
        };
        let shift = (N - 1 - top) * 64 + self.limbs[top].leading_zeros() as usize;
        if shift != 0 {
            let words = shift / 64;
            let bits = shift % 64;
            for i in (0..N).rev() {
                self.limbs[i] = if i >= words {
                    (self.limbs[i - words] << bits)
                        | if bits != 0 && i > words { self.limbs[i - words - 1] >> (64 - bits) } else { 0 }
                } else {
                    0
                };
            }
            self.exponent -= shift as i32;
        }
        self
    }

    pub fn normalized(self) -> Self {
        self.normalize()
    }

    fn shifted_right(self, shift: usize) -> [u64; N] {
        let mut out = [0; N];
        let words = shift / 64;
        let bits = shift % 64;
        for (i, word) in out.iter_mut().enumerate() {
            if i + words < N {
                *word = (self.limbs[i + words] >> bits)
                    | if bits != 0 && i + words + 1 < N { self.limbs[i + words + 1] << (64 - bits) } else { 0 };
            }
        }
        out
    }

    pub fn add(self, rhs: Self) -> Self {
        if self.is_zero() {
            return rhs;
        }
        if rhs.is_zero() {
            return self;
        }
        let (a, b) = if self.cmp_abs(rhs).is_lt() { (rhs, self) } else { (self, rhs) };
        let aligned = b.shifted_right((a.exponent - b.exponent) as usize);
        let mut out = a;
        let mut carry = false;
        if a.negative == b.negative {
            for (i, word) in aligned.into_iter().enumerate() {
                let (value, c1) = a.limbs[i].overflowing_add(word);
                let (value, c2) = value.overflowing_add(u64::from(carry));
                out.limbs[i] = value;
                carry = c1 || c2;
            }
            if carry {
                out.limbs = out.shifted_right(1);
                out.limbs[N - 1] |= 1 << 63;
                out.exponent += 1;
            }
        } else {
            for (i, word) in aligned.into_iter().enumerate() {
                let (value, c1) = a.limbs[i].overflowing_sub(word);
                let (value, c2) = value.overflowing_sub(u64::from(carry));
                out.limbs[i] = value;
                carry = c1 || c2;
            }
            debug_assert!(!carry);
            out = out.normalize();
        }
        out
    }

    pub fn sub(self, rhs: Self) -> Self {
        self.add(rhs.negate())
    }

    pub fn mul(self, rhs: Self) -> Self {
        // Two N-word halves avoid an unstable const-generic 2*N array length.
        let mut product = [[0u64; N]; 2];
        for i in 0..N {
            let mut carry = 0u128;
            for j in 0..N {
                let index = i + j;
                let value = u128::from(self.limbs[i]) * u128::from(rhs.limbs[j])
                    + u128::from(product[index / N][index % N])
                    + carry;
                product[index / N][index % N] = value as u64;
                carry = value >> 64;
            }
            product[(i + N) / N][(i + N) % N] = carry as u64;
        }
        let upper = product[1][N - 1] >> 63 != 0;
        let mut out = Self {
            negative: self.negative != rhs.negative,
            exponent: self.exponent + rhs.exponent + i32::from(upper),
            ..Self::ZERO
        };
        for i in 0..N {
            out.limbs[i] = if upper {
                product[1][i]
            } else {
                (product[1][i] << 1) | (product[(N + i - 1) / N][(N + i - 1) % N] >> 63)
            };
        }
        out.normalize()
    }

    pub fn div_int(self, denominator: u32) -> Self {
        assert_ne!(denominator, 0);
        let mut out = self;
        let mut remainder = 0u128;
        for i in (0..N).rev() {
            let numerator = (remainder << 64) | u128::from(self.limbs[i]);
            out.limbs[i] = (numerator / u128::from(denominator)) as u64;
            remainder = numerator % u128::from(denominator);
        }
        out.normalize()
    }

    pub fn div(self, rhs: Self) -> Self {
        assert!(!rhs.is_zero(), "private High division by zero");
        if self.is_zero() {
            return Self { negative: self.negative != rhs.negative, ..Self::ZERO };
        }
        let normalized = rhs.abs().scale(-rhs.exponent);
        let mut inverse = Self::from_wide(Wide::ONE.div(normalized.to_wide()));
        let mut accurate_bits = 118;
        while accurate_bits < N * 64 + 8 {
            inverse = inverse.add(inverse.mul(Self::one().sub(normalized.mul(inverse))));
            accurate_bits *= 2;
        }
        self.mul(inverse).scale(-rhs.exponent).with_sign(self.negative != rhs.negative)
    }

    pub fn with_sign(mut self, negative: bool) -> Self {
        self.negative = negative;
        self
    }

    pub fn sqrt(self) -> Self {
        assert!(!self.negative || self.is_zero(), "private High root of negative value");
        if self.is_zero() {
            return self;
        }
        let mut root = Self::from_wide(self.to_wide().sqrt());
        let mut accurate_bits = 118;
        while accurate_bits < N * 64 + 8 {
            root = root.add(self.div(root)).scale(-1);
            accurate_bits *= 2;
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_products_division_and_cancellation() {
        type H = High<6>;
        for a in [1, 3, 17, 65537, i32::MAX] {
            for b in [1, 7, 257, 65539, i32::MAX] {
                let x = H::integer(a);
                let y = H::integer(b);
                let expected = Wide::new(a as u128 * b as u128, 120, false);
                assert_eq!(x.mul(y).to_wide(), expected);
                let back = x.mul(y).div(y);
                assert!(back.sub(x).abs().exponent < x.exponent - 350 || back.sub(x).is_zero());
            }
        }
        let tiny = H::one().scale(-300);
        assert_eq!(H::one().add(tiny).sub(H::one()), tiny);
        let root = H::integer(2).sqrt();
        let residual = root.mul(root).sub(H::integer(2));
        assert!(residual.is_zero() || residual.exponent < -370);
        let tiny = High::<40>::one().scale(-2148);
        assert_eq!(High::<40>::one().add(tiny).sub(High::<40>::one()), tiny);
    }
}
