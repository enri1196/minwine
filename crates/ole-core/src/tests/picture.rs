//! Metafiles as pictures: placeable ones, one within another, and labels.

use std::alloc::System;
use std::vec::Vec;

use com::hr;
use metafile::wmf::{self, Header, meta};
use metafile::{Writer, emf};

use crate::picture::{
    HIMETRIC as INCH, Kind, frame, from_placeable, icon_place, kind_of, lines, nested, to_placeable, whole_axis,
};

/// A Windows metafile of `records`: each a function and its words.
fn metafile_of(records: &[(u16, &[i32])]) -> Vec<u8> {
    let mut w = Writer::new(std::alloc::Global);
    w.put(&[0; wmf::HEADER]);
    for (kind, words) in records {
        w.wmf(*kind).words(words).end_wmf();
    }
    w.wmf(meta::EOF).end_wmf();
    let h = Header { version: 0x300, size: w.bytes().len() as u32 / 2, objects: 1, max_record: w.largest() as u32 / 2 };
    w.patch_file(0, &h.to_bytes());
    w.into_bytes()
}

/// The records of a metafile, as [`metafile_of`] takes them.
fn records_of(b: &[u8]) -> Vec<(u16, Vec<i32>)> {
    assert_eq!(wmf::check(b), Some(b.len()));
    let words = |r: &[u8]| r[6..].chunks(2).map(|c| i32::from(i16::from_le_bytes([c[0], c[1]]))).collect();
    wmf::records(b).map(|r| (wmf::kind(r), words(r))).collect()
}

#[test]
fn a_placeable_metafile_keeps_the_size() {
    let m = metafile_of(&[(meta::SETWINDOWEXT, &[50, 100]), (meta::LINETO, &[1, 2])]);
    let f = to_placeable(&System, &m, [2540, 1270], INCH).unwrap();
    assert_eq!(kind_of(&f), Some(Kind::Placeable));
    assert_eq!(f[..16], [0xD7, 0xCD, 0xC6, 0x9A, 0, 0, 0, 0, 0, 0, 0xEC, 9, 0xF6, 4, 0xEC, 9]);
    let sum = f[..22].chunks(2).fold(0, |s, c| s ^ u16::from_le_bytes([c[0], c[1]]));
    assert_eq!(sum, 0, "the checksum is of the words before it");
    assert_eq!(from_placeable(&f).unwrap(), (&m[..], [2540, 1270]));
    // Native run D26 has these for a picture of the standard control.
    let f = to_placeable(&System, &m, [2540, 1270], 1440).unwrap();
    assert_eq!(f[10..16], [0xA0, 5, 0xD0, 2, 0xA0, 5]);
    assert_eq!(from_placeable(&f).unwrap().1, [2540, 1270]);
    // A ratio has no signs in it; a large picture has coarser units.
    let f = to_placeable(&System, &m, [(-300i32).cast_unsigned(), (-200i32).cast_unsigned()], INCH).unwrap();
    assert_eq!(from_placeable(&f).unwrap().1, [300, 200]);
    for size in [[100_000, 50_000], [i32::MAX as u32, 1], [1 << 31, 1 << 31], [0, 0]] {
        let f = to_placeable(&System, &m, size, INCH).unwrap();
        let back = from_placeable(&f).unwrap().1;
        for (a, b) in size.iter().zip(back) {
            // The units are at most an inch.
            assert!(b <= *a && (a - b <= a / 1000 + 2540 || *a > 80_000_000), "{size:?} {back:?}");
        }
    }
}

#[test]
fn damaged_placeable_metafiles_are_refused() {
    let m = metafile_of(&[(meta::LINETO, &[1, 2])]);
    let f = to_placeable(&System, &m, [100, 100], INCH).unwrap();
    for n in 0..f.len() {
        assert!(from_placeable(&f[..n]).is_err(), "{n}");
    }
    let mut no_inch = f.clone();
    no_inch[14..16].fill(0);
    assert!(from_placeable(&no_inch).is_err());
    let mut no_sum = f.clone();
    no_sum[20..22].fill(0);
    assert!(from_placeable(&no_sum).is_ok());
    for (b, kind) in [(&b"BMx"[..], Some(Kind::Bitmap)), (b"", None), (b"what is this", None), (&m, None)] {
        assert_eq!(kind_of(b), kind);
    }
}

