//! `RtlCharToInteger`, `RtlUnicodeStringToInteger` and the
//! `RtlIntegerToChar` family.

use nt_types::NtStatus;

fn digit(c: u16) -> Option<u32> {
    let from = match c {
        0x30..=0x39 => 0x30,
        // An upper-case or a lower-case letter: 10 to 35.
        0x41..=0x5A => 0x41 - 10,
        0x61..=0x7A => 0x61 - 10,
        _ => return None,
    };
    Some(u32::from(c - from))
}

/// Parse an integer the way `RtlCharToInteger` does: leading characters up
/// to and including the space are skipped, then an optional sign, then, if
/// `base` is 0, an optional `0b`/`0o`/`0x` prefix (otherwise base 10).
/// Digits accumulate (wrapping) until the first character that is not a
/// digit of the base. `base` must be 0, 2, 8, 10 or 16.
pub fn parse(s: impl Iterator<Item = u16> + Clone, base: u32) -> Result<u32, NtStatus> {
    let is = |c: Option<u16>, b: u8| c == Some(b as u16);
    let mut it = s.peekable();
    while it.next_if(|&c| c != 0 && c <= b' ' as u16).is_some() {}
    let negative = it.next_if(|&c| c == b'-' as u16).is_some();
    if !negative {
        it.next_if(|&c| c == b'+' as u16);
    }
    let base = match base {
        0 => {
            let mut look = it.clone();
            let (zero, p) = (look.next(), look.next());
            let b = if !is(zero, b'0') {
                10
            } else if is(p, b'b') {
                2
            } else if is(p, b'o') {
                8
            } else if is(p, b'x') {
                16
            } else {
                10
            };
            if b != 10 {
                it = look;
            }
            b
        }
        2 | 8 | 10 | 16 => base,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let mut v: u32 = 0;
    while let Some(d) = it.peek().copied().and_then(digit).filter(|&d| d < base) {
        v = v.wrapping_mul(base).wrapping_add(d);
        it.next();
    }
    Ok(if negative { v.wrapping_neg() } else { v })
}

/// The digits of `value` in `base` (0 means 10), upper-case, into the end
/// of `buf`. Returns the digits.
pub fn format(value: u64, base: u32, buf: &mut [u8; 64]) -> Result<&[u8], NtStatus> {
    let base = match base {
        0 => 10,
        2 | 8 | 10 | 16 => base as u64,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let mut v = value;
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b"0123456789ABCDEF"[(v % base) as usize];
        v /= base;
        if v == 0 {
            return Ok(&buf[i..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str, base: u32) -> Result<u32, NtStatus> {
        parse(s.encode_utf16(), base)
    }

    #[test]
    fn digits() {
        for c in 0..=u16::MAX {
            assert_eq!(digit(c), char::from_u32(c.into()).and_then(|c| c.to_digit(36)), "{c:#x}");
        }
    }

    #[test]
    fn parsing() {
        assert_eq!(p("  123", 0), Ok(123));
        assert_eq!(p("\t-42xyz", 10), Ok((-42i32) as u32));
        assert_eq!(p("+0x1F", 0), Ok(31));
        assert_eq!(p("0b101", 0), Ok(5));
        assert_eq!(p("0o17", 0), Ok(15));
        assert_eq!(p("0x1F", 16), Ok(0), "no prefix when the base is given");
        assert_eq!(p("ff", 16), Ok(255));
        assert_eq!(p("FF", 10), Ok(0));
        assert_eq!(p("", 0), Ok(0));
        assert_eq!(p("4294967296", 10), Ok(0), "wraps");
        assert_eq!(p("1", 7), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(p("1", 36), Err(NtStatus::INVALID_PARAMETER));
    }

    #[test]
    fn formatting() {
        let mut b = [0u8; 64];
        assert_eq!(format(0, 0, &mut b), Ok(&b"0"[..]));
        assert_eq!(format(255, 16, &mut b), Ok(&b"FF"[..]));
        assert_eq!(format(5, 2, &mut b), Ok(&b"101"[..]));
        assert_eq!(format(u64::MAX, 10, &mut b), Ok(&b"18446744073709551615"[..]));
        assert_eq!(format(u64::MAX, 2, &mut b).unwrap().len(), 64);
        assert_eq!(format(1, 3, &mut b), Err(NtStatus::INVALID_PARAMETER));
    }
}
