//! Pens, hatch and pattern brushes, lines, filled shapes and alpha
//! blending (D438); transparent blits and gradient fills (D737). Every shape is rasterized in device coordinates
//! (`crate::raster`) into a region and painted through the DC's clip with
//! the DC's ROP2 as a ROP3 whose pattern is the pen or the brush.

use super::*;
use crate::raster::{self, Cap, Join, Rows};

/// PS_* line styles and the pen bits.
pub mod ps {
    pub const SOLID: u32 = 0;
    pub const NULL: u32 = 5;
    pub const INSIDEFRAME: u32 = 6;
    pub const USERSTYLE: u32 = 7;
    pub const ALTERNATE: u32 = 8;
    pub const STYLE_MASK: u32 = 0xF;
    pub const ENDCAP_SQUARE: u32 = 0x100;
    pub const ENDCAP_FLAT: u32 = 0x200;
    pub const ENDCAP_MASK: u32 = 0xF00;
    pub const JOIN_BEVEL: u32 = 0x1000;
    pub const JOIN_MITER: u32 = 0x2000;
    pub const JOIN_MASK: u32 = 0xF000;
    pub const GEOMETRIC: u32 = 0x10000;
    pub const TYPE_MASK: u32 = 0xF0000;
}

/// What closes an arc (D1139).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    /// Arc: nothing, and nothing is filled.
    Open,
    /// Chord: the line between its ends.
    Chord,
    /// Pie: the lines to the centre.
    Pie,
}

/// RoundRect, Ellipse, Rectangle, and the part of an ellipse from the ray
/// through one point counterclockwise to the ray through another (logical
/// units; the rays start at the centre).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rectangle,
    RoundRect(i32, i32),
    Ellipse,
    Arc(Close, (i32, i32), (i32, i32)),
}

/// R2_* (1 to 16) as the ROP3 that combines the pen (or brush) as the
/// pattern with the destination the same way.
pub fn rop2_to_rop3(r2: i32) -> u8 {
    let t = ((r2 - 1) & 0xF) as u8;
    let mut r = 0u8;
    for i in 0..8u8 {
        let (p, d) = ((i >> 2) & 1, i & 1);
        if t >> (p * 2 + d) & 1 != 0 {
            r |= 1 << i;
        }
    }
    r
}

/// How the selected pen draws on a DC.
pub(super) struct PenDraw {
    pub(super) null: bool,
    pub(super) rgb: u32,
    pub(super) width: f64,
    /// One-pixel lines (a cosmetic pen, or a pen one device pixel wide).
    pub(super) thin: bool,
    pub(super) dashes: Option<Vec<u32>>,
    pub(super) cap: Cap,
    pub(super) join: Join,
    inside: bool,
}

impl Gdi {
    pub(super) fn pen_draw(&self, dc: &Dc) -> PenDraw {
        let p = &dc.pen_value;
        let style = p.style & ps::STYLE_MASK;
        let rgb = self.rgb_in(dc, if p.dc_pen { dc.dc_pen_color } else { p.color });
        let geometric = if p.ext { p.style & ps::TYPE_MASK == ps::GEOMETRIC } else { p.width > 1 };
        // In sixteenths, as device coordinates are: a picture played a
        // thousandth larger than it was recorded has lines no wider (inferred).
        let scaled = (f64::from(p.width) * dc.map.scale() * 16.0).round() / 16.0;
        let width = if geometric { scaled.max(1.0) } else { 1.0 };
        let thin = width < 1.5;
        // Cosmetic dash lengths in pixels: what Wine 11.22 draws (gdi_draw).
        let dashes = match style {
            1 => Some(vec![18, 6]),
            2 => Some(vec![3, 3]),
            3 => Some(vec![9, 6, 3, 6]),
            4 => Some(vec![9, 3, 3, 3, 3, 3]),
            ps::USERSTYLE if !p.user.is_empty() => Some(p.user.iter().map(|&v| v.max(1)).collect()),
            ps::ALTERNATE => Some(vec![1, 1]),
            _ => None,
        }
        .filter(|_| thin);
        let cap = match p.style & ps::ENDCAP_MASK {
            ps::ENDCAP_SQUARE => Cap::Square,
            ps::ENDCAP_FLAT => Cap::Flat,
            _ => Cap::Round,
        };
        let join = match p.style & ps::JOIN_MASK {
            ps::JOIN_BEVEL => Join::Bevel,
            ps::JOIN_MITER => Join::Miter,
            _ => Join::Round,
        };
        // A geometric pen with a hollow brush draws nothing.
        let null = style == ps::NULL || (p.ext && p.brush_style == 1);
        PenDraw { null, rgb, width, thin, dashes, cap, join, inside: style == ps::INSIDEFRAME }
    }

