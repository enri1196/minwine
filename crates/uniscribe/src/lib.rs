//! Uniscribe's rules for usp10.dll (M9 Task 46, D752), on the host: what
//! the seven functions OpenTTD 15.3 calls compute, apart from the font
//! work (`text::shape`).
//!
//! - [`itemize`]: ScriptItemize, UAX #9 levels (unicode-bidi) and UAX #24
//!   scripts (unicode-script) cut into items;
//! - [`breaks`]: ScriptBreak's `SCRIPT_LOGATTR`s (UAX #29 graphemes and
//!   words, UAX #14 line breaks);
//! - [`layout`]: ScriptLayout (UAX #9 rule L2) and ScriptGetLogicalWidths;
//! - [`clusters`]: a shaped run's `pwLogClust` and `SCRIPT_VISATTR`s;
//! - [`script`]: minwine's `eScript` numbers.
//!
//! Every rule is labelled in D752 as "doc" (Microsoft Learn) or
//! "inferred" (minwine's reading where Learn is silent).

#![no_std]

extern crate alloc;

pub mod breaks;
pub mod clusters;
pub mod itemize;
pub mod layout;
pub mod script;

use alloc::vec::Vec;

/// One code point of a UTF-16 string: the index of its first unit and the
/// character, U+FFFD for an unpaired surrogate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    pub at: usize,
    pub c: char,
}

/// The code points of `text`.
#[must_use]
pub fn decode(text: &[u16]) -> Vec<Unit> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    for r in char::decode_utf16(text.iter().copied()) {
        let (c, len) = match r {
            Ok(c) => (c, c.len_utf16()),
            Err(_) => (char::REPLACEMENT_CHARACTER, 1),
        };
        out.push(Unit { at, c });
        at += len;
    }
    out
}

/// `text` as UTF-8 for the segmentation crates, and for each byte offset
/// of a character the UTF-16 index of its first unit.
pub(crate) struct Utf8 {
    pub s: alloc::string::String,
    /// (byte offset, unit index), ascending.
    pub map: Vec<(usize, usize)>,
}

impl Utf8 {
    pub fn new(units: &[Unit]) -> Utf8 {
        let mut s = alloc::string::String::new();
        let mut map = Vec::with_capacity(units.len());
        for u in units {
            map.push((s.len(), u.at));
            s.push(u.c);
        }
        Utf8 { s, map }
    }

    /// The unit index of the character at byte offset `b`.
    pub fn unit(&self, b: usize) -> Option<usize> {
        self.map.binary_search_by_key(&b, |&(o, _)| o).ok().map(|i| self.map[i].1)
    }
}

/// A C0 or C1 control character (general category Cc).
#[must_use]
pub const fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1F}' | '\u{7F}'..='\u{9F}')
}
