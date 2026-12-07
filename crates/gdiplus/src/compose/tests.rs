//! Compositing against values computed by hand from the formulas in the
//! module comment (8-bit channels, rounded to nearest).

use super::*;
use gdi::format::Layout;

fn run(alpha: Alpha, mode: Mode, px: Pixel, init: u32, argb: u32, cov: u8) -> u32 {
    let mut bits: Vec<u8> = init.to_le_bytes().to_vec();
    let all = Rect::new(0, 0, 1, 1);
    let mut s =
        Surface { layout: Layout { width: 1, height: 1, stride: 4, top_down: true }, pixel: &px, bits: &mut bits };
    let c = Cov::from_alpha(0, 0, 1, 1, vec![cov]);
    compose(&mut s, alpha, &c, &[all], argb, mode).unwrap();
    u32::from_le_bytes(bits[..4].try_into().unwrap())
}

#[test]
fn source_over_straight_alpha() {
    // Half-transparent red over nothing: the colour with its alpha.
    assert_eq!(run(Alpha::Straight, Mode::SourceOver, Pixel::Rgb32, 0, 0x80FF_0000, 255), 0x80FF_0000);
    // Over opaque white: sa 128, da 127, out alpha 255, green and blue
    // (255 * 127 + 127) / 255 = 127.
    assert_eq!(run(Alpha::Straight, Mode::SourceOver, Pixel::Rgb32, 0xFFFF_FFFF, 0x80FF_0000, 255), 0xFFFF_7F7F);
    // Coverage scales the alpha: opaque red at coverage 128 over white.
    assert_eq!(run(Alpha::Straight, Mode::SourceOver, Pixel::Rgb32, 0xFFFF_FFFF, 0xFFFF_0000, 128), 0xFFFF_7F7F);
    // A transparent colour leaves the pixel alone.
    assert_eq!(run(Alpha::Straight, Mode::SourceOver, Pixel::Rgb32, 0x1234_5678, 0x00FF_0000, 255), 0x1234_5678);
}

#[test]
fn source_over_premultiplied() {
    // 50% red over nothing: red premultiplied by 128.
    assert_eq!(run(Alpha::Premultiplied, Mode::SourceOver, Pixel::Rgb32, 0, 0x80FF_0000, 255), 0x8080_0000);
    // Over opaque blue: blue keeps 255 * 127 / 255.
    assert_eq!(run(Alpha::Premultiplied, Mode::SourceOver, Pixel::Rgb32, 0xFF00_00FF, 0x80FF_0000, 255), 0xFF80_007F);
}

#[test]
fn source_copy_replaces_alpha_and_all() {
    assert_eq!(run(Alpha::Straight, Mode::SourceCopy, Pixel::Rgb32, 0xFFFF_FFFF, 0x4000_FF00, 255), 0x4000_FF00);
    assert_eq!(run(Alpha::Premultiplied, Mode::SourceCopy, Pixel::Rgb32, 0xFFFF_FFFF, 0x8000_FF00, 255), 0x8000_8000);
    // An edge pixel moves halfway (premultiplied) from white to black.
    assert_eq!(run(Alpha::Straight, Mode::SourceCopy, Pixel::Rgb32, 0xFFFF_FFFF, 0xFF00_0000, 128), 0xFF7F_7F7F);
    // On a colour-only surface the colour replaces the colour, the top
    // byte stays.
    assert_eq!(run(Alpha::ColourOnly, Mode::SourceCopy, Pixel::Rgb32, 0x11FF_FFFF, 0x4000_FF00, 255), 0x1100_FF00);
}

#[test]
fn colour_only_blends_the_colour_and_keeps_the_top_byte() {
    assert_eq!(run(Alpha::ColourOnly, Mode::SourceOver, Pixel::Rgb32, 0x00FF_FFFF, 0x80FF_0000, 255), 0x00FF_7F7F);
    assert_eq!(run(Alpha::ColourOnly, Mode::SourceOver, Pixel::Rgb32, 0xAB00_0000, 0xFF00_00FF, 255), 0xAB00_00FF);
}

#[test]
fn a_palette_surface_takes_the_colour_from_half_coverage() {
    let px = Pixel::Indexed { bpp: 8, table: vec![0, 0xFF_FFFF, 0xFF_0000] };
    let mut bits = vec![1u8, 1, 0, 0];
    let mut s =
        Surface { layout: Layout { width: 2, height: 1, stride: 4, top_down: true }, pixel: &px, bits: &mut bits };
    let c = Cov::from_alpha(0, 0, 2, 1, vec![127, 128]);
    compose(&mut s, Alpha::ColourOnly, &c, &[Rect::new(0, 0, 2, 1)], 0xFFFF_0000, Mode::SourceOver).unwrap();
    assert_eq!(&bits[..2], &[1, 2]);
}

#[test]
fn the_clip_bounds_the_change() {
    let px = Pixel::Rgb32;
    let mut bits = vec![0u8; 16];
    let mut s =
        Surface { layout: Layout { width: 4, height: 1, stride: 16, top_down: true }, pixel: &px, bits: &mut bits };
    let c = Cov::from_alpha(0, 0, 4, 1, vec![255; 4]);
    let changed =
        compose(&mut s, Alpha::Straight, &c, &[Rect::new(1, 0, 3, 1)], 0xFF11_2233, Mode::SourceCopy).unwrap();
    assert_eq!(changed, Rect::new(1, 0, 3, 1));
    let px: Vec<u32> = bits.chunks(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
    assert_eq!(px, [0, 0xFF11_2233, 0xFF11_2233, 0]);
}

#[test]
fn premultiplying_round_trips_opaque_and_rounds_the_rest() {
    assert_eq!(premultiply(0xFF12_3456), 0xFF12_3456);
    assert_eq!(unpremultiply(premultiply(0x80FF_8000)), 0x80FF_8000);
    assert_eq!(unpremultiply(0x0012_3456), 0);
}
