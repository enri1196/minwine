//! Round trips: encode with ours, decode with zune-png's decoder, compare
//! the pixels and the colour type.

use super::*;
use zune_png::PngDecoder;
use zune_png::zune_core::bytestream::ZCursor;

fn decode(png: &[u8]) -> (Vec<u8>, ColorSpace, usize, usize) {
    let mut d = PngDecoder::new(ZCursor::new(png));
    let px = d.decode_raw().expect("decodes");
    let (w, h) = d.dimensions().expect("dimensions");
    (px, d.colorspace().expect("colour space"), w, h)
}

/// A 3 x 2 BGRA test image.
fn bgra() -> Vec<u8> {
    let mut v = Vec::new();
    for (i, a) in [255u8, 128, 0, 64, 255, 1].into_iter().enumerate() {
        v.extend_from_slice(&[(i * 40) as u8, (i * 30 + 7) as u8, (200 - i * 20) as u8, a]);
    }
    v
}

#[test]
fn argb_round_trips_as_rgba() {
    let rows = bgra();
    let png = encode(&rows, 3, 2, format::ARGB32).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let (px, cs, w, h) = decode(&png);
    assert_eq!((cs, w, h), (ColorSpace::RGBA, 3, 2));
    let want: Vec<u8> = rows.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    assert_eq!(px, want);
}

#[test]
fn rgb32_and_rgb24_round_trip_as_rgb() {
    let rows = bgra();
    let (px, cs, ..) = decode(&encode(&rows, 3, 2, format::RGB32).unwrap());
    assert_eq!(cs, ColorSpace::RGB);
    let want: Vec<u8> = rows.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
    assert_eq!(px, want);
    let rows24: Vec<u8> = rows.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let (px, cs, ..) = decode(&encode(&rows24, 3, 2, format::RGB24).unwrap());
    assert_eq!(cs, ColorSpace::RGB);
    assert_eq!(px, want);
}

#[test]
fn pargb_is_unpremultiplied() {
    // Premultiplied (alpha 128): 0x80, 0x40, 0x00 are straight 255, 128, 0.
    let rows = [0x00u8, 0x40, 0x80, 0x80];
    let (px, cs, ..) = decode(&encode(&rows, 1, 1, format::PARGB32).unwrap());
    assert_eq!(cs, ColorSpace::RGBA);
    assert_eq!(px, [255, 128, 0, 128]);
}

#[test]
fn bad_sizes_and_formats_are_refused() {
    assert_eq!(encode(&[0; 4], 1, 1, 0x0003_0101), Err(Error::Format));
    assert_eq!(encode(&[0; 4], 2, 1, format::ARGB32), Err(Error::Format));
    assert_eq!(encode(&[], 0, 1, format::ARGB32), Err(Error::Format));
}

#[test]
fn a_larger_image_round_trips() {
    let (w, h) = (97u32, 61u32);
    let rows: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
    let (px, ..) = decode(&encode(&rows, w, h, format::ARGB32).unwrap());
    let want: Vec<u8> = rows.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    assert_eq!(px, want);
}
