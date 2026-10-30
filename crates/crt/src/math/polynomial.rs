//! D157 exact finite polynomial sums with caller-owned integer storage.
use super::{Environment, Error, Format, INEXACT, Outcome, Rounding, UNDERFLOW, invalid, nan, small};
use core::cmp::Ordering;

/// The caller owns a checked word allocation. Incorrect providers can produce
/// incorrect arithmetic, but this safe interface cannot invalidate Rust memory.
pub trait Storage {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn read(&self, index: usize) -> u64;
    fn write(&mut self, index: usize, value: u64);
}

impl Storage for [u64] {
    fn len(&self) -> usize {
        <[u64]>::len(self)
    }
    fn read(&self, index: usize) -> u64 {
        self[index]
    }
    fn write(&mut self, index: usize, value: u64) {
        self[index] = value;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolynomialError {
    NegativeDegree,
    SizeOverflow,
    InsufficientStorage,
}

fn layout(f: Format, bits: u64, degree: i32) -> Result<(usize, i64), PolynomialError> {
    if degree < 0 {
        return Err(PolynomialError::NegativeDegree);
    }
    let (mantissa, exponent) = f.decode(bits);
    let n = i64::from(degree);
    let lowest = 1 - f.bias() - f.fraction() as i32;
    let bottom = i64::from(lowest) + (i64::from(exponent) * n).min(0);
    let growth = i64::from(exponent) + i64::from(64 - mantissa.leading_zeros());
    let carry_bits = 64 - (n as u64 + 1).leading_zeros();
    let top = i64::from(f.bias() + 1) + (growth * n).max(0) + i64::from(carry_bits) + 2;
    let words = usize::try_from((top - bottom + 63) / 64).map_err(|_| PolynomialError::SizeOverflow)?;
    Ok((words, bottom))
}

/// Three exact magnitudes: positive sum, negative sum and integer x^i.
pub fn required_words(f: Format, bits: u64, degree: i32) -> Result<usize, PolynomialError> {
    if degree < 0 {
        return Err(PolynomialError::NegativeDegree);
    }
    if degree == 0 || f.magnitude(bits) >= f.infinity() {
        return Ok(0);
    }
    layout(f, bits, degree)?.0.checked_mul(3).ok_or(PolynomialError::SizeOverflow)
}

fn add_word(s: &mut (impl Storage + ?Sized), base: usize, words: usize, at: usize, value: u64) {
    let mut carry = value;
    let mut i = at;
    while carry != 0 {
        assert!(i < words, "proved polynomial accumulation extent");
        let (v, overflow) = s.read(base + i).overflowing_add(carry);
        s.write(base + i, v);
        carry = u64::from(overflow);
        i += 1;
    }
}

fn shifted_word(s: &mut (impl Storage + ?Sized), base: usize, words: usize, shift: usize, value: u64) {
    let at = shift / 64;
    let off = shift % 64;
    add_word(s, base, words, at, value << off);
    if off != 0 {
        add_word(s, base, words, at + 1, value >> (64 - off));
    }
}

fn finish(f: Format, mut out: Outcome, env: Environment) -> Outcome {
    if env.ftz && f.is_subnormal(out.bits) {
        out.bits &= f.sign();
        out.flags |= UNDERFLOW | INEXACT;
        out.error = Error::Underflow;
    }
    out
}

/// Evaluate sum(c_i*x^i) exactly, then round once. Coefficients are indexed in
/// ascending degree. Caller pointer faults remain at the provider boundary.
pub fn evaluate(
    f: Format,
    bits: u64,
    degree: i32,
    coefficient: impl Fn(usize) -> u64,
    env: Environment,
    s: &mut (impl Storage + ?Sized),
) -> Result<Outcome, PolynomialError> {
    if degree < 0 {
        return Err(PolynomialError::NegativeDegree);
    }
    let n = degree as usize;
    let mut propagated = if degree == 0 { None } else { nan(f, &[bits]) };
    let x = env.input(f, bits);
    // Inspect every original operand: a later signaling NaN still raises
    // INVALID when the selected earlier payload belongs to a quiet NaN.
    for i in 0..=n {
        if let Some(out) = nan(f, &[coefficient(i)]) {
            if let Some(selected) = &mut propagated {
                selected.flags |= out.flags;
            } else {
                propagated = Some(out);
            }
        }
    }
    if let Some(out) = propagated {
        return Ok(out);
    }
    if n == 0 {
        return Ok(finish(f, Outcome::exact(env.input(f, coefficient(0))), env));
    }
    if f.magnitude(x) == f.infinity() {
        // The extended-real polynomial limit is determined by the highest
        // nonzero coefficient. Exact Windows private special policy is open.
        for i in (1..=n).rev() {
            let c = env.input(f, coefficient(i));
            if f.magnitude(c) != 0 {
                return Ok(Outcome::exact(f.signed(f.infinity(), f.negative(c) ^ (f.negative(x) && i % 2 != 0))));
            }
        }
        return Ok(finish(f, Outcome::exact(env.input(f, coefficient(0))), env));
    }
    let mut infinity_sign = None;
    for i in 0..=n {
        let c = env.input(f, coefficient(i));
        if f.magnitude(c) == f.infinity() {
            if i != 0 && f.magnitude(x) == 0 {
                return Ok(invalid(f));
            }
            let negative = f.negative(c) ^ (f.negative(x) && i % 2 != 0);
            if infinity_sign.is_some_and(|prior| prior != negative) {
                return Ok(invalid(f));
            }
            infinity_sign = Some(negative);
        }
    }
    if let Some(negative) = infinity_sign {
        return Ok(Outcome::exact(f.signed(f.infinity(), negative)));
    }
    let (words, bottom) = layout(f, x, degree)?;
    if s.len() < words * 3 {
        return Err(PolynomialError::InsufficientStorage);
    }
    for i in 0..words * 3 {
        s.write(i, 0);
    }
    let power = words * 2;
    s.write(power, 1);
    let mut power_len = 1;
    let (xm, xe) = f.decode(x);
    let mut nonzero = false;
    let mut all_negative_zero = true;
    let mut all_positive_zero = true;
    for i in 0..=n {
        let c = env.input(f, coefficient(i));
        let negative = f.negative(c) ^ (f.negative(x) && i % 2 != 0);
        let (cm, ce) = f.decode(c);
        if cm != 0 && power_len != 0 {
            nonzero = true;
            let base = if negative { words } else { 0 };
            let shift = usize::try_from(i64::from(ce) + i64::from(xe) * i as i64 - bottom)
                .map_err(|_| PolynomialError::SizeOverflow)?;
            let mut carry = 0u128;
            for j in 0..power_len {
                let value = u128::from(s.read(power + j)) * u128::from(cm) + carry;
                shifted_word(s, base, words, shift + 64 * j, value as u64);
                carry = value >> 64;
            }
            if carry != 0 {
                shifted_word(s, base, words, shift + 64 * power_len, carry as u64);
            }
        } else {
            all_negative_zero &= negative;
            all_positive_zero &= !negative;
        }
        if i == n {
            break;
        }
        let mut carry = 0u128;
        for j in 0..power_len {
            let value = u128::from(s.read(power + j)) * u128::from(xm) + carry;
            s.write(power + j, value as u64);
            carry = value >> 64;
        }
        if carry != 0 {
            assert!(power_len < words, "proved polynomial power extent");
            s.write(power + power_len, carry as u64);
            power_len += 1;
        }
        while power_len != 0 && s.read(power + power_len - 1) == 0 {
            power_len -= 1;
        }
    }
    let comparison = (0..words)
        .rev()
        .find_map(|i| {
            let order = s.read(i).cmp(&s.read(words + i));
            if order == Ordering::Equal { None } else { Some(order) }
        })
        .unwrap_or(Ordering::Equal);
    if comparison == Ordering::Equal {
        let negative = if nonzero {
            env.rounding == Rounding::Down
        } else {
            all_negative_zero || (!all_positive_zero && env.rounding == Rounding::Down)
        };
        return Ok(Outcome::exact(f.signed(0, negative)));
    }
    let negative = comparison == Ordering::Less;
    let large = if negative { words } else { 0 };
    let other = if negative { 0 } else { words };
    let mut borrow = false;
    for i in 0..words {
        let (v, first) = s.read(large + i).overflowing_sub(s.read(other + i));
        let (v, second) = v.overflowing_sub(u64::from(borrow));
        s.write(large + i, v);
        borrow = first || second;
    }
    assert!(!borrow);
    let last = (0..words).rev().find(|&i| s.read(large + i) != 0).expect("nonzero difference");
    let top = 64 * last + 63 - s.read(large + last).leading_zeros() as usize;
    let cut = top.saturating_sub(f.fraction() as usize + 3);
    let mut mantissa = 0u128;
    for bit in (cut..=top).rev() {
        mantissa = (mantissa << 1) | u128::from((s.read(large + bit / 64) >> (bit % 64)) & 1);
    }
    if (0..cut / 64).any(|i| s.read(large + i) != 0)
        || (!cut.is_multiple_of(64) && s.read(large + cut / 64) & ((1u64 << (cut % 64)) - 1) != 0)
    {
        mantissa |= 1;
    }
    let exponent = (bottom + cut as i64).clamp(-8192, 8192) as i32;
    Ok(finish(f, small(f, mantissa, exponent, negative, env.rounding), env))
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;

    fn run(x: u64, coefficients: &[u64], rounding: Rounding) -> Outcome {
        let degree = coefficients.len() as i32 - 1;
        let size = required_words(Format::Binary64, x, degree).unwrap();
        let mut storage = std::vec![0; size];
        evaluate(
            Format::Binary64,
            x,
            degree,
            |i| coefficients[i],
            Environment { rounding, ..Environment::NEAREST },
            storage.as_mut_slice(),
        )
        .unwrap()
    }

    #[test]
    fn complete_integer_sums_recover_range_and_deep_cancellation() {
        for mode in [Rounding::NearestEven, Rounding::Down, Rounding::Up, Rounding::TowardZero] {
            let c = [3.0f64.to_bits(), 4.0f64.to_bits(), 5.0f64.to_bits()];
            assert_eq!(run(2.0f64.to_bits(), &c, mode), Outcome::exact(31.0f64.to_bits()));
            let c = [1.0f64.to_bits(), (-2.0f64).to_bits(), 1.0f64.to_bits()];
            assert_eq!(run(0x3ff0_0000_0000_0001, &c, mode), Outcome::exact(0x3970_0000_0000_0000));
            let m = f64::MAX.to_bits();
            assert_eq!(run(2.0f64.to_bits(), &[m | 1 << 63, m | 1 << 63, m], mode), Outcome::exact(m));
            let zero = run(1.0f64.to_bits(), &c, mode);
            assert_eq!(zero, Outcome::exact(if mode == Rounding::Down { 1 << 63 } else { 0 }));
        }
    }

    #[test]
    fn degree_32_preserves_all_cancelled_bits_before_tiny_rounding() {
        let mut c = [0u64; 33];
        let mut choose = 1u64;
        for (i, coefficient) in c.iter_mut().enumerate() {
            *coefficient = (choose as f64).to_bits() | if i % 2 != 0 { 1 << 63 } else { 0 };
            if i < 32 {
                choose = choose * (32 - i) as u64 / (i + 1) as u64;
            }
        }
        for mode in [Rounding::NearestEven, Rounding::Down, Rounding::Up, Rounding::TowardZero] {
            let got = run(0x3ff0_0000_0000_0001, &c, mode);
            assert_eq!(got.bits, u64::from(mode == Rounding::Up));
            assert_eq!(got.flags, UNDERFLOW | INEXACT);
            assert_eq!(got.error, Error::Underflow);
            let got = run(0x3ff0_0000_0040_0000, &c, mode); // x=1+2^-30
            assert_eq!(got, Outcome::exact(63u64 << 52)); // (x-1)^32=2^-960
        }
    }
}