    // ------------------------------------------------------------ creation

    /// CreatePen: a style past PS_INSIDEFRAME becomes PS_SOLID and a
    /// negative width its size (what Wine 11.22 answers, gdi_draw).
    pub fn create_pen(&mut self, style: u32, width: i32, color: u32) -> Result<Handle, Failed> {
        let s = style & ps::STYLE_MASK;
        let style = if s > ps::INSIDEFRAME || style > ps::STYLE_MASK { ps::SOLID } else { s };
        let p = PenObj {
            style,
            width: width.unsigned_abs(),
            color,
            ext: false,
            brush_style: 0,
            hatch: 0,
            user: Vec::new(),
            dc_pen: false,
        };
        self.add(Object::Pen(Box::new(p)))
    }

    /// ExtCreatePen (Learn): a cosmetic pen is one unit wide with a solid
    /// brush; PS_ALTERNATE is cosmetic only; style entries come with
    /// PS_USERSTYLE only (1 to 16 of them). Anything else is
    /// ERROR_INVALID_PARAMETER.
    pub fn ext_create_pen(
        &mut self,
        style: u32,
        width: u32,
        brush: (u32, u32, u64),
        user: Option<&[u32]>,
    ) -> Result<Handle, Failed> {
        let line = style & ps::STYLE_MASK;
        let geometric = match style & ps::TYPE_MASK {
            0 => false,
            ps::GEOMETRIC => true,
            _ => return Err(err::INVALID_PARAMETER),
        };
        let bad = line > ps::ALTERNATE
            || (!geometric && (width != 1 || brush.0 != 0))
            || (geometric && line == ps::ALTERNATE)
            || (line == ps::USERSTYLE) != user.is_some()
            || user.is_some_and(|u| u.is_empty() || u.len() > 16 || u.iter().all(|&v| v == 0))
            || style & !(ps::TYPE_MASK | ps::JOIN_MASK | ps::ENDCAP_MASK | ps::STYLE_MASK) != 0;
        if bad {
            return Err(err::INVALID_PARAMETER);
        }
        let p = PenObj {
            style,
            width,
            color: brush.1,
            ext: true,
            brush_style: brush.0,
            hatch: brush.2,
            user: user.map(<[u32]>::to_vec).unwrap_or_default(),
            dc_pen: false,
        };
        self.add(Object::Pen(Box::new(p)))
    }

    /// CreateHatchBrush: HS_HORIZONTAL (0) to HS_DIAGCROSS (5).
    pub fn create_hatch_brush(&mut self, style: i32, color: u32) -> Result<Handle, Failed> {
        if !(0..=5).contains(&style) {
            return Err(0);
        }
        self.add(Object::Brush(BrushObj { style: 2, color, hatch: style as u64, pattern: None, dc_brush: false }))
    }

