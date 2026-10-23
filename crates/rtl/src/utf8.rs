//! UTF-8 conversions: `RtlUTF8ToUnicodeN` and `RtlUnicodeToUTF8N`.
//!
//! Invalid input becomes U+FFFD and the status `STATUS_SOME_NOT_MAPPED`
//! (one replacement per maximal invalid subsequence). Output is written
//! through a callback, one unit at a time, so ntdll can write guest memory
//! directly. When the output has room for only part of the result, as many
//! whole characters as fit are written and the status is
//! `STATUS_BUFFER_TOO_SMALL`.

use nt_types::NtStatus;

/// The outcome of a conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Converted {
    /// Units written (or needed, when counting).
    pub units: usize,
    pub status: NtStatus,
}

/// Emit `units` if there is room for all of them; returns false when not.
fn emit<T: Copy>(units: &[T], at: &mut usize, capacity: Option<usize>, out: &mut impl FnMut(usize, T)) -> bool {
    if capacity.is_some_and(|c| *at + units.len() > c) {
        return false;
    }
    for &u in units {
        out(*at, u);
        *at += 1;
    }
    true
}

/// UTF-8 to UTF-16. `capacity` is the room in units, or `None` to count.
pub fn to_utf16(src: &[u8], capacity: Option<usize>, mut out: impl FnMut(usize, u16)) -> Converted {
    let (mut at, mut replaced) = (0, false);
    for chunk in src.utf8_chunks() {
        for ch in chunk.valid().chars() {
            let mut b = [0u16; 2];
            if !emit(ch.encode_utf16(&mut b), &mut at, capacity, &mut out) {
                return Converted { units: at, status: NtStatus::BUFFER_TOO_SMALL };
            }
        }
        if !chunk.invalid().is_empty() {
            replaced = true;
            if !emit(&[0xFFFD], &mut at, capacity, &mut out) {
                return Converted { units: at, status: NtStatus::BUFFER_TOO_SMALL };
            }
        }
    }
    Converted { units: at, status: if replaced { NtStatus::SOME_NOT_MAPPED } else { NtStatus::SUCCESS } }
}

/// UTF-16 to UTF-8. `capacity` is the room in bytes, or `None` to count.
pub fn to_utf8(
    src: impl IntoIterator<Item = u16>,
    capacity: Option<usize>,
    mut out: impl FnMut(usize, u8),
) -> Converted {
    let (mut at, mut replaced) = (0, false);
    for r in char::decode_utf16(src) {
        let ch = r.unwrap_or_else(|_| {
            replaced = true;
            char::REPLACEMENT_CHARACTER
        });
        let mut b = [0u8; 4];
        if !emit(ch.encode_utf8(&mut b).as_bytes(), &mut at, capacity, &mut out) {
            return Converted { units: at, status: NtStatus::BUFFER_TOO_SMALL };
        }
    }
    Converted { units: at, status: if replaced { NtStatus::SOME_NOT_MAPPED } else { NtStatus::SUCCESS } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(src: &[u8], cap: Option<usize>) -> ([u16; 16], Converted) {
        let mut buf = [0u16; 16];
        let c = to_utf16(src, cap, |i, u| buf[i] = u);
        (buf, c)
    }

    #[test]
    fn utf8_to_utf16() {
        let (b, c) = utf16("aé€😀".as_bytes(), None);
        assert_eq!(c, Converted { units: 5, status: NtStatus::SUCCESS });
        assert_eq!(&b[..5], &[0x61, 0xE9, 0x20AC, 0xD83D, 0xDE00]);
        let (b, c) = utf16(b"a\xFFb\xE2\x82", None);
        assert_eq!(c, Converted { units: 4, status: NtStatus::SOME_NOT_MAPPED });
        assert_eq!(&b[..4], &[0x61, 0xFFFD, 0x62, 0xFFFD]);
        // Only whole characters are written when the output is short.
        let (b, c) = utf16("a😀".as_bytes(), Some(2));
        assert_eq!(c, Converted { units: 1, status: NtStatus::BUFFER_TOO_SMALL });
        assert_eq!(b[0], 0x61);
        assert_eq!(utf16(b"", Some(0)).1, Converted { units: 0, status: NtStatus::SUCCESS });
    }

    #[test]
    fn utf16_to_utf8() {
        let mut buf = [0u8; 16];
        let c = to_utf8([0x61, 0xE9, 0xD83D, 0xDE00], None, |i, u| buf[i] = u);
        assert_eq!(c, Converted { units: 7, status: NtStatus::SUCCESS });
        assert_eq!(&buf[..7], "aé😀".as_bytes());
        let c = to_utf8([0xD800, 0x41], None, |i, u| buf[i] = u);
        assert_eq!(c, Converted { units: 4, status: NtStatus::SOME_NOT_MAPPED });
        assert_eq!(&buf[..4], b"\xEF\xBF\xBDA");
        let c = to_utf8([0x41, 0xE9], Some(2), |i, u| buf[i] = u);
        assert_eq!(c, Converted { units: 1, status: NtStatus::BUFFER_TOO_SMALL });
    }
}
