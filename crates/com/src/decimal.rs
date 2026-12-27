//! DECIMAL arithmetic (P15): a sign, a 96-bit integer and a power of ten
//! from 0 to 28 to divide it by ([MS-OAUT] 2.2.26).
//!
//! Every operation computes its exact result in 256 bits and rounds once, at
//! the end, to the most digits that fit. [MS-VBAL] 5.5.1.2.1 names banker's
//! rounding for a value that becomes a fixed-point one; that sums, products
//! and quotients round the same way is inferred.

use crate::hr;

/// The largest power of ten a DECIMAL divides by.
pub const MAX_SCALE: u8 = 28;

/// The largest 96-bit integer.
pub const MAX: u128 = (1 << 96) - 1;

/// Units of a currency value in 1.
const CY_SCALE: u8 = 4;

/// A DECIMAL's value: `mant / 10^scale`, negated for `neg`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dec {
    pub neg: bool,
    pub scale: u8,
    /// At most [`MAX`].
    pub mant: u128,
}

/// A 256-bit integer, the low 32 bits first.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Wide([u32; 8]);

impl Wide {
    fn new(v: u128) -> Wide {
        let mut w = Wide([0; 8]);
        for (i, limb) in w.0.iter_mut().take(4).enumerate() {
            *limb = (v >> (32 * i)) as u32;
        }
        w
    }

    /// `self * m`. The callers' products stay below 2^192 * 10^k with k small
    /// enough: at most 2^96 * 10^28 or 2^96 * 2^96.
    fn times(self, m: u32) -> Wide {
        let mut out = [0u32; 8];
        let mut carry = 0u64;
        for (o, limb) in out.iter_mut().zip(self.0) {
            let v = u64::from(limb) * u64::from(m) + carry;
            *o = v as u32;
            carry = v >> 32;
        }
        Wide(out)
    }

    fn times_ten(self, power: u8) -> Wide {
        (0..power).fold(self, |w, _| w.times(10))
    }

    /// The product of two 96-bit integers.
    fn product(a: u128, b: u128) -> Wide {
        let a = Wide::new(a);
        (0..3).fold(Wide([0; 8]), |sum, i| sum.plus(a.times((b >> (32 * i)) as u32).shifted(i)))
    }

    /// `self << 32 * limbs`.
    fn shifted(self, limbs: usize) -> Wide {
        let mut out = [0u32; 8];
        for (i, o) in out.iter_mut().enumerate().skip(limbs) {
            *o = self.0[i - limbs];
        }
        Wide(out)
    }

    fn plus(self, other: Wide) -> Wide {
        let mut out = [0u32; 8];
        let mut carry = 0u64;
        for ((o, a), b) in out.iter_mut().zip(self.0).zip(other.0) {
            let v = u64::from(a) + u64::from(b) + carry;
            *o = v as u32;
            carry = v >> 32;
        }
        Wide(out)
    }

    /// `self - other`, which must not be larger.
    fn minus(self, other: Wide) -> Wide {
        let mut out = [0u32; 8];
        let mut borrow = 0i64;
        for ((o, a), b) in out.iter_mut().zip(self.0).zip(other.0) {
            let v = i64::from(a) - i64::from(b) - borrow;
            *o = v as u32;
            borrow = i64::from(v < 0);
        }
        Wide(out)
    }

    fn cmp(self, other: Wide) -> core::cmp::Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }

    /// The quotient by a small divisor, and the remainder.
    fn over(self, d: u32) -> (Wide, u32) {
        let mut out = [0u32; 8];
        let mut rem = 0u64;
        for (o, limb) in out.iter_mut().zip(self.0).rev() {
            let v = (rem << 32) | u64::from(limb);
            *o = (v / u64::from(d)) as u32;
            rem = v % u64::from(d);
        }
        (Wide(out), rem as u32)
    }

    /// The quotient by a 96-bit divisor other than 0, and the remainder.
    fn over_long(self, d: u128) -> (Wide, u128) {
        let mut out = [0u32; 8];
        let mut rem = 0u128;
        for bit in (0..256).rev() {
            let (limb, at) = (bit / 32, bit % 32);
            rem = (rem << 1) | u128::from((self.0[limb] >> at) & 1);
            if rem >= d {
                rem -= d;
                out[limb] |= 1 << at;
            }
        }
        (Wide(out), rem)
    }

    /// The value if 96 bits hold it.
    fn mantissa(self) -> Option<u128> {
        self.0[3..]
            .iter()
            .all(|&l| l == 0)
            .then(|| u128::from(self.0[0]) | (u128::from(self.0[1]) << 32) | (u128::from(self.0[2]) << 64))
    }
}