    /// CreatePatternBrush: the bitmap's pixels are copied, so the bitmap
    /// may go (what Wine 11.22 shows); GetObject gives BS_PATTERN and the
    /// bitmap's handle.
    pub fn create_pattern_brush(&mut self, mem: &dyn GuestMemory, hbm: Handle) -> Result<Handle, Failed> {
        let b = self.bitmap(hbm).ok_or(0u32)?;
        let (w, h) = (b.layout.width, b.layout.height);
        if u64::from(w) * u64::from(h) > 1 << 24 {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        let mono = b.pixel == Pixel::Mono;
        let bpp = b.pixel.bpp();
        let mut cells = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let raw = match &b.store {
                Store::Owned(v) => crate::format::read_row(v, &b.layout, bpp, y, 0, w),
                Store::Guest { base, len } => {
                    crate::format::read_row(&GuestBits { mem, base: *base, len: *len }, &b.layout, bpp, y, 0, w)
                }
            }
            .map_err(|_| err::INVALID_PARAMETER)?;
            cells.extend(raw.into_iter().map(|v| if mono { v & 1 } else { b.pixel.decode(v) }));
        }
        let pattern = Arc::new(PatternBits { width: w, height: h, cells, mono, indices: false });
        self.add(Object::Brush(BrushObj { style: 3, color: 0, hatch: hbm, pattern: Some(pattern), dc_brush: false }))
    }

    // ------------------------------------------------------------ painting

    pub(super) fn paint(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        reg: &Region,
        r: u8,
        brush: Brush,
    ) -> Result<(), Failed> {
        if reg.is_empty() {
            return Ok(());
        }
        self.draw_in(hdc, mem, frames, reg.bounds(), r, Some(brush), None, Some(reg))
    }

    /// One-pixel lines through `pts`, in sixteenths of a device unit (back
    /// to the first when `closed`), each leaving out its last point: the dashes' pixels to `fg` and the
    /// gaps' to `bg`.
    pub(super) fn thin_lines(
        pts: &[(i64, i64)],
        closed: bool,
        dashes: Option<&[u32]>,
        limit: Rect,
        fg: &mut Rows,
        bg: &mut Rows,
    ) {
        let total: u64 = dashes.map_or(0, |d| d.iter().map(|&v| u64::from(v)).sum());
        let mut base = 0u64;
        let n = pts.len();
        let segs = if closed { n } else { n.saturating_sub(1) };
        for i in 0..segs {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            base += raster::line(a, b, limit, &mut |x, y, k| {
                let on = match dashes {
                    Some(d) if total > 0 => {
                        let mut pos = (base + k) % total;
                        let mut on = true;
                        for &len in d {
                            if pos < u64::from(len) {
                                break;
                            }
                            pos -= u64::from(len);
                            on = !on;
                        }
                        on
                    }
                    _ => true,
                };
                raster::add_span(if on { &mut *fg } else { &mut *bg }, y, x, x + 1);
            });
        }
    }

    /// Stroke a device path with the selected pen and fill it with the
    /// selected brush first (`fill`), the outline's pixels left out of the
    /// fill so the ROP2 meets each pixel once.
    #[allow(clippy::too_many_arguments)]
    fn draw_path(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dc: &Dc,
        path: &[(f64, f64)],
        closed: bool,
        fill: bool,
    ) -> Result<(), Failed> {
        self.draw_figures(hdc, mem, frames, dc, &[(path, closed)], true, fill)
    }

    pub(super) fn device_path(dc: &Dc, pts: &[(i32, i32)]) -> Vec<(f64, f64)> {
        pts.iter().map(|&(x, y)| dc.map.to_device_f(f64::from(x), f64::from(y))).collect()
    }

    /// LineTo: from the current position to (`x`, `y`), which becomes the
    /// current position. The bounds that SetBoundsRect accumulates take in its
    /// last pixel, which is not drawn (run 51923981536).
    pub fn line_to(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        x: i32,
        y: i32,
    ) -> Result<(), Failed> {
        let live = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if live.more.path.is_open() {
            return self.polyline_to(hdc, mem, frames, &[(x, y)]);
        }
        let dc = live.clone();
        let path = [dc.cur, (x, y)].map(|(x, y)| dc.map.to_device_f(f64::from(x), f64::from(y)));
        let r = self.draw_path(hdc, mem, frames, &dc, &path, false, false);
        if let Some(d) = self.dc_mut(hdc) {
            d.cur = (x, y);
        }
        if r.is_ok() && dc.more.bounds_on {
            let last = path.map(|p| Rect::new(xform::round(p.0), xform::round(p.1), 0, 0));
            for p in last {
                self.drawn(hdc, Rect::sized(1, 1).offset(p.left, p.top));
            }
        }
        r
    }

