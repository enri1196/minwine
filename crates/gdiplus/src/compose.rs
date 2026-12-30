//! A colour through a coverage onto a surface (D744), by GDI+'s
//! compositing modes (Learn, `CompositingMode`):
//! - SourceOver blends the colour over the destination by its alpha times
//!   the coverage;
//! - SourceCopy replaces the destination where the coverage is full and
//!   moves edge pixels toward the colour by their coverage (inferred).
//!
//! The destination's alpha rule: a 32bppARGB bitmap blends with straight
//! alpha, a 32bppPARGB one premultiplied, and every other target (32bppRGB
//! and 24bppRGB bitmaps, DC surfaces) by colour only, a 32-bpp surface's
//! top byte left as it is (inferred). A palette or monochrome surface takes
//! the colour where the effective coverage is at least half (its formats
//! hold no blend, as `gdi::blit::blend`).

use gdi::blit::Surface;
use gdi::format::{Fault, Pixel, read_row, write_row};
use gdi::rect::Rect;

use crate::cov::Cov;

/// How a target's raw values hold alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alpha {
    /// 0xAARRGGBB, straight alpha (PixelFormat32bppARGB).
    Straight,
    /// 0xAARRGGBB, premultiplied (PixelFormat32bppPARGB).
    Premultiplied,
    /// The colour only, in the surface's own format.
    ColourOnly,
}

/// `CompositingMode` (Learn): SourceOver (0) or SourceCopy (1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    SourceOver,
    SourceCopy,
}

impl Mode {
    pub fn from_raw(v: u32) -> Mode {
        if v == 1 { Mode::SourceCopy } else { Mode::SourceOver }
    }
}

/// `a * b / 255`, rounded to nearest.
fn mul(a: u32, b: u32) -> u32 {
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}

fn channels(v: u32) -> [u32; 4] {
    [v >> 24, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF]
}

fn pack(c: [u32; 4]) -> u32 {
    (c[0].min(255) << 24) | (c[1].min(255) << 16) | (c[2].min(255) << 8) | c[3].min(255)
}

/// Straight ARGB to premultiplied.
pub fn premultiply(v: u32) -> u32 {
    let c = channels(v);
    pack([c[0], mul(c[1], c[0]), mul(c[2], c[0]), mul(c[3], c[0])])
}

/// Premultiplied ARGB to straight (0 for no alpha).
pub fn unpremultiply(v: u32) -> u32 {
    let c = channels(v);
    if c[0] == 0 {
        return 0;
    }
    let un = |x: u32| ((x * 255 + c[0] / 2) / c[0]).min(255);
    pack([c[0], un(c[1]), un(c[2]), un(c[3])])
}

/// `d` moved toward `s` by `t`/255, each channel.
fn lerp(d: u32, s: u32, t: u32) -> u32 {
    let (d, s) = (channels(d), channels(s));
    let m = |k: usize| (d[k] * (255 - t) + s[k] * t + 127) / 255;
    pack([m(0), m(1), m(2), m(3)])
}

/// One pixel's new raw value: `raw` with `argb` composited at coverage `c`
/// (1 to 255).
fn pixel(raw: u32, argb: u32, c: u32, alpha: Alpha, mode: Mode, px: &Pixel) -> u32 {
    let a = argb >> 24;
    match (alpha, mode) {
        (Alpha::Straight, Mode::SourceOver) => {
            let sa = mul(a, c);
            let (s, d) = (channels(argb), channels(raw));
            let da = mul(d[0], 255 - sa);
            let oa = sa + da;
            if oa == 0 {
                return 0;
            }
            let m = |k: usize| (s[k] * sa + d[k] * da + oa / 2) / oa;
            pack([oa, m(1), m(2), m(3)])
        }
        (Alpha::Premultiplied, Mode::SourceOver) => {
            let sa = mul(a, c);
            let (s, d) = (channels(argb), channels(raw));
            let m = |k: usize| mul(s[k], sa) + mul(d[k], 255 - sa);
            pack([sa + mul(d[0], 255 - sa), m(1), m(2), m(3)])
        }
        (Alpha::Straight, Mode::SourceCopy) => {
            if c == 255 {
                argb
            } else {
                unpremultiply(lerp(premultiply(raw), premultiply(argb), c))
            }
        }
        (Alpha::Premultiplied, Mode::SourceCopy) => lerp(raw, premultiply(argb), c),
        (Alpha::ColourOnly, _) => {
            let t = if mode == Mode::SourceOver { mul(a, c) } else { c };
            let direct = matches!(px, Pixel::Rgb24 | Pixel::Rgb32 | Pixel::Masks { .. });
            if !direct {
                return if t >= 128 { px.encode(argb & 0xFF_FFFF) } else { raw };
            }
            let d = px.decode(raw);
            let rgb = lerp(d, argb, t) & 0xFF_FFFF;
            let top = if *px == Pixel::Rgb32 { raw & 0xFF00_0000 } else { 0 };
            top | px.encode(rgb)
        }
    }
}

/// Composite `argb` through `cov` onto `s` within `clip` (surface
/// coordinates); the rectangle changed.
pub fn compose(s: &mut Surface, alpha: Alpha, cov: &Cov, clip: &[Rect], argb: u32, mode: Mode) -> Result<Rect, Fault> {
    if mode == Mode::SourceOver && argb >> 24 == 0 {
        return Ok(Rect::default());
    }
    compose_by(s, alpha, cov, clip, &|_, _| argb, mode)
}

/// As [`compose`], each pixel in the colour that `ink` has for it (D1623).
pub fn compose_by(
    s: &mut Surface,
    alpha: Alpha,
    cov: &Cov,
    clip: &[Rect],
    ink: &dyn Fn(i32, i32) -> u32,
    mode: Mode,
) -> Result<Rect, Fault> {
    let bounds = s.layout.bounds();
    let bpp = s.pixel.bpp();
    let mut changed = Rect::default();
    for c in clip {
        let part = cov.area.intersect(c).intersect(&bounds);
        if part.is_empty() {
            continue;
        }
        let (x0, x1) = (part.left as u32, part.right as u32);
        let mut touched = false;
        for y in part.top..part.bottom {
            let mut row = read_row(s.bits, &s.layout, bpp, y as u32, x0, x1)?;
            let mut any = false;
            for (i, v) in row.iter_mut().enumerate() {
                let k = u32::from(cov.get(part.left + i as i32, y));
                if k == 0 {
                    continue;
                }
                *v = pixel(*v, ink(part.left + i as i32, y), k, alpha, mode, s.pixel);
                any = true;
            }
            if any {
                write_row(s.bits, &s.layout, bpp, y as u32, x0, &row)?;
                touched = true;
            }
        }
        if touched {
            changed = changed.union(&part);
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests;
