//! Exact integer returns and representation helpers, D130.
use super::{Error, Format, Function, INVALID, Outcome, Rounding, integral};

pub(super) fn conversion(f: Format, fun: Function, x: u64, rounding: Rounding) -> Outcome {
    let width = fun.integer_width().expect("integer descriptor");
    if fun == Function::Ilogb {
        let magnitude = f.magnitude(x);
        if magnitude == 0 || magnitude >= f.infinity() {
            let value = if magnitude == 0 { i32::MIN } else { i32::MAX };
            return Outcome::flags(value as i64 as u64, INVALID, Error::Domain);
        }
        let (m, e) = f.decode(x);
        let exponent = e + 63 - m.leading_zeros() as i32;
        return Outcome::exact(exponent as i64 as u64);
    }
    if f.magnitude(x) >= f.infinity() {
        return Outcome::flags(0, INVALID, Error::Domain);
    }
    let nearest_away = matches!(fun, Function::Lround | Function::Llround);
    let rounded = integral(f, x, if nearest_away { Rounding::NearestAway } else { rounding }, !nearest_away);
    let (m, e) = f.decode(rounded.bits);
    let bits = 64 - m.leading_zeros() as i32 + e;
    if bits > width as i32 {
        return Outcome::flags(0, INVALID, Error::Domain);
    }
    let value = if e >= 0 {
        u128::from(m) << e
    } else if e <= -64 {
        0
    } else {
        u128::from(m) >> -e
    };
    let negative = f.negative(x);
    let limit = 1u128 << (width - 1);
    if value > limit || (value == limit && !negative) {
        return Outcome::flags(0, INVALID, Error::Domain);
    }
    let result = if negative { (value as u64).wrapping_neg() } else { value as u64 };
    Outcome::flags(result, rounded.flags, Error::None)
}

/// Windows _FPCLASS bit codes; no FP arithmetic, including for signaling NaNs.
pub fn fpclass(f: Format, bits: u64) -> i32 {
    let magnitude = f.magnitude(bits);
    if magnitude > f.infinity() {
        return if bits & f.quiet() != 0 { 2 } else { 1 };
    }
    let negative = f.negative(bits);
    if magnitude == f.infinity() {
        return if negative { 4 } else { 0x200 };
    }
    if magnitude == 0 {
        return if negative { 0x20 } else { 0x40 };
    }
    if magnitude < 1 << f.fraction() {
        return if negative { 0x10 } else { 0x80 };
    }
    if negative { 8 } else { 0x100 }
}

/// Project NaN token policy, not a Windows payload-identity claim.
pub fn nan_payload(f: Format, tag: &[u8]) -> u64 {
    let (base, start) = if tag.starts_with(b"0x") || tag.starts_with(b"0X") {
        (16, 2)
    } else if tag.len() > 1 && tag[0] == b'0' {
        (8, 1)
    } else {
        (10, 0)
    };
    let mut payload = 0u64;
    let mut valid = !tag.is_empty() && start < tag.len();
    for &byte in &tag[start..] {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => 255,
        };
        if u64::from(digit) >= base {
            valid = false;
            break;
        }
        payload = payload.wrapping_mul(base).wrapping_add(u64::from(digit));
    }
    f.infinity() | f.quiet() | if valid { payload & (f.quiet() - 1) } else { 0 }
}

pub fn quotient32(numerator: i32, denominator: i32) -> Option<(i32, i32)> {
    numerator.checked_div(denominator).map(|q| (q, numerator - q * denominator))
}
pub fn quotient64(numerator: i64, denominator: i64) -> Option<(i64, i64)> {
    numerator.checked_div(denominator).map(|q| (q, numerator - q * denominator))
}

/// Integer callback return marshaling without hidden host FP effects.
pub fn integer_as_double(bits: u64) -> u64 {
    let value = bits as i64;
    super::small(Format::Binary64, u128::from(value.unsigned_abs()), 0, value < 0, Rounding::NearestEven).bits
}

pub fn integer_from_double(bits: u64, width: u32, environment: super::Environment) -> Outcome {
    let fun = if width == 32 { Function::Lrint } else { Function::Llrint };
    conversion(Format::Binary64, fun, environment.input(Format::Binary64, bits), Rounding::TowardZero)
}
