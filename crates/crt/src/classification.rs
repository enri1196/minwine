//! Retained CTYPE1/code pages (D177) and Windows-observed BMP CTYPE2/3 (D206).
#[path = "casing_data.rs"]
mod casing;
#[path = "ctype_data.rs"]
mod ctype_data;
#[path = "classification_data.rs"]
mod data;

use crate::ntcrt;

fn observed_mask(runs: &[(u16, u16, u16)], unit: u16) -> u16 {
    let i = runs.partition_point(|&(_, last, _)| last < unit);
    // Generated tables cover every u16 exactly once; no fallback mask.
    runs[i].2
}

/// CTYPE2 mask of one UTF-16 unit, observed in Windows run 42221195630.
pub fn ctype2(unit: u16) -> u16 {
    observed_mask(ctype_data::CTYPE2, unit)
}

/// CTYPE3 mask of one UTF-16 unit, observed in Windows run 42221195630.
pub fn ctype3(unit: u16) -> u16 {
    observed_mask(ctype_data::CTYPE3, unit)
}

/// Single-byte/UTF-8 pages retained by kernelbase. Other pages are unsupported.
pub fn single_byte_page(cp: u32) -> bool {
    matches!(cp, 0 | 1 | 2 | 3 | 437 | 1252 | 65001 | 20127)
}

/// Lead-byte query only (D210), from Windows runs 42215027991/42221195630.
/// `None` preserves the wrapper's invalid-page error. This does not extend
/// the independently selected multibyte conversion code pages.
pub fn dbcs_lead_byte(cp: u32, byte: u8) -> Option<bool> {
    Some(match cp {
        932 => matches!(byte, 0x81..=0x9f | 0xe0..=0xfc),
        936 | 949 | 950 => matches!(byte, 0x81..=0xfe),
        1361 => matches!(byte, 0x84..=0xd3 | 0xd8..=0xde | 0xe0..=0xf9),
        _ if single_byte_page(cp) => false,
        _ => return None,
    })
}

/// `_ismbblead(c)` under multibyte code page `cp` (D435): is the low byte
/// of `c` a lead byte? D210's table, except code page 1361, whose CRT lead
/// bytes start at 0x81 where `IsDBCSLeadByteEx`'s start at 0x84 (D897, r3
/// `mbcs-1361-lead 81-d3,d8-de,e0-f9`). A page outside D210's table has no
/// lead bytes here.
pub fn mbb_lead(cp: u32, c: u32) -> bool {
    let b = c as u8;
    if cp == 1361 {
        return matches!(b, 0x81..=0xd3 | 0xd8..=0xde | 0xe0..=0xf9);
    }
    dbcs_lead_byte(cp, b) == Some(true)
}

/// `wctype(property)` (D738): the class mask `iswctype` takes for one of
/// the twelve C names, or 0 for any other name. The masks are UCRT's
/// table bits (`_UPPER` 0x1, `_LOWER` 0x2, `_DIGIT` 0x4, `_SPACE` 0x8,
/// `_PUNCT` 0x10, `_CONTROL` 0x20, `_BLANK` 0x40, `_HEX` 0x80, `_ALPHA`
/// 0x103), combined as each `isw*` function combines them.
pub fn wctype(name: &[u8]) -> u16 {
    const ALPHA: u16 = 0x103;
    match name {
        b"alnum" => ALPHA | 0x4,
        b"alpha" => ALPHA,
        b"blank" => 0x40,
        b"cntrl" => 0x20,
        b"digit" => 0x4,
        b"graph" => 0x10 | ALPHA | 0x4,
        b"lower" => 0x2,
        b"print" => 0x40 | 0x10 | ALPHA | 0x4,
        b"punct" => 0x10,
        b"space" => 0x8,
        b"upper" => 0x1,
        b"xdigit" => 0x80,
        _ => 0,
    }
}

/// `wctrans("toupper")` and `wctrans("tolower")`: what `towctrans` takes.
pub const TO_UPPER: u16 = 1;
pub const TO_LOWER: u16 = 2;

/// `wctrans(name)` (D1271): 0 for a name C does not define.
pub fn wctrans(name: &[u8]) -> u16 {
    match name {
        b"toupper" => TO_UPPER,
        b"tolower" => TO_LOWER,
        _ => 0,
    }
}

/// None means outside the declared table, not an unclassified character.
pub fn ctype1(unit: u16) -> Option<u16> {
    let i = data::CTYPE1.partition_point(|&(_, last, _)| last < unit);
    data::CTYPE1.get(i).and_then(|&(first, _, mask)| (unit >= first).then_some(mask))
}

