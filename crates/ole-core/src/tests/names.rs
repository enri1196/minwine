use std::string::String;
use std::vec::Vec;

use com::hr;

use super::{Rng, w};
use crate::names::*;
use crate::{dosdate, names};

#[test]
fn names_and_their_order() {
    for bad in ["", "a/b", "a\\b", "a:b", "a!b", &"x".repeat(32)] {
        assert_eq!(Name::new(&w(bad)).err(), Some(hr::STG_E_INVALIDNAME), "{bad}");
    }
    let n = |s: &str| Name::new(&w(s)).unwrap();
    assert!(n("zz") < n("aaa"));
    assert!(n("abc") < n("ABD"));
    assert_eq!(n("StReAm é"), n("sTrEaM É"));
    assert_eq!(n(&"x".repeat(31)).units().len(), 31);
}

/// The names [MS-OLEPS] 2.24.1 gives, and those made from the bits, which
/// lead back to the identifier.
#[test]
fn names_of_property_sets() {
    let text = |f: &[u8; 16]| String::from_utf16(names::from_fmtid(f).units()).unwrap();
    assert_eq!(text(&FMTID_SUMMARY), "\u{5}SummaryInformation");
    assert_eq!(text(&FMTID_DOC_SUMMARY), "\u{5}DocumentSummaryInformation");
    assert_eq!(text(&FMTID_USER_DEFINED), "\u{5}DocumentSummaryInformation");
    assert_eq!(to_fmtid(&w("\u{5}SummaryInformation")), Ok(FMTID_SUMMARY));
    assert_eq!(text(&[0; 16]), "\u{5}AaaaaaaaAaaaaaaaAaaaaaaaAa");
    // The image property set's identifier and the name files carry it under.
    let image = com::guid::of(0x2000_1801, 0x5DE6, 0x11D1, [0x8E, 0x38, 0, 0xC0, 0x4F, 0xB9, 0x38, 0x6D]);
    assert_eq!(text(&image), "\u{5}Bagaaqy23kudbhchAaq5u2chNd");
    let mut rng = Rng(5);
    for _ in 0..200 {
        let f: Vec<u8> = (0..16).map(|_| rng.below(256) as u8).collect();
        let f: [u8; 16] = f.try_into().unwrap();
        assert_eq!(to_fmtid(names::from_fmtid(&f).units()), Ok(f));
    }
    for bad in ["", "Contents", "\u{5}short", "\u{5}aaaaaaaaaaaaaaaaaaaaaaaaa5", "\u{5}aaaaaaaaaaaaaaaaaaaaaaaaa9"] {
        assert_eq!(to_fmtid(&w(bad)), Err(hr::STG_E_INVALIDNAME), "{bad}");
    }
}

#[test]
fn dos_dates() {
    // 1996-02-29 23:59:58.
    let (d, t) = (16 << 9 | 2 << 5 | 29, 23 << 11 | 59 << 5 | 29);
    let ft = dosdate::to_filetime(d, t).unwrap();
    assert_eq!(ft, 124_701_119_980_000_000);
    assert_eq!(dosdate::from_filetime(ft), Some((d, t)));
    // A part of a second counts as a whole one.
    assert_eq!(dosdate::from_filetime(ft - 1), Some((d, t)));
    assert_eq!(dosdate::from_filetime(ft + 1), Some((16 << 9 | 3 << 5 | 1, 0)));
    for (d, t) in [(0, 0), (1, 0), (13 << 5 | 1, 0), (2 << 5 | 30, 0), (33, 24 << 11), (33, 60 << 5), (33, 30)] {
        assert_eq!(dosdate::to_filetime(d, t), None, "{d} {t}");
    }
    assert_eq!(dosdate::from_filetime(0), None);
    assert_eq!(dosdate::from_filetime(u64::MAX), None);
    let last = dosdate::to_filetime(127 << 9 | 12 << 5 | 31, t).unwrap();
    assert!(dosdate::from_filetime(last).is_some());
    assert_eq!(dosdate::from_filetime(last + 10_000_001), None);
}
