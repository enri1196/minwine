//! UTF-8 conversions: `RtlUTF8ToUnicodeN` and `RtlUnicodeToUTF8N`.
//!
//! Invalid input becomes U+FFFD and the status `STATUS_SOME_NOT_MAPPED`
//! (one replacement per maximal invalid subsequence). Output is written
//! through a callback, one unit at a time, so ntdll can write guest memory
//! directly. When the output has room for only part of the result, as many
//! whole characters as fit are written and the status is
//! `STATUS_BUFFER_TOO_SMALL`.
//!
//! Input is read one unit at a time through an iterator as well, so ntdll
//! never holds a Rust reference over the program's source while it writes
//! the destination: the two may overlap (D683).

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
///
/// The bytes are decoded as they arrive, with the Unicode Standard's
/// "maximal subpart" rule (section 3.9, table 3-7) that `str::from_utf8`
/// and `<[u8]>::utf8_chunks` follow: each maximal invalid subsequence is
/// one U+FFFD. Reading stops when the output is full.
pub fn to_utf16(
    src: impl IntoIterator<Item = u8>,
    capacity: Option<usize>,
    mut out: impl FnMut(usize, u16),
) -> Converted {
    let (mut at, mut replaced) = (0, false);
    let mut d = Decoder::default();
    let mut put = |r: Option<char>, at: &mut usize| -> bool {
        let ch = r.unwrap_or_else(|| {
            replaced = true;
            char::REPLACEMENT_CHARACTER
        });
        let mut b = [0u16; 2];
        emit(ch.encode_utf16(&mut b), at, capacity, &mut out)
    };
    for byte in src {
        let (first, second) = d.push(byte);
        for r in [first, second].into_iter().flatten() {
            if !put(r, &mut at) {
                return Converted { units: at, status: NtStatus::BUFFER_TOO_SMALL };
            }
        }
    }
    if d.need > 0 && !put(None, &mut at) {
        return Converted { units: at, status: NtStatus::BUFFER_TOO_SMALL };
    }
    Converted { units: at, status: if replaced { NtStatus::SOME_NOT_MAPPED } else { NtStatus::SUCCESS } }
}

/// A UTF-8 decoder fed one byte at a time.
#[derive(Default)]
struct Decoder {
    /// Continuation bytes still needed.
    need: u8,
    /// The code point so far.
    cp: u32,
    /// The range the next continuation byte must be in (table 3-7).
    lo: u8,
    hi: u8,
}

impl Decoder {
    /// Feed `b`. Returns up to two results: `Some(Some(ch))` for a decoded
    /// character, `Some(None)` for a maximal invalid subsequence. Two come
    /// back when `b` ends an invalid subsequence and is itself a whole
    /// character or invalid (it is then read again as a lead byte).
    fn push(&mut self, b: u8) -> (Option<Option<char>>, Option<Option<char>>) {
        if self.need > 0 {
            if (self.lo..=self.hi).contains(&b) {
                self.cp = (self.cp << 6) | u32::from(b & 0x3F);
                self.need -= 1;
                (self.lo, self.hi) = (0x80, 0xBF);
                return (if self.need == 0 { Some(char::from_u32(self.cp)) } else { None }, None);
            }
            self.need = 0;
            return (Some(None), self.lead(b));
        }
        (self.lead(b), None)
    }

    /// `b` as the first byte of a sequence.
    fn lead(&mut self, b: u8) -> Option<Option<char>> {
        let (need, cp, lo, hi) = match b {
            0x00..=0x7F => return Some(Some(char::from(b))),
            0xC2..=0xDF => (1, b & 0x1F, 0x80, 0xBF),
            0xE0 => (2, 0, 0xA0, 0xBF),
            0xE1..=0xEC | 0xEE..=0xEF => (2, b & 0x0F, 0x80, 0xBF),
            0xED => (2, 0x0D, 0x80, 0x9F),
            0xF0 => (3, 0, 0x90, 0xBF),
            0xF1..=0xF3 => (3, b & 0x07, 0x80, 0xBF),
            0xF4 => (3, 0x04, 0x80, 0x8F),
            _ => return Some(None),
        };
        (self.need, self.cp, self.lo, self.hi) = (need, u32::from(cp), lo, hi);
        None
    }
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
    extern crate std;

    use super::*;

    fn utf16(src: &[u8], cap: Option<usize>) -> ([u16; 16], Converted) {
        let mut buf = [0u16; 16];
        let c = to_utf16(src.iter().copied(), cap, |i, u| buf[i] = u);
        (buf, c)
    }

    /// What `utf8_chunks`, the standard library's maximal-subpart decoder,
    /// makes of `src`: the units and whether anything was replaced.
    fn reference(src: &[u8]) -> (std::vec::Vec<u16>, bool) {
        let (mut v, mut replaced) = (std::vec::Vec::new(), false);
        for chunk in src.utf8_chunks() {
            v.extend(chunk.valid().encode_utf16());
            if !chunk.invalid().is_empty() {
                replaced = true;
                v.push(0xFFFD);
            }
        }
        (v, replaced)
    }

    fn check(src: &[u8]) {
        let mut got = std::vec::Vec::new();
        let c = to_utf16(src.iter().copied(), None, |i, u| {
            assert_eq!(i, got.len());
            got.push(u);
        });
        let (want, replaced) = reference(src);
        assert_eq!(got, want, "{src:02x?}");
        assert_eq!(c.units, want.len(), "{src:02x?}");
        let status = if replaced { NtStatus::SOME_NOT_MAPPED } else { NtStatus::SUCCESS };
        assert_eq!(c.status, status, "{src:02x?}");
    }

    /// The byte-at-a-time decoder agrees with `utf8_chunks` on every
    /// sequence of up to two bytes, and on every sequence of up to four
    /// bytes drawn from the values where table 3-7's ranges change.
    #[test]
    fn streaming_matches_utf8_chunks() {
        for a in 0..=255u8 {
            check(&[a]);
            for b in 0..=255u8 {
                check(&[a, b]);
            }
        }
        const EDGES: [u8; 25] = [
            0x00, 0x41, 0x7F, 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0, 0xC1, 0xC2, 0xDF, 0xE0, 0xE1, 0xEC, 0xED, 0xEE,
            0xEF, 0xF0, 0xF1, 0xF3, 0xF4, 0xF5, 0xFF,
        ];
        for &a in &EDGES {
            for &b in &EDGES {
                for &c in &EDGES {
                    check(&[a, b, c]);
                    for &d in &EDGES {
                        check(&[a, b, c, d]);
                        check(&[0x41, a, b, c, d, 0x42]);
                    }
                }
            }
        }
    }

    /// The source is read only as far as the output needs: a reader that
    /// would fault past the room is never asked for those bytes.
    #[test]
    fn reading_stops_when_the_output_is_full() {
        let src = b"abcdef";
        let mut read = 0;
        let c = to_utf16(src.iter().copied().inspect(|_| read += 1), Some(2), |_, _| {});
        assert_eq!(c, Converted { units: 2, status: NtStatus::BUFFER_TOO_SMALL });
        assert_eq!(read, 3);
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
