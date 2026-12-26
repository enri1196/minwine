//! `RtlIsTextUnicode`, which advapi32's `IsTextUnicode` is: is a buffer
//! likely to be UTF-16 text? The tests are Learn's of `IsTextUnicode`
//! (D1281), as native run 51923981536 (probe `text`) showed them (D1334). The
//! one it leaves open is the statistical one: Learn only says that the low
//! bytes must vary more than the high ones.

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

/// Whether the low bytes of `units` vary more than the high ones. The sums of
/// differences and the factor are inferred: that run's samples put it between
/// 1.6 (a reversed signature, which fails) and 1.8 (U+2028, which passes).
fn varies(units: impl Iterator<Item = u16> + Clone) -> bool {
    let (mut low, mut high) = (0u32, 0u32);
    for (a, b) in units.clone().zip(units.skip(1)) {
        low += u32::from((a as u8).abs_diff(b as u8));
        high += u32::from(((a >> 8) as u8).abs_diff((b >> 8) as u8));
    }
    3 * low > 5 * high
}

fn is_control(u: u16) -> bool {
    matches!(u, 0x0D | 0x0A | 0x20 | 0x3000 | 0x09)
}

/// Every test `text` passes. No test tells DBCS lead bytes apart
/// (`IS_TEXT_UNICODE_DBCS_LEADBYTE`): the ANSI code page has none (D48).
fn tests(text: &[u8]) -> u32 {
    let (pairs, odd) = text.as_chunks::<2>();
    let units = pairs.iter().map(|&p| u16::from_le_bytes(p));
    let swapped = units.clone().map(u16::swap_bytes);
    if units.clone().next() == Some(0xFEFF) {
        // The signature settles it: no other test runs.
        return SIGNATURE;
    }
    let mut passed = 0;
    let mut set = |yes: bool, bit: u32| passed |= u32::from(yes) * bit;
    // In this byte order only a text with its terminator and without one of
    // the control characters is ASCII, in the other one a text without a NUL.
    let ends = pairs.last() == Some(&[0, 0]);
    set(ends && units.clone().all(|u| u < 0x80 && !is_control(u)), ASCII16);
    set(!pairs.is_empty() && swapped.clone().all(|u| (1..0x80).contains(&u)), ASCII16 << REVERSE_SHIFT);
    // Windows does not take the bytes "this app", whose even ones vary more,
    // or "abc\0defg", whose odd ones do, for Unicode. That ASCII texts whose
    // units are mostly two characters are never taken for it is inferred.
    let letter = |b: &u8| matches!(b, b'\t' | b'\n' | b'\r' | b' '..=b'~');
    let two = pairs.iter().filter(|p| p.iter().all(letter)).count();
    let ascii = text.iter().all(|b| *b == 0 || letter(b)) && 2 * two > pairs.len();
    set(!ascii && varies(units.clone()), STATISTICS);
    set(!ascii && varies(swapped.clone()), STATISTICS << REVERSE_SHIFT);
    set(units.clone().any(is_control), CONTROLS);
    set(swapped.clone().any(is_control), CONTROLS << REVERSE_SHIFT);
    set(swapped.clone().next() == Some(0xFEFF), SIGNATURE << REVERSE_SHIFT);
    // A terminator is none of the text's characters.
    let nul = pairs.split_last().is_some_and(|(_, rest)| rest.contains(&[0, 0]));
    set(nul || units.clone().any(|u| matches!(u, 0x0A0D | 0xFFFE | 0xFFFF)), ILLEGAL_CHARS);
    set(!odd.is_empty(), ODD_LENGTH);
    set(text.contains(&0), NULL_BYTES);
    passed
}

