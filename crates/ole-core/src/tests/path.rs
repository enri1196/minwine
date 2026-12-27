use std::alloc::System;
use std::string::String;

use com::hr;

use super::w;
use crate::path::*;

#[test]
fn composing_and_its_ups() {
    let c = |l: &str, r: &str| compose(&System, &w(l), &w(r)).map(|v| String::from_utf16(&v).unwrap());
    assert_eq!(c(r"C:\a\b", r"c\d.txt").unwrap(), r"C:\a\b\c\d.txt");
    assert_eq!(c(r"C:\work\docs\report.doc", r"..\..\art\picture.bmp").unwrap(), r"C:\work\art\picture.bmp");
    assert_eq!(c("a", "..").unwrap(), "");
    assert_eq!(c("a", r"..\..\b").unwrap(), r"..\b");
    assert_eq!(c("", "x").unwrap(), "x");
    assert_eq!(c(r"C:\", "x").unwrap(), r"C:\x");
    assert_eq!(c(r"\\s\share\d", r"..\e").unwrap(), r"\\s\share\e");
    for abs in [r"e:\reports", r"\reports", r"\\s\share\x"] {
        assert_eq!(c(r"d:\work", abs), Err(hr::MK_E_SYNTAX), "{abs}");
    }
}

#[test]
fn common_prefixes() {
    let c = |a: &str, b: &str| common(&w(a), &w(b));
    // Learn's example, which is "c:\projects\secret" there; Windows has the
    // separator too (native run r2).
    assert_eq!(c(r"c:\projects\secret\art\pict1.bmp", r"c:\projects\secret\docs\chap1.txt"), Common::Part(19));
    assert_eq!(c(r"C:\a\b", r"c:\A\B"), Common::Same);
    assert_eq!(c(r"C:\a", r"C:\a\b"), Common::First);
    assert_eq!(c(r"C:\a\b", r"C:\a"), Common::Second);
    assert_eq!(c(r"C:\ab", r"C:\a"), Common::Part(3));
    assert_eq!(c(r"C:\a", r"D:\a"), Common::None);
    // A machine and share are one component (Learn).
    assert_eq!(c(r"\\myserver\public\work", r"\\myserver\private\games"), Common::None);
    assert_eq!(c(r"\\m\s\a", r"\\m\s\b"), Common::Part(6));
}

#[test]
fn relative_paths_compose_back() {
    let r = |a: &str, b: &str| relative(&System, &w(a), &w(b)).unwrap().map(|v| String::from_utf16(&v).unwrap());
    // Learn's example.
    assert_eq!(r(r"C:\work\docs\report.doc", r"C:\work\art\picture.bmp").unwrap(), r"..\..\art\picture.bmp");
    assert_eq!(r(r"C:\a", r"C:\a").unwrap(), "");
    assert_eq!(r(r"C:\a", r"D:\a"), None);
    for (a, b) in [(r"C:\a\b\c", r"C:\x"), (r"\\s\t\a", r"\\s\t\b\c"), (r"C:\a", r"C:\a\b")] {
        let back = compose(&System, &w(a), &w(&r(a, b).unwrap())).unwrap();
        assert_eq!(String::from_utf16(&back).unwrap(), b);
    }
}

#[test]
fn ups_at_the_beginning() {
    assert_eq!(split_up(&w(r"..\..\a\b")), (2, &w(r"a\b")[..]));
    assert_eq!(split_up(&w("..")), (1, &[][..]));
    assert_eq!(split_up(&w(r"a\..")), (0, &w(r"a\..")[..]));
}

/// The numbers and pairs of native run r1 (51923981536, D1403).
#[test]
fn the_case_and_hash_of_texts() {
    for (s, h) in [("gone.txt", 0x1_86E3), ("GONE.TXT", 0x1_86E3), (r"a\b\gone.txt", 0x74_EA82), ("item", 0x5F5)] {
        assert_eq!(hash_text(&w(s)), h, "{s}");
    }
    for (a, b) in [("é", "É"), ("ÿ", "Ÿ"), ("ǆ", "Ǆ"), ("σ", "Σ"), ("ς", "Σ"), ("ⓐ", "Ⓐ"), ("ａ", "Ａ"), ("ⱡ", "Ⱡ")]
    {
        assert!(same_text(&w(a), &w(b)), "{a} {b}");
    }
    for (a, b) in [("a", "ab"), ("ı", "I"), ("ǆ", "ǅ"), ("ა", "Ა"), ("ſ", "S"), ("µ", "Μ"), ("ꙁ", "Ꙁ"), ("ᵹ", "Ᵹ")]
    {
        assert!(!same_text(&w(a), &w(b)), "{a} {b}");
    }
}
