//! The blit engine: a destination surface, an optional source mapped onto
//! it, a brush and a ROP, clipped to a list of rectangles.
//!
//! A source is first gathered into owned memory in the destination's raw
//! format, then applied. So a blit within one bitmap behaves as if the
//! source were copied first (run r1, bitblt-overlap-*), and a source in
//! guest memory is read once, by guarded copies.

use crate::format::{Bits, Fault, Layout, Pixel, dither_mono, read_row, write_row};
use crate::rect::Rect;
use crate::rop;
use crate::stretch;
use std::sync::Arc;

/// A bitmap to draw on.
pub struct Surface<'a> {
    pub layout: Layout,
    pub pixel: &'a Pixel,
    pub bits: &'a mut dyn Bits,
}

impl std::fmt::Debug for Surface<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Surface({:?}, {:?})", self.layout, self.pixel)
    }
}

/// A bitmap to read.
pub struct Source<'a> {
    pub layout: Layout,
    pub pixel: &'a Pixel,
    pub bits: &'a dyn Bits,
}

impl std::fmt::Debug for Source<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Source({:?}, {:?})", self.layout, self.pixel)
    }
}

/// What a drawing operation paints with: the null brush, a solid colour
/// (RGB, dithered on a monochrome bitmap), a pen's colour (the nearest
/// colour, never dithered: D438), or a pattern (a hatch or bitmap brush,
/// D438) repeating from an origin in surface coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Brush {
    Null,
    Solid(u32),
    Pen(u32),
    Pattern(Arc<Pattern>, (i32, i32)),
}

impl Brush {
    /// The same brush on a surface whose coordinates are the DC's moved by
    /// (`dx`, `dy`): a pattern keeps its place on the DC.
    pub fn moved(&self, dx: i32, dy: i32) -> Brush {
        match self {
            Brush::Pattern(p, (x, y)) => Brush::Pattern(p.clone(), (x.saturating_add(dx), y.saturating_add(dy))),
            b => b.clone(),
        }
    }
}

/// A brush's pattern: `width` by `height` RGB cells, row by row; `None`
/// leaves the pixel alone (a hatch's background in TRANSPARENT mode).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub width: u32,
    pub height: u32,
    pub cells: Vec<Option<u32>>,
}

/// SetStretchBltMode's modes: how the source pixels a shrunk destination
/// pixel covers combine (Learn, SetStretchBltMode).
pub mod stretch_mode {
    /// AND of the pixels (the default).
    pub const BLACKONWHITE: u8 = 1;
    /// OR of the pixels.
    pub const WHITEONBLACK: u8 = 2;
    /// One of them, the others deleted.
    pub const COLORONCOLOR: u8 = 3;
    /// Their average (D438: a box filter, Windows' halftone pattern is not
    /// reproduced).
    pub const HALFTONE: u8 = 4;
}

/// Which source pixels each destination pixel takes: for destination
/// rectangle `dest`, columns and rows of source coordinates (more than one
/// when shrinking: they are ANDed, the BLACKONWHITE mode).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub dest: Rect,
    pub cols: Vec<Vec<i32>>,
    pub rows: Vec<Vec<i32>>,
    /// How a group of source pixels combines ([`stretch_mode`]).
    pub mode: u8,
}

impl Plan {
    /// BitBlt: the same size, source at `(sx, sy)`; a negative width or
    /// height moves both rectangles' origins (run r1,
    /// bitblt-negative-width), it does not mirror.
    pub fn copy(x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32) -> Plan {
        let (x, sx, w) =
            if w < 0 { (x.saturating_add(w), sx.saturating_add(w), w.saturating_neg()) } else { (x, sx, w) };
        let (y, sy, h) =
            if h < 0 { (y.saturating_add(h), sy.saturating_add(h), h.saturating_neg()) } else { (y, sy, h) };
        Plan {
            dest: Rect::new(x, y, x.saturating_add(w), y.saturating_add(h)),
            cols: (0..w).map(|i| vec![sx.saturating_add(i)]).collect(),
            rows: (0..h).map(|i| vec![sy.saturating_add(i)]).collect(),
            mode: stretch_mode::BLACKONWHITE,
        }
    }

