//! What ntdll's C runtime does its own way (M11, D1161): its character
//! classes, which know Latin-1 and nothing beyond, and the number
//! conversions that check nothing. ntdll's CRT has the "C" locale only. The
//! rules are those of D1161, D1162 and D1199; `strtol` and its relatives are
//! [`crate::strto::int`], as ucrtbase's (D987), and the string functions
//! both runtimes share are in [`crate::cstring`].

use crate::classification::ctype1;
use crate::printf::Unit;
use crate::strto;

/// The `_ctype` bits.
pub const UPPER: u16 = 0x1;
pub const LOWER: u16 = 0x2;
pub const DIGIT: u16 = 0x4;
pub const SPACE: u16 = 0x8;
pub const PUNCT: u16 = 0x10;
pub const CONTROL: u16 = 0x20;
pub const BLANK: u16 = 0x40;
pub const HEX: u16 = 0x80;
/// The bit only the wide classification sets.
pub const LETTER: u16 = 0x100;
/// CTYPE1's mark of an assigned character, which no class function has.
const DEFINED: u16 = 0x200;
/// `isalpha`, `isalnum`, `isgraph`, `isprint` as masks of a byte.
pub const ALPHA: u16 = UPPER | LOWER;
pub const ALNUM: u16 = ALPHA | DIGIT;
pub const GRAPH: u16 = ALNUM | PUNCT;
pub const PRINT: u16 = GRAPH | BLANK;

/// The class of UTF-16 unit `c`: Latin-1's, and 0 for any other (D1199).
///
/// The bits are those of [`ctype1`], this crate's CTYPE1 from the Unicode
/// Character Database (D177), whose [`PUNCT`] above ASCII is Unicode's
/// punctuation only. Learn has `iswpunct` true for each printable character
/// that is no space, letter or digit, so a symbol or a number that is no
/// digit is [`PUNCT`] too. The soft hyphen, a format character, has no class.
pub fn wide_class(c: u32) -> u16 {
    let Ok(unit @ 0..=0xff) = u16::try_from(c) else { return 0 };
    match ctype1(unit).unwrap_or(0) & !DEFINED {
        0 if unit != 0xad => PUNCT,
        class => class,
    }
}

/// `iswctype(c, mask)`: the bits of `mask` that `c` has.
pub fn wide_is(c: u32, mask: u16) -> i32 {
    i32::from(wide_class(c) & mask)
}

/// `isalpha` and the others: the bits of `mask` that the byte `c` has.
/// ASCII only, -1 (`EOF`) and every other value have none. A tab is not
/// [`BLANK`], which would make it printable, and no byte has [`LETTER`],
/// unlike the wide classes.
pub fn narrow_is(c: i32, mask: u16) -> i32 {
    match c {
        0x09 => i32::from((CONTROL | SPACE) & mask),
        0..=0x7f => i32::from(wide_class(c as u32) & !LETTER & mask),
        _ => 0,
    }
}

/// `__iscsymf` and `__iscsym`: a letter, or an underscore, or for the
/// latter a digit too.
pub fn is_symbol(c: i32, first: bool) -> bool {
    c == 0x5f || narrow_is(c, if first { ALPHA } else { ALNUM }) != 0
}

/// `towlower`: Latin-1's capitals only.
pub fn wide_lower(c: u16) -> u16 {
    if matches!(c, 0x41..=0x5a | 0xc0..=0xd6 | 0xd8..=0xde) { c + 0x20 } else { c }
}

/// `tolower(c)`: `c`'s low byte decides, the rest of `c` stays.
pub fn lower(c: i32) -> i32 {
    if (c as u8).is_ascii_uppercase() { c.wrapping_add(0x20) } else { c }
}

