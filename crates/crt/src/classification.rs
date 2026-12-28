//! CTYPE1 (D1402), code pages (D177) and Windows-observed BMP CTYPE2/3 (D206).
#[path = "casing_data.rs"]
mod casing;
#[path = "ctype1_data.rs"]
pub(crate) mod ctype1_data;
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

/// CTYPE1 mask of one UTF-16 unit; never `None` (D1402). The table is computed
/// from Unicode; native run 51923981536 has the same mask for each unit up to
/// U+00FF and the same number of units per mask, and run 52259299635 the same
/// letters in the three pages it asked for (D1465).
pub fn ctype1(unit: u16) -> Option<u16> {
    Some(observed_mask(ctype1_data::CTYPE1, unit))
}

/// The simple uppercase (`upper`) or lowercase mapping of `unit`, for
/// LCMapString's case conversion (D178). None outside the ranges D177 declares.
pub fn map_case(unit: u16, upper: bool) -> Option<u16> {
    let declared = data::CTYPE1.partition_point(|&(_, last, _)| last < unit);
    data::CTYPE1.get(declared).filter(|&&(first, _, _)| unit >= first)?;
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

/// The class bits of the UTF-16 unit `c` in ucrtbase: CTYPE1's (D1402; native
/// run 51923981536 has 12 characters above ASCII, the rest is inferred). A
/// symbol or a number above U+00FF has none.
pub fn wide_class(c: u32) -> u32 {
    match u16::try_from(c) {
        Ok(0..=0x7f) => class(c),
        Ok(unit) => u32::from(ctype1(unit).unwrap_or(0) & 0x1ff),
        Err(_) => 0,
    }
}

/// [`wide_class`] as ucrtbase's `isw*` functions have it: U+00A0 is space, but not blank
/// (run 52258090154), unlike the byte of a code page that is this character.
pub fn ucrt_wide_class(c: u32) -> u32 {
    if c == 0xa0 { u32::from(ntcrt::SPACE) } else { wide_class(c) }
}

/// [`wide_class`] in msvcrt: CTYPE1 too, but for five characters, in every
/// locale (run 51923981536). A tab is blank, so `iswprint` has it.
pub fn msvcrt_wide_class(c: u32) -> u32 {
    match c {
        0x09 => u32::from(ntcrt::SPACE | ntcrt::CONTROL | ntcrt::BLANK),
        0x85 => u32::from(ntcrt::CONTROL),
        0xaa | 0xad | 0xb5 | 0xba => u32::from(ntcrt::PUNCT),
        _ => wide_class(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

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

    /// ASCII from `u8`'s own classes, but msvcrt's tab. Above it, those of
    /// native run 51923981536 (`class.*` of m11_b_p16_ucrt_learn, `[classes]` of
    /// the C runtime probe), U+0152, U+0416, U+2019, U+3000 and U+4E2D by Unicode.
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
            let msvcrt = class(c) | if b == 9 { 0x40 } else { 0 };
            assert_eq!([wide_class(c), msvcrt_wide_class(c)], [class(c), msvcrt], "{b:#x}");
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
            ('\u{aa}', 0x112, 0x10),
            ('\u{ad}', 0x30, 0x10),
            ('\u{b2}', 0x14, 0x14),
            ('\u{ba}', 0x112, 0x10),
            ('\u{bd}', 0x10, 0x10),
            ('\u{d7}', 0x10, 0x10),
            ('\u{df}', 0x102, 0x102),
            ('\u{152}', 0x101, 0x101),
            ('\u{2dc}', 0, 0),
            ('\u{301}', 0, 0),
            ('\u{416}', 0x101, 0x101),
            ('\u{2019}', 0x10, 0x10),
            ('\u{20ac}', 0, 0),
            ('\u{20bf}', 0, 0),
            ('\u{2122}', 0, 0),
            ('\u{2192}', 0, 0),
            ('\u{3000}', 0x48, 0x48),
            ('\u{4e2d}', 0x100, 0x100),
        ] {
            assert_eq!([wide_class(c.into()), msvcrt_wide_class(c.into())], [ucrt, msvcrt], "{c:?}");
        }
        assert_eq!([0xa0, 0xaa, 0x3000].map(ucrt_wide_class), [0x8, 0x112, 0x48]);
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

    /// Run 51923981536 of the text probe: "GetStringTypeW, CT_CTYPE1" has the
    /// units from U+0080 to U+00FF, "CTYPE1 combinations" how many units have
    /// each mask and which is the first.
    #[test]
    fn ctype1_as_windows() {
        let run = include_str!("../../../docs/m11-evidence/base-api-waves/r1/probes/m11_waves_text_probe-stdout.txt");
        let line = |name: &str| run.lines().find_map(|l| l.strip_prefix(name)).unwrap();
        let hex = |s: &str| u16::from_str_radix(s, 16).unwrap();
        let all: Vec<u16> = (0..=u16::MAX).map(|u| ctype1(u).unwrap()).collect();
        let latin: Vec<u16> = line("GetStringTypeW, CT_CTYPE1: ").split_whitespace().map(hex).collect();
        assert_eq!(all[0x80..0x100], latin);
        let mut units = 0;
        for item in line("CTYPE1 combinations: ").split_terminator(';') {
            let (mask, rest) = item.trim().split_once(": ").unwrap();
            let (count, first) = rest.split_once(" from ").unwrap();
            let (mask, count) = (hex(mask), count.parse::<usize>().unwrap());
            assert_eq!(all.iter().filter(|&&m| m == mask).count(), count, "{mask:#x}");
            assert_eq!(all.iter().position(|&m| m == mask), Some(usize::from(hex(first))), "{mask:#x}");
            units += count;
        }
        assert_eq!(units, 65536);
        // Run 42221195630's own CTYPE1 samples.
        for (u, mask) in [(9, 0x268), (0x20, 0x248), (0x30, 0x284), (0x41, 0x381), (0x301, 0x200), (0x3a9, 0x301)] {
            assert_eq!(ctype1(u), Some(mask), "U+{u:04X}");
        }
    }

    /// The letters of U+0300 to U+0FFF, U+2000 to U+2FFF and U+A000 to U+AFFF in run
    /// 52259299635 (D1465), by `GetStringTypeW` and by `iswctype` of both runtimes.
    #[test]
    fn letters_as_windows() {
        let run = include_str!("../../../docs/m11-evidence/typed/C22/m11_crt_state_probe11-stdout.txt");
        let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
        let pages = [0x300..0x1000u32, 0x2000..0x3000, 0xA000..0xB000];
        for name in ["letters: ", "letters of GetStringTypeW: "] {
            let lines: Vec<&str> = run.lines().filter_map(|l| l.strip_prefix(name)).collect();
            assert_eq!(lines.len(), 6, "three pages of ucrtbase and of msvcrt");
            for (line, page) in lines.iter().zip(pages.iter().cycle()) {
                let windows: Vec<u32> = line
                    .split_whitespace()
                    .flat_map(|run| {
                        let (first, last) = run.split_once('-').unwrap_or((run, run));
                        hex(first)..=hex(last)
                    })
                    .collect();
                for class in [wide_class, ucrt_wide_class, msvcrt_wide_class] {
                    let ours: Vec<u32> = page.clone().filter(|&c| class(c) & 0x100 != 0).collect();
                    assert_eq!(ours, windows, "{name}{page:x?}");
                }
            }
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