    /// The same plan with stretch mode `mode`.
    pub fn with_mode(mut self, mode: u8) -> Plan {
        self.mode = mode;
        self
    }

    /// StretchBlt (`one_pixel_rule`) and StretchDIBits: a negative extent
    /// covers the pixels before its origin plus the origin itself (run r1,
    /// stretch-2: `x = 9, w = -7` covers 3..=9), and a negative extent on
    /// one side only mirrors: the source is read reversed through the
    /// general mapping (run r2, stretch-*-mirror-*). StretchBlt's
    /// one-pixel-difference rule of [`crate::stretch::axis`] holds for an
    /// axis that is not mirrored: horizontally always (run r3,
    /// stretch2d-*), vertically unless the width shrinks by more than one
    /// pixel (run r2 stretch-col-3/5, r3 stretch2d-1x4-* and -8x2-7x1 keep
    /// it; run r1 stretch-6, 8 to 5 wide, maps 4 rows to 3 generally).
    /// StretchDIBits maps generally on both axes (run r3,
    /// stretchdib-groups-*).
    #[allow(clippy::too_many_arguments)]
    pub fn stretch(x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32, sw: i32, sh: i32, one_pixel_rule: bool) -> Plan {
        if w == 0 || h == 0 || sw == 0 || sh == 0 {
            return Plan { dest: Rect::new(x, y, x, y), cols: Vec::new(), rows: Vec::new(), mode: 1 };
        }
        // The width shrinking by more than one pixel (the ANDing path)
        // turns the vertical rule off.
        let shrinks_x = w.unsigned_abs() + 1 < sw.unsigned_abs();
        let (dx, dw, cols) = axis_plan(x, w, sx, sw, one_pixel_rule);
        let (dy, dh, rows) = axis_plan(y, h, sy, sh, one_pixel_rule && !shrinks_x);
        Plan { dest: Rect::new(dx, dy, dx.saturating_add(dw), dy.saturating_add(dh)), cols, rows, mode: 1 }
    }

    /// The same plan reading a source moved by (`dx`, `dy`): a window DC's
    /// coordinates onto its top-level frame.
    pub fn source_moved(&self, dx: i32, dy: i32) -> Plan {
        let shift =
            |v: &Vec<Vec<i32>>, d: i32| v.iter().map(|g| g.iter().map(|c| c.saturating_add(d)).collect()).collect();
        Plan { dest: self.dest, cols: shift(&self.cols, dx), rows: shift(&self.rows, dy), mode: self.mode }
    }
}

/// One axis of a stretch: destination start and length, and the source
/// coordinates of each destination pixel in order.
fn axis_plan(d: i32, dn: i32, s: i32, sn: i32, one_pixel_rule: bool) -> (i32, i32, Vec<Vec<i32>>) {
    let (dstart, dlen, drev) =
        if dn < 0 { (d.saturating_add(dn).saturating_add(1), dn.saturating_neg(), true) } else { (d, dn, false) };
    let (sstart, slen, srev) =
        if sn < 0 { (s.saturating_add(sn).saturating_add(1), sn.saturating_neg(), true) } else { (s, sn, false) };
    let mirror = drev != srev;
    let g = if mirror || !one_pixel_rule {
        stretch::general(slen as u32, dlen as u32)
    } else {
        stretch::axis(slen as u32, dlen as u32)
    };
    let cols = g
        .into_iter()
        .map(|grp| {
            grp.into_iter().map(|i| if mirror { sstart + slen - 1 - i as i32 } else { sstart + i as i32 }).collect()
        })
        .collect();
    (dstart, dlen, cols)
}

/// A source gathered in the destination's raw format over `area`.
#[derive(Debug)]
pub struct Gathered {
    pub area: Rect,
    pub vals: Vec<u32>,
    /// `None`: every pixel has a source value.
    pub present: Option<Vec<bool>>,
}

/// Convert a source raw value to the destination's raw value.
fn convert(src: &Pixel, dst: &Pixel, raw: u32) -> u32 {
    if src == dst {
        return raw & dst.raw_mask();
    }
    dst.encode(src.decode(raw))
}