    /// Polyline (`polygon` false; the current position is neither used nor
    /// changed) and Polygon (closed and filled by the DC's fill mode). At
    /// least two points (Learn).
    pub fn poly(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        pts: &[(i32, i32)],
        polygon: bool,
    ) -> Result<(), Failed> {
        let live = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if pts.len() < 2 {
            return Err(0);
        }
        if live.more.path.is_open() {
            return self.poly_poly(hdc, mem, frames, &[pts.to_vec()], polygon);
        }
        let dc = live.clone();
        let path = Self::device_path(&dc, pts);
        self.draw_path(hdc, mem, frames, &dc, &path, polygon, polygon)
    }

    /// The counterclockwise sector between two device points seen from `c`,
    /// wide enough to hold anything within `limit` and the shape, and the
    /// two directions; `None` when they are the same one (a whole ellipse,
    /// Learn, Arc).
    #[allow(clippy::type_complexity)]
    fn sector(c: (f64, f64), a: (f64, f64), b: (f64, f64)) -> Option<(Vec<(f64, f64)>, f64, f64)> {
        use std::f64::consts::TAU;
        // Counterclockwise on the screen, whose y grows downwards.
        let angle = |p: (f64, f64)| (c.1 - p.1).atan2(p.0 - c.0);
        let (from, to) = (angle(a), angle(b));
        let sweep = (to - from).rem_euclid(TAU);
        if sweep < 1e-9 || TAU - sweep < 1e-9 {
            return None;
        }
        const FAR: f64 = 1e7;
        let at = |t: f64| (c.0 + FAR * t.cos(), c.1 - FAR * t.sin());
        let steps = (sweep / (TAU / 16.0)).ceil();
        let mut p = vec![c];
        p.extend((0..=steps as u32).map(|k| at(from + sweep * f64::from(k) / steps)));
        Some((p, from, to))
    }