/// The simple uppercase (`upper`) or lowercase mapping of `unit`, for
/// LCMapString's case conversion (D178). None outside the declared table.
pub fn map_case(unit: u16, upper: bool) -> Option<u16> {
    ctype1(unit)?;
    let i = casing::CASE.partition_point(|&(c, _, _)| c < unit);
    Some(match casing::CASE.get(i) {
        Some(&(c, u, l)) if c == unit => {
            if upper {
                u
            } else {
                l
            }
        }
        _ => unit,
    })
}

/// The `_ctype` bits of `c` (0 to 0x7F) in the C runtimes' "C" locale. A tab
/// is no [`ntcrt::BLANK`]: that would make it printable.
pub fn class(c: u32) -> u32 {
    match c {
        0x09 => u32::from(ntcrt::SPACE | ntcrt::CONTROL),
        0..=0x7f => u32::from(ntcrt::wide_class(c)),
        _ => 0,
    }
}

/// The class bits of the UTF-16 unit `c` in ucrtbase: above ASCII Unicode's
/// properties, with every symbol as punctuation (partial: Windows uses its own
/// NLS tables).
pub fn wide_class(c: u32) -> u32 {
    if c <= 0x7f {
        return class(c);
    }
    let m = unicode_class(c);
    let numeric = char::from_u32(c).is_none_or(char::is_numeric);
    u32::from(if m == 0 && !numeric && c != 0xad { ntcrt::PUNCT } else { m })
}

/// [`wide_class`] in msvcrt, which differs where ucrtbase's shows Unicode and
/// nothing observed (D1323; inferred but where a run is named):
///
/// - Up to U+00FF the classes are ntdll's, [`ntcrt::wide_class`]: U+0085 is no
///   space, and the superscript digits and the fractions are punctuation. But
///   U+00AA and U+00BA are lower case, as `_mbctype` of code page 1252 has them
///   (native run r3 of m11_os_twins_probe3, `mbcs-1252-mbctype`).
/// - Above, a symbol has no class where [`ctype1`] can tell it from punctuation.
///   Windows' CTYPE1 has none for U+20AC and U+0301 (run 42221195630), and by
///   them U+02DC and U+2122 have none either. That table covers a few scripts
///   and symbols only. For the units outside it, such as U+20BF and U+2192,
///   nothing here tells a symbol from punctuation, so they are punctuation as in
///   ucrtbase.
pub fn msvcrt_wide_class(c: u32) -> u32 {
    if c == 0x09 {
        return class(c);
    }
    if c <= 0xff {
        let ordinal = if matches!(c, 0xaa | 0xba) { ntcrt::LOWER } else { 0 };
        return u32::from(ntcrt::wide_class(c) | ordinal);
    }
    match u16::try_from(c).ok().and_then(ctype1) {
        Some(mask) if wide_class(c) == u32::from(ntcrt::PUNCT) => u32::from(mask & ntcrt::PUNCT),
        _ => wide_class(c),
    }
}

