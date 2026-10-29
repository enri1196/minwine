//! Private extended-range integer intermediates, D127. No FP/environment access.
use super::{Format, Outcome, Rounding, fixed::multiply, small};
use core::cmp::Ordering;

pub(super) const Q: u128 = 1 << 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wide {
    pub negative: bool,
    pub mantissa: u128,
    pub exponent: i32,
}

impl Wide {
    pub const ZERO: Self = Self { negative: false, mantissa: 0, exponent: 0 };
    pub const ONE: Self = Self { negative: false, mantissa: Q, exponent: 0 };

    pub fn new(mantissa: u128, exponent: i32, negative: bool) -> Self {
        if mantissa == 0 {
            return Self { negative, ..Self::ZERO };
        }
        let shift = 127 - mantissa.leading_zeros() as i32 - 120;
        let value = if shift > 0 { mantissa >> shift } else { mantissa << -shift };
        Self { mantissa: value, exponent: exponent + shift, negative }
    }

    pub fn from_bits(f: Format, bits: u64) -> Self {
        let (m, e) = f.decode(bits);
        Self::new(u128::from(m), e + 120, f.negative(bits))
    }

    pub fn integer(value: i32) -> Self {
        Self::new(u128::from(value.unsigned_abs()), 120, value < 0)
    }

    pub fn fixed(value: i128) -> Self {
        Self::new(value.unsigned_abs(), 0, value < 0)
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
        if self.mantissa == 0 || rhs.mantissa == 0 {
            self.mantissa.cmp(&rhs.mantissa)
        } else {
            self.exponent.cmp(&rhs.exponent).then(self.mantissa.cmp(&rhs.mantissa))
        }
    }

    pub fn add(self, rhs: Self) -> Self {
        if self.mantissa == 0 {
            return rhs;
        }
        if rhs.mantissa == 0 {
            return self;
        }
        let (a, b) = if self.cmp_abs(rhs) == Ordering::Less { (rhs, self) } else { (self, rhs) };
        let gap = a.exponent - b.exponent;
        let aligned = if gap >= 128 { 0 } else { b.mantissa >> gap };
        let mantissa = if a.negative == b.negative { a.mantissa + aligned } else { a.mantissa - aligned };
        Self::new(mantissa, a.exponent, a.negative)
    }

    pub fn sub(self, rhs: Self) -> Self {
        self.add(rhs.negate())
    }

    pub fn mul(self, rhs: Self) -> Self {
        let product = multiply(self.mantissa as i128, rhs.mantissa as i128) as u128;
        Self::new(product, self.exponent + rhs.exponent, self.negative != rhs.negative)
    }

    pub fn div(self, rhs: Self) -> Self {
        assert_ne!(rhs.mantissa, 0, "private Wide division by zero");
        if self.mantissa == 0 {
            return Self { negative: self.negative != rhs.negative, ..Self::ZERO };
        }
        let mut remainder = self.mantissa % rhs.mantissa;
        let mut value = self.mantissa / rhs.mantissa;
        for _ in 0..120 {
            remainder <<= 1;
            value <<= 1;
            if remainder >= rhs.mantissa {
                remainder -= rhs.mantissa;
                value |= 1;
            }
        }
        Self::new(value, self.exponent - rhs.exponent, self.negative != rhs.negative)
    }

    pub fn div_int(self, value: i32) -> Self {
        assert_ne!(value, 0);
        if self.mantissa == 0 {
            return self;
        }
        let denominator = u128::from(value.unsigned_abs());
        let shift = 128 - denominator.leading_zeros();
        let whole = self.mantissa / denominator;
        let remainder = self.mantissa % denominator;
        let significand = (whole << shift) + ((remainder << shift) / denominator);
        Self::new(significand, self.exponent - shift as i32, self.negative != (value < 0))
    }

    pub fn sqrt(self) -> Self {
        debug_assert!(!self.negative);
        if self.mantissa == 0 {
            return self;
        }
        let significand = self.mantissa << self.exponent.rem_euclid(2);
        let mut remainder = 0u128;
        let mut root = 0u128;
        for pair in (0..122).rev() {
            let bit = 2 * pair - 120;
            let pair_value = if bit >= 0 { (significand >> bit) & 3 } else { 0 };
            remainder = (remainder << 2) | pair_value;
            root <<= 1;
            let trial = (root << 1) | 1;
            if remainder >= trial {
                remainder -= trial;
                root += 1;
            }
        }
        Self::new(root, self.exponent.div_euclid(2), false)
    }

    /// Truncate to Q120 only when the result fits i128; callers bound range.
    pub fn to_scaled(self, fraction: i32) -> i128 {
        let shift = self.exponent + fraction - 120;
        let value = if shift >= 0 {
            self.mantissa << shift
        } else if shift <= -128 {
            0
        } else {
            self.mantissa >> -shift
        };
        if self.negative { -(value as i128) } else { value as i128 }
    }

    pub fn pack_signed(mut self, f: Format, mode: Rounding, negative: bool) -> Outcome {
        self.negative = negative;
        self.pack(f, mode)
    }

    pub fn pack(self, f: Format, mode: Rounding) -> Outcome {
        small(f, self.mantissa, self.exponent - 120, self.negative, mode)
    }
}
