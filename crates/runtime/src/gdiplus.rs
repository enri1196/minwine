//! gdiplus.dll's drawing behind the GDI bridge (D744, D746): `GDI_DC`'s
//! `GP_*` selectors. The graphics' target and state (its world transform
//! and page scale included) come in a `GpTarget` block, a string's in a
//! `GpString`; the pixels are `crates/gdiplus`'s work, on
//! a DC's surface (through its clip and mapping, as gdi32's drawing) or on
//! a GDI+ bitmap's memory in the guest. The font engine is never locked
//! with `gdi` (text.rs).

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::blit::Surface;
use gdi::format::{GuestBits, Layout, Pixel};
use gdi::rect::Rect;
use gdi::xform::Matrix;
use gdiplus::compose::{Alpha, Mode, compose, compose_by};
use gdiplus::cov::{self, Cov, Width};
use gdiplus::image::{Outside, Sampler};
use gdiplus::layout::{self, Block, Format, Hotkey, Measures, Refused};
use gdiplus::picture::{self, Picture};
use gdiplus::pixels;
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_types::abi::LogFontW;
use nt_types::window::{GpBits, GpFamily, GpMeasure, GpPicture, GpString, GpTarget, gdi_dc as sel};
use std::collections::HashMap;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const INVALID_HANDLE: u32 = 6;
/// What gdiplus.dll answers `NotImplemented` for (D744's limits).
const NOT_IMPLEMENTED: u32 = 120;
/// The longest string drawn at once.
const MAX_UNITS: u64 = 1 << 16;
/// The largest bitmap encoded, in bytes of pixels.
const MAX_PNG_PIXELS: u64 = 1 << 30;

/// The largest picture file decoded, and the most points of a polygon.
const MAX_FILE: u64 = 1 << 30;
const MAX_POINTS: u64 = 1 << 20;

/// Decoded pictures by their tokens, and the latest token.
#[derive(Debug, Default)]
pub(crate) struct Pictures {
    last: u64,
    held: HashMap<u64, Picture>,
}

/// What a shape is drawn with.
enum Ink {
    Solid(u32),
    /// A bitmap, whose pixels the matrix puts on the page.
    Image(Sampler, Matrix),
}

/// Whether a PixelOffsetMode puts a pixel's centre half a pixel from its edge
/// (Learn): HighQuality and Half.
fn half_offset(t: &GpTarget) -> bool {
    matches!(t.pixel_offset, 2 | 4)
}

/// A string laid out in its font.
struct Laid {
    /// As it is drawn, and which of it has the hotkey's line under it.
    units: Vec<u16>,
    under: Option<usize>,
    extents: Vec<i32>,
    font: text::Font,
    block: Block,
}

/// A float carried in a bridge slot's low 32 bits.
fn f(v: u64) -> f64 {
    f64::from(f32::from_bits(v as u32))
}

/// A graphics' world-to-device-before-the-DC mapping (D746): its world
/// transform, then the page unit's scale.
fn world_page(t: &GpTarget) -> Matrix {
    let w = Matrix::from_floats([t.m11, t.m12, t.m21, t.m22, t.dx, t.dy]);
    let (s, by) = (f64::from(t.scale), if half_offset(t) { -0.5 } else { 0.0 });
    w.then(&Matrix { m11: s, m22: s, dx: by, dy: by, ..Matrix::IDENTITY })
}

/// A pen's width slot and its `world` flag (D746).
fn pen_width(v: u64, world: u64) -> Width {
    if world == 1 { Width::World(f(v)) } else { Width::Device(f(v)) }
}

/// The union of `clip` within `bounds`: where a drawing may land.
fn limit_of(clip: &[Rect], bounds: Rect) -> Rect {
    clip.iter().fold(Rect::default(), |a, c| a.union(c)).intersect(&bounds)
}

