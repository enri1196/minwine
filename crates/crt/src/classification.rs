//! Retained CTYPE1/code pages (D177) and Windows-observed BMP CTYPE2/3 (D206).
#[path = "casing_data.rs"]
mod casing;
#[path = "ctype_data.rs"]
mod ctype_data;
#[path = "classification_data.rs"]
mod data;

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

#[cfg(test)]
mod tests {
    use super::*;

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
