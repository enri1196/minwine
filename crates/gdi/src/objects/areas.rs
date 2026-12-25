//! Region painting, flood fills, masked blits, and what the getters of a
//! DC, a region, a palette and a bitmap answer (D1139).

use super::*;
use crate::raster::{self, Rows};

/// `region_paint`'s operations.
pub mod paint {
    /// FillRgn: the region with a brush.
    pub const FILL: u32 = 0;
    /// FrameRgn: the region's border, `w` by `h` wide, with a brush.
    pub const FRAME: u32 = 1;
    /// PaintRgn: the region with the DC's brush and ROP2.
    pub const PAINT: u32 = 2;
    /// InvertRgn.
    pub const INVERT: u32 = 3;
}

/// The most pixels a MaskBlt with a mask draws at once.
const MAX_MASKED: usize = 1 << 32;

/// ExtFloodFill's FLOODFILLSURFACE; FLOODFILLBORDER is 0.
const FLOOD_SURFACE: u32 = 1;

/// The points of `reg` within `area` closer than `w` and `h` pixels to its
/// outside: the part of it that its complement, grown by that much, covers.
pub(super) fn border(reg: &Region, w: i32, h: i32, area: &Rect) -> Result<Region, TooLarge> {
    let b = reg.bounds();
    let grow = |r: &Rect, w: i32, h: i32| {
        Rect::new(
            r.left.saturating_sub(w),
            r.top.saturating_sub(h),
            r.right.saturating_add(w),
            r.bottom.saturating_add(h),
        )
    };
    // One pixel of outside on each side is enough to grow from.
    let around = grow(&b, 1, 1).intersect(&grow(area, w, h));
    let outside = Region::from_rect(around).subtract_on(reg, &around)?;
    let near = Region::union_of_on(outside.rects(), &|r| Region::from_rect(grow(r, w, h).intersect(area)), area)?;
    reg.intersect_on(&near, area)
}

impl Gdi {
    /// A device region made of a logical one, for drawing within `limit`:
    /// each rectangle's corners mapped.
    fn region_to_device(&self, dc: &Dc, reg: &Region, limit: &Rect) -> Result<Region, TooLarge> {
        match dc.map.translation() {
            Some((tx, ty)) => Ok(reg.offset(tx, ty)),
            None => Region::union_of_on(reg.rects(), &|&r| self.device_area(dc, r).intersect_rect(*limit), limit),
        }
    }