/// A bitmap target's memory: (address of the first row in memory, bytes,
/// layout, format, alpha rule).
fn bitmap_of(t: &GpTarget) -> std::result::Result<(u64, u64, Layout, Pixel, Alpha), u32> {
    let bpp = gdiplus::format::bytes(t.format).ok_or(INVALID_PARAMETER)?;
    let (w, h) = (t.width, t.height);
    let stride = t.stride.unsigned_abs();
    if w == 0 || h == 0 || t.bits == 0 || stride < u64::from(w) * u64::from(bpp) || stride > u64::from(u32::MAX) {
        return Err(INVALID_PARAMETER);
    }
    let len = stride.checked_mul(u64::from(h)).ok_or(INVALID_PARAMETER)?;
    let first = if t.stride < 0 { t.bits.wrapping_sub(stride * u64::from(h - 1)) } else { t.bits };
    let layout = Layout { width: w, height: h, stride: stride as u32, top_down: t.stride > 0 };
    let (pixel, alpha) = match t.format {
        gdiplus::format::ARGB32 => (Pixel::Rgb32, Alpha::Straight),
        gdiplus::format::PARGB32 => (Pixel::Rgb32, Alpha::Premultiplied),
        gdiplus::format::RGB24 => (Pixel::Rgb24, Alpha::ColourOnly),
        _ => (Pixel::Rgb32, Alpha::ColourOnly),
    };
    Ok((first, len, layout, pixel, alpha))
}

impl<H: Host> Runtime<H> {
    pub(crate) fn gdiplus_op(&self, a: [u64; 12]) -> R {
        match a[0] {
            sel::GP_FILL | sel::GP_ELLIPSE => {
                let t = self.gp_target(a[1])?;
                let wp = world_page(&t);
                let r = (f(a[3]), f(a[4]), f(a[5]), f(a[6]));
                if !(r.2 > 0.0 && r.3 > 0.0) {
                    return Ok(1);
                }
                let aa = gdiplus::anti_aliased(t.smoothing);
                let ellipse = a[0] == sel::GP_ELLIPSE;
                self.gp_paint(&t, &mut self.gp_ink(&t, a[2], &a)?, &mut |m, limit| {
                    let m = wp.then(m);
                    if ellipse { cov::ellipse(r, &m, aa, limit) } else { cov::fill_rect(r, &m, aa, limit) }
                })
            }
            sel::GP_LINE => {
                let t = self.gp_target(a[1])?;
                let wp = world_page(&t);
                let width = pen_width(a[3], a[8]);
                let (p1, p2) = ((f(a[4]), f(a[5])), (f(a[6]), f(a[7])));
                let aa = gdiplus::anti_aliased(t.smoothing);
                self.gp_paint(&t, &mut Ink::Solid(a[2] as u32), &mut |m, limit| {
                    cov::stroke(p1, p2, width, &wp.then(m), aa, limit)
                })
            }
            sel::GP_FRAME => {
                let t = self.gp_target(a[1])?;
                let wp = world_page(&t);
                let width = pen_width(a[3], a[8]);
                let r = (f(a[4]), f(a[5]), f(a[6]), f(a[7]));
                let aa = gdiplus::anti_aliased(t.smoothing);
                self.gp_paint(&t, &mut Ink::Solid(a[2] as u32), &mut |m, limit| {
                    cov::frame(r, width, &wp.then(m), aa, limit)
                })
            }
            sel::GP_POLYGON => {
                let t = self.gp_target(a[1])?;
                if a[4] > MAX_POINTS {
                    return Err(INVALID_PARAMETER);
                }
                let points = self.floats(a[3], 2 * a[4] as usize)?;
                let (wp, aa) = (world_page(&t), gdiplus::anti_aliased(t.smoothing));
                self.gp_paint(&t, &mut self.gp_ink(&t, a[2], &a)?, &mut |m, limit| {
                    let m = wp.then(m);
                    let points: Vec<_> = points.as_chunks::<2>().0.iter().map(|p| m.apply(p[0], p[1])).collect();
                    cov::polygon_by(&points, a[5] == 1, aa, limit)
                })
            }
            sel::GP_STRING => self.gp_string(&a),
            sel::GP_MEASURE => self.gp_measure(a[1], a[2], a[3]),
            sel::GP_FAMILY => self.gp_family(a),
            sel::GP_ADD_FONT => self.gp_add_font(a),
            sel::GP_DECODE => self.gp_decode(a),
            sel::GP_TAKE => self.gp_take(a),
            sel::GP_CONVERT => self.gp_convert(a[1], a[2]),
            sel::GP_IMAGE => self.gp_image(a),
            sel::GP_PNG => self.gp_png(a),
            _ => Err(INVALID_PARAMETER),
        }
    }

