//! Palettes, bitmap bits and dimensions, DIB pattern brushes and
//! parallelogram blits (P10, D1310).

use super::*;
use crate::format::{read_row, write_row};

/// A LOGBRUSH's BS_DIBPATTERN, what GetObject reports for a DIB pattern
/// brush, CreateDIBPatternBrushPt's too (Wine 11.23's answer).
pub const BS_DIBPATTERN: u32 = 5;
/// The most entries a palette has (LOGPALETTE's count is a WORD, and
/// ResizePalette's limit is 1024: Learn).
const MAX_RESIZE: u32 = 1024;
/// PC_RESERVED: AnimatePalette changes only such entries (Learn).
const PC_RESERVED: u8 = 1;
/// The largest pattern or parallelogram, in pixels.
const MAX_PIXELS: u64 = 1 << 24;

impl Gdi {
    fn palette_mut(&mut self, h: Handle) -> Result<&mut Vec<[u8; 4]>, Failed> {
        let i = self.index(h).filter(|&i| !self.slots[i].stock).ok_or(err::INVALID_HANDLE)?;
        match self.slots[i].obj.as_mut() {
            Some(Object::Palette(p)) => Ok(p),
            _ => Err(err::INVALID_HANDLE),
        }
    }

    /// SetPaletteEntries, and with `animate` AnimatePalette, which changes
    /// only entries marked PC_RESERVED (Learn): how many entries of the
    /// palette `new` covers from `start` on. The default palette cannot be
    /// changed. Surfaces here have no palette of their own, so what was
    /// drawn keeps its colours.
    pub fn set_palette(&mut self, h: Handle, start: u32, new: &[[u8; 4]], animate: bool) -> Result<u32, Failed> {
        let p = self.palette_mut(h)?;
        let Some(to) = p.get_mut(start as usize..) else { return Ok(0) };
        let mut n = 0;
        for (d, s) in to.iter_mut().zip(new) {
            if !animate || d[3] & PC_RESERVED != 0 {
                *d = *s;
            }
            n += 1;
        }
        Ok(n)
    }

    /// ResizePalette: new entries are black with no flags (Learn); at most
    /// 1024. None at all fails without an error code (run 51923981536).
    pub fn resize_palette(&mut self, h: Handle, n: u32) -> Result<(), Failed> {
        let p = self.palette_mut(h)?;
        if n == 0 {
            return Err(0);
        }
        if n > MAX_RESIZE {
            return Err(err::INVALID_PARAMETER);
        }
        p.resize(n as usize, [0; 4]);
        Ok(())
    }

    /// GetNearestPaletteIndex: the entry with the least squared distance,
    /// the first of equals (the measure is inferred). A PALETTEINDEX is
    /// itself.
    pub fn nearest_index(&self, h: Handle, color: u32) -> Result<u32, Failed> {
        let Some(Object::Palette(p)) = self.obj(h) else { return Err(err::INVALID_HANDLE) };
        let want = color.to_le_bytes();
        let far = |e: &[u8; 4]| -> i32 { (0..3).map(|k| (i32::from(e[k]) - i32::from(want[k])).pow(2)).sum() };
        if want[3] == 1 {
            let i = color & 0xFFFF;
            return if (i as usize) < p.len() { Ok(i) } else { Err(err::INVALID_PARAMETER) };
        }
        p.iter().enumerate().min_by_key(|(_, e)| far(e)).map(|(i, _)| i as u32).ok_or(0)
    }

    /// SetBitmapBits: `bits` as GetBitmapBits gives them, the rows from the
    /// top, each a multiple of two bytes, as many as there are; how many
    /// bytes were used.
    pub fn put_bitmap_bits(&mut self, mem: &dyn GuestMemory, hbm: Handle, bits: &[u8]) -> Result<u32, Failed> {
        let b = self.bitmap_mut(hbm).ok_or(err::INVALID_HANDLE)?;
        let (w, h, bpp) = (b.layout.width, b.layout.height, b.pixel.bpp());
        let stride = ddb_stride(w, bpp).ok_or(err::INVALID_PARAMETER)?;
        let from = Layout { width: w, height: h, stride, top_down: true };
        let bits = bits.to_vec();
        let used = bits.len().min(from.size() as usize);
        let full = used / stride as usize;
        // A last part of a row changes only its pixels.
        let part = ((used % stride as usize) * 8 / bpp as usize).min(w as usize) as u32;
        for y in 0..h.min(full as u32 + 1) {
            let n = if (y as usize) < full { w } else { part };
            if n == 0 {
                break;
            }
            let row = read_row(&bits, &from, bpp, y, 0, n).map_err(|_| err::INVALID_PARAMETER)?;
            match &mut b.store {
                Store::Owned(v) => write_row(v, &b.layout, bpp, y, 0, &row),
                Store::Guest { base, len } => {
                    write_row(&mut GuestBits { mem, base: *base, len: *len }, &b.layout, bpp, y, 0, &row)
                }
            }
            .map_err(|_| err::INVALID_PARAMETER)?;
        }
        Ok(used as u32)
    }

