//! `RtlHashUnicodeString`.

use nt_types::NtStatus;

use crate::case;

/// `HASH_STRING_ALGORITHM_DEFAULT` and `HASH_STRING_ALGORITHM_X65599`.
pub const DEFAULT: u32 = 0;
pub const X65599: u32 = 1;

/// The documented x65599 hash: `h = h * 65599 + c` over the (upcased, if
/// case-insensitive) UTF-16 units. The default algorithm is x65599.
pub fn hash(s: impl IntoIterator<Item = u16>, case_insensitive: bool, algorithm: u32) -> Result<u32, NtStatus> {
    if algorithm != DEFAULT && algorithm != X65599 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(s.into_iter().fold(0u32, |h, c| {
        let c = if case_insensitive { case::upcase(c) } else { c };
        h.wrapping_mul(65599).wrapping_add(c as u32)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x65599() {
        assert_eq!(hash([], false, X65599), Ok(0));
        assert_eq!(hash([0x41], false, DEFAULT), Ok(0x41));
        assert_eq!(hash([0x41, 0x42], false, X65599), Ok(0x41 * 65599 + 0x42));
        assert_eq!(hash([0x61, 0x62], true, X65599), hash([0x41, 0x42], false, X65599));
        assert_eq!(hash([0x41], false, 2), Err(NtStatus::INVALID_PARAMETER));
    }
}