    /// Rectangle, RoundRect and Ellipse within the logical rectangle `rect`
    /// (corners in any order). With a one-pixel pen the shape's right and
    /// bottom edges are left out in GM_COMPATIBLE and kept in GM_ADVANCED
    /// ([`Gdi::inclusive`]), and the lines are those of the shape's path
    /// (the pixels of run 51923981536, D1404); a PS_NULL pen leaves a
    /// rectangle a pixel smaller (Learn, Rectangle); PS_INSIDEFRAME keeps a
    /// wide pen inside.
    pub fn shape(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        rect: Rect,
        shape: Shape,
    ) -> Result<(), Failed> {
        let live = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let rect = rect.normalized();
        if live.more.path.is_open() {
            let path = self.shape_path(live, rect, shape);
            return self.to_path(hdc, &path, false).map(|_| ());
        }
        let dc = live.clone();
        let asked = shape;
        let pen = self.pen_draw(&dc);
        if pen.thin && !pen.null && shape != Shape::Rectangle {
            let d = Self::device_rect(&dc, rect);
            if d.is_empty() && dc.map.axis_aligned() && !Self::inclusive(&dc) {
                return Ok(());
            }
            let figures = self.shape_path(&dc, rect, shape).figures()?;
            let fill = !matches!(shape, Shape::Arc(Close::Open, ..));
            return self.draw_figures(hdc, mem, frames, &dc, &figures, true, fill);
        }
        // The part of the ellipse clockwise between two rays is the one
        // counterclockwise between them exchanged (SetArcDirection).
        let shape = match shape {
            Shape::Arc(c, from, to) if path::clockwise(&dc) => Shape::Arc(c, to, from),
            other => other,
        };
        if shape == Shape::Rectangle && !dc.map.axis_aligned() {
            // A rotated rectangle is the parallelogram of its corners.
            let c =
                [(rect.left, rect.top), (rect.right, rect.top), (rect.right, rect.bottom), (rect.left, rect.bottom)];
            let path = Self::device_path(&dc, &c);
            return self.draw_path(hdc, mem, frames, &dc, &path, true, true);
        }
        // Otherwise the device rectangle (a rotated ellipse is drawn in its
        // device bounds, D438's limit).
        let mut d =
            if dc.map.axis_aligned() { Self::device_rect(&dc, rect) } else { self.device_area(&dc, rect).bounds() };
        // A rectangle that a wide PS_INSIDEFRAME pen stays within is no larger
        // in GM_ADVANCED (run 52106714478).
        let within = shape == Shape::Rectangle && pen.inside && !pen.thin;
        if Self::inclusive(&dc) && !within {
            d = Rect::new(d.left, d.top, d.right.saturating_add(1), d.bottom.saturating_add(1));
        }
        if d.width() < 1 || d.height() < 1 {
            return Ok(());
        }
        let inset = if pen.inside && !pen.thin { (pen.width - 1.0) / 2.0 } else { 0.0 };
        let (l, t, r, b) = (
            f64::from(d.left) + inset,
            f64::from(d.top) + inset,
            f64::from(d.right - 1) - inset,
            f64::from(d.bottom - 1) - inset,
        );
        if shape == Shape::Rectangle {
            let path = [(l, t), (r, t), (r, b), (l, b)];
            return self.draw_path(hdc, mem, frames, &dc, &path, true, true);
        }
        let (rx, ry) = match shape {
            Shape::RoundRect(w, h) => {
                let m = dc.map.matrix();
                ((f64::from(w) * m.m11).abs() / 2.0, (f64::from(h) * m.m22).abs() / 2.0)
            }
            _ => ((r - l) / 2.0, (b - t) / 2.0),
        };
        if let DcKind::Meta { .. } = dc.kind {
            // What is covered, without the pixels ([`Gdi::figures_cover`]).
            if let Shape::Arc(close, ..) = asked {
                let figures = self.shape_path(&dc, rect, asked).figures()?;
                let all = Self::figures_cover(&dc, &pen, &figures, true, close != Close::Open)?;
                let area = if pen.inside { all.intersect(&d) } else { all };
                return self.draw_in(hdc, mem, frames, area, 0, Some(Brush::Null), None, None);
            }
            let h = if pen.null { 0.0 } else { pen.width / 2.0 };
            let far = |v: f64| ((v + h).floor() as i32).saturating_add(1);
            let area = Rect::new((l - h).ceil() as i32, (t - h).ceil() as i32, far(r), far(b));
            return self.draw_in(hdc, mem, frames, area, 0, Some(Brush::Null), None, None);
        }
        let out = if pen.null { 2 } else { xform::round(pen.width).saturating_add(2) };
        let extent = Rect::new(
            d.left.saturating_sub(out),
            d.top.saturating_sub(out),
            d.right.saturating_add(out),
            d.bottom.saturating_add(out),
        );
        let limit = self.limit_on(&dc, frames, extent);
        // Grown one pixel so the outline is found at the limit's edges.
        let wide = Rect::new(limit.left - 1, limit.top - 1, limit.right + 1, limit.bottom + 1);
        let rounded = |e: f64| {
            let mut rows = Rows::new();
            raster::rounded(l, t, r, b, rx, ry, e, wide, &mut rows);
            rows
        };
        let (outline, area) = if pen.null {
            (Region::new(), raster::region(&rounded(0.5)))
        } else {
            let h = pen.width / 2.0;
            let inner = raster::region(&rounded(-h));
            (raster::region(&rounded(h)).subtract_on(&inner, &wide)?, inner)
        };
        let (outline, area) = match shape {
            Shape::Arc(close, from, to) => {
                let p = Self::device_path(&dc, &[from, to]);
                self.arc_part(&dc, &pen, (l, t, r, b), close, (p[0], p[1]), wide, outline, area)?
            }
            _ => (outline, area),
        };
        let (outline, area) = (outline.intersect_rect(limit), area.intersect_rect(limit));
        let rop = rop2_to_rop3(dc.rop2);
        let brush = self.realize_brush(&dc, &dc.brush_value);
        self.paint(hdc, mem, frames, &area, rop, brush)?;
        self.paint(hdc, mem, frames, &outline, rop, Brush::Pen(pen.rgb))
    }

