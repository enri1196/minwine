//! `RtlIsTextUnicode`, which advapi32's `IsTextUnicode` is: is a buffer
//! likely to be UTF-16 text? The tests are Learn's of `IsTextUnicode`
//! (D1175). The one Learn leaves open is the statistical one: it only says
//! that the low bytes must vary more than the high ones.

pub const ASCII16: u32 = 0x1;
pub const STATISTICS: u32 = 0x2;
pub const CONTROLS: u32 = 0x4;
pub const SIGNATURE: u32 = 0x8;
/// The four of [`UNICODE_MASK`] for byte-reversed text are 4 bits higher.
const REVERSE_SHIFT: u32 = 4;
pub const ILLEGAL_CHARS: u32 = 0x100;
pub const ODD_LENGTH: u32 = 0x200;
pub const NULL_BYTES: u32 = 0x1000;
pub const UNICODE_MASK: u32 = 0xF;
pub const REVERSE_MASK: u32 = 0xF0;
pub const NOT_UNICODE_MASK: u32 = 0xF00;

/// The tests of [`UNICODE_MASK`] `units` pass.
fn unicode_tests(units: impl Iterator<Item = u16> + Clone) -> u32 {
    let Some(first) = units.clone().next() else { return 0 };
    let mut passed = 0;
    // No NUL is ASCII text, the terminator included (inferred, from what Wine
    // expects of `IsTextUnicode`; D1167).
    if units.clone().all(|u| (1..0x80).contains(&u)) {
        passed |= ASCII16;
    }
    // Text of one script stays on few pages: its low bytes vary more than
    // twice as much as its high ones (the factor is inferred; Learn's
    // example of 41 0A 0D 1D, which must pass, allows up to 2.7).
    let (mut low, mut high) = (0u32, 0u32);
    let mut last = first;
    // A byte-order mark is no letter.
    for u in units.clone().skip_while(|&u| u == 0xFEFF) {
        if last == 0xFEFF {
            last = u;
        }
        low += u32::from((u as u8).abs_diff(last as u8));
        high += u32::from(((u >> 8) as u8).abs_diff((last >> 8) as u8));
        last = u;
    }
    if low > 2 * high {
        passed |= STATISTICS;
    }
    if units.into_iter().any(|u| matches!(u, 0x0D | 0x0A | 0x20 | 0x3000 | 0x09)) {
        passed |= CONTROLS;
    }
    if first == 0xFEFF {
        passed |= SIGNATURE;
    }
    passed
}

/// Every test `text` passes. No test tells DBCS lead bytes apart
/// (`IS_TEXT_UNICODE_DBCS_LEADBYTE`): the ANSI code page has none (D48).
fn tests(text: &[u8]) -> u32 {
    let (pairs, odd) = text.as_chunks::<2>();
    let units = pairs.iter().map(|&p| u16::from_le_bytes(p));
    let mut passed = unicode_tests(units.clone()) | unicode_tests(units.clone().map(u16::swap_bytes)) << REVERSE_SHIFT;
    let embedded_bom = units.clone().skip(1).any(|u| u == 0xFFFE);
    // A terminator is none of the text's characters (inferred, as above).
    let nul = pairs.split_last().is_some_and(|(_, rest)| rest.contains(&[0, 0]));
    if embedded_bom || nul || units.clone().any(|u| matches!(u, 0x0A0D | 0xFFFF)) {
        passed |= ILLEGAL_CHARS;
    }
    if !odd.is_empty() {
        passed |= ODD_LENGTH;
    }
    if text.contains(&0) {
        passed |= NULL_BYTES;
    }
    passed
}

/// `IsTextUnicode`: the verdict, and which of the `asked` tests passed
/// (`None` asks for all, and for text in this byte order). The text is
/// Unicode when it passes a test for it and none of [`NOT_UNICODE_MASK`]
/// (inferred: Learn only says "passes the specified tests"). Null bytes
/// alone decide only when nothing about Unicode is asked.
pub fn is_unicode(text: &[u8], asked: Option<u32>) -> (bool, u32) {
    let passed = tests(text) & asked.unwrap_or(u32::MAX);
    let both = UNICODE_MASK | REVERSE_MASK;
    let decides = match asked {
        None => UNICODE_MASK,
        Some(a) if a & both == 0 => !NOT_UNICODE_MASK,
        Some(_) => both,
    };
    (passed & decides != 0 && passed & NOT_UNICODE_MASK == 0, passed)
}

#[cfg(test)]
mod check {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn reversed(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }

    #[test]
    fn text_in_either_order_and_ansi_text() {
        let (yes, all) = is_unicode(&wide("The quick fox"), None);
        assert!(yes);
        assert_eq!(all & 0xF7F, ASCII16 | STATISTICS | CONTROLS);
        assert!(is_unicode(&wide("\u{FEFF}Привет мир"), None).0);
        assert_eq!(is_unicode(&wide("\u{FEFF}Привет мир"), Some(0xF)).1, STATISTICS | CONTROLS | SIGNATURE);
        assert!(!is_unicode(b"plain old text, no nulls", None).0);
        // Reversed text only counts when it is asked for.
        let r = reversed("\u{FEFF}reversed");
        assert!(!is_unicode(&r, None).0);
        assert_eq!(is_unicode(&r, Some(REVERSE_MASK)), (true, (STATISTICS | SIGNATURE) << 4));
        assert_eq!(is_unicode(&r, Some(SIGNATURE)), (false, 0));
    }

    #[test]
    fn learns_example_passes_the_statistical_test() {
        assert_eq!(is_unicode(&[0x41, 0x0A, 0x0D, 0x1D], Some(STATISTICS)), (true, STATISTICS));
        // Repeated letters vary nowhere.
        assert_eq!(is_unicode(b"aaaaaaaa", Some(STATISTICS)), (false, 0));
    }

    #[test]
    fn what_cannot_be_unicode() {
        let mut odd = wide("text");
        odd.push(b'x');
        assert_eq!(is_unicode(&odd, Some(ASCII16 | ODD_LENGTH)), (false, ASCII16 | ODD_LENGTH));
        assert_eq!(is_unicode(&odd, Some(ASCII16)), (true, ASCII16), "not asked");
        for bad in ["a\0b", "a\u{0A0D}b", "a\u{FFFE}b", "a\u{FFFF}b"] {
            assert_eq!(is_unicode(&wide(bad), Some(ILLEGAL_CHARS)), (false, ILLEGAL_CHARS), "{bad:?}");
            assert!(!is_unicode(&wide(bad), None).0);
        }
        assert_eq!(is_unicode(b"a\0", Some(NULL_BYTES)), (true, NULL_BYTES));
        let (terminated, passed) = is_unicode(&wide("ends\0"), None);
        assert!(terminated && passed & (ASCII16 | ILLEGAL_CHARS) == 0 && passed & STATISTICS != 0);
        assert_eq!(is_unicode(&wide("ends\0\0"), Some(ILLEGAL_CHARS)), (false, ILLEGAL_CHARS));
        // Too short to tell.
        assert_eq!(is_unicode(b"", None), (false, 0));
        assert_eq!(is_unicode(b"a", None), (false, ODD_LENGTH));
    }
}