#[test]
fn an_enhanced_metafile_has_its_frames_size() {
    let mut h = emf::Header { size: 108, frame: [10, 20, 1010, 520], ..Default::default() };
    assert_eq!(frame(&h.to_bytes()).unwrap(), [1000, 500]);
    assert_eq!(kind_of(&h.to_bytes()), Some(Kind::Enhanced));
    h.frame = [i32::MIN, 0, i32::MAX, 0];
    assert_eq!(frame(&h.to_bytes()).unwrap(), [u32::MAX, 0]);
    assert!(frame(&h.to_bytes()[..50]).is_err());
}

/// Where the outer window's player puts the inner point `p`, in the outer
/// window's units: by the window records `r` last set.
fn seen(r: &[(u16, Vec<i32>)], p: [i32; 2], window: [i32; 4]) -> [i32; 2] {
    let last = |k: u16| r.iter().rev().find(|(kind, _)| *kind == k).map(|(_, w)| [w[1], w[0]]).unwrap();
    let (org, ext) = (last(meta::SETWINDOWORG), last(meta::SETWINDOWEXT));
    [0, 1].map(|i| (p[i] - org[i]) * window[2 + i] / ext[i] + window[i])
}

#[test]
fn a_nested_metafile_lands_in_its_bounds() {
    let (window, bounds) = ([0, 0, 1000, 800], [200, 80, 700, 480]);
    // The window it sets: from (10, 20), 100 by 50.
    let m = metafile_of(&[
        (meta::SETMAPMODE, &[8]),
        (meta::SETVIEWPORTEXT, &[7, 7]),
        (meta::SETWINDOWORG, &[20, 10]),
        (meta::SETWINDOWEXT, &[50, 100]),
        (meta::LINETO, &[1, 2]),
    ]);
    let n = nested(&System, &m, [5000, 2500], bounds, window).unwrap();
    let r = records_of(&n);
    assert_eq!((seen(&r, [10, 20], window), seen(&r, [110, 70], window)), ([200, 80], [700, 480]));
    assert!(!r.iter().any(|(k, _)| matches!(*k, meta::SETMAPMODE | meta::SETVIEWPORTEXT)));
    assert_eq!(r.last(), Some(&(meta::LINETO, Vec::from([1, 2]))));
    // Without a window of its own it has its size as one.
    let m = metafile_of(&[(meta::LINETO, &[1, 2])]);
    let r = records_of(&nested(&System, &m, [500, 200], bounds, window).unwrap());
    assert_eq!((seen(&r, [0, 0], window), seen(&r, [500, 200], window)), ([200, 80], [700, 480]));
    // The outer window's own origin counts.
    let r = records_of(&nested(&System, &m, [500, 200], bounds, [100, 40, 1000, 800]).unwrap());
    assert_eq!(seen(&r, [500, 200], [100, 40, 1000, 800]), [700, 480]);
}

#[test]
fn a_nested_metafiles_window_follows_its_records() {
    let same = |m: &[(u16, &[i32])]| {
        let b = nested(&System, &metafile_of(m), [100, 100], [0, 0, 10, 10], [0, 0, 10, 10]).unwrap();
        let last = |k| records_of(&b).iter().rev().find(|(kind, _)| *kind == k).unwrap().1.clone();
        (last(meta::SETWINDOWORG), last(meta::SETWINDOWEXT))
    };
    let v = Vec::from;
    assert_eq!(same(&[]), (v([0, 0]), v([100, 100])));
    assert_eq!(same(&[(meta::OFFSETWINDOWORG, &[1, 2]), (meta::OFFSETWINDOWORG, &[1, 2])]), (v([2, 4]), v([100, 100])));
    // y's divisor and factor, then x's.
    assert_eq!(same(&[(meta::SCALEWINDOWEXT, &[2, 1, 1, 3])]), (v([0, 0]), v([50, 300])));
    assert_eq!(same(&[(meta::SCALEWINDOWEXT, &[0, 1, 1, 30000])]), (v([0, 0]), v([100, 100])));
    assert_eq!(same(&[(meta::SETWINDOWEXT, &[0, 5])]), (v([0, 0]), v([100, 100])));
    let saved: &[(u16, &[i32])] = &[
        (meta::SAVEDC, &[]),
        (meta::SETWINDOWEXT, &[7, 7]),
        (meta::RESTOREDC, &[-1]),
        (meta::OFFSETWINDOWORG, &[1, 1]),
    ];
    assert_eq!(same(saved), (v([1, 1]), v([100, 100])));
    let first: &[(u16, &[i32])] = &[
        (meta::SAVEDC, &[]),
        (meta::SETWINDOWEXT, &[7, 7]),
        (meta::SAVEDC, &[]),
        (meta::RESTOREDC, &[1]),
        (meta::RESTOREDC, &[-9]),
        (meta::OFFSETWINDOWORG, &[1, 1]),
    ];
    assert_eq!(same(first), (v([1, 1]), v([100, 100])));
}