    /// The part of an ellipse's outline and inside that an arc, a chord or
    /// a pie keeps, with the lines that close it.
    #[allow(clippy::too_many_arguments)]
    fn arc_part(
        &self,
        dc: &Dc,
        pen: &PenDraw,
        (l, t, r, b): (f64, f64, f64, f64),
        close: Close,
        (from, to): ((f64, f64), (f64, f64)),
        limit: Rect,
        outline: Region,
        area: Region,
    ) -> Result<(Region, Region), TooLarge> {
        let c = ((l + r) / 2.0, (t + b) / 2.0);
        let Some((sector, a0, a1)) = Self::sector(c, from, to) else {
            return Ok((outline, if close == Close::Open { Region::new() } else { area }));
        };
        // The sector reaches far beyond the ellipse; only what the two parts
        // hold is asked of it.
        let near = limit.intersect(&outline.bounds().union(&area.bounds()));
        let filled = |p: Vec<(f64, f64)>| {
            let mut rows = Rows::new();
            raster::polygon(&[p], true, near, &mut rows);
            raster::region(&rows)
        };
        // The point of the ellipse in a direction from its centre.
        let (rx, ry) = ((r - l) / 2.0, (b - t) / 2.0);
        let edge = |angle: f64| {
            let (dx, dy) = (angle.cos(), -angle.sin());
            let q = ((dx * ry).powi(2) + (dy * rx).powi(2)).sqrt();
            let k = if q > 0.0 { rx * ry / q } else { 0.0 };
            (c.0 + dx * k, c.1 + dy * k)
        };
        let (e0, e1) = (edge(a0), edge(a1));
        let sector = filled(sector);
        let outline = outline.intersect_on(&sector, &limit)?;
        let (area, lines) = match close {
            Close::Open => return Ok((outline, Region::new())),
            Close::Pie => (area.intersect_on(&sector, &limit)?, vec![e0, c, e1]),
            Close::Chord => {
                // The arc's side of the chord: the sector less the triangle
                // to the centre, or with it when the arc is past a half
                // turn.
                let triangle = filled(vec![c, e0, e1]);
                let part = if (a1 - a0).rem_euclid(std::f64::consts::TAU) > std::f64::consts::PI {
                    sector.union_on(&triangle, &limit)?
                } else {
                    sector.subtract_on(&triangle, &limit)?
                };
                (area.intersect_on(&part, &limit)?, vec![e0, e1])
            }
        };
        if pen.null {
            return Ok((outline, area));
        }
        let mut rows = Rows::new();
        raster::stroke(&lines, false, &pen.stroke(dc), limit, &mut rows);
        let outline = outline.union_on(&raster::region(&rows), &limit)?;
        let area = area.subtract_on(&outline, &limit)?;
        Ok((outline, area))
    }

    // ------------------------------------------------------------ alpha blending