    fn gp_target(&self, at: u64) -> std::result::Result<GpTarget, u32> {
        let t: GpTarget = self.mem.read_pod(GuestPtr::new(at)).map_err(|_| BAD_POINTER)?;
        let world = [t.m11, t.m12, t.m21, t.m22, t.dx, t.dy];
        if !(t.scale.is_finite() && t.scale > 0.0) || world.iter().any(|v| !v.is_finite()) {
            return Err(INVALID_PARAMETER);
        }
        Ok(t)
    }

    /// `count` finite floats at `at`.
    fn floats(&self, at: u64, count: usize) -> std::result::Result<Vec<f64>, u32> {
        let b = self.mem.read_vec(at, 4 * count).map_err(|_| BAD_POINTER)?;
        let v: Vec<f64> = b.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c).into()).collect();
        if v.iter().all(|v| v.is_finite()) { Ok(v) } else { Err(INVALID_PARAMETER) }
    }

    /// Paint `ink` on `t` through the coverage `cover` makes from the
    /// page-to-surface mapping (the DC's own, or none for a bitmap) and the
    /// area it may land in.
    fn gp_paint(&self, t: &GpTarget, ink: &mut Ink, cover: &mut dyn FnMut(&Matrix, Rect) -> Cov) -> R {
        let mode = Mode::from_raw(t.compositing);
        // The graphics' clip, in device pixels before the DC's mapping.
        let own = match t.clip {
            0 => None,
            h => Some(lock(&self.gdi).region(h).ok_or(INVALID_PARAMETER)?.clone()),
        };
        let within = |m: &Matrix, clip: &[Rect]| -> Vec<Rect> {
            let Some(own) = &own else { return clip.to_vec() };
            let c = |v: f64| gdi::xform::round(v);
            let to = |r: &Rect| {
                let (a, b) = (m.apply(r.left.into(), r.top.into()), m.apply(r.right.into(), r.bottom.into()));
                Rect::new(c(a.0.min(b.0)), c(a.1.min(b.1)), c(a.0.max(b.0)), c(a.1.max(b.1)))
            };
            let each = |r: &Rect| clip.iter().map(|k| k.intersect(r)).filter(|r| !r.is_empty()).collect::<Vec<_>>();
            own.rects().iter().flat_map(|r| each(&to(r))).collect()
        };
        let mut draw = |surf: &mut Surface, alpha, clip: &[Rect], m: &Matrix| {
            let clip = within(m, clip);
            let c = cover(m, limit_of(&clip, surf.layout.bounds()));
            if c.is_empty() {
                return Ok(Rect::default());
            }
            match &mut *ink {
                Ink::Solid(argb) => compose(surf, alpha, &c, &clip, *argb, mode),
                Ink::Image(sampler, to_page) => {
                    let Some(back) = to_page.then(m).invert() else { return Ok(Rect::default()) };
                    let by = if half_offset(t) { -0.5 } else { 0.0 };
                    sampler.back = back.then(&Matrix { dx: by, dy: by, ..Matrix::IDENTITY });
                    compose_by(surf, alpha, &c, &clip, &|x, y| sampler.colour(x, y), mode)
                }
            }
        };
        let mem = &*self.mem;
        if t.hdc != 0 {
            let f = self.rt_frames();
            let mut g = lock(&self.gdi);
            let map = g.dc(t.hdc).ok_or(INVALID_HANDLE)?.map.matrix();
            return g
                .on_surface(t.hdc, mem, &f, &mut |surf, clip, (ox, oy)| {
                    let m = map.then(&Matrix { dx: f64::from(ox), dy: f64::from(oy), ..Matrix::IDENTITY });
                    draw(surf, Alpha::ColourOnly, clip, &m)
                })
                .map(|()| 1);
        }
        let (first, len, layout, pixel, alpha) = bitmap_of(t)?;
        let mut bits = GuestBits { mem, base: first, len };
        let mut surf = Surface { layout, pixel: &pixel, bits: &mut bits };
        let all = [layout.bounds()];
        draw(&mut surf, alpha, &all, &Matrix::IDENTITY).map(|_| 1).map_err(|_| INVALID_PARAMETER)
    }

    /// A string laid out for `t` (D744, D1623) in device pixels before the
    /// DC's mapping; `None` for one of no units.
    fn gp_layout(&self, t: &GpTarget, g: &GpString) -> std::result::Result<Option<Laid>, u32> {
        if g.length > MAX_UNITS {
            return Err(INVALID_PARAMETER);
        }
        let hotkey = match g.options >> 1 & 3 {
            1 => Hotkey::Show,
            2 => Hotkey::Hide,
            _ => Hotkey::None,
        };
        let (units, under) = layout::hotkeys(&self.read_units(g.text, g.length)?, hotkey);
        if units.is_empty() {
            return Ok(None);
        }
        let mut lf: LogFontW = self.mem.read_pod(GuestPtr::new(g.logfont)).map_err(|_| BAD_POINTER)?;
        // D746: a world transform that moves and scales evenly is honoured;
        // any other is a limit.
        let w = Matrix::from_floats([t.m11, t.m12, t.m21, t.m22, t.dx, t.dy]);
        if !(w.axis_aligned() && w.m11 == w.m22 && w.m11 > 0.0) {
            self.restriction(
                "gdiplus-transformed-text",
                "absent",
                "GdipDrawString through a world transform other than a move and an even scale answers NotImplemented (D746)",
            );
            return Err(NOT_IMPLEMENTED);
        }
        let k = w.m11;
        let ps = f64::from(t.scale);
        let s = ps * k;
        // A font in device pixels does not grow with the page's units.
        let grow = if g.options & 8 != 0 { k } else { s };
        if grow != 1.0 {
            lf.height = gdi::xform::round(f64::from(lf.height) * grow);
            lf.width = gdi::xform::round(f64::from(lf.width) * grow);
        }
        let font = self.realize(&lf)?;
        // A line break is as wide as nothing that is drawn; it is measured as
        // a space, so that the text stays one run.
        let measured: Vec<u16> =
            units.iter().map(|&u| if matches!(u, 0x0A | 0x0D | 0x2028 | 0x2029) { 0x20 } else { u }).collect();
        let (lay, ell) = {
            let mut e = lock(&self.fonts);
            (e.layout(&font, &measured), e.layout(&font, &[layout::ELLIPSIS]).width)
        };
        let tight = g.options & 1 != 0;
        let m = Measures {
            extents: &lay.extents,
            width: lay.width,
            ellipsis: ell,
            em: if tight { 0.0 } else { f64::from(font.size) },
            line: f64::from(font.metrics.height + font.metrics.external_leading),
        };
        let rect = (
            (f64::from(g.x) * k + w.dx) * ps,
            (f64::from(g.y) * k + w.dy) * ps,
            f64::from(g.width) * s,
            f64::from(g.height) * s,
        );
        let fmt = Format { flags: g.flags, align: g.align, line_align: g.line_align, trimming: g.trimming };
        match layout::block(&units, &m, rect, fmt) {
            Ok(block) => Ok(Some(Laid { units, under, extents: lay.extents, font, block })),
            Err(Refused::MultiLine | Refused::Direction) => {
                self.restriction(
                    "gdiplus-text-direction",
                    "absent",
                    "GdipDrawString of right-to-left or vertical text answers NotImplemented (D744)",
                );
                Err(NOT_IMPLEMENTED)
            }
        }
    }

    /// GdipDrawString (D744): each line laid out and drawn.
    fn gp_string(&self, a: &[u64; 12]) -> R {
        let t = self.gp_target(a[1])?;
        let g: GpString = self.mem.read_pod(GuestPtr::new(a[2])).map_err(|_| BAD_POINTER)?;
        let Some(laid) = self.gp_layout(&t, &g)? else { return Ok(1) };
        let aa = gdiplus::text_anti_aliased(t.text_hint);
        let mut ink = self.gp_ink(&t, g.argb.into(), a)?;
        for row in &laid.block.rows {
            let line = row.line;
            let end = row.start + line.keep;
            let mut shown = laid.units[row.start..end].to_vec();
            if line.ellipsis {
                shown.push(layout::ELLIPSIS);
            }
            if shown.is_empty() {
                continue;
            }
            let (_, mut mask) = lock(&self.fonts).render(&laid.font, &shown);
            if let Some(i) = laid.under.filter(|i| (row.start..end).contains(i)) {
                let from = |i: usize| i.checked_sub(1).map_or(0, |i| laid.extents[i]);
                let left = from(i) - from(row.start);
                let width = (laid.extents[i] - from(i)).max(0);
                let thick = gdi::xform::round(f64::from(laid.font.size) / 14.0).max(1);
                let alpha = vec![255; (width * thick) as usize];
                mask.merge(&text::Mask { left, top: laid.font.metrics.ascent + 1, width, height: thick, alpha }, 0, 0);
            }
            self.gp_paint(&t, &mut ink, &mut |mm, limit| {
                let (ox, oy) = mm.apply(line.x, line.y);
                let (ix, iy) = (gdi::xform::round(ox), gdi::xform::round(oy));
                let mut c = Cov::from_alpha(mask.left + ix, mask.top + iy, mask.width, mask.height, mask.alpha.clone());
                let mut keep = limit;
                if let Some((l, tp, r, b)) = line.clip {
                    let (l, tp) = mm.apply(l, tp);
                    let (r, b) = mm.apply(r, b);
                    let c = |v: f64| v.ceil().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
                    keep = keep.intersect(&Rect::new(c(l.min(r)), c(tp.min(b)), c(l.max(r)), c(tp.max(b))));
                }
                c.clip_to(keep);
                if !aa {
                    c.threshold();
                }
                c
            })?;
        }
        Ok(1)
    }

    /// GdipMeasureString (D1623).
    fn gp_measure(&self, target: u64, string: u64, out: u64) -> R {
        let t = self.gp_target(target)?;
        let g: GpString = self.mem.read_pod(GuestPtr::new(string)).map_err(|_| BAD_POINTER)?;
        let mut m = GpMeasure { x: g.x, y: g.y, ..GpMeasure::default() };
        if let Some(laid) = self.gp_layout(&t, &g)? {
            let (ps, k) = (f64::from(t.scale), f64::from(t.m11));
            let (x, y, w, h) = laid.block.bounds;
            m = GpMeasure {
                x: ((x / ps - f64::from(t.dx)) / k) as f32,
                y: ((y / ps - f64::from(t.dy)) / k) as f32,
                width: (w / ps / k) as f32,
                height: (h / ps / k) as f32,
                units: laid.block.units as u32,
                lines: laid.block.rows.len() as u32,
            };
        }
        self.mem.write_pod(GuestPtr::new(out), &m).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    /// A font family by its name (D1623).
    fn gp_family(&self, a: [u64; 12]) -> R {
        let name = String::from_utf16_lossy(&self.read_units(a[1], a[2])?);
        let Some((family, m)) = lock(&self.fonts).family(&name) else { return Ok(0) };
        let mut f = GpFamily {
            em: text::FAMILY_EM as u32,
            ascent: m.ascent.max(0) as u32,
            descent: m.descent.max(0) as u32,
            spacing: (m.height + m.external_leading).max(0) as u32,
            ..GpFamily::default()
        };
        f.name.iter_mut().zip(family.encode_utf16().take(31)).for_each(|(to, u)| *to = u);
        self.mem.write_pod(GuestPtr::new(a[3]), &f).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    /// A private font file (D1623).
    fn gp_add_font(&self, a: [u64; 12]) -> R {
        if a[2] > crate::text::MAX_FONT_FILE {
            return Err(INVALID_PARAMETER);
        }
        let data = self.mem.read_vec(a[1], a[2] as usize).map_err(|_| BAD_POINTER)?;
        let names = lock(&self.fonts).add_private(data);
        for (i, name) in names.iter().take(a[4] as usize).enumerate() {
            let mut units = [0u16; 32];
            units.iter_mut().zip(name.encode_utf16().take(31)).for_each(|(to, u)| *to = u);
            let b: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
            self.mem.write(a[3] + 64 * i as u64, &b).map_err(|_| BAD_POINTER)?;
        }
        Ok(names.len() as u64)
    }

    /// A picture file decoded and held (D1623).
    fn gp_decode(&self, a: [u64; 12]) -> R {
        if a[2] > MAX_FILE {
            return Err(INVALID_PARAMETER);
        }
        let file = self.mem.read_vec(a[1], a[2] as usize).map_err(|_| BAD_POINTER)?;
        let p = picture::decode(&file).ok_or(INVALID_PARAMETER)?;
        let mut all = lock(&self.pictures);
        all.last += 1;
        let info = GpPicture {
            token: all.last,
            width: p.width,
            height: p.height,
            format: p.format,
            kind: p.kind,
            dpi_x: p.dpi.0,
            dpi_y: p.dpi.1,
            colours: p.palette.len() as u32,
            _pad0: 0,
        };
        self.mem.write_pod(GuestPtr::new(a[3]), &info).map_err(|_| BAD_POINTER)?;
        all.held.insert(info.token, p);
        Ok(1)
    }

    /// The pixels of a held picture, which is held no longer (D1623).
    fn gp_take(&self, a: [u64; 12]) -> R {
        let p = lock(&self.pictures).held.remove(&a[1]).ok_or(INVALID_PARAMETER)?;
        if a[2] == 0 {
            return Ok(1);
        }
        for (y, row) in p.rows.chunks_exact(p.stride()).enumerate() {
            let at = a[2].wrapping_add_signed(y as i64 * a[3] as i64);
            self.mem.write(at, row).map_err(|_| BAD_POINTER)?;
        }
        if a[4] != 0 {
            let b: Vec<u8> = p.palette.iter().flat_map(|c| c.to_le_bytes()).collect();
            self.mem.write(a[4], &b).map_err(|_| BAD_POINTER)?;
        }
        Ok(1)
    }

    /// The program's pixels and their colours.
    fn gp_bits(&self, at: u64) -> std::result::Result<(GpBits, Vec<u32>), u32> {
        let b: GpBits = self.mem.read_pod(GuestPtr::new(at)).map_err(|_| BAD_POINTER)?;
        let size = u64::from(b.width) * u64::from(b.height);
        if pixels::bits(b.format).is_none() || size == 0 || size > MAX_PNG_PIXELS / 4 || b.colours > 256 {
            return Err(INVALID_PARAMETER);
        }
        let table = match b.colours {
            0 => Vec::new(),
            n => self.mem.read_vec(b.palette, 4 * n as usize).map_err(|_| BAD_POINTER)?,
        };
        Ok((b, table.as_chunks::<4>().0.iter().map(|&c| u32::from_le_bytes(c)).collect()))
    }

    /// The colours of the program's pixels, row by row.
    fn gp_colours(&self, from: &GpBits, table: &[u32]) -> std::result::Result<Vec<u32>, u32> {
        let mut colours = Vec::with_capacity(from.width as usize * from.height as usize);
        for y in 0..from.height {
            let (at, n) = Self::row_of(from, y);
            let row = self.mem.read_vec(at, n).map_err(|_| BAD_POINTER)?;
            colours.extend(pixels::read(from.format, &row, from.x, from.width, table));
        }
        Ok(colours)
    }

    /// What a brush paints with (D1623): `argb`, or the texture in the last
    /// three slots, whose pixels its matrix puts in the world, one in a unit.
    fn gp_ink(&self, t: &GpTarget, argb: u64, a: &[u64; 12]) -> std::result::Result<Ink, u32> {
        if a[9] == 0 {
            return Ok(Ink::Solid(argb as u32));
        }
        let (from, table) = self.gp_bits(a[9])?;
        let m = self.floats(a[10], 6)?;
        let place = Matrix { m11: m[0], m12: m[1], m21: m[2], m22: m[3], dx: m[4], dy: m[5] };
        let sampler = Sampler {
            width: from.width,
            height: from.height,
            pixels: self.gp_colours(&from, &table)?,
            back: Matrix::IDENTITY,
            mode: gdiplus::image::Mode::from_raw(t.interpolation),
            outside: Outside::from_raw(a[11] as u32).ok_or(INVALID_PARAMETER)?,
        };
        Ok(Ink::Image(sampler, place.then(&world_page(t))))
    }

    /// The bytes of row `y` that hold its pixels: where, and how many.
    fn row_of(b: &GpBits, y: u32) -> (u64, usize) {
        let (from, len) = pixels::span(b.format, b.x, b.width).unwrap_or_default();
        (b.bits.wrapping_add_signed(i64::from(y) * b.stride).wrapping_add(from), len as usize)
    }

    /// Pixels in one format into another (D1623).
    fn gp_convert(&self, from: u64, to: u64) -> R {
        let ((from, mut a), (to, mut b)) = (self.gp_bits(from)?, self.gp_bits(to)?);
        if (from.width, from.height) != (to.width, to.height) {
            return Err(INVALID_PARAMETER);
        }
        // Between two of the same format the pixels stay what they are, those
        // of an indexed one the same indices.
        let same = from.format == to.format;
        let whole = same && pixels::bits(from.format).is_some_and(|n| n >= 8);
        if same {
            (a, b) = ((0..256).collect(), (0..256).collect());
        }
        for y in 0..from.height {
            let ((at, n), (out, len)) = (Self::row_of(&from, y), Self::row_of(&to, y));
            let row = self.mem.read_vec(at, n).map_err(|_| BAD_POINTER)?;
            if whole {
                self.mem.write(out, &row).map_err(|_| BAD_POINTER)?;
                continue;
            }
            let mut old = self.mem.read_vec(out, len).map_err(|_| BAD_POINTER)?;
            let colours = pixels::read(from.format, &row, from.x, from.width, &a);
            pixels::write(to.format, &mut old, to.x, &colours, &b);
            self.mem.write(out, &old).map_err(|_| BAD_POINTER)?;
        }
        Ok(1)
    }

    /// GdipDrawImageRectRect (D1623): the part of the source that is in the
    /// bitmap, where it falls in the destination. A negative width or height
    /// mirrors.
    fn gp_image(&self, a: [u64; 12]) -> R {
        let t = self.gp_target(a[1])?;
        let (mut from, table) = self.gp_bits(a[2])?;
        let r = self.floats(a[3], 8)?;
        let ([sx, sy, sw, sh], [dx, dy, dw, dh]) = ([r[0], r[1], r[2], r[3]], [r[4], r[5], r[6], r[7]]);
        if sw <= 0.0 || sh <= 0.0 {
            return Err(INVALID_PARAMETER);
        }
        // The source's pixels that are there: the first, and past the last.
        let there = |s: f64, len: f64, all: u32| {
            let all = f64::from(all);
            (s.clamp(0.0, all), (s + len).clamp(0.0, all))
        };
        let ((x0, x1), (y0, y1)) = (there(sx, sw, from.width), there(sy, sh, from.height));
        if x0 >= x1 || y0 >= y1 || dw == 0.0 || dh == 0.0 {
            return Ok(1);
        }
        let (kx, ky) = (dw / sw, dh / sh);
        let (l, r) = (dx + (x0 - sx) * kx, dx + (x1 - sx) * kx);
        let (tp, b) = (dy + (y0 - sy) * ky, dy + (y1 - sy) * ky);
        let (px, py) = (x0.floor() as u32, y0.floor() as u32);
        let (qx, qy) = (x1.ceil() as u32, y1.ceil() as u32);
        from.bits = from.bits.wrapping_add_signed(i64::from(py) * from.stride);
        (from.x, from.width, from.height) = (from.x + px, qx - px, qy - py);
        let colours = self.gp_colours(&from, &table)?;
        // A mirrored bitmap's first pixel is before the edge that it starts
        // at, not after it.
        let turn = |k: f64, half: bool| if k < 0.0 && !half { 0.5 - 0.5 * k } else { 0.0 };
        let half = half_offset(&t);
        let place = Matrix {
            m11: kx,
            m22: ky,
            dx: dx + (f64::from(px) - sx) * kx - turn(kx, half),
            dy: dy + (f64::from(py) - sy) * ky - turn(ky, half),
            ..Matrix::IDENTITY
        };
        let sampler = Sampler {
            width: from.width,
            height: from.height,
            pixels: colours,
            back: Matrix::IDENTITY,
            mode: gdiplus::image::Mode::from_raw(t.interpolation),
            outside: Outside::Edge,
        };
        let wp = world_page(&t);
        let area = (l.min(r), tp.min(b), (r - l).abs(), (b - tp).abs());
        self.gp_paint(&t, &mut Ink::Image(sampler, place.then(&wp)), &mut |m, limit| {
            cov::fill_rect(area, &wp.then(m), false, limit)
        })
    }

    /// The PNG encoder (D744): `[bits*, stride, width, height, format,
    /// out*, capacity]`; the encoded size, the bytes written to `out` when
    /// they fit.
    fn gp_png(&self, a: [u64; 12]) -> R {
        let (bits, stride, w, h, fmt, out, cap) =
            (a[1], a[2] as i64, a[3] as u32, a[4] as u32, a[5] as u32, a[6], a[7]);
        let bpp = gdiplus::format::bytes(fmt).ok_or(INVALID_PARAMETER)?;
        let row = u64::from(w) * u64::from(bpp);
        if w == 0 || h == 0 || row * u64::from(h) > MAX_PNG_PIXELS || stride.unsigned_abs() < row {
            return Err(INVALID_PARAMETER);
        }
        let mut rows = Vec::with_capacity((row * u64::from(h)) as usize);
        for y in 0..i64::from(h) {
            let at = bits.wrapping_add_signed(y * stride);
            rows.extend(self.mem.read_vec(at, row as usize).map_err(|_| BAD_POINTER)?);
        }
        let png = gdiplus::png::encode(&rows, w, h, fmt).map_err(|_| INVALID_PARAMETER)?;
        let n = png.len() as u64;
        if out != 0 && cap >= n {
            self.mem.write(out, &png).map_err(|_| BAD_POINTER)?;
        }
        Ok(n)
    }
}