/// `atoi`, `atol`, `_atoi64` and the wide forms: white space, a sign and
/// decimal digits, the value modulo 2^64 (the caller keeps its low half for
/// an `int`).
pub fn decimal(at: impl Fn(usize) -> u32) -> u64 {
    let mut i = 0;
    while strto::is_space(at(i)) {
        i += 1;
    }
    let negative = at(i) == 0x2d;
    if negative || at(i) == 0x2b {
        i += 1;
    }
    let mut value = 0u64;
    while let d @ 0x30..=0x39 = at(i) {
        value = value.wrapping_mul(10).wrapping_add(u64::from(d - 0x30));
        i += 1;
    }
    if negative { value.wrapping_neg() } else { value }
}

/// `_itoa` and its forms, which check nothing: the text of `v` in `radix`,
/// a minus sign first when `negative`, and its length in `out`. A radix
/// above 36 goes on past `z`. One below 2 has no digits, so the text is
/// empty.
pub fn digits<C: Unit>(mut v: u64, negative: bool, radix: u32, out: &mut [C; 66]) -> usize {
    if radix < 2 {
        return 0;
    }
    let mut n = 0;
    loop {
        let d = (v % u64::from(radix)) as u32;
        out[n] = C::from_u32(if d < 10 { 0x30 + d } else { 0x61 - 10 + d });
        n += 1;
        v /= u64::from(radix);
        if v == 0 {
            break;
        }
    }
    if negative {
        out[n] = C::from_u32(0x2d);
        n += 1;
    }
    out[..n].reverse();
    n
}

