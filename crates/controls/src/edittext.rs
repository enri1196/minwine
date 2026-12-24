//! Which messages of edit controls carry text, and the sizes user32 converts
//! it with between ANSI and Unicode senders and procedures (D1104). The
//! numbers are the system's, below WM_USER, whatever the window's class.

/// lParam is the string that goes in.
pub const EM_REPLACESEL: u32 = 0xC2;
/// lParam is the buffer line wParam's text comes back in. Its first WORD is
/// its size "in TCHARs", and the copied line has no terminating null character
/// (Learn, EM_GETLINE).
pub const EM_GETLINE: u32 = 0xC4;
/// wParam is a character.
pub const EM_SETPASSWORDCHAR: u32 = 0xCC;

/// The size EM_GETLINE asks a procedure of the other character set for, whose
/// answer is to fill the caller's `max` characters: an ANSI one's needs
/// `max_char` bytes for each, as many as the buffer's WORD can say; a Unicode
/// one's never needs more units than the caller has bytes.
pub fn line_request(max: u16, max_char: u32, to_ansi: bool) -> u16 {
    if to_ansi { u16::try_from(u32::from(max).saturating_mul(max_char.max(1))).unwrap_or(u16::MAX) } else { max }
}

/// How many of the `len` UTF-16 units `unit` gives fit in `max` as whole
/// characters, a surrogate pair being one, each taking what `size` answers for
/// its first unit and its number of units.
pub fn whole_characters(
    len: usize,
    max: usize,
    unit: impl Fn(usize) -> u16,
    size: impl Fn(usize, usize) -> usize,
) -> usize {
    let (mut at, mut used) = (0, 0);
    while at < len {
        let pair = at + 1 < len && (0xD800..0xDC00).contains(&unit(at)) && (0xDC00..0xE000).contains(&unit(at + 1));
        let units = if pair { 2 } else { 1 };
        used += size(at, units);
        if used > max {
            break;
        }
        at += units;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ansi_line_is_asked_for_with_room_for_its_longest_characters() {
        assert_eq!(line_request(10, 1, true), 10);
        assert_eq!(line_request(10, 2, true), 20);
        assert_eq!(line_request(10, 4, true), 40);
        assert_eq!(line_request(0, 4, true), 0);
        // The buffer's size is a WORD.
        assert_eq!(line_request(0x4000, 4, true), 0xFFFF);
        assert_eq!(line_request(0xFFFF, 1, true), 0xFFFF);
        // GetCPInfo gave nothing.
        assert_eq!(line_request(10, 0, true), 10);
        assert_eq!(line_request(10, 4, false), 10);
        assert_eq!(line_request(0xFFFF, 4, false), 0xFFFF);
    }

    fn fit(text: &str, max: usize, size: impl Fn(&str) -> usize) -> usize {
        let mut units = [0u16; 16];
        let len = text.encode_utf16().zip(&mut units).map(|(u, to)| *to = u).count();
        whole_characters(
            len,
            max,
            |i| units[i],
            |at, n| {
                let c = char::decode_utf16(units[at..at + n].iter().copied()).next().unwrap().unwrap();
                size(c.encode_utf8(&mut [0; 4]))
            },
        )
    }

    #[test]
    fn a_line_is_cut_between_characters() {
        // UTF-8: 1, 2, 3 and 4 bytes, the last a surrogate pair.
        let text = "a\u{e9}\u{3042}\u{1F600}b";
        let utf8 = |s: &str| s.len();
        let expected = [0, 1, 1, 2, 2, 2, 3, 3, 3, 3, 5, 6, 6];
        for (max, units) in expected.into_iter().enumerate() {
            assert_eq!(fit(text, max, utf8), units, "{max} bytes");
        }
        // A double-byte code page: "a" and katakana.
        let dbcs = |s: &str| if s.len() > 1 { 2 } else { 1 };
        assert_eq!([0, 1, 2, 3, 4, 5].map(|max| fit("a\u{30A2}\u{30A4}", max, dbcs)), [0, 1, 1, 2, 2, 3]);
        // Units of a UTF-16 buffer.
        let utf16 = |s: &str| s.encode_utf16().count();
        assert_eq!([2, 3, 4, 5, 6].map(|max| fit(text, max, utf16)), [2, 3, 3, 5, 6]);
    }

    #[test]
    fn a_lone_surrogate_is_a_character() {
        for units in [[0xD83Du16, 0x61], [0xDE00, 0xD83D], [0x61, 0xD83D]] {
            assert_eq!(whole_characters(2, 1, |i| units[i], |_, n| n), 1);
            assert_eq!(whole_characters(2, 2, |i| units[i], |_, n| n), 2);
        }
    }
}