/// Gather the source pixels `plan` maps onto `area` (a part of
/// `plan.dest`), in `dst`'s format. Source pixels outside the source
/// bitmap are absent: those destination pixels are left alone (run r1,
/// bitblt-src-outside).
pub fn gather(plan: &Plan, src: &Source, dst: &Pixel, area: Rect) -> Result<Gathered, Fault> {
    let area = area.intersect(&plan.dest);
    let (w, h) = (area.width().max(0) as usize, area.height().max(0) as usize);
    let mut vals = vec![0u32; w * h];
    let mut present = vec![true; w * h];
    let mut all = true;
    if w == 0 || h == 0 {
        return Ok(Gathered { area, vals, present: None });
    }
    let sb = src.layout.bounds();
    let bpp = src.pixel.bpp();
    let cols = &plan.cols[(area.left - plan.dest.left) as usize..(area.right - plan.dest.left) as usize];
    let rows = &plan.rows[(area.top - plan.dest.top) as usize..(area.bottom - plan.dest.top) as usize];
    // The source columns needed, read once per source row.
    let (mut cmin, mut cmax) = (i32::MAX, i32::MIN);
    for &c in cols.iter().flatten() {
        if c >= sb.left && c < sb.right {
            cmin = cmin.min(c);
            cmax = cmax.max(c);
        }
    }
    let mut cache: std::collections::HashMap<i32, Vec<u32>> = std::collections::HashMap::new();
    for (j, rg) in rows.iter().enumerate() {
        for &r in rg {
            if r >= sb.top && r < sb.bottom && cmin <= cmax && !cache.contains_key(&r) {
                let row = read_row(src.bits, &src.layout, bpp, r as u32, cmin as u32, cmax as u32 + 1)?;
                cache.insert(r, row);
            }
        }
        for (i, cg) in cols.iter().enumerate() {
            let mut acc: Option<u32> = None;
            // HALFTONE: channel sums and the count.
            let mut sum = [0u64; 4];
            for &r in rg {
                let Some(row) = cache.get(&r) else { continue };
                for &c in cg {
                    if c >= sb.left && c < sb.right {
                        let v = row[(c - cmin) as usize];
                        acc = Some(match (acc, plan.mode) {
                            (None, _) => v,
                            (Some(a), stretch_mode::WHITEONBLACK) => a | v,
                            (Some(a), stretch_mode::COLORONCOLOR | stretch_mode::HALFTONE) => a,
                            (Some(a), _) => a & v,
                        });
                        if plan.mode == stretch_mode::HALFTONE {
                            let rgb = src.pixel.decode(v);
                            sum[0] += u64::from(rgb >> 16 & 0xFF);
                            sum[1] += u64::from(rgb >> 8 & 0xFF);
                            sum[2] += u64::from(rgb & 0xFF);
                            sum[3] += 1;
                        }
                    }
                }
            }
            let k = j * w + i;
            match acc {
                Some(_) if plan.mode == stretch_mode::HALFTONE && sum[3] > 1 => {
                    let n = sum[3];
                    let ch = |s: u64| ((s + n / 2) / n) as u32;
                    vals[k] = dst.encode(ch(sum[0]) << 16 | ch(sum[1]) << 8 | ch(sum[2]));
                }
                Some(v) => vals[k] = convert(src.pixel, dst, v),
                None => {
                    present[k] = false;
                    all = false;
                }
            }
        }
    }
    Ok(Gathered { area, vals, present: (!all).then_some(present) })
}

/// The raw brush value at surface `(x, y)` in `pixel`'s format: a solid
/// brush on a monochrome bitmap is dithered (run r2, mono-dither-*);
/// `None` where a pattern leaves the pixel alone.
pub fn brush_raw(pixel: &Pixel, brush: &Brush, x: i32, y: i32) -> Option<u32> {
    Some(match brush {
        Brush::Null => 0,
        Brush::Solid(rgb) => match pixel {
            Pixel::Mono => dither_mono(*rgb, x, y),
            p => p.encode(*rgb),
        },
        Brush::Pen(rgb) => pixel.encode(*rgb),
        Brush::Pattern(p, (ox, oy)) => {
            if p.width == 0 || p.height == 0 {
                return None;
            }
            let px = (i64::from(x) - i64::from(*ox)).rem_euclid(i64::from(p.width)) as usize;
            let py = (i64::from(y) - i64::from(*oy)).rem_euclid(i64::from(p.height)) as usize;
            pixel.encode(p.cells[py * p.width as usize + px]?)
        }
    })
}