/// `IsTextUnicode`: the verdict, and which of the `asked` tests passed
/// (`None` asks for all). The text is Unicode when it passes one and none of
/// [`REVERSE_MASK`] and [`NOT_UNICODE_MASK`].
pub fn is_unicode(text: &[u8], asked: Option<u32>) -> (bool, u32) {
    if text.len() <= 2 && text != [0xFF, 0xFE] {
        // Too short to tell: Windows says so with these two, asked or not.
        return (false, ASCII16 | CONTROLS);
    }
    let passed = tests(text) & asked.unwrap_or(u32::MAX);
    (passed != 0 && passed & (REVERSE_MASK | NOT_UNICODE_MASK) == 0, passed)
}

#[cfg(test)]
mod check {
    extern crate std;
    use super::*;

    /// Run 51923981536: the verdict and the tests passed when all are asked.
    #[test]
    fn as_windows() {
        let samples: [(&[u8], bool, u32); 20] = [
            (b"a\0b\0c\0 \0d\0e\0", true, 0x1006),
            (b"\0a\0b\0c\0 \0d\0e", false, 0x1070),
            (b"abcdefghijkl", false, 0),
            (b"abcdefghijk", false, 0x200),
            (b"\xFF\xFEa\0b\0", true, 8),
            (b"\xFE\xFF\0a\0b", false, 0x1180),
            (b"\xFF\xFE", true, 8),
            (b"a\0\xFF\xFFb\0", false, 0x1100),
            (b"a\0\0\0b\0", false, 0x1102),
            (b"a\0b\0\0\0", true, 0x1003),
            (b"a\0\r\0\n\0b\0", true, 0x1006),
            (b"a\0\x0D\x0Ab\0", false, 0x1102),
            (b"a\0\x28\x20b\0", true, 0x1002),
            (b"\x1F\x04\x40\x04\x38\x04\x32\x04\x35\x04\x42\x04", true, 2),
            (b"\x53\x30\x93\x30\x6B\x30\x61\x30\x6F\x30", true, 2),
            (b"a\0", false, 5),
            (b"", false, 5),
            (b"\0\0\0\0\0\0\0\0", false, 0x1101),
            (b"this app", false, 0),
            (b"abc\0defg", true, 0x1000),
        ];
        for (text, yes, passed) in samples {
            assert_eq!(is_unicode(text, None), (yes, passed), "{text:x?}");
        }
    }

    #[test]
    fn only_what_is_asked_counts() {
        let text = b"a\0\0\0b\0";
        assert_eq!(is_unicode(text, Some(UNICODE_MASK)), (true, STATISTICS));
        assert_eq!(is_unicode(text, Some(ILLEGAL_CHARS)), (false, ILLEGAL_CHARS));
        assert_eq!(is_unicode(text, Some(NULL_BYTES)), (true, NULL_BYTES));
        assert_eq!(is_unicode(text, Some(0)), (false, 0));
        assert_eq!(is_unicode(b"\0a\0b\0c", Some(REVERSE_MASK)), (false, 0x30));
        assert_eq!(is_unicode(b"\xFF\xFEa\0b\0", Some(STATISTICS)), (false, 0));
        assert_eq!(is_unicode(b"a", Some(0)), (false, 5));
    }

    /// The same run's m11_b_p04_text_checks and m11_b_p08_names.
    #[test]
    fn a_blank_keeps_a_text_from_being_ascii() {
        assert_eq!(is_unicode(b"a\0 \0b\0", Some(ASCII16)), (false, 0));
        assert_eq!(is_unicode(b"a\0 \0b\0\0\0", Some(ASCII16 | ILLEGAL_CHARS)), (false, 0));
        assert_eq!(is_unicode(b"\0t\0w\0o\0 ", Some(ASCII16 << REVERSE_SHIFT)), (false, 0x10));
    }

    #[test]
    fn learns_example_passes_the_statistical_test() {
        assert_eq!(is_unicode(&[0x41, 0x0A, 0x0D, 0x1D], Some(STATISTICS)), (true, STATISTICS));
        // Repeated letters vary nowhere.
        assert_eq!(is_unicode(b"\xE9\xE9\xE9\xE9", Some(STATISTICS)), (false, 0));
    }
}
