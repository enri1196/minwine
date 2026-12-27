//! What ntdll's C runtime does its own way (M11, D1271): its character
//! classes, which know Latin-1 and nothing beyond, and the number
//! conversions. ntdll's CRT has the "C" locale only. The rules are those of
//! D1271 and D1272 as Windows' run r1 corrects them (D1400); `strtol` and its
//! relatives are [`crate::strto::int`] with ntdll's differences, and the
//! string functions are in [`crate::cstring`].

use crate::printf::Unit;
use crate::strto::{self, Int};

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
/// `isalpha`, `isalnum`, `isgraph`, `isprint` as masks of a byte.
pub const ALPHA: u16 = UPPER | LOWER;
pub const ALNUM: u16 = ALPHA | DIGIT;
pub const GRAPH: u16 = ALNUM | PUNCT;
pub const PRINT: u16 = GRAPH | BLANK;

/// The class of UTF-16 unit `c`: Latin-1's, and 0 for any other (run r1).
///
/// The superscript digits are [`DIGIT`] and [`PUNCT`]; the ordinal
/// indicators, the micro sign and the soft hyphen are punctuation, as every
/// other sign above ASCII.
pub fn wide_class(c: u32) -> u16 {
    match c {
        0x09 => CONTROL | SPACE | BLANK,
        0x0a..=0x0d => CONTROL | SPACE,
        0..=0x1f | 0x7f..=0x9f => CONTROL,
        0x20 | 0xa0 => SPACE | BLANK,
        0x30..=0x39 => DIGIT | HEX,
        0x41..=0x46 => LETTER | UPPER | HEX,
        0x61..=0x66 => LETTER | LOWER | HEX,
        0x41..=0x5a | 0xc0..=0xd6 | 0xd8..=0xde => LETTER | UPPER,
        0x61..=0x7a | 0xdf..=0xf6 | 0xf8..=0xff => LETTER | LOWER,
        0xb2 | 0xb3 | 0xb9 => DIGIT | PUNCT,
        0x21..=0xff => PUNCT,
        _ => 0,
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

/// The zeros of the scripts whose decimal digits the wide functions read, up
/// to 9 above each. Run 52106714478 shows that ucrtbase and msvcrt read exactly
/// these (D1418), and r1 U+0660, U+0966, U+0E50 and U+FF10 of ntdll; that ntdll
/// has the others too is inferred.
const ZEROS: [u16; 17] = [
    0x660, 0x6f0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xc66, 0xce6, 0xd66, 0xe50, 0xed0, 0xf20, 0x1040, 0x17e0, 0x1810,
    0xff10,
];

/// The unit `c` of a number's text as a narrow function reads it: another
/// script's digit as ASCII's, a no-break space as a space.
fn plain(c: u32) -> u32 {
    match c {
        0..=0x9f => c,
        0xa0 => 0x20,
        _ => wide_digit(c).map_or(c, |d| 0x30 + d),
    }
}

/// The value of `c` among the digits of [`ZEROS`]'s scripts.
pub fn wide_digit(c: u32) -> Option<u32> {
    ZEROS.iter().find_map(|&z| c.checked_sub(z.into()).filter(|&d| d < 10))
}

/// Does the text start with a `0x` that no hexadecimal digit follows? ntdll's
/// functions see no number there (run r1).
pub fn prefix_alone(at: impl Fn(usize) -> u32, base: u32) -> bool {
    let mut i = 0;
    while strto::is_space(at(i)) {
        i += 1;
    }
    if matches!(at(i), 0x2b | 0x2d) {
        i += 1;
    }
    let digit = |c: u32| char::from_u32(c).is_some_and(|c| c.is_ascii_hexdigit());
    (base == 0 || base == 16) && at(i) == 0x30 && matches!(at(i + 1), 0x58 | 0x78) && !digit(at(i + 2))
}

/// `strtol`, `strtoul` and their relatives: [`strto::int`], but a `0x` alone
/// is no number, and a negative number out of an unsigned type's range is the
/// largest one negated, 1 (run r1). `wide` text may have the digits of other
/// scripts and no-break spaces.
pub fn integer(at: impl Fn(usize) -> u32, base: u32, signed: bool, bits: u32, wide: bool) -> Int {
    let at = |i| if wide { plain(at(i)) } else { at(i) };
    if prefix_alone(at, base) {
        return Int { value: 0, end: 0, overflow: false };
    }
    let mut r = strto::int(at, base, signed, bits);
    let negative = || (0..r.end).map(at).find(|&c| !strto::is_space(c)) == Some(0x2d);
    if r.overflow && !signed && negative() {
        r.value = 1;
    }
    r
}

/// `atoi`, `atol` and the wide forms: white space, a sign and decimal digits,
/// the value modulo 2^64, of which the caller keeps the low half. `_atoi64`
/// is [`integer`].
pub fn decimal(at: impl Fn(usize) -> u32, wide: bool) -> u64 {
    let at = |i| if wide { plain(at(i)) } else { at(i) };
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

    /// ASCII by the properties Learn names, and the rest as run r1 has it
    /// (`iswctype:` of m11_waves_nt_probe).
    #[test]
    fn classes_of_latin_1() {
        for ch in '\0'..='\u{7f}' {
            let mut want = 0;
            for (bit, has) in [
                (LETTER, ch.is_ascii_alphabetic()),
                (UPPER, ch.is_ascii_uppercase()),
                (LOWER, ch.is_ascii_lowercase()),
                (DIGIT, ch.is_ascii_digit()),
                (HEX, ch.is_ascii_hexdigit()),
                (CONTROL, ch.is_control()),
                (SPACE, ch.is_whitespace()),
                (BLANK, matches!(ch, '\t' | ' ')),
                (PUNCT, ch.is_ascii_punctuation()),
            ] {
                want |= if has { bit } else { 0 };
            }
            assert_eq!(wide_class(u32::from(ch)), want, "{ch:?}");
        }
        for (first, last, want) in [
            (0x80, 0x9f, 0x20),
            (0xa0, 0xa0, 0x48),
            (0xa1, 0xb1, 0x10),
            (0xb2, 0xb3, 0x14),
            (0xb4, 0xb8, 0x10),
            (0xb9, 0xb9, 0x14),
            (0xba, 0xbf, 0x10),
            (0xc0, 0xd6, 0x101),
            (0xd7, 0xd7, 0x10),
            (0xd8, 0xde, 0x101),
            (0xdf, 0xf6, 0x102),
            (0xf7, 0xf7, 0x10),
            (0xf8, 0xff, 0x102),
        ] {
            (first..=last).for_each(|c| assert_eq!(wide_class(c), want, "{c:#x}"));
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
        decimal(|i| b.get(i).map_or(0, |&c| u32::from(c)), false)
    }

    fn narrow(s: &str, base: u32, signed: bool, bits: u32) -> (i64, usize, bool) {
        let b: std::vec::Vec<u32> = s.chars().map(u32::from).collect();
        let r = integer(|i| b.get(i).copied().unwrap_or(0), base, signed, bits, false);
        (r.value as i64, r.end, r.overflow)
    }

    /// The lines of run r1's crt-numbers.
    #[test]
    fn numbers_of_run_r1() {
        for (s, long, unsigned) in [
            ("2147483648", (0x7fff_ffff, 10, true), (0x8000_0000, 10, false)),
            ("-2147483649", (-0x8000_0000, 11, true), (0x7fff_ffff, 11, false)),
            ("4294967296", (0x7fff_ffff, 10, true), (0xffff_ffff, 10, true)),
            ("-4294967297", (-0x8000_0000, 11, true), (1, 11, true)),
            ("-99999999999999999999", (-0x8000_0000, 21, true), (1, 21, true)),
            ("-1", (-1, 2, false), (0xffff_ffff, 2, false)),
            ("0x", (0, 0, false), (0, 0, false)),
            ("0x1F", (31, 4, false), (31, 4, false)),
            ("\u{a0}5", (0, 0, false), (0, 0, false)),
        ] {
            assert_eq!(narrow(s, 0, true, 32), long, "{s}");
            assert_eq!(narrow(s, 0, false, 32), unsigned, "{s}");
        }
        assert_eq!(narrow(" -0Xg", 16, true, 32), (0, 0, false));
        assert_eq!(narrow("0x", 10, true, 32), (0, 1, false));
        assert_eq!(narrow("-18446744073709551616", 10, false, 64), (1, 21, true));
        assert_eq!(narrow("99999999999999999999", 10, true, 64).0, i64::MAX);
        for (s, value, end) in [
            ("\u{664}\u{665}", 45, 2),
            ("\u{967}", 1, 1),
            ("\u{e53}", 3, 1),
            ("\u{ff15}", 5, 1),
            ("\u{b2}", 0, 0),
            ("\u{a0}5", 5, 2),
            ("\u{3000}5", 0, 0),
            ("\u{85}5", 0, 0),
            ("\u{ff0d}5", 0, 0),
        ] {
            let b: std::vec::Vec<u32> = s.chars().map(u32::from).collect();
            let at = |i: usize| b.get(i).copied().unwrap_or(0);
            let r = integer(at, 10, true, 32, true);
            assert_eq!((r.value, r.end), (value, end), "{s:?}");
            assert_eq!(decimal(at, true), value, "{s:?}");
        }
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