/// Apply `rop` over `area` ∩ each clip rectangle, with the gathered source
/// if the operation reads one. A null brush in an operation that reads the
/// pattern draws nothing (run r1, fill-null-brush).
pub fn apply(
    dst: &mut Surface,
    area: Rect,
    clip: &[Rect],
    r: u8,
    brush: &Brush,
    src: Option<&Gathered>,
) -> Result<Rect, Fault> {
    if rop::uses_pattern(r) && *brush == Brush::Null {
        return Ok(Rect::default());
    }
    let pattern = rop::uses_pattern(r);
    let gaps = pattern && matches!(brush, Brush::Pattern(p, _) if p.cells.iter().any(Option::is_none));
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let mask = dst.pixel.raw_mask();
    let mut changed = Rect::default();
    for c in clip {
        let part = area.intersect(c).intersect(&bounds);
        let part = match src {
            Some(g) => part.intersect(&g.area),
            None => part,
        };
        if part.is_empty() {
            continue;
        }
        changed = changed.union(&part);
        let (x0, x1) = (part.left as u32, part.right as u32);
        for y in part.top..part.bottom {
            let d = if rop::uses_destination(r) || gaps || src.is_some_and(|g| g.present.is_some()) {
                read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?
            } else {
                vec![0; (x1 - x0) as usize]
            };
            let mut out = d.clone();
            for (i, o) in out.iter_mut().enumerate() {
                let x = part.left + i as i32;
                let s = match src {
                    Some(g) => {
                        let k = ((y - g.area.top) * g.area.width() + (x - g.area.left)) as usize;
                        if g.present.as_ref().is_some_and(|p| !p[k]) {
                            continue;
                        }
                        g.vals[k]
                    }
                    None => 0,
                };
                let p = if pattern {
                    match brush_raw(dst.pixel, brush, x, y) {
                        Some(p) => p,
                        None => continue,
                    }
                } else {
                    0
                };
                *o = rop::apply(r, p, s, d[i]) & mask;
            }
            write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &out)?;
        }
    }
    Ok(changed)
}

/// Coverage to blend a colour through (rendered text, M9 Task 26, D385):
/// `alpha` is `width * height` values (0 to 255) over the rectangle at
/// (`left`, `top`) in device coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Coverage<'a> {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub alpha: &'a [u8],
}

/// Blend `rgb` through `cov` onto `dst`, clipped: each pixel moves from its
/// colour toward `rgb` by its coverage. A monochrome or palette surface
/// takes the colour where the coverage is at least half (its formats hold
/// no blend).
pub fn blend(dst: &mut Surface, cov: &Coverage, clip: &[Rect], rgb: u32) -> Result<Rect, Fault> {
    let area = Rect::new(cov.left, cov.top, cov.left.saturating_add(cov.width), cov.top.saturating_add(cov.height));
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let direct = matches!(dst.pixel, Pixel::Rgb24 | Pixel::Rgb32 | Pixel::Masks { .. });
    let mut changed = Rect::default();
    let mix = |d: u32, a: u32| -> u32 {
        let ch = |s: u32| -> u32 {
            let (c, t) = ((d >> s) & 0xFF, (rgb >> s) & 0xFF);
            ((c * (255 - a) + t * a + 127) / 255) << s
        };
        ch(16) | ch(8) | ch(0)
    };
    for c in clip {
        let part = area.intersect(c).intersect(&bounds);
        if part.is_empty() {
            continue;
        }
        let (x0, x1) = (part.left as u32, part.right as u32);
        let mut touched = false;
        for y in part.top..part.bottom {
            let row = (y - cov.top) as usize * cov.width as usize;
            let mut vals = read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?;
            let mut any = false;
            for (i, v) in vals.iter_mut().enumerate() {
                let a = u32::from(cov.alpha.get(row + (part.left - cov.left) as usize + i).copied().unwrap_or(0));
                if a == 0 {
                    continue;
                }
                any = true;
                *v = if direct {
                    dst.pixel.encode(mix(dst.pixel.decode(*v), a))
                } else if a >= 128 {
                    dst.pixel.encode(rgb)
                } else {
                    *v
                };
            }
            if any {
                write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &vals)?;
                touched = true;
            }
        }
        if touched {
            changed = changed.union(&part);
        }
    }
    Ok(changed)
}