    /// GdiAlphaBlend (Learn, AlphaBlend and BLENDFUNCTION): AC_SRC_OVER
    /// only, no flags, AlphaFormat 0 or AC_SRC_ALPHA (a 32 bpp source);
    /// extents not negative; the source rectangle inside the source
    /// surface; the same bitmap not overlapping. Each is
    /// ERROR_INVALID_PARAMETER. A stretch maps as COLORONCOLOR.
    #[allow(clippy::too_many_arguments)]
    pub fn alpha_blend(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dst: Handle,
        (x, y, w, h): (i32, i32, i32, i32),
        src: Handle,
        (sx, sy, sw, sh): (i32, i32, i32, i32),
        blend: u32,
    ) -> Result<(), Failed> {
        let dd = self.live_dc(dst).ok_or(err::INVALID_HANDLE)?.clone();
        let sd = self.live_dc(src).ok_or(err::INVALID_HANDLE)?.clone();
        let (op, flags, sca, format) = (blend & 0xFF, (blend >> 8) & 0xFF, (blend >> 16) & 0xFF, blend >> 24);
        if op != 0 || flags != 0 || format > 1 || w < 0 || h < 0 || sw < 0 || sh < 0 {
            return Err(err::INVALID_PARAMETER);
        }
        let per_pixel = format == 1;
        let dr = Self::device_rect(&dd, Rect::new(x, y, x.saturating_add(w), y.saturating_add(h)));
        let sr = Self::device_rect(&sd, Rect::new(sx, sy, sx.saturating_add(sw), sy.saturating_add(sh)));
        if sd.kind == DcKind::Memory {
            let b = self.bitmap(sd.bitmap).ok_or(err::INVALID_PARAMETER)?;
            if sr.intersect(&b.layout.bounds()) != sr && !sr.is_empty() {
                return Err(err::INVALID_PARAMETER);
            }
            if per_pixel && b.pixel.bpp() != 32 {
                return Err(err::INVALID_PARAMETER);
            }
            if dd.kind == DcKind::Memory && dd.bitmap == sd.bitmap && !dr.intersect(&sr).is_empty() {
                return Err(err::INVALID_PARAMETER);
            }
        }
        if dr.is_empty() || sr.is_empty() {
            return Ok(());
        }
        let to = (dr.left, dr.top, dr.width(), dr.height());
        let plan = if (dr.width(), dr.height()) == (sr.width(), sr.height()) {
            Plan::copy_in(&self.reach(&dd, &sd), to, (sr.left, sr.top))
        } else {
            Plan::stretch_in(&self.reach(&dd, &sd), to, (sr.left, sr.top, sr.width(), sr.height()), false)
        }
        .with_mode(blit::stretch_mode::COLORONCOLOR);
        let g =
            self.gather_dc(src, mem, frames, &plan, &Pixel::Rgb32, plan.dest).map_err(|_| err::INVALID_PARAMETER)?;
        let area = plan.dest;
        self.on_surface(dst, mem, frames, &mut |s, clip, (ox, oy)| {
            let moved =
                blit::Gathered { area: g.area.offset(ox, oy), vals: g.vals.clone(), present: g.present.clone() };
            blit::alpha_blend(s, area.offset(ox, oy), clip, &moved, sca, per_pixel)
        })
    }

    // ------------------------------------------------------------ transparent blits, gradients

