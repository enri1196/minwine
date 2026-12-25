//! `RtlIsTextUnicode` (Learn's `IsTextUnicode`, D1167): tests that guess
//! whether a buffer is UTF-16 text.
//!
//! Learn describes each test. *Inferred*: the statistics, for which it gives
//! only the idea (text varies more in its low bytes than in its high ones)
//! and one example that passes, and how the tests make one answer.

/// `IS_TEXT_UNICODE_*`.
pub const ASCII16: u32 = 0x1;
pub const STATISTICS: u32 = 0x2;
pub const CONTROLS: u32 = 0x4;
pub const SIGNATURE: u32 = 0x8;
pub const REVERSE_ASCII16: u32 = 0x10;
pub const REVERSE_STATISTICS: u32 = 0x20;
pub const REVERSE_CONTROLS: u32 = 0x40;
pub const REVERSE_SIGNATURE: u32 = 0x80;
pub const ILLEGAL_CHARS: u32 = 0x100;
pub const ODD_LENGTH: u32 = 0x200;
pub const NULL_BYTES: u32 = 0x1000;
pub const UNICODE_MASK: u32 = 0xF;
pub const REVERSE_MASK: u32 = 0xF0;
pub const NOT_UNICODE_MASK: u32 = 0xF00;
pub const NOT_ASCII_MASK: u32 = 0xF000;

const BOM: u16 = 0xFEFF;

/// RETURN, LINEFEED, SPACE, CJK_SPACE and TAB.
fn control(u: u16) -> bool {
    matches!(u, 0x0D | 0x0A | 0x20 | 0x3000 | 0x09)
}

/// The tests the `len` bytes `at(0..len)` pass, and those that fail them.
pub fn tests(at: impl Fn(usize) -> u8, len: usize) -> u32 {
    let mut found = 0;
    if len < 2 {
        return found;
    }
    let (mut ascii, mut reverse_ascii) = (true, true);
    let (mut low, mut high) = (0u64, 0u64);
    let mut last = [0u8; 2];
    for i in 0..len / 2 {
        let b = [at(2 * i), at(2 * i + 1)];
        let (u, reversed) = (u16::from_le_bytes(b), u16::from_be_bytes(b));
        // A NUL passes neither ASCII test.
        ascii &= u < 0x80 && u != 0;
        reverse_ascii &= reversed < 0x80;
        low += u64::from(b[0].abs_diff(last[0]));
        high += u64::from(b[1].abs_diff(last[1]));
        last = b;
        if control(u) {
            found |= CONTROLS;
        }
        if control(reversed) {
            found |= REVERSE_CONTROLS;
        }
        if b.contains(&0) {
            found |= NULL_BYTES;
        }
        match (i, u) {
            (0, BOM) => found |= SIGNATURE,
            (0, _) if reversed == BOM => found |= REVERSE_SIGNATURE,
            // The terminator of a text is none of its characters *(inferred,
            // from what Wine expects)*.
            (_, 0) if 2 * i + 2 == len => {}
            // An embedded reversed mark, NUL, CR LF in one unit, U+FFFF.
            (_, 0xFFFE | 0 | 0x0A0D | 0xFFFF) => found |= ILLEGAL_CHARS,
            _ => {}
        }
    }
    if !len.is_multiple_of(2) {
        found |= ODD_LENGTH;
    }
    for (passed, flag) in [
        (ascii, ASCII16),
        (reverse_ascii, REVERSE_ASCII16),
        (3 * high < low, STATISTICS),
        (3 * low < high, REVERSE_STATISTICS),
    ] {
        if passed {
            found |= flag;
        }
    }
    found
}

/// Is a buffer that passes the tests `found` Unicode text? Not one with an
/// illegal character or an odd length, nor one whose bytes are reversed.
pub fn verdict(found: u32) -> bool {
    found & (NOT_UNICODE_MASK | REVERSE_MASK) == 0 && found & (UNICODE_MASK | NOT_ASCII_MASK) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(b: &[u8]) -> (u32, bool) {
        let found = tests(|i| b[i], b.len());
        (found, verdict(found))
    }

    #[test]
    fn each_test() {
        assert_eq!(of(b""), (0, false));
        assert_eq!(of(b"a"), (0, false));
        assert_eq!(of(b"a\0b\0"), (ASCII16 | STATISTICS | NULL_BYTES, true));
        assert_eq!(of(b"a\0 \0"), (ASCII16 | STATISTICS | CONTROLS | NULL_BYTES, true));
        assert_eq!(of(b"\0a\0b"), (REVERSE_ASCII16 | REVERSE_STATISTICS | NULL_BYTES, false));
        assert_eq!(of(b"\0a\0\t").0 & REVERSE_CONTROLS, REVERSE_CONTROLS);
        assert_eq!(of(b"\xFF\xFEa\0").0 & (SIGNATURE | REVERSE_SIGNATURE), SIGNATURE);
        assert_eq!(of(b"\xFE\xFF\0a").0 & (SIGNATURE | REVERSE_SIGNATURE | ILLEGAL_CHARS), REVERSE_SIGNATURE);
        for illegal in [b"\xFE\xFF", b"\0\0", b"\r\n", b"\xFF\xFF"] {
            assert_eq!(of(&[b'a', 0, illegal[0], illegal[1], b'b', 0]).0 & ILLEGAL_CHARS, ILLEGAL_CHARS);
        }
        let (terminated, text) = of(b"c\0d\0\0\0");
        assert!(text && terminated & (ILLEGAL_CHARS | ASCII16) == 0);
        assert_eq!(of(b"a\0b").0 & ODD_LENGTH, ODD_LENGTH);
        assert!(!of(b"a\0b").1);
        assert!(!of(b"plain text of bytes, sixty per cent").1);
    }

    #[test]
    fn learns_example_passes_the_statistics() {
        assert_eq!(of(b"\x41\x0A\x0D\x1D").0 & STATISTICS, STATISTICS);
    }
}
