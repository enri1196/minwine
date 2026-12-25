//! Bitmaps: whole ones, their size, and ones that lie about it.

use std::alloc::System;
use std::vec::Vec;

use crate::dib::{Dib, from_file, to_file};

/// A bitmap with a BITMAPINFOHEADER; `used` colours.
fn dib(width: i32, height: i32, depth: u16, used: u32, per_metre: u32) -> Vec<u8> {
    let mut b = Vec::new();
    for v in [40, width.cast_unsigned(), height.cast_unsigned(), 1 | u32::from(depth) << 16, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    for v in [per_metre, per_metre, used, 0] {
        b.extend(v.to_le_bytes());
    }
    let colours = if used == 0 && depth <= 8 { 1 << depth } else { used as usize };
    b.resize(40 + 4 * colours, 0x11);
    let row = (width.unsigned_abs() as usize * usize::from(depth)).div_ceil(32) * 4;
    b.resize(b.len() + row * height.unsigned_abs() as usize, 0x77);
    b
}

#[test]
fn a_header_says_where_the_bits_are() {
    for (depth, used, bits) in [(1, 0, 48), (8, 0, 1064), (8, 3, 52), (24, 0, 40), (32, 0, 40)] {
        let d = Dib::parse(&dib(5, -3, depth, used, 0)).unwrap();
        assert_eq!((d.width, d.height, d.bits), (5, 3, bits), "{depth}");
        assert_eq!(d.colours(&dib(5, -3, depth, used, 0)).len(), bits - 40);
    }
    // A BITMAPCOREHEADER: 16-bit sizes, colours of three bytes.
    let mut b: Vec<u8> = Vec::from([12, 0, 0, 0, 9, 0, 2, 0, 1, 0, 1, 0]);
    b.resize(12 + 6 + 8, 0);
    let d = Dib::parse(&b).unwrap();
    assert_eq!((d.width, d.height, d.bits), (9, 2, 18));
}

#[test]
fn the_extent_follows_the_resolution() {
    assert_eq!(Dib::parse(&dib(96, 48, 24, 0, 0)).unwrap().extent(), [2540, 1270]);
    assert_eq!(Dib::parse(&dib(96, 48, 24, 0, 1000)).unwrap().extent(), [9600, 4800]);
}

#[test]
fn a_file_and_back() {
    let b = dib(7, 4, 8, 16, 0);
    let mut f = to_file(&System, &b).unwrap().to_vec();
    assert_eq!(f.len(), b.len() + 14);
    assert_eq!(from_file(&System, &f).unwrap()[..], b[..]);
    // A gap before the bits.
    let bits = 14 + 40 + 64;
    f.splice(bits..bits, [0xEE; 6]);
    f[10] += 6;
    assert_eq!(from_file(&System, &f).unwrap()[..], b[..]);
    f[10] = 20;
    assert!(from_file(&System, &f).is_err());
    f[0] = b'X';
    assert!(from_file(&System, &f).is_err());
}

#[test]
fn damaged_bitmaps_are_refused() {
    let whole = dib(5, 3, 8, 4, 0);
    for n in 0..whole.len() {
        assert!(Dib::parse(&whole[..n]).is_err(), "{n} bytes");
    }
    let file = to_file(&System, &whole).unwrap();
    for n in 0..file.len() {
        assert!(from_file(&System, &file[..n]).is_err(), "{n} bytes of the file");
    }
    // Sizes, planes, a depth and a count of colours that cannot be.
    for (at, v) in [(0, 13), (4, 0), (7, 0x80), (7, 0x7f), (11, 0x7f), (12, 2), (14, 9), (33, 2)] {
        let mut b = whole.clone();
        b[at] = v;
        assert!(Dib::parse(&b).is_err(), "byte {at}");
    }
    // Every byte of the header changed: an answer, never a panic.
    for at in 0..40 {
        for v in [0, 1, 0x7f, 0x80, 0xff] {
            let mut b = whole.clone();
            b[at] = v;
            let _ = Dib::parse(&b).map(|d| d.extent());
        }
    }
}