/// The magnitude and sign `_itoa`, `_ltoa` and `_i64toa` write: only a
/// decimal number is signed; in another radix a negative one is its bits.
pub fn signed_parts(v: i64, bits: u32, radix: i32) -> (u64, bool) {
    if radix == 10 && v < 0 {
        (v.unsigned_abs(), true)
    } else {
        (if bits == 64 { v as u64 } else { u64::from(v as u32) }, false)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::{String, ToString};

    /// Each Latin-1 character by Unicode's properties and Learn's
    /// definitions of the `isw*` functions, without the table's help.
    #[test]
    fn classes_of_latin_1() {
        for ch in '\0'..='\u{ff}' {
            let ascii_or_no_break_space = ch.is_ascii() || ch == '\u{a0}';
            let mut want = 0;
            for (bit, has) in [
                (LETTER, ch.is_alphabetic()),
                (UPPER, ch.is_uppercase()),
                // With a capital: the ordinal indicators have none.
                (LOWER, ch.is_lowercase() && ch.to_uppercase().next() != Some(ch)),
                (DIGIT, ch.is_ascii_digit()),
                (HEX, ch.is_ascii_hexdigit()),
                (CONTROL, ch.is_control()),
                // U+0085 is a control only.
                (SPACE, ch.is_whitespace() && ascii_or_no_break_space),
                (BLANK, matches!(ch, '\t' | ' ' | '\u{a0}')),
            ] {
                want |= if has { bit } else { 0 };
            }
            if want == 0 && ch != '\u{ad}' {
                want = PUNCT;
            }
            assert_eq!(wide_class(u32::from(ch)), want, "{ch:?}");
        }
        for c in (0x100..0x10000).chain([0x10041, u32::MAX]) {
            assert_eq!(wide_class(c), 0, "{c:#x}");
        }
        assert_eq!(wide_is(u32::from(b'A'), LETTER | ALPHA), i32::from(LETTER | UPPER));
    }

    #[test]
    fn bytes_are_ascii_only() {
        assert_eq!(narrow_is(i32::from(b'A'), ALPHA), 1);
        assert_eq!(narrow_is(i32::from(b'a'), HEX), 0x80);
        assert_eq!(narrow_is(9, BLANK), 0);
        assert_eq!(narrow_is(9, SPACE), 8);
        assert_eq!(narrow_is(0x20, PRINT), 0x40);
        assert_eq!(narrow_is(0x20, GRAPH), 0);
        assert_eq!(narrow_is(0x41, 0xffff), 0x81);
        for c in (0x80..=0xff).chain([-1, -0x80, 0x100 + 0x41, i32::MAX, i32::MIN]) {
            assert_eq!(narrow_is(c, 0xffff), 0, "{c}");
        }
        assert!(is_symbol(i32::from(b'_'), true) && is_symbol(i32::from(b'z'), true));
        assert!(!is_symbol(i32::from(b'1'), true) && is_symbol(i32::from(b'1'), false));
        assert!(!is_symbol(i32::from(b'-'), false) && !is_symbol(-1, false));
    }

    #[test]
    fn case_mapping() {
        for c in 0..=0xffffu16 {
            // Latin-1's capitals, by Unicode's own mapping, and nothing else.
            let ch = char::from_u32(u32::from(c));
            let want =
                ch.filter(|ch| c < 0x100 && ch.is_uppercase()).map_or(c, |ch| ch.to_lowercase().next().unwrap() as u16);
            assert_eq!(wide_lower(c), want, "{c:#x}");
        }
        // The low byte decides, and what is above it stays.
        for high in [0, 0x100, 0x7fff_ff00, i32::MIN, -0x100] {
            for byte in 0..=0xffu8 {
                assert_eq!(lower(high | i32::from(byte)), high | i32::from(byte.to_ascii_lowercase()), "{high:#x}");
            }
        }
    }

    fn dec(s: &str) -> u64 {
        let b = s.as_bytes();
        decimal(|i| b.get(i).map_or(0, |&c| u32::from(c)))
    }

    #[test]
    fn decimal_wraps() {
        for bits in [0, 7, 31, 32, 33, 63, 64, 65, 100] {
            for near in [-1i128, 0, 1] {
                let v = (1i128 << bits) + near;
                assert_eq!(dec(&v.to_string()), v as u64, "{v}");
                assert_eq!(dec(&(-v).to_string()), v.wrapping_neg() as u64, "-{v}");
            }
        }
    }

    #[test]
    fn decimal_reads_space_sign_digits() {
        for (space, n) in [("", 0), (" ", 1), ("\t\n\u{b}\u{c}\r ", 6)] {
            assert_eq!(space.len(), n);
            for (sign, negative) in [("", false), ("+", false), ("-", true)] {
                for rest in ["", " ", "a", ".5", "-", "+3", "\u{e9}"] {
                    let want = if negative { 0u64.wrapping_sub(83) } else { 83 };
                    assert_eq!(dec(&std::format!("{space}{sign}83{rest}")), want);
                    // Without a digit first there is no number.
                    if !matches!((sign, rest), ("", "-" | "+3" | " " | "")) {
                        assert_eq!(dec(&std::format!("{space}{sign}{rest}")), 0);
                    }
                }
            }
        }
    }

    fn text(v: u64, neg: bool, radix: u32) -> String {
        let mut b = [0u8; 66];
        let n = digits(v, neg, radix, &mut b);
        String::from_utf8(b[..n].to_vec()).unwrap()
    }

    #[test]
    fn number_text() {
        for radix in 2..=36 {
            for v in [0, 1, u64::from(radix) - 1, u64::from(radix), u64::from(u32::MAX), 1 << 63, u64::MAX] {
                let s = text(v, false, radix);
                assert_eq!(u64::from_str_radix(&s, radix), Ok(v), "{radix}");
                assert!(s == "0" || !s.starts_with('0'));
                assert!(!s.bytes().any(|b| b.is_ascii_uppercase()));
                assert_eq!(text(v, true, radix), std::format!("-{s}"));
            }
        }
        // The caller's mistakes end too.
        assert_eq!(text(5, false, 1), "");
        assert_eq!(text(5, false, 0), "");
    }

    #[test]
    fn only_decimal_text_is_signed() {
        for (v, bits, unsigned) in [(-9, 32, 0xffff_fff7), (-9, 64, 0xffff_ffff_ffff_fff7), (i64::MIN, 64, 1 << 63)] {
            assert_eq!(signed_parts(v, bits, 10), (v.unsigned_abs(), true));
            for radix in [2, 9, 11, 16, 36] {
                assert_eq!(signed_parts(v, bits, radix), (unsigned, false));
            }
            assert_eq!(signed_parts(9, bits, 10), (9, false));
        }
    }
}