/// `n / 10^scale` as a DECIMAL: as few digits dropped as make it fit, the
/// rest rounded half to even once.
fn fit(neg: bool, mut n: Wide, mut scale: u8) -> Result<Dec, u32> {
    let mut last = 0; // the digit dropped last
    let mut more = false; // whether a digit below it was not 0
    loop {
        if scale <= MAX_SCALE
            && let Some(m) = n.mantissa()
        {
            let up = last > 5 || last == 5 && (more || m % 2 != 0);
            // The one value that rounds out of the 96 bits drops one digit more.
            if m < MAX || !up {
                return Ok(Dec { neg, scale, mant: m + u128::from(up) });
            }
        }
        if scale == 0 {
            return Err(hr::DISP_E_OVERFLOW);
        }
        more |= last != 0;
        (n, last) = n.over(10);
        scale -= 1;
    }
}

impl Dec {
    pub const ZERO: Dec = Dec { neg: false, scale: 0, mant: 0 };

    pub fn from_int(v: i128) -> Option<Dec> {
        let mant = v.unsigned_abs();
        (mant <= MAX).then_some(Dec { neg: v < 0, scale: 0, mant })
    }

    /// A currency value, with its four places.
    pub fn from_cy(v: i64) -> Dec {
        Dec { neg: v < 0, scale: CY_SCALE, mant: u128::from(v.unsigned_abs()) }
    }

    /// `digits * 10^power`, rounded.
    pub fn from_digits(neg: bool, digits: u128, power: i32) -> Result<Dec, u32> {
        if digits == 0 {
            return Ok(Dec { neg, ..Dec::ZERO });
        }
        if power > i32::from(MAX_SCALE) {
            return Err(hr::DISP_E_OVERFLOW);
        }
        if power >= 0 {
            return fit(neg, Wide::new(digits).times_ten(power as u8), 0);
        }
        // Below 10^-(28+39) nothing of 128 bits is left.
        match u8::try_from(-power) {
            Ok(scale) if scale <= 70 => fit(neg, Wide::new(digits), scale),
            _ => Ok(Dec { neg, ..Dec::ZERO }),
        }
    }

    /// A floating-point value to its first `digits` significant digits (15
    /// for a double, 7 for a float), without trailing zeros: what the
    /// automation functions keep (the page of .NET's `Decimal(Double)`, which
    /// is built on them, states both counts).
    pub fn from_f64(x: f64, digits: usize) -> Result<Dec, u32> {
        use core::fmt::Write;
        if !x.is_finite() || x.abs() > 1e29 {
            return Err(hr::DISP_E_OVERFLOW);
        }
        let mut text = Ascii { b: [0; 48], n: 0 };
        let _ = write!(text, "{:.*e}", digits - 1, x.abs());
        let s = core::str::from_utf8(&text.b[..text.n]).unwrap_or("0e0");
        let (mantissa, exponent) = s.split_once('e').unwrap_or((s, "0"));
        let value = mantissa.bytes().filter(u8::is_ascii_digit).fold(0, |v, d| v * 10 + u128::from(d - b'0'));
        let power = exponent.parse::<i32>().unwrap_or(0) + 1 - digits as i32;
        let d = Dec::from_digits(x < 0.0 && value != 0, value, power)?;
        Ok(d.trimmed())
    }

    /// The same value without the zeros after its last other digit.
    pub fn trimmed(mut self) -> Dec {
        while self.scale > 0 && self.mant.is_multiple_of(10) {
            self.mant /= 10;
            self.scale -= 1;
        }
        self
    }

    /// The nearest double.
    pub fn to_f64(self) -> f64 {
        use core::fmt::Write;
        let mut text = Ascii { b: [0; 48], n: 0 };
        let _ = write!(text, "{}e-{}", self.mant, self.scale);
        let x: f64 = core::str::from_utf8(&text.b[..text.n]).ok().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        if self.neg { -x } else { x }
    }

    /// The nearest integer, half to even.
    pub fn to_int(self) -> i128 {
        let r = self.round(0);
        if r.neg { -(r.mant as i128) } else { r.mant as i128 }
    }

    /// The nearest currency value, half to even.
    pub fn to_cy(self) -> Result<i64, u32> {
        let r = self.round(CY_SCALE);
        let units = Wide::new(r.mant).times_ten(CY_SCALE - r.scale).mantissa().ok_or(hr::DISP_E_OVERFLOW)? as i128;
        i64::try_from(if r.neg { -units } else { units }).map_err(|_| hr::DISP_E_OVERFLOW)
    }

    pub fn is_zero(self) -> bool {
        self.mant == 0
    }

    pub fn negated(self) -> Dec {
        Dec { neg: !self.neg, ..self }
    }

    pub fn abs(self) -> Dec {
        Dec { neg: false, ..self }
    }

