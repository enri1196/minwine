//! GDI+'s pixel formats (Learn, "Image Pixel Format Constants") to and from
//! 0xAARRGGBB with straight alpha (D1623). What an opaque format reads has
//! full alpha, and it forgets the alpha it is given (inferred). An indexed
//! format takes the nearest of its colours.

use crate::compose::{premultiply, unpremultiply};
use crate::format::*;

/// The bits per pixel of a format that minwine knows.
pub fn bits(format: u32) -> Option<u32> {
    match format {
        INDEXED1 => Some(1),
        INDEXED4 => Some(4),
        INDEXED8 => Some(8),
        RGB555 | RGB565 | ARGB1555 => Some(16),
        RGB24 => Some(24),
        RGB32 | ARGB32 | PARGB32 => Some(32),
        _ => None,
    }
}

const OPAQUE: u32 = 0xFF00_0000;

/// `v`, `width` bits, as 8.
fn widen(v: u32, width: u32) -> u32 {
    (v << (8 - width)) | (v >> (2 * width - 8))
}

/// The colour that the bits `raw` of a pixel are.
fn colour(format: u32, raw: u32, palette: &[u32]) -> u32 {
    let five = |at: u32| widen((raw >> at) & 31, 5);
    match format {
        INDEXED1 | INDEXED4 | INDEXED8 => palette.get(raw as usize).copied().unwrap_or(OPAQUE),
        RGB555 => OPAQUE | five(10) << 16 | five(5) << 8 | five(0),
        ARGB1555 => ((raw >> 15) * OPAQUE) | five(10) << 16 | five(5) << 8 | five(0),
        RGB565 => OPAQUE | five(11) << 16 | widen((raw >> 5) & 63, 6) << 8 | five(0),
        PARGB32 => unpremultiply(raw),
        ARGB32 => raw,
        _ => OPAQUE | raw,
    }
}

/// The colour of `palette` nearest to `argb`, the first of equals.
fn nearest(argb: u32, palette: &[u32]) -> u32 {
    let far = |c: u32| {
        argb.to_le_bytes().iter().zip(c.to_le_bytes()).map(|(&a, b)| u32::from(a.abs_diff(b)).pow(2)).sum::<u32>()
    };
    palette.iter().enumerate().min_by_key(|&(_, &c)| far(c)).map_or(0, |(i, _)| i as u32)
}

/// The bits of a pixel of `argb`.
fn raw(format: u32, argb: u32, palette: &[u32]) -> u32 {
    let part = |at: u32, width: u32| (argb >> (at + 8 - width)) & ((1 << width) - 1);
    match format {
        INDEXED1 | INDEXED4 | INDEXED8 => nearest(argb, palette),
        RGB555 => part(16, 5) << 10 | part(8, 5) << 5 | part(0, 5),
        ARGB1555 => (argb >> 31) << 15 | part(16, 5) << 10 | part(8, 5) << 5 | part(0, 5),
        RGB565 => part(16, 5) << 11 | part(8, 6) << 5 | part(0, 5),
        PARGB32 => premultiply(argb),
        ARGB32 => argb,
        _ => argb | OPAQUE,
    }
}

/// The bytes that `width` pixels from the `x`th take: where they start in the
/// row, and how many they are.
pub fn span(format: u32, x: u32, width: u32) -> Option<(u64, u64)> {
    let bits = u64::from(bits(format)?);
    let (from, to) = (u64::from(x) * bits, (u64::from(x) + u64::from(width)) * bits);
    Some((from / 8, to.div_ceil(8) - from / 8))
}

/// The colours of `width` pixels from the `x`th, of which `row` has the
/// [`span`].
pub fn read(format: u32, row: &[u8], x: u32, width: u32, palette: &[u32]) -> Vec<u32> {
    let Some(n) = bits(format) else { return Vec::new() };
    if n >= 8 {
        let size = (n / 8) as usize;
        let value = |b: &[u8]| b.iter().rev().fold(0, |v, &b| v << 8 | u32::from(b));
        return row.chunks_exact(size).take(width as usize).map(|b| colour(format, value(b), palette)).collect();
    }
    let first = x * n % 8;
    let at = |i: u32| {
        let bit = first + i * n;
        let byte = row.get((bit / 8) as usize).copied().unwrap_or(0);
        u32::from(byte) >> (8 - n - bit % 8) & ((1 << n) - 1)
    };
    (0..width).map(|i| colour(format, at(i), palette)).collect()
}

/// Write `colours` as the pixels from the `x`th, of which `row` is the
/// [`span`]. What else shares its bytes stays.
pub fn write(format: u32, row: &mut [u8], x: u32, colours: &[u32], palette: &[u32]) {
    let Some(n) = bits(format) else { return };
    if n >= 8 {
        let size = (n / 8) as usize;
        for (b, &c) in row.chunks_exact_mut(size).zip(colours) {
            b.copy_from_slice(&raw(format, c, palette).to_le_bytes()[..size]);
        }
        return;
    }
    let first = x * n % 8;
    for (i, &c) in colours.iter().enumerate() {
        let bit = first + i as u32 * n;
        let shift = 8 - n - bit % 8;
        if let Some(b) = row.get_mut((bit / 8) as usize) {
            *b = *b & !(((1 << n) - 1) << shift) as u8 | (raw(format, c, palette) << shift) as u8;
        }
    }
}

#[cfg(test)]
mod tests;