/// GdiAlphaBlend's blend (D438), Learn's formulas on 8-bit channels: with
/// constant alpha only (`per_pixel` false) each channel, alpha included,
/// moves from the destination toward the source by `sca`/255; with
/// per-pixel alpha (AC_SRC_ALPHA, premultiplied source) the source scaled
/// by `sca`/255 is added to the destination scaled by one less the scaled
/// source alpha. `src` holds 32-bit ARGB values over its area. A
/// destination without an alpha channel blends its colour only.
pub fn alpha_blend(
    dst: &mut Surface,
    area: Rect,
    clip: &[Rect],
    src: &Gathered,
    sca: u32,
    per_pixel: bool,
) -> Result<Rect, Fault> {
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let argb = *dst.pixel == Pixel::Rgb32;
    let mut changed = Rect::default();
    let div = |v: u32| (v + 127) / 255;
    for c in clip {
        let part = area.intersect(c).intersect(&bounds).intersect(&src.area);
        if part.is_empty() {
            continue;
        }
        changed = changed.union(&part);
        let (x0, x1) = (part.left as u32, part.right as u32);
        for y in part.top..part.bottom {
            let mut row = read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?;
            for (i, v) in row.iter_mut().enumerate() {
                let x = part.left + i as i32;
                let k = ((y - src.area.top) * src.area.width() + (x - src.area.left)) as usize;
                if src.present.as_ref().is_some_and(|p| !p[k]) {
                    continue;
                }
                let s = src.vals[k];
                let d = if argb { *v } else { dst.pixel.decode(*v) };
                let ch = |w: u32, sh: u32| (w >> sh) & 0xFF;
                let mut out = 0u32;
                let sa = if per_pixel { div(ch(s, 24) * sca) } else { 0 };
                for sh in [0, 8, 16, 24] {
                    let (sc, dc) = (ch(s, sh), ch(d, sh));
                    let o =
                        if per_pixel { div(sc * sca) + div(dc * (255 - sa)) } else { div(sc * sca + dc * (255 - sca)) };
                    out |= o.min(255) << sh;
                }
                *v = if argb { out } else { dst.pixel.encode(out & 0xFFFFFF) };
            }
            write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &row)?;
        }
    }
    Ok(changed)
}

/// Write `src`'s present pixels, 32-bit `0xAARRGGBB` values, over `area`
/// under `clip`: GdiTransparentBlt's and GdiGradientFill's writes (D737).
/// A 32-bpp destination takes the alpha byte too when `keep_alpha`
/// (TransparentBlt "just copies the alpha value over"); otherwise the
/// colour is encoded in the destination's format.
pub fn put_argb(dst: &mut Surface, area: Rect, clip: &[Rect], src: &Gathered, keep_alpha: bool) -> Result<Rect, Fault> {
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let argb = *dst.pixel == Pixel::Rgb32;
    let mut changed = Rect::default();
    for c in clip {
        let part = area.intersect(c).intersect(&bounds).intersect(&src.area);
        if part.is_empty() {
            continue;
        }
        let (x0, x1) = (part.left as u32, part.right as u32);
        let mut touched = false;
        for y in part.top..part.bottom {
            let mut row = read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?;
            let mut any = false;
            for (i, v) in row.iter_mut().enumerate() {
                let x = part.left + i as i32;
                let k = ((y - src.area.top) * src.area.width() + (x - src.area.left)) as usize;
                if src.present.as_ref().is_some_and(|p| !p[k]) {
                    continue;
                }
                let s = src.vals[k];
                *v = if argb && keep_alpha { s } else { dst.pixel.encode(s & 0xFF_FFFF) };
                any = true;
            }
            if any {
                write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &row)?;
                touched = true;
            }
        }
        if touched {
            changed = changed.union(&part);
        }
    }
    Ok(changed)
}