    pub fn plus(self, other: Dec) -> Result<Dec, u32> {
        let scale = self.scale.max(other.scale);
        let a = Wide::new(self.mant).times_ten(scale - self.scale);
        let b = Wide::new(other.mant).times_ten(scale - other.scale);
        if self.neg == other.neg {
            return fit(self.neg, a.plus(b), scale);
        }
        match a.cmp(b) {
            core::cmp::Ordering::Less => fit(other.neg, b.minus(a), scale),
            core::cmp::Ordering::Equal => Ok(Dec { scale, ..Dec::ZERO }),
            core::cmp::Ordering::Greater => fit(self.neg, a.minus(b), scale),
        }
    }

    pub fn minus(self, other: Dec) -> Result<Dec, u32> {
        self.plus(other.negated())
    }

    pub fn times(self, other: Dec) -> Result<Dec, u32> {
        if self.is_zero() || other.is_zero() {
            return Ok(Dec { neg: false, scale: 0, mant: 0 });
        }
        fit(self.neg != other.neg, Wide::product(self.mant, other.mant), self.scale + other.scale)
    }

    /// The quotient with as many digits as it takes to be exact, or as fit. Its
    /// sign is that of the signs, for 0 too. Zeros at the end of its fraction
    /// are dropped: by 64-bit Windows always, by the 32-bit one when there was
    /// a remainder (3.2500 / 1.25 in native run r2, `m11_b_p15_arith`).
    pub fn over(self, other: Dec) -> Result<Dec, u32> {
        if other.is_zero() {
            return Err(hr::DISP_E_DIVBYZERO);
        }
        let neg = self.neg != other.neg;
        // The scale of the integer quotient; the numerator takes what is
        // missing to 0.
        let mut scale = self.scale.saturating_sub(other.scale);
        let numerator = Wide::new(self.mant).times_ten(other.scale.saturating_sub(self.scale));
        let (q, mut rem) = numerator.over_long(other.mant);
        let mut q = q.mantissa().ok_or(hr::DISP_E_OVERFLOW)?;
        let exact = rem == 0;
        while rem != 0 && scale < MAX_SCALE {
            let next = rem * 10;
            let digit = next / other.mant;
            let Some(longer) = q.checked_mul(10).map(|q| q + digit).filter(|&q| q <= MAX) else { break };
            q = longer;
            rem = next % other.mant;
            scale += 1;
        }
        let up = 2 * rem > other.mant || 2 * rem == other.mant && !q.is_multiple_of(2);
        if up && q == MAX {
            return match scale {
                0 => Err(hr::DISP_E_OVERFLOW),
                // 2^96 ends in 6 in decimal, so its tenth is rounded up.
                _ => Ok(Dec { neg, scale: scale - 1, mant: MAX / 10 + 1 }),
            };
        }
        let q = Dec { neg, scale, mant: q + u128::from(up) };
        Ok(if exact && cfg!(target_pointer_width = "32") { q } else { q.trimmed() })
    }

    /// To `places` digits after the point, half to even.
    pub fn round(self, places: u8) -> Dec {
        if places >= self.scale {
            return self;
        }
        let unit = 10u128.pow(u32::from(self.scale - places));
        let (q, rem) = (self.mant / unit, self.mant % unit);
        let up = 2 * rem > unit || 2 * rem == unit && !q.is_multiple_of(2);
        Dec { neg: self.neg, scale: places, mant: q + u128::from(up) }
    }

    /// The integer part (`VarDecFix`).
    pub fn fix(self) -> Dec {
        Dec { neg: self.neg, scale: 0, mant: self.mant / 10u128.pow(u32::from(self.scale)) }
    }

    /// The largest integer that is not above the value (`VarDecInt`).
    pub fn floor(self) -> Dec {
        let f = self.fix();
        let whole = self.mant.is_multiple_of(10u128.pow(u32::from(self.scale)));
        // Without a fraction the mantissa is unchanged, and with one it is at
        // most a tenth of the 96 bits.
        Dec { mant: f.mant + u128::from(self.neg && !whole), ..f }
    }

    /// The order of the values, whatever the scales; -0 is 0.
    pub fn compare(self, other: Dec) -> core::cmp::Ordering {
        let sign = |d: Dec| {
            if d.is_zero() {
                0
            } else if d.neg {
                -1
            } else {
                1
            }
        };
        let order = sign(self).cmp(&sign(other));
        if order.is_ne() || self.is_zero() {
            return order;
        }
        let scale = self.scale.max(other.scale);
        let a = Wide::new(self.mant).times_ten(scale - self.scale);
        let b = Wide::new(other.mant).times_ten(scale - other.scale);
        if self.neg { b.cmp(a) } else { a.cmp(b) }
    }
}

/// ASCII text for the number formatter of `core`.
struct Ascii {
    b: [u8; 48],
    n: usize,
}

impl core::fmt::Write for Ascii {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = self.b.get_mut(self.n..self.n + s.len()).ok_or(core::fmt::Error)?;
        room.copy_from_slice(s.as_bytes());
        self.n += s.len();
        Ok(())
    }
}