    /// A rectangle that holds every logical point which `dc` maps into `r`.
    fn logical_bounds(dc: &Dc, r: Rect) -> Rect {
        if let Some((tx, ty)) = dc.map.translation() {
            return r.offset(tx.saturating_neg(), ty.saturating_neg());
        }
        let Some(inv) = dc.map.matrix().invert() else {
            return Rect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX);
        };
        // A device pixel more on each side for rounding, and a logical one.
        let (l, t, r, b) =
            (f64::from(r.left) - 1.0, f64::from(r.top) - 1.0, f64::from(r.right) + 1.0, f64::from(r.bottom) + 1.0);
        let at = [(l, t), (r, t), (l, b), (r, b)].map(|(x, y)| inv.apply(x, y));
        let of = |f: fn(f64, f64) -> f64, v: [f64; 4]| v.into_iter().reduce(f).unwrap_or(0.0);
        let (xs, ys) = (at.map(|p| p.0), at.map(|p| p.1));
        Rect::new(
            xform::round(of(f64::min, xs).floor() - 1.0),
            xform::round(of(f64::min, ys).floor() - 1.0),
            xform::round(of(f64::max, xs).ceil() + 1.0),
            xform::round(of(f64::max, ys).ceil() + 1.0),
        )
    }

    /// FillRgn, FrameRgn, PaintRgn and InvertRgn (Learn): `op` of
    /// [`paint`], the region in logical units.
    #[allow(clippy::too_many_arguments)]
    pub fn region_paint(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        op: u32,
        hrgn: Handle,
        brush: Handle,
        (w, h): (i32, i32),
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        let reg = self.region(hrgn).ok_or(err::INVALID_HANDLE)?.clone();
        let limit = self.limit_on(&dc, frames, self.dc_bounds(&dc));
        let (reg, value, rop3) = match op {
            paint::FILL => (reg, self.brush_of(brush).ok_or(err::INVALID_HANDLE)?, 0xF0),
            paint::FRAME => {
                if w == 0 || h == 0 {
                    return Err(0);
                }
                let b = self.brush_of(brush).ok_or(err::INVALID_HANDLE)?;
                let within = Self::logical_bounds(&dc, limit);
                (border(&reg, w.saturating_abs(), h.saturating_abs(), &within)?, b, 0xF0)
            }
            paint::PAINT => (reg, dc.brush_value.clone(), shapes::rop2_to_rop3(dc.rop2)),
            paint::INVERT => (reg, dc.brush_value.clone(), 0x55),
            _ => return Err(err::INVALID_PARAMETER),
        };
        let area = self.region_to_device(&dc, &reg, &limit)?;
        if area.is_empty() {
            return Ok(());
        }
        let b = if op == paint::INVERT { Brush::Solid(0) } else { self.realize_brush(&dc, &value) };
        self.draw_in(hdc, mem, frames, area.bounds(), rop3, Some(b), None, Some(&area))
    }

    /// ExtFloodFill (Learn): the DC's brush over the area around (`x`,
    /// `y`), 4-connected, up to the colour (FLOODFILLBORDER) or as far as
    /// the colour goes (FLOODFILLSURFACE). It fails when the point is
    /// clipped out, is the border's colour, or is not the surface's.
    #[allow(clippy::too_many_arguments)]
    pub fn flood_fill(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        (x, y): (i32, i32),
        color: u32,
        kind: u32,
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        let (px, py) = dc.map.to_device(x, y);
        let rgb = self.rgb_in(&dc, color);
        let mut rows = Rows::new();
        self.on_surface(hdc, mem, frames, &mut |s, clip, (ox, oy)| {
            let bounds = s.layout.bounds();
            let start = (px.saturating_add(ox), py.saturating_add(oy));
            if !clip.iter().any(|c| c.contains(start.0, start.1)) {
                return Ok(Rect::default());
            }
            let (w, h) = (bounds.width() as usize, bounds.height() as usize);
            let want = s.pixel.decode(s.pixel.encode(rgb));
            // Every pixel that may be filled and is not yet.
            let mut open = vec![false; w * h];
            for r in clip {
                for yy in r.top..r.bottom {
                    let raw = crate::format::read_row(
                        s.bits,
                        &s.layout,
                        s.pixel.bpp(),
                        yy as u32,
                        r.left as u32,
                        r.right as u32,
                    )?;
                    for (k, v) in raw.into_iter().enumerate() {
                        let same = s.pixel.decode(v) == want;
                        open[yy as usize * w + r.left as usize + k] = same == (kind == FLOOD_SURFACE);
                    }
                }
            }
            let mut stack = vec![(start.0 as usize, start.1 as usize)];
            while let Some((x, y)) = stack.pop() {
                let row = &mut open[y * w..(y + 1) * w];
                if !row[x] {
                    continue;
                }
                let l = row[..x].iter().rposition(|&o| !o).map_or(0, |k| k + 1);
                let r = row[x..].iter().position(|&o| !o).map_or(w, |k| x + k);
                row[l..r].fill(false);
                raster::add_span(&mut rows, y as i32 - oy, l as i32 - ox, r as i32 - ox);
                for ny in [y.checked_sub(1), Some(y + 1).filter(|&n| n < h)].into_iter().flatten() {
                    let next = &open[ny * w..(ny + 1) * w];
                    // The first open pixel of each run above or below.
                    stack.extend((l..r).filter(|&k| next[k] && (k == l || !next[k - 1])).map(|k| (k, ny)));
                }
            }
            Ok(Rect::default())
        })?;
        let area = raster::region(&rows);
        if area.is_empty() {
            return Err(0);
        }
        let b = self.realize_brush(&dc, &dc.brush_value);
        self.draw_in(hdc, mem, frames, area.bounds(), shapes::rop2_to_rop3(dc.rop2), Some(b), None, Some(&area))
    }

    /// MaskBlt (Learn): the foreground raster operation (`rop4`'s low
    /// three bytes) where the monochrome mask is 1, the background one (its
    /// high byte) where it is 0. Without a mask it is BitBlt. The mask must
    /// be monochrome and hold the whole rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn mask_blt(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dst: Handle,
        (x, y, w, h): (i32, i32, i32, i32),
        src: Handle,
        (sx, sy): (i32, i32),
        mask: Handle,
        (mx, my): (i32, i32),
        rop4: u32,
    ) -> Result<(), Failed> {
        let fore = rop4 & 0x00FF_FFFF;
        if mask == 0 {
            return self.stretch_blt(mem, frames, dst, (x, y, w, h), src, (sx, sy, w, h), fore, false);
        }
        let dc = self.live_dc(dst).ok_or(err::INVALID_HANDLE)?.clone();
        let m = self.bitmap(mask).filter(|m| m.pixel == Pixel::Mono).ok_or(err::INVALID_HANDLE)?;
        if w <= 0 || h <= 0 {
            return Err(err::INVALID_PARAMETER);
        }
        let used = Rect::sized(w, h).offset(mx, my);
        if m.layout.bounds().intersect(&used) != used {
            return Err(err::INVALID_PARAMETER);
        }
        let mut on: Vec<bool> = Vec::with_capacity(w as usize * h as usize);
        for j in 0..h {
            let raw = self.bitmap_row(mem, m, (my + j) as u32, mx as u32, (mx + w) as u32)?;
            on.extend(raw.into_iter().map(|v| v & 1 != 0));
        }
        // Each pixel takes one of the two operations by its own mask pixel,
        // so no region is made of the mask (D1310), and both take the source
        // as it was before the first drew.
        let (fore, back) = (rop::index(fore), rop::index((rop4 >> 24) << 16));
        let r = if rop::uses_source(fore) { fore } else { back };
        let plan = self.blt_plan(dst, (x, y, w, h), src, (sx, sy, w, h), r, false)?;
        let area = plan.dest.intersect(&self.limit_on(&dc, frames, plan.dest));
        if area.is_empty() {
            return Ok(());
        }
        let n = area.width() as usize * area.height() as usize;
        if n > MAX_MASKED {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        let on = Self::mask_on(&dc, area, Rect::sized(w, h).offset(x, y), &on);
        let source = std::cell::OnceCell::new();
        for (r, one) in [(fore, true), (back, false)] {
            if !on.contains(&Some(one)) {
                continue;
            }
            let f = |g: &Gdi, pixel: &Pixel, area: Rect| {
                let mut out = if rop::uses_source(r) {
                    if source.get().is_none() {
                        let _ = source.set(g.gather_dc(src, mem, frames, &plan, pixel, area)?);
                    }
                    source.get().expect("set").clone()
                } else {
                    Gathered { area, vals: vec![0; n], present: None }
                };
                let mut present = out.present.take().unwrap_or_else(|| vec![true; n]);
                present.iter_mut().zip(&on).for_each(|(p, &m)| *p &= m == Some(one));
                out.present = Some(present);
                Ok(DrawSource::Read(Gather::Vals(out)))
            };
            self.draw(dst, mem, frames, area, r, None, Some(&f))?;
        }
        Ok(())
    }

    /// For each pixel of `area` (device units) the mask pixel it shows, `on`
    /// being the mask over the logical rectangle `rect`; `None` outside it.
    pub(super) fn mask_on(dc: &Dc, area: Rect, rect: Rect, on: &[bool]) -> Vec<Option<bool>> {
        let (w, h) = (rect.width(), rect.height());
        let mut out = vec![None; area.width() as usize * area.height() as usize];
        let rows = out.chunks_mut(area.width() as usize);
        if dc.map.axis_aligned() {
            // The mask pixel each column and each row shows: the device
            // rectangles of the mask's pixels, one axis at a time.
            let axis = |n: i32, from: i32, to: i32, edge: &dyn Fn(i32) -> i32| {
                let mut v = vec![None; (to - from) as usize];
                for i in 0..n {
                    let (a, b) = (edge(i), edge(i + 1));
                    for p in a.min(b).max(from)..a.max(b).min(to) {
                        v[(p - from) as usize] = Some(i as usize);
                    }
                }
                v
            };
            let edge = |i: i32| dc.map.to_device(rect.left.saturating_add(i), rect.top.saturating_add(i));
            let cols = axis(w, area.left, area.right, &|i| edge(i).0);
            let lines = axis(h, area.top, area.bottom, &|i| edge(i).1);
            for (row, j) in rows.zip(lines) {
                let Some(j) = j else { continue };
                row.iter_mut().zip(&cols).for_each(|(o, i)| *o = i.map(|i| on[j * w as usize + i]));
            }
        } else if let Some(inv) = dc.map.matrix().invert() {
            // The mask pixel under the pixel's point, one on a left or top
            // edge being inside and one on a right or bottom edge outside
            // (as `raster` fills areas).
            const IN: f64 = 1e-6;
            for (row, y) in rows.zip(area.top..) {
                for (o, x) in row.iter_mut().zip(area.left..) {
                    let (u, v) = inv.apply(f64::from(x) + IN, f64::from(y) + IN);
                    let (u, v) = ((u - f64::from(rect.left)).floor(), (v - f64::from(rect.top)).floor());
                    if (0.0..f64::from(w)).contains(&u) && (0.0..f64::from(h)).contains(&v) {
                        *o = Some(on[v as usize * w as usize + u as usize]);
                    }
                }
            }
        }
        out
    }

    pub(super) fn bitmap_row(
        &self,
        mem: &dyn GuestMemory,
        b: &Bitmap,
        y: u32,
        x0: u32,
        x1: u32,
    ) -> Result<Vec<u32>, Failed> {
        match &b.store {
            Store::Owned(v) => crate::format::read_row(v, &b.layout, b.pixel.bpp(), y, x0, x1),
            Store::Guest { base, len } => {
                let g = GuestBits { mem, base: *base, len: *len };
                crate::format::read_row(&g, &b.layout, b.pixel.bpp(), y, x0, x1)
            }
        }
        .map_err(|_| err::INVALID_PARAMETER)
    }

    /// GetBitmapBits: the size of the bitmap's bits as a device-dependent
    /// bitmap has them (rows top to bottom, each a multiple of two bytes),
    /// and up to `count` bytes of them when asked for.
    pub fn bitmap_bits(
        &self,
        mem: &dyn GuestMemory,
        hbm: Handle,
        count: Option<u32>,
    ) -> Result<(u32, Vec<u8>), Failed> {
        let b = self.bitmap(hbm).ok_or(0u32)?;
        let (w, h, bpp) = (b.layout.width, b.layout.height, b.pixel.bpp());
        let stride = ddb_stride(w, bpp).ok_or(err::INVALID_PARAMETER)?;
        let size = stride.checked_mul(h).ok_or(err::INVALID_PARAMETER)?;
        let Some(count) = count else { return Ok((size, Vec::new())) };
        let count = count.min(size) as usize;
        let layout = Layout { width: w, height: h, stride, top_down: true };
        let rows = (count as u32).div_ceil(stride.max(1));
        let mut out = vec![0u8; (rows * stride) as usize];
        for y in 0..rows {
            let raw = self.bitmap_row(mem, b, y, 0, w)?;
            crate::format::write_row(&mut out, &layout, bpp, y, 0, &raw).map_err(|_| err::INVALID_PARAMETER)?;
        }
        out.truncate(count);
        Ok((size, out))
    }

    /// GetPaletteEntries: how many entries the palette has, and those from
    /// `start` on, at most `count`.
    pub fn palette_entries(&self, hpal: Handle, start: u32, count: u32) -> Result<(u32, &[[u8; 4]]), Failed> {
        let Some(Object::Palette(p)) = self.obj(hpal) else { return Err(err::INVALID_HANDLE) };
        let from = (start as usize).min(p.len());
        let to = from.saturating_add(count as usize).min(p.len());
        Ok((p.len() as u32, &p[from..to]))
    }

    /// CreateHalftonePalette: the 20 static colours at the ends, as a
    /// display's own table has them, and between them the 6 by 6 by 6
    /// colour cube and 20 greys.
    pub fn create_halftone_palette(&mut self) -> Result<Handle, Failed> {
        let rgb = |c: u32| [(c >> 16) as u8, (c >> 8) as u8, c as u8, 0];
        let mut t: Vec<[u8; 4]> = DEFAULT_PALETTE[..10].iter().map(|&c| rgb(c)).collect();
        t.extend((1..=20u32).map(|k| (k * 255 / 21) as u8).map(|g| [g, g, g, 0]));
        t.extend((0..216u32).map(|k| [(k / 36 * 51) as u8, (k / 6 % 6 * 51) as u8, (k % 6 * 51) as u8, 0]));
        t.extend(DEFAULT_PALETTE[10..].iter().map(|&c| rgb(c)));
        self.create_palette(t)
    }

    /// One of the DC's points as [`Gdi::dc_point`] sets them, in logical
    /// units.
    pub fn get_dc_point(&self, hdc: Handle, which: u32) -> Result<(i32, i32), Failed> {
        use dc::point;
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        match which {
            point::VIEWPORT_ORG => Ok(dc.map.viewport_org),
            point::WINDOW_ORG => Ok(dc.map.window_org),
            point::BRUSH_ORG => Ok(dc.brush_org),
            point::MOVE_TO => Ok(dc.cur),
            _ => Err(err::INVALID_PARAMETER),
        }
    }

    /// The top-level window a DC draws in and the DC's origin there
    /// (GetDCOrgEx); window 0 for a memory or screen DC.
    pub fn dc_place(&self, hdc: Handle) -> Result<(u64, (i32, i32)), Failed> {
        Ok(match &self.dc(hdc).ok_or(err::INVALID_HANDLE)?.kind {
            DcKind::Window(w) => (if w.root != 0 { w.root } else { w.hwnd }, w.origin),
            _ => (0, (0, 0)),
        })
    }
}
