//! The scripts of characters, for kernelbase's `GetStringScripts`,
//! `VerifyScripts` and `IsNLSDefinedString` (D1279, D1334), by their Learn
//! pages and native run 51923981536 (probe `text`).
//!
//! Learn names Unicode 4.1's Scripts.txt; the data here is newer, so a
//! character added since then has its script rather than "Zzzz".

use crate::script_data::{NAMES, RUNS};

/// Unicode's codes for unassigned and private characters, for the common
/// ones and for the inherited ones; Windows calls the last "Qaai".
const UNKNOWN: [u8; 4] = *b"Zzzz";
const COMMON: [u8; 4] = *b"Zyyy";
const INHERITED: [u8; 4] = *b"Zinh";
const QAAI: [u8; 4] = *b"Qaai";

/// The ISO 15924 code of a character's script.
fn script(c: u32) -> [u8; 4] {
    let run = RUNS.partition_point(|&r| r >> 8 <= c) - 1;
    NAMES[(RUNS[run] & 0xFF) as usize]
}

/// Whether an NLS function has a defined result for each character (Learn,
/// `IsNLSDefinedString`): false for an undefined character and for a
/// surrogate without its pair, and for a private-use character.
pub fn all_defined(units: impl Iterator<Item = u16>) -> bool {
    char::decode_utf16(units).all(|c| c.is_ok_and(|c| c == '\0' || script(c as u32) != UNKNOWN))
}

/// The scripts of a string, each once.
#[derive(Debug, Default)]
pub struct Found {
    /// A bit for each of `NAMES`.
    seen: [u32; NAMES.len().div_ceil(32)],
}

impl Found {
    pub fn new(units: impl Iterator<Item = u16>) -> Found {
        let mut found = Found::default();
        for c in char::decode_utf16(units) {
            // A surrogate without its pair is no character: it has no script.
            let name = c.map_or(UNKNOWN, |c| script(c as u32));
            let i = NAMES.partition_point(|n| *n < name);
            found.seen[i / 32] |= 1 << (i % 32);
        }
        found
    }

    /// The codes in alphabetical order; with `inherited_common`, "Zyyy" and
    /// "Qaai" before them. That "Zyyy" is first is observed, the place of
    /// "Qaai" inferred.
    pub fn names(&self, inherited_common: bool) -> impl Iterator<Item = [u8; 4]> {
        let has = |name: &[u8; 4]| {
            let i = NAMES.partition_point(|n| n < name);
            self.seen[i / 32] & 1 << (i % 32) != 0
        };
        let common = (inherited_common && has(&COMMON)).then_some(COMMON);
        let inherited = (inherited_common && has(&INHERITED)).then_some(QAAI);
        let plain = NAMES.iter().copied().filter(move |n| has(n) && ![INHERITED, COMMON].contains(n));
        common.into_iter().chain(inherited).chain(plain)
    }
}

/// A list of scripts, "Latn;Cyrl;" (Learn, `VerifyScripts`): a capital,
/// three small letters and a semicolon each. `None` for a string that is not
/// one.
pub fn count(list: impl Iterator<Item = u16>) -> Option<usize> {
    let mut n = 0;
    for c in list {
        let right = u8::try_from(c).is_ok_and(|c| match n % 5 {
            0 => c.is_ascii_uppercase(),
            4 => c == b';',
            _ => c.is_ascii_lowercase(),
        });
        if !right {
            return None;
        }
        n += 1;
    }
    (n % 5 == 0).then_some(n / 5)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;
    use unicode_script::UnicodeScript;

    fn units(s: &str) -> impl Iterator<Item = u16> {
        s.encode_utf16()
    }

    fn scripts(s: impl Iterator<Item = u16>, all: bool) -> String {
        Found::new(s).names(all).map(|n| String::from_utf8(n.to_vec()).unwrap() + ";").collect()
    }

    #[test]
    fn learns_examples() {
        assert_eq!(scripts(units("Microsoft.com"), false), "Latn;");
        // Windows has the common ones first, Learn last.
        assert_eq!(scripts(units("Microsoft.com"), true), "Zyyy;Latn;");
        assert_eq!(scripts(units("Ni\u{f1}o"), true), "Latn;");
        assert_eq!(scripts(units("Nin\u{303}o"), true), "Qaai;Latn;");
        // Its text says alphabetical order, its table "Latn;Cyrl;".
        assert_eq!(scripts(units("Sp\u{43e}\u{43e}f"), false), "Cyrl;Latn;");
        assert_eq!(scripts(units("\u{f000}"), false), "Zzzz;");
        assert_eq!(scripts(units("\u{f000}"), true), "Zzzz;");
    }

    #[test]
    fn supplementary_and_ill_formed() {
        assert_eq!(scripts(units("\u{10330}\u{20000}"), false), "Goth;Hani;");
        assert_eq!(scripts([0xD800, 0x41].into_iter(), false), "Latn;Zzzz;");
        assert_eq!(scripts(units(""), true), "");
        assert!(all_defined(units("a\u{20000}\0\u{303}")));
        for bad in [&[0x378u16][..], &[0xE000], &[0xD800], &[0xDC00, 0xD800], &[0xDB80, 0xDC00], &[0xFFFF]] {
            assert!(!all_defined(bad.iter().copied()), "{bad:x?}");
        }
    }

    #[test]
    fn the_table_is_the_crates() {
        for c in (0..=0x10FFFF).filter_map(char::from_u32) {
            assert_eq!(script(c as u32), c.script().short_name().as_bytes(), "U+{:04X}", c as u32);
        }
        assert!(NAMES.is_sorted() && !NAMES.contains(&QAAI));
    }

    #[test]
    fn lists() {
        let n = |s: &str| count(units(s).collect::<Vec<_>>().into_iter());
        assert_eq!((n("Latn;"), n("Hani;Hira;Kana;"), n("")), (Some(1), Some(3), Some(0)));
        for bad in ["Latn", "Latn;Cyrl", "Lat;", "Latn;;", ";", "La1n;", "Latn; ", "latn;", "LATN;", "Latin;"] {
            assert_eq!(n(bad), None, "{bad}");
        }
    }
}
