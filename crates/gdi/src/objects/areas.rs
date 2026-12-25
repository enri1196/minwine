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

/// ExtFloodFill's FLOODFILLSURFACE; FLOODFILLBORDER is 0.
const FLOOD_SURFACE: u32 = 1;

/// The points of `reg` closer than `w` and `h` pixels to its outside: the
/// part of it that its complement, grown by that much, covers.
fn border(reg: &Region, w: i32, h: i32) -> Result<Region, TooLarge> {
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
    let around = grow(&b, 1, 1);
    let outside = Region::from_rect(around).subtract(reg)?;
    let near = Region::union_of(outside.rects(), &|r| Region::from_rect(grow(r, w, h)))?;
    reg.intersect(&near)
}

impl Gdi {
    /// A device region made of a logical one: each rectangle's corners
    /// mapped.
    fn region_to_device(&self, dc: &Dc, reg: &Region) -> Result<Region, TooLarge> {
        match dc.map.translation() {
            Some((tx, ty)) => Ok(reg.offset(tx, ty)),
            None => Region::union_of(reg.rects(), &|&r| self.device_area(dc, r)),
        }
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
        let (reg, value, rop3) = match op {
            paint::FILL => (reg, self.brush_of(brush).ok_or(err::INVALID_HANDLE)?, 0xF0),
            paint::FRAME => {
                if w == 0 || h == 0 {
                    return Err(0);
                }
                let b = self.brush_of(brush).ok_or(err::INVALID_HANDLE)?;
                (border(&reg, w.saturating_abs(), h.saturating_abs())?, b, 0xF0)
            }
            paint::PAINT => (reg, dc.brush_value.clone(), shapes::rop2_to_rop3(dc.rop2)),
            paint::INVERT => (reg, dc.brush_value.clone(), 0x55),
            _ => return Err(err::INVALID_PARAMETER),
        };
        let area = self.region_to_device(&dc, &reg)?;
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
        let mut refused = None;
        self.on_surface(hdc, mem, frames, &mut |s, clip, (ox, oy)| {
            let bounds = s.layout.bounds();
            let clip = match Region::union_of(clip, &|&c| Region::from_rect(c)) {
                Ok(c) => c.intersect_rect(bounds),
                Err(e) => {
                    refused = Some(e);
                    return Ok(Rect::default());
                }
            };
            let start = (px.saturating_add(ox), py.saturating_add(oy));
            if !clip.contains(start.0, start.1) {
                return Ok(Rect::default());
            }
            let (w, h) = (bounds.width() as usize, bounds.height() as usize);
            let want = s.pixel.decode(s.pixel.encode(rgb));
            // Every pixel that may be filled and is not yet.
            let mut open = vec![false; w * h];
            for r in clip.rects() {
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
        if let Some(e) = refused {
            return Err(e.into());
        }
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
        let mut rows = Rows::new();
        for j in 0..h {
            let raw = self.bitmap_row(mem, m, (my + j) as u32, mx as u32, (mx + w) as u32)?;
            for (i, v) in raw.into_iter().enumerate() {
                if v & 1 != 0 {
                    let at = x.saturating_add(i as i32);
                    raster::add_span(&mut rows, y.saturating_add(j), at, at.saturating_add(1));
                }
            }
        }
        let ones = self.region_to_device(&dc, &raster::region(&rows))?;
        let zeros = self.device_area(&dc, Rect::sized(w, h).offset(x, y)).subtract(&ones)?;
        // The DC's clip narrowed to each part for its blit, both parts
        // before anything is drawn.
        let within = |part: Region| dc.clip.as_ref().map_or(Ok(part.clone()), |c| part.intersect(c));
        let (ones, zeros) = (within(ones)?, within(zeros)?);
        let mut done = Ok(());
        for (part, rop) in [(ones, fore), (zeros, (rop4 >> 24) << 16)] {
            if part.is_empty() || done.is_err() {
                continue;
            }
            self.dc_mut(dst).ok_or(err::INVALID_HANDLE)?.clip = Some(part);
            done = self.stretch_blt(mem, frames, dst, (x, y, w, h), src, (sx, sy, w, h), rop, false);
        }
        if let Some(d) = self.dc_mut(dst) {
            d.clip = dc.clip;
        }
        done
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