    /// GetBitmapDimensionEx and SetBitmapDimensionEx: the size a program
    /// keeps with a bitmap, in 0.1 mm; the one before. A DIB section's
    /// cannot be set (Learn).
    pub fn bitmap_dimension(&mut self, hbm: Handle, set: Option<(i32, i32)>) -> Result<(i32, i32), Failed> {
        let b = self.bitmap_mut(hbm).ok_or(err::INVALID_HANDLE)?;
        let old = b.dimension;
        if let Some(d) = set {
            if b.section.is_some() {
                return Err(err::INVALID_PARAMETER);
            }
            b.dimension = d;
        }
        Ok(old)
    }

    /// CreateDIBPatternBrushPt: a brush of a DIB's pixels, copied. With
    /// DIB_PAL_COLORS it keeps the colour table's indices, which go through
    /// the palette of the DC when the brush is drawn (Learn).
    pub fn create_dib_brush(
        &mut self,
        mem: &dyn GuestMemory,
        info: u64,
        bits: Option<u64>,
        usage: u32,
    ) -> Result<Handle, Failed> {
        let at = info;
        let info = Info::read(mem, at).map_err(|_| err::INVALID_PARAMETER)?;
        let indices = usage == dib::DIB_PAL_COLORS && info.bpp <= 8;
        // Through a palette whose entries are their own indices, a pixel's
        // value is its WORD of the table.
        let own: Vec<u32> = if indices { (0..=u32::from(u16::MAX)).collect() } else { Vec::new() };
        let (layout, pixel) = dib::transfer(&info, usage, &own).ok_or(err::INVALID_PARAMETER)?;
        let (w, h) = (layout.width, layout.height);
        if u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        // A packed DIB's bits follow its colour table.
        let bits = bits.unwrap_or_else(|| {
            let masks = if info.compression == dib::BI_BITFIELDS && info.size < 52 { 12 } else { 0 };
            let entries = if info.bpp <= 8 { info.colors() } else { info.clr_used };
            let entry = if usage == dib::DIB_PAL_COLORS { 2 } else { 4 };
            at + u64::from(info.size) + masks + u64::from(entries) * entry
        });
        let g = GuestBits { mem, base: bits, len: layout.size() };
        let mut cells = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let row = read_row(&g, &layout, pixel.bpp(), y, 0, w).map_err(|_| err::NOACCESS)?;
            cells.extend(row.into_iter().map(|v| pixel.decode(v)));
        }
        let pattern = Arc::new(PatternBits { width: w, height: h, cells, mono: false, indices });
        self.add(Object::Brush(BrushObj {
            style: BS_DIBPATTERN,
            color: 0,
            hatch: 0,
            pattern: Some(pattern),
            dc_brush: false,
        }))
    }

    /// PlgBlt (Learn): the source rectangle onto the parallelogram whose
    /// upper left, upper right and lower left corners are given (logical
    /// units), only where a mask is 1; a mask smaller than the source is
    /// repeated (Learn: "the function replicates the mask pattern"), from
    /// its position on in both directions (inferred). The mapping takes the
    /// nearest pixel (as COLORONCOLOR). A source DC that rotates or shears
    /// fails.
    #[allow(clippy::too_many_arguments)]
    pub fn plg_blt(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dst: Handle,
        corners: [(i32, i32); 3],
        src: Handle,
        (sx, sy, sw, sh): (i32, i32, i32, i32),
        mask: Handle,
        (mx, my): (i32, i32),
    ) -> Result<(), Failed> {
        let dd = self.live_dc(dst).ok_or(err::INVALID_HANDLE)?.clone();
        let sd = self.live_dc(src).ok_or(err::INVALID_HANDLE)?.clone();
        if !sd.map.axis_aligned() {
            return Err(err::INVALID_PARAMETER);
        }
        let from = Self::device_rect(&sd, Rect::new(sx, sy, sx.saturating_add(sw), sy.saturating_add(sh)));
        let (w, h) = (from.width(), from.height());
        if from.is_empty() {
            return Ok(());
        }
        if u64::from(w as u32) * u64::from(h as u32) > MAX_PIXELS {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        let on = match mask {
            0 => None,
            _ => {
                let m = self.bitmap(mask).filter(|m| m.pixel == Pixel::Mono).ok_or(err::INVALID_HANDLE)?;
                // One that does not cover the source is refused, not
                // repeated (run 51923981536; Learn says it is an error).
                let want = Rect::sized(w, h).offset(mx, my);
                if mx < 0 || my < 0 || want.intersect(&m.layout.bounds()) != want {
                    return Err(err::INVALID_PARAMETER);
                }
                let mut on: Vec<bool> = Vec::with_capacity(w as usize * h as usize);
                for y in want.top..want.bottom {
                    let row = self.bitmap_row(mem, m, y as u32, want.left as u32, want.right as u32)?;
                    on.extend(row.iter().map(|v| v & 1 != 0));
                }
                Some(on)
            }
        };
        let plan = Plan::copy(0, 0, w, h, from.left, from.top);
        let g = self
            .gather_dc(src, mem, frames, &plan, &Pixel::Rgb32, Rect::sized(w, h))
            .map_err(|_| err::INVALID_PARAMETER)?;
        // Device to source: the inverse of the corners' transform.
        let c = corners.map(|(x, y)| dd.map.to_device_f(f64::from(x), f64::from(y)));
        let (fw, fh) = (f64::from(w), f64::from(h));
        let m = xform::Matrix {
            m11: (c[1].0 - c[0].0) / fw,
            m12: (c[1].1 - c[0].1) / fw,
            m21: (c[2].0 - c[0].0) / fh,
            m22: (c[2].1 - c[0].1) / fh,
            dx: c[0].0,
            dy: c[0].1,
        };
        let inv = m.invert().ok_or(err::INVALID_PARAMETER)?;
        // A plain stretch takes the source pixel under a pixel's centre, one
        // that turns, mirrors or skews the one under its corner, and there
        // the far edges are drawn too (run 51923981536).
        let plain = m.axis_aligned() && m.m11 > 0.0 && m.m22 > 0.0;
        let (centre, far) = if plain { (0.5, 0) } else { (0.0, 1) };
        let last = m.apply(fw, fh);
        let of = |f: fn(f64, f64) -> f64, v: [f64; 4]| v.into_iter().reduce(f).unwrap_or(0.0);
        let xs = [c[0].0, c[1].0, c[2].0, last.0];
        let ys = [c[0].1, c[1].1, c[2].1, last.1];
        let area = Rect::new(
            xform::round(of(f64::min, xs).floor()),
            xform::round(of(f64::min, ys).floor()),
            xform::round(of(f64::max, xs).ceil()).saturating_add(far),
            xform::round(of(f64::max, ys).ceil()).saturating_add(far),
        )
        .intersect(&self.limit(&dd));
        if area.is_empty() {
            return Ok(());
        }
        if u64::from(area.width() as u32) * u64::from(area.height() as u32) > 4 * MAX_PIXELS {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        let n = area.width() as usize * area.height() as usize;
        let (mut vals, mut present) = (vec![0u32; n], vec![false; n]);
        for y in area.top..area.bottom {
            for x in area.left..area.right {
                let (u, v) = inv.apply(f64::from(x) + centre, f64::from(y) + centre);
                let (u, v) = ((u + 1e-6).floor(), (v + 1e-6).floor());
                if u < 0.0 || v < 0.0 || u >= fw || v >= fh {
                    continue;
                }
                let i = (v as i32 * w + u as i32) as usize;
                let k = ((y - area.top) * area.width() + (x - area.left)) as usize;
                if on.as_ref().is_none_or(|on| on[i]) && g.present.as_ref().is_none_or(|p| p[i]) {
                    (vals[k], present[k]) = (g.vals[i], true);
                }
            }
        }
        self.on_surface(dst, mem, frames, &mut |s, clip, (ox, oy)| {
            let moved = Gathered { area: area.offset(ox, oy), vals: vals.clone(), present: Some(present.clone()) };
            blit::put_argb(s, moved.area, clip, &moved, true)
        })
    }
}
