//! ScriptBreak (D752 §8): one `SCRIPT_LOGATTR` per UTF-16 unit.

use alloc::vec;
use alloc::vec::Vec;

use nt_types::abi::ScriptLogAttr;
use unicode_linebreak::{BreakClass, break_property, linebreaks};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Utf8, decode};

/// ScriptBreak's attributes, and whether a character whose words need a
/// dictionary (UAX #14 class SA) was met (`limit usp10-dictionary-breaks`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Breaks {
    pub attrs: Vec<ScriptLogAttr>,
    pub dictionary: bool,
}

/// `fWhiteSpace` (doc: breakable white space, all but the no-break
/// spaces): White_Space less U+00A0, U+2007 and U+202F.
#[must_use]
pub fn is_breakable_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{A0}' | '\u{2007}' | '\u{202F}')
}

/// ScriptBreak over `text`. A surrogate pair's second unit gets no
/// attribute.
#[must_use]
pub fn breaks(text: &[u16]) -> Breaks {
    let units = decode(text);
    let utf8 = Utf8::new(&units);
    let mut attrs = vec![ScriptLogAttr::default(); text.len()];
    // fCharStop: extended grapheme cluster starts (UAX #29).
    for (b, _) in utf8.s.grapheme_indices(true) {
        if let Some(i) = utf8.unit(b) {
            attrs[i].set_char_stop(1);
        }
    }
    // fWordStop: starts of word segments that are not white space.
    for (b, w) in utf8.s.split_word_bound_indices() {
        if !w.chars().all(char::is_whitespace)
            && let Some(i) = utf8.unit(b)
        {
            attrs[i].set_word_stop(1);
        }
    }
    // fSoftBreak: a line break opportunity before the character (UAX #14),
    // never before the first.
    for (b, _) in linebreaks(&utf8.s) {
        if b > 0
            && b < utf8.s.len()
            && let Some(i) = utf8.unit(b)
        {
            attrs[i].set_soft_break(1);
        }
    }
    let mut dictionary = false;
    for u in &units {
        if is_breakable_space(u.c) {
            attrs[u.at].set_white_space(1);
        }
        dictionary |= break_property(u32::from(u.c)) == BreakClass::ComplexContext;
    }
    Breaks { attrs, dictionary }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// One digit per unit: 1 where `which` is set.
    fn flags(text: &str, which: fn(&ScriptLogAttr) -> u8) -> String {
        breaks(&u(text)).attrs.iter().map(|a| if which(a) != 0 { '1' } else { '0' }).collect()
    }

    #[test]
    fn latin_words() {
        let t = "Hello, big world";
        assert_eq!(flags(t, ScriptLogAttr::char_stop), "1111111111111111");
        assert_eq!(flags(t, ScriptLogAttr::word_stop), "1000010100010000");
        assert_eq!(flags(t, ScriptLogAttr::soft_break), "0000000100010000");
        assert_eq!(flags(t, ScriptLogAttr::white_space), "0000001000100000");
        assert_eq!(flags(t, ScriptLogAttr::invalid), "0000000000000000");
        assert!(!breaks(&u(t)).dictionary);
    }

    #[test]
    fn combining_marks_are_not_char_stops() {
        // e + COMBINING ACUTE, then x.
        assert_eq!(flags("e\u{301}x", ScriptLogAttr::char_stop), "101");
        assert_eq!(flags("e\u{301}x", ScriptLogAttr::word_stop), "100");
    }

    #[test]
    fn no_break_spaces_are_not_breakable_white_space() {
        assert_eq!(flags("a\u{A0}b\u{2007}c\u{202F}d e\tf", ScriptLogAttr::white_space), "00000001010");
        assert_eq!(flags("a\u{A0}b", ScriptLogAttr::soft_break), "000");
    }

    #[test]
    fn a_mandatory_break_allows_a_break_after_it() {
        assert_eq!(flags("ab\ncd", ScriptLogAttr::soft_break), "00010");
        assert_eq!(flags("ab\ncd", ScriptLogAttr::white_space), "00100");
    }

    #[test]
    fn surrogate_pairs_have_one_set_of_attributes() {
        let a = breaks(&u("a\u{10330}b"));
        assert_eq!(a.attrs.len(), 4);
        assert_eq!(a.attrs[2], ScriptLogAttr::default());
        assert_eq!(a.attrs[1].char_stop(), 1);
    }

    #[test]
    fn thai_is_reported_as_needing_a_dictionary() {
        let b = breaks(&u("\u{E01}\u{E32}\u{E23}"));
        assert!(b.dictionary);
        assert_eq!(b.attrs.iter().filter(|a| a.soft_break() != 0).count(), 0);
    }
}
