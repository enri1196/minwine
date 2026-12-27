//! The claim of a resource attribute entry (D1273): a
//! `CLAIM_SECURITY_ATTRIBUTE_V1` as the relative form an ACE holds
//! (`CLAIM_SECURITY_ATTRIBUTE_RELATIVE_V1`, `winnt.h`, [MS-DTYP] 2.4.10.1).

use crate::acl::Error;

/// `CLAIM_SECURITY_ATTRIBUTE_TYPE_*` (`winnt.h`).
pub const INT64: u16 = 1;
pub const UINT64: u16 = 2;
pub const STRING: u16 = 3;
pub const FQBN: u16 = 4;
pub const SID: u16 = 5;
pub const BOOLEAN: u16 = 6;
pub const OCTETS: u16 = 0x10;

/// The relative form's fixed part: the name's offset, the type, a reserved
/// word, the flags and the value count; the values' offsets follow.
const HEADER: usize = 16;

/// One value of a claim.
#[derive(Clone, Copy, Debug)]
pub enum Value<'a> {
    /// `INT64`, `UINT64` and `BOOLEAN`.
    Number(u64),
    /// A string's UTF-16 bytes, without a terminator.
    Text(&'a [u8]),
    /// `SID` and `OCTETS`: counted bytes.
    Counted(&'a [u8]),
}

/// Write the relative form of the claim `name` (UTF-16 bytes, no
/// terminator) through `put(offset, bytes)`; returns its size, a multiple
/// of 4. `value(i)` gives the `count` values. A `put` that keeps nothing
/// measures it. A claim with no value, or larger than an ACE can be, is
/// `InvalidParameter`.
pub fn relative<'a>(
    name: &[u8],
    ty: u16,
    flags: u32,
    count: u32,
    value: &dyn Fn(u32) -> Value<'a>,
    put: &mut dyn FnMut(usize, &[u8]),
) -> Result<usize, Error> {
    let n = count as usize;
    if n == 0 || n > usize::from(u16::MAX) / 4 {
        return Err(Error::InvalidParameter);
    }
    let mut at = HEADER + 4 * n;
    let mut item = |parts: [&[u8]; 2], put: &mut dyn FnMut(usize, &[u8])| -> Result<u32, Error> {
        let start = at;
        for p in parts {
            put(at, p);
            at += p.len();
        }
        let end = at.next_multiple_of(4);
        put(at, &[0u8; 3][..end - at]);
        at = end;
        if end > usize::from(u16::MAX) { Err(Error::InvalidParameter) } else { Ok(start as u32) }
    };
    let name = item([name, &[0, 0]], put)?;
    for (offset, bytes) in [(0, &name.to_le_bytes()[..]), (4, &ty.to_le_bytes()), (6, &[0, 0])] {
        put(offset, bytes);
    }
    put(8, &flags.to_le_bytes());
    put(12, &count.to_le_bytes());
    for i in 0..count {
        let offset = match value(i) {
            Value::Number(v) => item([&v.to_le_bytes(), &[]], put)?,
            Value::Text(t) => item([t, &[0, 0]], put)?,
            Value::Counted(b) => item([&(b.len() as u32).to_le_bytes(), b], put)?,
        };
        put(HEADER + 4 * i as usize, &offset.to_le_bytes());
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn claims_take_their_relative_form() {
        let values = [Value::Number(7), Value::Text(b"a\0b\0"), Value::Counted(&[1, 2, 3])];
        let mut b = std::vec![0xCCu8; 128];
        let n =
            relative(b"N\0", STRING, 5, 3, &|i| values[i as usize], &mut |o, x| b[o..o + x.len()].copy_from_slice(x))
                .unwrap();
        assert_eq!(relative(b"N\0", STRING, 5, 3, &|i| values[i as usize], &mut |_, _| {}), Ok(n));
        let word = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        assert_eq!((word(0), word(4), word(8), word(12)), (28, 3, 5, 3));
        assert_eq!((word(16), word(20), word(24)), (32, 40, 48));
        assert_eq!(&b[28..32], b"N\0\0\0");
        assert_eq!(&b[32..40], &7u64.to_le_bytes());
        assert_eq!(&b[40..48], b"a\0b\0\0\0\0\0");
        assert_eq!(&b[48..56], &[3, 0, 0, 0, 1, 2, 3, 0]);
        assert_eq!((n, b[56]), (56, 0xCC));
    }

    #[test]
    fn empty_and_oversized_claims_are_refused() {
        let v = |_| Value::Number(0);
        assert_eq!(relative(b"", INT64, 0, 0, &v, &mut |_, _| {}), Err(Error::InvalidParameter));
        assert_eq!(relative(b"", INT64, 0, u32::MAX, &v, &mut |_, _| {}), Err(Error::InvalidParameter));
        let big = [0u8; 65536];
        let v = |_| Value::Counted(&big);
        assert_eq!(relative(b"", OCTETS, 0, 1, &v, &mut |_, _| {}), Err(Error::InvalidParameter));
    }
}