/// The classes Unicode's properties give `c`, punctuation aside.
fn unicode_class(c: u32) -> u16 {
    use ntcrt::{BLANK, CONTROL, LETTER, LOWER, SPACE, UPPER};
    let Some(ch) = char::from_u32(c) else { return 0 };
    let mut m = 0;
    if ch.is_uppercase() {
        m |= LETTER | UPPER;
    } else if ch.is_lowercase() {
        m |= LETTER | LOWER;
    } else if ch.is_alphabetic() {
        m |= LETTER;
    }
    if ch.is_whitespace() {
        m |= SPACE;
        if matches!(ch, '\u{a0}' | '\u{3000}') {
            m |= BLANK;
        }
    }
    if ch.is_control() {
        m |= CONTROL;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wctype_names() {
        assert_eq!(wctype(b"alpha"), 0x103);
        assert_eq!(wctype(b"alnum"), 0x107);
        assert_eq!(wctype(b"print"), 0x157);
        assert_eq!(wctype(b"graph"), 0x117);
        assert_eq!(wctype(b"xdigit"), 0x80);
        assert_eq!(wctype(b"blank"), 0x40);
        // Case matters, and an unknown or empty name is 0.
        assert_eq!(wctype(b"Alpha"), 0);
        assert_eq!(wctype(b""), 0);
        assert_eq!(wctype(b"alphanum"), 0);
    }

    /// ASCII from `u8`'s own classes. Above it ucrtbase's and msvcrt's choices
    /// (D1323); observed are only the case of U+00AA and that U+0301 and U+20AC
    /// have no CTYPE1 class.
    #[test]
    fn classes_of_the_c_runtimes() {
        type Is = fn(&u8) -> bool;
        const IS: [(u32, Is); 7] = [
            (0x1, u8::is_ascii_uppercase),
            (0x2, u8::is_ascii_lowercase),
            (0x4, u8::is_ascii_digit),
            (0x10, u8::is_ascii_punctuation),
            (0x20, u8::is_ascii_control),
            (0x80, u8::is_ascii_hexdigit),
            (0x100, u8::is_ascii_alphabetic),
        ];
        for b in 0..0x80u8 {
            let c = u32::from(b);
            assert_eq!([wide_class(c), msvcrt_wide_class(c)], [class(c); 2], "{b:#x}");
            for (bit, is) in IS {
                assert_eq!(class(c) & bit != 0, is(&b), "{b:#x} {bit:#x}");
            }
            assert_eq!(class(c) & 0x8 != 0, matches!(b, 9..=13 | 32), "{b:#x}");
            assert_eq!(class(c) & 0x40 != 0, b == b' ', "{b:#x}");
        }
        assert_eq!(class(0x80), 0);
        for (c, ucrt, msvcrt) in [
            ('\u{85}', 0x28, 0x20),
            ('\u{a0}', 0x48, 0x48),
            ('\u{a3}', 0x10, 0x10),
            ('\u{aa}', 0x102, 0x102),
            ('\u{ad}', 0, 0),
            ('\u{b2}', 0, 0x10),
            ('\u{ba}', 0x102, 0x102),
            ('\u{bd}', 0, 0x10),
            ('\u{d7}', 0x10, 0x10),
            ('\u{df}', 0x102, 0x102),
            ('\u{152}', 0x101, 0x101),
            ('\u{2dc}', 0x10, 0),
            ('\u{301}', 0x10, 0),
            ('\u{416}', 0x101, 0x101),
            ('\u{2019}', 0x10, 0x10),
            ('\u{20ac}', 0x10, 0),
            ('\u{20bf}', 0x10, 0x10),
            ('\u{2122}', 0x10, 0),
            ('\u{2192}', 0x10, 0x10),
            ('\u{3000}', 0x48, 0x48),
            ('\u{4e2d}', 0x100, 0x100),
        ] {
            assert_eq!([wide_class(c.into()), msvcrt_wide_class(c.into())], [ucrt, msvcrt], "{c:?}");
        }
        assert_eq!([0xd800, 0xdfff].map(|c| [wide_class(c), msvcrt_wide_class(c)]), [[0; 2]; 2]);
    }

    #[test]
    fn observed_dbcs_boundaries() {
        // Each range's endpoints and their immediate outside neighbors.
        // Windows Server 2025 build 26100, LEADALL, run 42215027991 (D210).
        for (cp, ranges, count) in [
            (932, &[(0x81u8, 0x9fu8), (0xe0, 0xfc)][..], 60),
            (936, &[(0x81, 0xfe)][..], 126),
            (949, &[(0x81, 0xfe)][..], 126),
            (950, &[(0x81, 0xfe)][..], 126),
            (1361, &[(0x84, 0xd3), (0xd8, 0xde), (0xe0, 0xf9)][..], 113),
        ] {
            for &(first, last) in ranges {
                for (byte, want) in [(first - 1, false), (first, true), (last, true), (last + 1, false)] {
                    assert_eq!(dbcs_lead_byte(cp, byte), Some(want), "cp={cp} byte={byte:02x}");
                }
            }
            let mut leads = 0;
            for byte in 0..=u8::MAX {
                let want = ranges.iter().any(|&(first, last)| (first..=last).contains(&byte));
                assert_eq!(dbcs_lead_byte(cp, byte), Some(want), "cp={cp} byte={byte:02x}");
                leads += usize::from(want);
            }
            assert_eq!(leads, count);
        }
    }

    #[test]
    fn ismbblead_mask() {
        assert!(mbb_lead(932, 0x81));
        assert!(mbb_lead(932, 0x0181), "the low byte");
        assert!(!mbb_lead(932, 0xa0));
        assert!(!mbb_lead(1252, 0x81));
        assert!(!mbb_lead(65001, 0xc3));
        assert!(!mbb_lead(4, 0x81), "a page outside the table");
    }

    #[test]
    fn lead_query_other_pages() {
        for cp in [0, 1, 2, 3, 437, 1252, 20127, 65001] {
            for byte in 0..=u8::MAX {
                assert_eq!(dbcs_lead_byte(cp, byte), Some(false));
            }
        }
        // D210: 1200 is not a lead-byte page; Windows reports error 87 (run 42215027991).
        for byte in 0..=u8::MAX {
            assert_eq!(dbcs_lead_byte(1200, byte), None);
        }
        for cp in [4, 99999, u32::MAX] {
            for byte in 0..=u8::MAX {
                assert_eq!(dbcs_lead_byte(cp, byte), None);
            }
        }
    }

    #[test]
    fn observed_run_boundaries_and_samples() {
        for (runs, lookup) in
            [(ctype_data::CTYPE2, ctype2 as fn(u16) -> u16), (ctype_data::CTYPE3, ctype3 as fn(u16) -> u16)]
        {
            let mut next = 0u32;
            for &(first, last, mask) in runs {
                assert_eq!(u32::from(first), next);
                assert!(first <= last);
                assert_eq!(lookup(first), mask, "first U+{first:04X}");
                assert_eq!(lookup(last), mask, "last U+{last:04X}");
                next = u32::from(last) + 1;
            }
            assert_eq!(next, 65536);
        }
        assert_eq!((ctype2(0x41), ctype3(0x41)), (1, 32832));
        assert_eq!((ctype2(0x20), ctype3(0x20)), (10, 72));
    }

    #[test]
    fn every_unit_matches_windows_observation() {
        let src = include_str!("../../../tests/windows-observations/ctype/bmp-run-42221195630.txt");
        for (prefix, lookup) in [("CTYPE2 RUN ", ctype2 as fn(u16) -> u16), ("CTYPE3 RUN ", ctype3 as fn(u16) -> u16)] {
            let mut next = 0u32;
            for line in src.lines().filter_map(|s| s.strip_prefix(prefix)) {
                let mut fields = line.split_whitespace();
                let first: u32 = fields.next().unwrap().strip_prefix("from=").unwrap().parse().unwrap();
                let last: u32 = fields.next().unwrap().strip_prefix("to=").unwrap().parse().unwrap();
                assert_eq!(fields.next(), Some("ok=1"));
                assert_eq!(fields.next(), Some("exception=0"));
                let mask: u16 = fields.next().unwrap().strip_prefix("mask=").unwrap().parse().unwrap();
                assert_eq!(fields.next(), None);
                assert_eq!(first, next);
                assert!(first <= last && last <= 65535);
                for unit in first..=last {
                    assert_eq!(lookup(unit as u16), mask, "{prefix}U+{unit:04X}");
                }
                next = last + 1;
            }
            assert_eq!(next, 65536);
        }
    }
    #[test]
    fn unicode_and_boundaries() {
        for (u, mask) in [
            (0, 0x220),
            (9, 0x268),
            (32, 0x248),
            (65, 0x381),
            (103, 0x302),
            (48, 0x284),
            (0xe9, 0x302),
            (0xc9, 0x301),
            (0xa0, 0x248),
            (0x3a9, 0x301),
            (0x416, 0x301),
            (0x4e2d, 0x300),
            (0x301, 0x200),
            (0x20ac, 0x200),
            (0xd800, 0x200),
            (0xdbff, 0x200),
            (0xdc00, 0x200),
            (0xdfff, 0x200),
        ] {
            assert_eq!(ctype1(u), Some(mask), "U+{u:04X}");
        }
        for u in [0x500, 0x20b0, 0x3000, 0xffff] {
            assert_eq!(ctype1(u), None);
        }
        for (a, b) in data::CTYPE1.iter().zip(&data::CTYPE1[1..]) {
            assert!(a.1 < b.0);
        }
    }
    #[test]
    fn simple_case_mappings() {
        for (u, up, low) in [
            (0x61, 0x41, 0x61),
            (0x41, 0x41, 0x61),
            (0xe9, 0xc9, 0xe9),
            (0xff, 0x178, 0xff),
            (0x178, 0x178, 0xff),
            (0x161, 0x160, 0x161),
            (0xdf, 0xdf, 0xdf),
            (0x3c9, 0x3a9, 0x3c9),
            (0x416, 0x416, 0x436),
            (0x31, 0x31, 0x31),
            (0x4e2d, 0x4e2d, 0x4e2d),
            (0xd800, 0xd800, 0xd800),
        ] {
            assert_eq!(map_case(u, true), Some(up), "U+{u:04X}");
            assert_eq!(map_case(u, false), Some(low), "U+{u:04X}");
        }
        assert_eq!(map_case(0x500, true), None);
        for (a, b) in casing::CASE.iter().zip(&casing::CASE[1..]) {
            assert!(a.0 < b.0);
        }
    }

    #[test]
    fn mapping_names() {
        assert_eq!([wctrans(b"toupper"), wctrans(b"tolower")], [TO_UPPER, TO_LOWER]);
        assert_eq!([wctrans(b""), wctrans(b"TOUPPER"), wctrans(b"toupper ")], [0; 3]);
    }

    #[test]
    fn supported_pages() {
        // 0, 1, 2, 3, 437: Windows reports FALSE with no error (probe, D190).
        for cp in [0, 1, 2, 3, 437, 1252, 65001, 20127] {
            assert!(single_byte_page(cp));
        }
        for cp in [932, 936, 949, 950, 1361, 1200, u32::MAX] {
            assert!(!single_byte_page(cp));
        }
    }
}