    /// GdiTransparentBlt (D737): both rectangles logical in their own DC,
    /// stretched as COLORONCOLOR; a source pixel whose RGB is
    /// `transparent`'s (a COLORREF) is not drawn, the others are copied
    /// with their alpha byte. Negative extents, a source rectangle outside
    /// the source bitmap and the same bitmap overlapping are
    /// ERROR_INVALID_PARAMETER, as GdiAlphaBlend's (inferred).
    #[allow(clippy::too_many_arguments)]
    pub fn transparent_blt(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dst: Handle,
        (x, y, w, h): (i32, i32, i32, i32),
        src: Handle,
        (sx, sy, sw, sh): (i32, i32, i32, i32),
        transparent: u32,
    ) -> Result<(), Failed> {
        let dd = self.live_dc(dst).ok_or(err::INVALID_HANDLE)?.clone();
        let sd = self.live_dc(src).ok_or(err::INVALID_HANDLE)?.clone();
        if w < 0 || h < 0 || sw < 0 || sh < 0 {
            return Err(err::INVALID_PARAMETER);
        }
        let dr = Self::device_rect(&dd, Rect::new(x, y, x.saturating_add(w), y.saturating_add(h)));
        let sr = Self::device_rect(&sd, Rect::new(sx, sy, sx.saturating_add(sw), sy.saturating_add(sh)));
        if sd.kind == DcKind::Memory {
            let b = self.bitmap(sd.bitmap).ok_or(err::INVALID_PARAMETER)?;
            if sr.intersect(&b.layout.bounds()) != sr && !sr.is_empty() {
                return Err(err::INVALID_PARAMETER);
            }
            if dd.kind == DcKind::Memory && dd.bitmap == sd.bitmap && !dr.intersect(&sr).is_empty() {
                return Err(err::INVALID_PARAMETER);
            }
        }
        if dr.is_empty() || sr.is_empty() {
            return Ok(());
        }
        let to = (dr.left, dr.top, dr.width(), dr.height());
        let plan = if (dr.width(), dr.height()) == (sr.width(), sr.height()) {
            Plan::copy_in(&self.reach(&dd, &sd), to, (sr.left, sr.top))
        } else {
            Plan::stretch_in(&self.reach(&dd, &sd), to, (sr.left, sr.top, sr.width(), sr.height()), false)
        }
        .with_mode(blit::stretch_mode::COLORONCOLOR);
        let mut g =
            self.gather_dc(src, mem, frames, &plan, &Pixel::Rgb32, plan.dest).map_err(|_| err::INVALID_PARAMETER)?;
        let key = colorref_rgb(transparent & 0xFF_FFFF);
        let mut present = g.present.take().unwrap_or_else(|| vec![true; g.vals.len()]);
        for (p, v) in present.iter_mut().zip(&g.vals) {
            *p &= v & 0xFF_FFFF != key;
        }
        g.present = Some(present);
        let area = plan.dest;
        self.on_surface(dst, mem, frames, &mut |s, clip, (ox, oy)| {
            let moved =
                blit::Gathered { area: g.area.offset(ox, oy), vals: g.vals.clone(), present: g.present.clone() };
            blit::put_argb(s, area.offset(ox, oy), clip, &moved, true)
        })
    }

    /// GdiGradientFill (D737): `vertices` as TRIVERTEX (logical point, 16-bit
    /// red, green, blue), `mesh` as GRADIENT_RECT index pairs (modes 0
    /// and 1) or GRADIENT_TRIANGLE index triples (mode 2). Another mode or
    /// an index past the vertices is ERROR_INVALID_PARAMETER (inferred).
    pub fn gradient_fill(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        hdc: Handle,
        vertices: &[(i32, i32, [u16; 3])],
        mesh: &[[u32; 3]],
        mode: u32,
    ) -> Result<(), Failed> {
        const RECT_H: u32 = 0;
        const RECT_V: u32 = 1;
        const TRIANGLE: u32 = 2;
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        let corners = match mode {
            RECT_H | RECT_V => 2,
            TRIANGLE => 3,
            _ => return Err(err::INVALID_PARAMETER),
        };
        let mut device = Vec::with_capacity(vertices.len());
        for &(x, y, rgb) in vertices {
            let (dx, dy) = dc.map.to_device(x, y);
            device.push(crate::gradient::Vertex { x: dx, y: dy, rgb });
        }
        let mut elements = Vec::with_capacity(mesh.len());
        for m in mesh {
            let mut v = [device.first().copied().unwrap_or(crate::gradient::Vertex { x: 0, y: 0, rgb: [0; 3] }); 3];
            for k in 0..corners {
                v[k] = *device.get(m[k] as usize).ok_or(err::INVALID_PARAMETER)?;
            }
            elements.push(v);
        }
        self.on_surface(hdc, mem, frames, &mut |s, clip, (ox, oy)| {
            let mut changed = Rect::default();
            let limit = clip.iter().fold(Rect::default(), |a, c| a.union(c)).intersect(&s.layout.bounds());
            for v in &elements {
                let moved =
                    v.map(|p| crate::gradient::Vertex { x: p.x.saturating_add(ox), y: p.y.saturating_add(oy), ..p });
                let g = match mode {
                    TRIANGLE => crate::gradient::triangle(moved, limit),
                    _ => crate::gradient::rect(moved[0], moved[1], mode == RECT_V, limit),
                };
                if let Some(g) = g {
                    changed = changed.union(&blit::put_argb(s, g.area, clip, &g, false)?);
                }
            }
            Ok(changed)
        })
    }
}