#[test]
fn a_nested_metafile_that_cannot_be_is_refused() {
    let m = metafile_of(&[(meta::LINETO, &[1, 2])]);
    let at = |bounds, window| nested(&System, &m, [100, 100], bounds, window).unwrap_err();
    assert_eq!(at([5, 5, 5, 9], [0, 0, 10, 10]), hr::OLE_E_INVALIDRECT);
    assert_eq!(at([0, 0, 10, 10], [0, 0, 10, 0]), hr::OLE_E_INVALIDRECT);
    // Its window would not fit a word.
    assert_eq!(at([0, 0, 1, 1], [0, 0, 30000, 10]), hr::VIEW_E_DRAW);
    let ends = [i32::MIN, i32::MIN, i32::MAX, i32::MAX];
    assert!(nested(&System, &m, [u32::MAX; 2], ends, ends).is_ok());
    for n in 0..m.len() {
        assert!(nested(&System, &m[..n], [100, 100], [0, 0, 9, 9], [0, 0, 9, 9]).is_err(), "{n}");
    }
    // A record too short for what it says it is.
    let short = metafile_of(&[(meta::SETWINDOWORG, &[1])]);
    assert!(nested(&System, &short, [100, 100], [0, 0, 9, 9], [0, 0, 9, 9]).is_err());
}

#[test]
fn a_label_is_broken_into_lines() {
    let text = |s: &str| -> Vec<u16> { s.encode_utf16().collect() };
    let broken = |s: &str| -> Vec<std::string::String> {
        let t = text(s);
        lines(&t, 5, |s| s.len() as u32).map(std::string::String::from_utf16_lossy).collect()
    };
    assert_eq!(broken(""), [""; 0]);
    assert_eq!(broken("   "), [""; 0]);
    assert_eq!(broken("short"), ["short"]);
    assert_eq!(broken("a bc def ghij"), ["a bc", "def", "ghij"]);
    assert_eq!(broken("abcde fgh"), ["abcde", "fgh"]);
    assert_eq!(broken("longerword x"), ["longe", "rword", "x"]);
    // Even one character may be too wide.
    assert_eq!(lines(&text("ab"), 0, |_| 9).count(), 2);
}

#[test]
fn an_icons_place_has_a_file_and_an_index() {
    let place = |s: &str| {
        let t: Vec<u16> = s.encode_utf16().collect();
        let (file, index) = icon_place(&t);
        (std::string::String::from_utf16_lossy(file), index)
    };
    for (s, file, index) in [
        ("C:\\a.exe,3", "C:\\a.exe", 3),
        ("\"C:\\a b.exe\", -12", "C:\\a b.exe", -12),
        ("a.ico", "a.ico", 0),
        ("a,b.ico", "a,b.ico", 0),
        ("a.dll,", "a.dll,", 0),
        ("a.dll,99999999999", "a.dll,99999999999", 0),
        ("", "", 0),
        (",", ",", 0),
        ("\" \"", "", 0),
    ] {
        assert_eq!(place(s), (file.into(), index), "{s}");
    }
}

#[test]
fn the_whole_around_a_part() {
    // All of it, a half of it, and one that is turned round.
    assert_eq!(whole_axis([10, 50], [0, 100], 100), Some([10, 60]));
    assert_eq!(whole_axis([10, 50], [50, 50], 100), Some([-40, 60]));
    assert_eq!(whole_axis([10, 50], [100, -100], 100), Some([60, 10]));
    // A half goes away from 0.
    assert_eq!(whole_axis([0, 1], [1, 2], 3), Some([-1, 1]));
    assert_eq!(whole_axis([0, 5], [3, 0], 7), None);
    // The largest numbers there are.
    const LAST: i32 = i32::MAX;
    const FIRST: i32 = i32::MIN;
    for size in [FIRST, 0, LAST] {
        for from in [FIRST, LAST].map(i64::from) {
            for part in [i64::from(FIRST), -1, 1, i64::from(LAST)] {
                for at in [FIRST, LAST] {
                    for length in [FIRST, LAST] {
                        for from in [from, i64::from(LAST) - from, i64::from(FIRST) - from] {
                            assert!(whole_axis([at, length], [from, part], size).is_some());
                        }
                    }
                }
            }
        }
    }
    assert_eq!(whole_axis([0, LAST], [i64::from(LAST) - i64::from(FIRST), 1], LAST), Some([FIRST, FIRST]));
    assert_eq!(whole_axis([0, FIRST], [1 << 32, 1], LAST), Some([LAST, LAST]));
}
