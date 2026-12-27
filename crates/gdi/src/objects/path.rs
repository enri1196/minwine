//! Paths and curves (P10, D1310): BeginPath to EndPath collect what the
//! line, curve and shape functions would draw, in device units; the closed
//! path is then stroked, filled, widened, read or made a region. The curve
//! functions outside a path draw the same figures at once.
//!
//! The order of a shape's points (from its right side, in the arc
//! direction), the cuts of its curves at the quadrants, WidenPath's outlines
//! and the error codes are what native run 51923981536 showed (D1404). How
//! finely a curve is flattened is fitted to that run's shapes.

use super::dc::{RGN_AND, RGN_COPY, point};
use super::ext::{AD_CLOCKWISE, polygons};
use super::shapes::{Close, PenDraw, Shape, rop2_to_rop3};
use super::*;
use crate::raster::{self, Cap, Join, Rows, Stroke, Work};
use std::f64::consts::{FRAC_PI_2, TAU};

pub const PT_CLOSEFIGURE: u8 = 1;
pub const PT_LINETO: u8 = 2;
pub const PT_BEZIERTO: u8 = 4;
pub const PT_MOVETO: u8 = 6;

/// The most points a path keeps, and its curves may become as lines.
const MAX_POINTS: usize = 1 << 22;
/// The most a flattened curve may bend over a line: what gives the shapes and
/// regions of run 51923981536 the lines they have there.
const FLATNESS: f64 = 0.8;
/// The most AngleArc sweeps, in degrees.
const MAX_SWEEP: f32 = 360.0 * 1024.0;

type P = (f64, f64);

/// Points with GetPath's types.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub points: Vec<P>,
    pub types: Vec<u8>,
    /// The last figure goes on when the next line starts where it ends:
    /// not after MoveToEx, CloseFigure or a figure of its own (Polyline).
    open: bool,
}

/// A DC's path: none, between BeginPath and EndPath, or after EndPath. It
/// is shared, so a copy of the DC (every draw makes one) costs nothing.
#[derive(Clone, Debug, Default)]
pub enum PathState {
    #[default]
    None,
    Open(Arc<Path>),
    Closed(Arc<Path>),
}

impl PathState {
    pub fn is_open(&self) -> bool {
        matches!(self, PathState::Open(_))
    }
}

/// One figure as a polyline, and whether it is closed.
type Figure = (Vec<P>, bool);

fn mid(p: P, q: P) -> P {
    ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)
}

/// The points of a flattened Bézier curve after its first, in equal steps of
/// its parameter, halved until they stay within [`FLATNESS`]; `false` when
/// they are more than `room`, which goes down by them.
fn flatten_curve([a, b, d, e]: [P; 4], room: &mut usize, out: &mut Vec<P>) -> bool {
    // Half as long a line bends a quarter as much.
    let bend = |p: P, q: P, r: P| (p.0 - 2.0 * q.0 + r.0).abs() + (p.1 - 2.0 * q.1 + r.1).abs();
    let most = bend(a, b, d).max(bend(b, d, e)) / FLATNESS;
    let n = if most > 1.0 { (most.log2() / 2.0).ceil().exp2() } else { 1.0 };
    let Some(left) = room.checked_sub(n as usize) else { return false };
    *room = left;
    out.extend((1..n as usize).map(|i| {
        let t = i as f64 / n;
        let u = 1.0 - t;
        let (wa, wb, wd, we) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        (wa * a.0 + wb * b.0 + wd * d.0 + we * e.0, wa * a.1 + wb * b.1 + wd * d.1 + we * e.1)
    }));
    out.push(e);
    true
}

/// The cosine and sine of an angle in quarter turns, exact on the axes.
fn quarter(q: f64) -> P {
    if q.fract() != 0.0 {
        let (s, c) = (q * FRAC_PI_2).sin_cos();
        return (c, s);
    }
    [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][q.rem_euclid(4.0) as usize & 3]
}

/// An angle in quarter turns, one a hair from an axis on it.
fn quarters(angle: f64) -> f64 {
    let q = angle / FRAC_PI_2;
    if (q - q.round()).abs() < 1e-9 { q.round() } else { q }
}

impl Path {
    pub fn move_to(&mut self, p: P) {
        self.points.push(p);
        self.types.push(PT_MOVETO);
        self.open = true;
    }

    pub fn line_to(&mut self, p: P) {
        self.points.push(p);
        self.types.push(PT_LINETO);
    }

    pub fn curve_to(&mut self, a: P, b: P, c: P) {
        self.points.extend([a, b, c]);
        self.types.extend([PT_BEZIERTO; 3]);
    }

    /// Close the last figure, if it has a line.
    pub fn close(&mut self) {
        if let Some(t) = self.types.last_mut().filter(|t| **t != PT_MOVETO) {
            *t |= PT_CLOSEFIGURE;
        }
        self.open = false;
    }

    fn add_polyline(&mut self, pts: &[P], closed: bool) {
        for (i, &q) in pts.iter().enumerate() {
            if i == 0 { self.move_to(q) } else { self.line_to(q) }
        }
        if closed {
            self.close();
        }
        self.open = false;
    }

    /// Add `other`. One that starts at the current position goes on with
    /// the last figure when that ends there.
    fn append(&mut self, other: &Path, from_current: bool) -> Result<(), Failed> {
        if self.points.len() + other.points.len() > MAX_POINTS {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        let skip = usize::from(from_current && self.open && self.points.last() == other.points.first());
        self.points.extend_from_slice(&other.points[skip..]);
        self.types.extend_from_slice(&other.types[skip..]);
        self.open = from_current && other.open;
        Ok(())
    }

    /// The figures as polylines; ERROR_NOT_ENOUGH_MEMORY when their curves
    /// take more than [`MAX_POINTS`].
    pub(super) fn figures(&self) -> Result<Vec<Figure>, Failed> {
        self.figures_within(MAX_POINTS)
    }

    pub(super) fn figures_within(&self, mut room: usize) -> Result<Vec<Figure>, Failed> {
        let mut out: Vec<Figure> = Vec::new();
        let mut i = 0;
        while i < self.points.len() {
            let p = self.points[i];
            match (self.types[i] & !PT_CLOSEFIGURE, out.last_mut()) {
                (PT_BEZIERTO, Some((f, _))) if i + 2 < self.points.len() => {
                    let from = *f.last().expect("a figure has its first point");
                    if !flatten_curve([from, p, self.points[i + 1], self.points[i + 2]], &mut room, f) {
                        return Err(err::NOT_ENOUGH_MEMORY);
                    }
                    i += 2;
                }
                (PT_LINETO, Some((f, _))) => f.push(p),
                _ => out.push((vec![p], false)),
            }
            if self.types[i] & PT_CLOSEFIGURE != 0
                && let Some(f) = out.last_mut()
            {
                f.1 = true;
            }
            i += 1;
        }
        // A lone MoveToEx draws nothing.
        out.retain(|f| f.0.len() > 1);
        Ok(out)
    }

    /// FlattenPath: every curve as lines.
    fn flattened(&self) -> Result<Path, Failed> {
        let mut p = Path::default();
        for (pts, closed) in self.figures()? {
            p.add_polyline(&pts, closed);
        }
        Ok(p)
    }
}

/// An ellipse on the device: its centre, and from there the ends of its
/// horizontal axis (to the right) and vertical axis (upwards).
#[derive(Clone, Copy)]
struct Round {
    c: P,
    ax: P,
    ay: P,
}

impl Round {
    fn within(&self, u: f64, v: f64) -> P {
        (self.c.0 + u * self.ax.0 + v * self.ay.0, self.c.1 + u * self.ax.1 + v * self.ay.1)
    }

    /// A point of its path, in whole sixteenths of a device unit, as
    /// Windows' are (28.4 fixed point).
    fn at(&self, u: f64, v: f64) -> P {
        let p = self.within(u, v);
        [p.0, p.1].map(|v| (v * 16.0 + 0.5).floor() / 16.0).into()
    }

    /// The direction of a device point from the centre, as the angle whose
    /// point of the ellipse lies on that ray.
    fn angle(&self, p: P) -> f64 {
        let (dx, dy) = (p.0 - self.c.0, p.1 - self.c.1);
        let det = self.ax.0 * self.ay.1 - self.ax.1 * self.ay.0;
        if det == 0.0 {
            return 0.0;
        }
        let u = (dx * self.ay.1 - dy * self.ay.0) / det;
        let v = (dy * self.ax.0 - dx * self.ax.1) / det;
        v.atan2(u)
    }

    /// The point at an angle.
    fn start(&self, angle: f64) -> P {
        let (c, s) = quarter(quarters(angle));
        self.at(c, s)
    }

    /// Curves along the ellipse from angle `from`, `sweep` counterclockwise,
    /// one for each quadrant they go through; `path` ends at their start.
    fn arc(&self, path: &mut Path, from: f64, sweep: f64) {
        let from = from.rem_euclid(TAU);
        let (mut a, end) = (quarters(from), quarters(from + sweep));
        let up = end > a;
        while a != end {
            let b = if up { (a.floor() + 1.0).min(end) } else { (a.ceil() - 1.0).max(end) };
            let k = 4.0 / 3.0 * ((b - a) * FRAC_PI_2 / 4.0).tan();
            let ((ca, sa), (cb, sb)) = (quarter(a), quarter(b));
            path.curve_to(self.at(ca - k * sa, sa + k * ca), self.at(cb + k * sb, sb - k * cb), self.at(cb, sb));
            a = b;
        }
    }
}

/// The outline CreateRoundRectRgn and CreateEllipticRgn fill. Its box ends
/// almost two units before the rectangle's right and bottom and starts a
/// little before its left and top, its corners are a unit smaller than asked:
/// that is fitted to the six regions of run 51923981536 and gives each
/// of them (D1404).
pub(super) fn round_figure(rc: &Rect, (w, h): (i32, i32)) -> Result<Vec<P>, Failed> {
    let at = |v: i32, sixteenths: i32| f64::from(v) - f64::from(sixteenths) / 16.0;
    let (l, t, r, b) = (at(rc.left, 3), at(rc.top, 3), at(rc.right, 30), at(rc.bottom, 29));
    if r <= l || b <= t {
        return Ok(Vec::new());
    }
    let radius = |v: i32, side: i32, size: f64| {
        (f64::from(v.unsigned_abs().min(side.unsigned_abs())) / 2.0 - 1.0).clamp(0.0, size / 2.0)
    };
    let (rx, ry) = (radius(w, rc.width(), r - l), radius(h, rc.height(), b - t));
    let corners = [(r - rx, t + ry), (l + rx, t + ry), (l + rx, b - ry), (r - rx, b - ry)];
    let mut path = Path::default();
    for (k, c) in corners.into_iter().enumerate() {
        let e = Round { c, ax: (rx, 0.0), ay: (0.0, -ry) };
        let from = k as f64 * FRAC_PI_2;
        if k == 0 {
            path.move_to(e.start(from))
        } else {
            path.line_to(e.start(from))
        }
        e.arc(&mut path, from, FRAC_PI_2);
    }
    Ok(path.figures()?.pop().map(|f| f.0).unwrap_or_default())
}

impl PenDraw {
    /// How this pen strokes when it is wide.
    pub(super) fn stroke(&self, dc: &Dc) -> Stroke {
        Stroke { width: self.width, cap: self.cap, join: self.join, miter: f64::from(dc.more.miter) }
    }
}

/// Whether arcs go clockwise on the device. In GM_COMPATIBLE that is the arc
/// direction; in GM_ADVANCED that is the direction in logical space, which a
/// mapping that mirrors MM_TEXT's axes turns around (run 51923981536: Learn's
/// "always counterclockwise in logical space" does not hold).
pub(super) fn clockwise(dc: &Dc) -> bool {
    if let Some(d) = dc.more.played_direction {
        return d == AD_CLOCKWISE;
    }
    let m = dc.map.matrix();
    let mirrored = dc.graphics_mode == xform::GM_ADVANCED && m.m11 * m.m22 - m.m12 * m.m21 < 0.0;
    (dc.more.arc_direction == AD_CLOCKWISE) != mirrored
}

impl Gdi {
    // ------------------------------------------------------------ figures

    /// Draw figures, or add them to an open path: where every curve of this
    /// file goes. `from_current`: they start at the current position.
    fn figures(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        path: &Path,
        from_current: bool,
        fill: bool,
    ) -> Result<(), Failed> {
        if self.to_path(hdc, path, from_current)? {
            return Ok(());
        }
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        self.draw_figures(hdc, mem, frames, &dc, &path.figures()?, true, fill)
    }

    /// Whether the DC is between BeginPath and EndPath; `None` for no DC.
    pub fn in_path(&self, hdc: Handle) -> Option<bool> {
        self.dc(hdc).map(|d| d.more.path.is_open())
    }

    /// Add figures to the DC's path if one is open; whether it was.
    pub fn to_path(&mut self, hdc: Handle, path: &Path, from_current: bool) -> Result<bool, Failed> {
        match self.dc_mut(hdc).map(|d| &mut d.more.path) {
            Some(PathState::Open(p)) => Arc::make_mut(p).append(path, from_current).map(|()| true),
            _ => Ok(false),
        }
    }

    /// Stroke figures with the selected pen (`pen`) after filling them
    /// together with the selected brush (`fill`), the outline's pixels left
    /// out of the fill so the ROP2 meets each pixel once.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_figures(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dc: &Dc,
        figures: &[(impl AsRef<[P]>, bool)],
        pen: bool,
        fill: bool,
    ) -> Result<(), Failed> {
        let p = self.pen_draw(dc);
        if let DcKind::Meta { .. } = dc.kind {
            let covered = Self::figures_cover(dc, &p, figures, pen, fill)?;
            return self.draw_in(hdc, mem, frames, covered, 0, Some(Brush::Null), None, None);
        }
        // How far the figures go. A wide pen goes further, and stroking with
        // one costs far more than looking for the window's edges.
        let extent = if pen && !p.null && !p.thin {
            self.dc_bounds(dc)
        } else {
            let at = figures.iter().flat_map(|f| f.0.as_ref()).map(|&(x, y)| (xform::round(x), xform::round(y)));
            let (min, max) = at.fold(((i32::MAX, i32::MAX), (i32::MIN, i32::MIN)), |(a, b), p| {
                ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1)))
            });
            Rect::new(
                min.0.saturating_sub(1),
                min.1.saturating_sub(1),
                max.0.saturating_add(2),
                max.1.saturating_add(2),
            )
        };
        let limit = self.limit_on(dc, frames, extent);
        let r = rop2_to_rop3(dc.rop2);
        let mut outline = Region::new();
        let mut gaps = Region::new();
        if pen && !p.null {
            let (mut fg, mut bg) = (Rows::new(), Rows::new());
            for (path, closed) in figures {
                if p.thin {
                    let pts: Vec<_> =
                        path.as_ref().iter().map(|&(x, y)| (raster::sixteenths(x), raster::sixteenths(y))).collect();
                    Self::thin_lines(&pts, *closed, p.dashes.as_deref(), limit, &mut fg, &mut bg);
                } else {
                    raster::stroke(path.as_ref(), *closed, &p.stroke(dc), limit, &mut fg);
                }
            }
            outline = raster::region(&fg);
            if dc.bk_mode == 2 {
                gaps = raster::region(&bg);
            }
        }
        if fill {
            let polys = figures.iter().map(|f| f.0.as_ref());
            let area = raster::polygon_region(polys, dc.poly_fill == 2, limit, Work::DRAWING).unwrap_or_default();
            let area = area.subtract_on(&outline, &limit)?.subtract_on(&gaps, &limit)?;
            let brush = self.realize_brush(dc, &dc.brush_value);
            self.paint(hdc, mem, frames, &area, r, brush)?;
        }
        if !gaps.is_empty() {
            let bk = self.rgb_in(dc, dc.bk_color);
            self.paint(hdc, mem, frames, &gaps, r, Brush::Pen(bk))?;
        }
        self.paint(hdc, mem, frames, &outline, r, Brush::Pen(p.rgb))
    }

    /// The rectangle around what [`Gdi::draw_figures`] draws, from the points
    /// alone: a metafile's DC has no pixels, and a drawing in 0.01 mm would
    /// have millions of them. An open line's last pixel, which is not drawn,
    /// is within too (inferred).
    pub(super) fn figures_cover(
        dc: &Dc,
        p: &PenDraw,
        figures: &[(impl AsRef<[P]>, bool)],
        pen: bool,
        fill: bool,
    ) -> Result<Rect, Failed> {
        const NONE: (P, P) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        let around = |r: (P, P), q: &P| ((r.0.0.min(q.0), r.0.1.min(q.1)), (r.1.0.max(q.0), r.1.1.max(q.1)));
        // The pixels whose centres are between two edges.
        let inside =
            |(a, b): (P, P)| Rect::new(a.0.ceil() as i32, a.1.ceil() as i32, b.0.ceil() as i32, b.1.ceil() as i32);
        let points = figures.iter().flat_map(|f| f.0.as_ref()).fold(NONE, around);
        if points.0.0 > points.1.0 {
            return Ok(Rect::default());
        }
        let mut r = if fill { inside(points) } else { Rect::default() };
        if pen && !p.null && p.thin {
            let (a, b) = points;
            let far = |v: f64| xform::round(v).saturating_add(1);
            r = r.union(&Rect::new(xform::round(a.0), xform::round(a.1), far(b.0), far(b.1)));
        } else if pen && !p.null {
            // Round joins and caps reach half the width beyond their point,
            // and the pen's straight parts give the rest: without the arcs a
            // pen of any width costs a few points for each of the figure's.
            let mut s = p.stroke(dc);
            let (caps, joins) = (s.cap == Cap::Round, s.join == Join::Round);
            if caps {
                s.cap = Cap::Flat;
            }
            if joins {
                s.join = Join::Bevel;
            }
            let h = s.width / 2.0;
            let mut wide = NONE;
            for (pts, closed) in figures {
                let pts = pts.as_ref();
                let lines = raster::widen(pts, *closed, &s, MAX_POINTS).ok_or(err::NOT_ENOUGH_MEMORY)?;
                wide = lines.iter().flatten().fold(wide, around);
                let dot = pts.iter().all(|q| *q == pts[0]);
                for (i, q) in pts.iter().enumerate() {
                    let end = dot || !closed && (i == 0 || i + 1 == pts.len());
                    if if end { caps } else { joins } {
                        wide = around(around(wide, &(q.0 - h, q.1 - h)), &(q.0 + h, q.1 + h));
                    }
                }
            }
            if wide.0.0 <= wide.1.0 {
                r = r.union(&inside(wide));
            }
        }
        Ok(r)
    }

    /// Whether a shape takes in its right and bottom edges: in GM_ADVANCED
    /// (Learn, SetGraphicsMode), and in GM_COMPATIBLE on a DC that has had a
    /// world transform. That is how run 51923981536 has ellipses, round
    /// rectangles, arcs, pies and chords after one; that it holds for
    /// Rectangle, and that the transform is why, is inferred.
    pub(super) fn inclusive(dc: &Dc) -> bool {
        dc.graphics_mode == xform::GM_ADVANCED || dc.more.had_world
    }

    /// The figure a shape is in a path. Its right and bottom edges are a
    /// device unit in unless they are [`Gdi::inclusive`], as when it is drawn.
    pub(super) fn shape_path(&self, dc: &Dc, rect: Rect, shape: Shape) -> Path {
        let mut path = Path::default();
        let aligned = dc.map.axis_aligned();
        // A mapping that is not aligned is GM_ADVANCED's, and there the axes
        // below are the logical ones.
        let clockwise = if aligned { clockwise(dc) } else { dc.more.arc_direction == AD_CLOCKWISE };
        let less = if Self::inclusive(dc) { 0.0 } else { 1.0 };
        let d = Self::device_rect(dc, rect);
        let (l, t) = (f64::from(d.left), f64::from(d.top));
        let (r, b) = ((f64::from(d.right) - less).max(l), (f64::from(d.bottom) - less).max(t));
        let corner = |right: bool, bottom: bool| {
            if aligned {
                (if right { r } else { l }, if bottom { b } else { t })
            } else {
                let x = if right { rect.right } else { rect.left };
                let y = if bottom { rect.bottom } else { rect.top };
                dc.map.to_device_f(f64::from(x), f64::from(y))
            }
        };
        let c = mid(corner(false, false), corner(true, true));
        let right = mid(corner(true, false), corner(true, true));
        let top = mid(corner(false, false), corner(true, false));
        let whole = Round { c, ax: (right.0 - c.0, right.1 - c.1), ay: (top.0 - c.0, top.1 - c.1) };
        match shape {
            Shape::Rectangle => {
                let mut c = [corner(true, false), corner(false, false), corner(false, true), corner(true, true)];
                if clockwise {
                    c.reverse();
                }
                path.add_polyline(&c, true);
            }
            Shape::Ellipse => {
                path.move_to(whole.start(0.0));
                whole.arc(&mut path, 0.0, if clockwise { -TAU } else { TAU });
                path.close();
            }
            Shape::RoundRect(w, h) => {
                // The corners' part of the whole ellipse's axes.
                let m = dc.map.matrix();
                let part = |v: i32, m: f64, axis: P| {
                    let size = 2.0 * axis.0.hypot(axis.1);
                    if size > 0.0 { (f64::from(v).abs() * m / size).min(1.0) } else { 0.0 }
                };
                let px = part(w, m.m11.hypot(m.m12), whole.ax);
                let py = part(h, m.m21.hypot(m.m22), whole.ay);
                // The quarter that starts at angle k * 90 degrees.
                let quarters = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
                for i in 0..4 {
                    let k = if clockwise { 3 - i } else { i };
                    let e = Round {
                        c: whole.within(quarters[k].0 * (1.0 - px), quarters[k].1 * (1.0 - py)),
                        ax: (whole.ax.0 * px, whole.ax.1 * px),
                        ay: (whole.ay.0 * py, whole.ay.1 * py),
                    };
                    let from = (k + usize::from(clockwise)) as f64 * FRAC_PI_2;
                    let p = e.start(from);
                    if i == 0 {
                        path.move_to(p)
                    } else {
                        path.line_to(p)
                    }
                    e.arc(&mut path, from, if clockwise { -FRAC_PI_2 } else { FRAC_PI_2 });
                }
                path.close();
            }
            Shape::Arc(close, from, to) => {
                // The rays are those of the whole rectangle's ellipse, its
                // right and bottom edges included (the same run).
                // A record's rectangle leaves them out, so while one is played
                // they are a unit further out, as if it was recorded in
                // GM_COMPATIBLE (inferred: a record does not say).
                let played = less == 0.0 && aligned && dc.more.played_direction.is_some();
                let m = dc.map.matrix();
                let (h, v) = if played { (m.m11.abs() / 2.0, m.m22.abs() / 2.0) } else { (less / 2.0, less / 2.0) };
                let full =
                    Round { c: (c.0 + h, c.1 + v), ax: (whole.ax.0 + h, whole.ax.1), ay: (whole.ay.0, whole.ay.1 - v) };
                let at = |p: (i32, i32)| full.angle(dc.map.to_device_f(f64::from(p.0), f64::from(p.1)));
                let (a, b) = (at(from), at(to));
                let turn = if clockwise { a - b } else { b - a }.rem_euclid(TAU);
                // The same ray twice is a whole ellipse (Learn, Arc).
                let all = turn < 1e-9 || TAU - turn < 1e-9;
                let turn = if all { TAU } else { turn };
                let start = whole.start(a);
                path.move_to(start);
                whole.arc(&mut path, a, if clockwise { -turn } else { turn });
                if all && quarters(a).fract() == 0.0 {
                    // From an axis around to it, Windows starts one more
                    // quadrant and stops at once (the same run).
                    path.curve_to(start, start, start);
                }
                if close == Close::Pie {
                    path.line_to(whole.c);
                }
                if close != Close::Open {
                    path.close();
                }
            }
        }
        path
    }

    /// The current position on the device, as the start of a path.
    fn from_current(dc: &Dc) -> Path {
        let mut p = Path::default();
        p.move_to(dc.map.to_device_f(f64::from(dc.cur.0), f64::from(dc.cur.1)));
        p
    }

    fn set_current(&mut self, hdc: Handle, p: (i32, i32)) {
        if let Some(d) = self.dc_mut(hdc) {
            d.cur = p;
        }
    }

    /// MoveToEx: the position before; in an open path the next line starts
    /// a figure.
    pub fn move_to(&mut self, hdc: Handle, x: i32, y: i32) -> Result<(i32, i32), Failed> {
        let old = self.dc_point(hdc, point::MOVE_TO, x, y)?;
        self.end_figure(hdc);
        Ok(old)
    }

    /// The next line of an open path starts a figure.
    fn end_figure(&mut self, hdc: Handle) {
        if let Some(Dc { more: ext::Extra { path: PathState::Open(p), .. }, .. }) = self.dc_mut(hdc) {
            Arc::make_mut(p).open = false;
        }
    }

    // ------------------------------------------------------------ curves

    /// PolyBezier (`to` false: 3n + 1 points, the first where it starts)
    /// and PolyBezierTo (3n points, from and to the current position).
    /// Another count is ERROR_INVALID_PARAMETER.
    pub fn poly_bezier(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        pts: &[(i32, i32)],
        to: bool,
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if pts.len() < 3 || pts.len() % 3 != usize::from(!to) {
            return Err(err::INVALID_PARAMETER);
        }
        let d = Self::device_path(dc, pts);
        let mut path = Self::from_current(dc);
        let mut rest = &d[..];
        if !to {
            path.points[0] = d[0];
            rest = &d[1..];
        }
        for c in rest.as_chunks::<3>().0 {
            path.curve_to(c[0], c[1], c[2]);
        }
        self.figures(hdc, mem, frames, &path, to, false)?;
        if to {
            self.set_current(hdc, *pts.last().expect("points"));
        }
        Ok(())
    }

    /// PolylineTo: lines from the current position, which moves to the last
    /// point.
    pub fn polyline_to(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        pts: &[(i32, i32)],
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let Some(&last) = pts.last() else { return Err(0) };
        let mut path = Self::from_current(dc);
        for p in Self::device_path(dc, pts) {
            path.line_to(p);
        }
        self.figures(hdc, mem, frames, &path, true, false)?;
        self.set_current(hdc, last);
        Ok(())
    }

    /// PolyDraw (Learn): lines and curves by their types from the current
    /// position on; a closed figure's line goes back to where the figure
    /// started, and the last point given is the current position all the same
    /// (run 51923981536; Learn's "ending point of the closing line" reads
    /// otherwise). Types that make no figure are ERROR_INVALID_PARAMETER and
    /// draw nothing.
    pub fn poly_draw(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        pts: &[(i32, i32)],
        types: &[u8],
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if pts.len() != types.len() {
            return Err(err::INVALID_PARAMETER);
        }
        let d = Self::device_path(dc, pts);
        let mut start = dc.map.to_device_f(f64::from(dc.cur.0), f64::from(dc.cur.1));
        // A first PT_MOVETO starts a figure in place of the current position.
        let moves = types.first() == Some(&PT_MOVETO);
        let mut path = if moves { Path::default() } else { Self::from_current(dc) };
        let mut i = 0;
        while i < pts.len() {
            match types[i] {
                PT_MOVETO => {
                    path.move_to(d[i]);
                    start = d[i];
                }
                t if t & !PT_CLOSEFIGURE == PT_LINETO || t == PT_BEZIERTO => {
                    if !path.open {
                        path.move_to(start);
                    }
                    if t != PT_BEZIERTO {
                        path.line_to(d[i]);
                    } else {
                        let last = types.get(i + 2).map(|t| t & !PT_CLOSEFIGURE);
                        if last != Some(PT_BEZIERTO) || types[i + 1] != PT_BEZIERTO {
                            return Err(err::INVALID_PARAMETER);
                        }
                        path.curve_to(d[i], d[i + 1], d[i + 2]);
                        i += 2;
                    }
                }
                _ => return Err(err::INVALID_PARAMETER),
            }
            if types[i] & PT_CLOSEFIGURE != 0 {
                path.close();
            }
            i += 1;
        }
        if moves {
            self.end_figure(hdc);
        }
        self.figures(hdc, mem, frames, &path, true, false)?;
        if let Some(&last) = pts.last() {
            self.set_current(hdc, last);
        }
        Ok(())
    }

    /// PolyPolygon (`closed`: filled together by the DC's fill mode) and
    /// PolyPolyline. Each figure has at least two points (Learn).
    pub fn poly_poly(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        polys: &[Vec<(i32, i32)>],
        closed: bool,
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if polys.is_empty() || polys.iter().any(|p| p.len() < 2) {
            return Err(err::INVALID_PARAMETER);
        }
        let mut path = Path::default();
        for p in polys {
            path.add_polyline(&Self::device_path(dc, p), closed);
        }
        self.figures(hdc, mem, frames, &path, false, closed)
    }

    /// ArcTo: a line from the current position to the arc's start and the
    /// arc; its end becomes the current position.
    pub fn arc_to(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        rect: Rect,
        from: (i32, i32),
        to: (i32, i32),
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let rect = rect.normalized();
        if rect.is_empty() {
            return Err(0);
        }
        let joined = Self::join_arc(dc, &self.shape_path(dc, rect, Shape::Arc(Close::Open, from, to)))?;
        self.draw_joined(hdc, mem, frames, joined)
    }

    /// AngleArc: the arc of a circle around `c` from `start` degrees, by
    /// `sweep` degrees counterclockwise; the circle is a logical one.
    #[allow(clippy::too_many_arguments)]
    pub fn angle_arc(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        c: (i32, i32),
        radius: u32,
        start: f32,
        sweep: f32,
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if !start.is_finite() || !sweep.is_finite() || sweep.abs() > MAX_SWEEP || radius > i32::MAX as u32 {
            return Err(err::INVALID_PARAMETER);
        }
        let m = dc.map.matrix();
        let r = f64::from(radius);
        let e = Round {
            c: m.apply(f64::from(c.0), f64::from(c.1)),
            ax: (r * m.m11, r * m.m12),
            ay: (-r * m.m21, -r * m.m22),
        };
        let a = f64::from(start).to_radians();
        let mut arc = Path::default();
        arc.move_to(e.start(a));
        e.arc(&mut arc, a, f64::from(sweep).to_radians());
        let joined = Self::join_arc(dc, &arc)?;
        self.draw_joined(hdc, mem, frames, joined)
    }

    /// A line from the current position to `arc`'s start and `arc`, and the
    /// position it ends at.
    fn join_arc(dc: &Dc, arc: &Path) -> Result<(Path, (i32, i32)), Failed> {
        let mut path = Self::from_current(dc);
        path.line_to(arc.points[0]);
        path.points.extend_from_slice(&arc.points[1..]);
        path.types.extend_from_slice(&arc.types[1..]);
        // The position is whole logical units, and the next line starts
        // there: so does the arc end there.
        let end = path.points.last_mut().expect("points");
        let inv = dc.map.matrix().invert().ok_or(0u32)?;
        let p = inv.apply(end.0, end.1);
        let p = (xform::round(p.0), xform::round(p.1));
        *end = dc.map.to_device_f(f64::from(p.0), f64::from(p.1));
        Ok((path, p))
    }

    fn draw_joined(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        (path, end): (Path, (i32, i32)),
    ) -> Result<(), Failed> {
        self.figures(hdc, mem, frames, &path, true, false)?;
        self.set_current(hdc, end);
        Ok(())
    }

    // ------------------------------------------------------------ paths

    /// BeginPath: a new, empty path; one the DC had goes.
    pub fn begin_path(&mut self, hdc: Handle) -> Result<(), Failed> {
        self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more.path = PathState::Open(Arc::default());
        Ok(())
    }

    /// EndPath. Without BeginPath: ERROR_CAN_NOT_COMPLETE (Wine 11.23's
    /// answer, as for every function here that finds no path).
    pub fn end_path(&mut self, hdc: Handle) -> Result<(), Failed> {
        let p = &mut self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more.path;
        let PathState::Open(open) = p else { return Err(err::CAN_NOT_COMPLETE) };
        *p = PathState::Closed(std::mem::take(open));
        Ok(())
    }

    /// AbortPath: no path.
    pub fn abort_path(&mut self, hdc: Handle) -> Result<(), Failed> {
        self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more.path = PathState::None;
        Ok(())
    }

    /// CloseFigure, in an open path (else ERROR_CAN_NOT_COMPLETE).
    pub fn close_figure(&mut self, hdc: Handle) -> Result<(), Failed> {
        let PathState::Open(p) = &mut self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more.path else {
            return Err(err::CAN_NOT_COMPLETE);
        };
        Arc::make_mut(p).close();
        Ok(())
    }

    /// The closed path (else ERROR_CAN_NOT_COMPLETE); `take` it from the DC.
    fn closed_path(&mut self, hdc: Handle, take: bool) -> Result<Arc<Path>, Failed> {
        let p = &mut self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more.path;
        let PathState::Closed(path) = p else { return Err(err::CAN_NOT_COMPLETE) };
        if !take {
            return Ok(path.clone());
        }
        let path = std::mem::take(path);
        *p = PathState::None;
        Ok(path)
    }

    /// FlattenPath.
    pub fn flatten_path(&mut self, hdc: Handle) -> Result<(), Failed> {
        let p = self.closed_path(hdc, false)?.flattened()?;
        self.dc_mut(hdc).expect("dc").more.path = PathState::Closed(Arc::new(p));
        Ok(())
    }

    /// WidenPath: the outlines of what the selected pen would paint along
    /// the path. A pen a device unit wide or thinner widens to one unit (run
    /// 51923981536), against Learn, which wants a wider or a geometric pen;
    /// that PS_NULL fails with ERROR_CAN_NOT_COMPLETE is inferred.
    pub fn widen_path(&mut self, hdc: Handle) -> Result<(), Failed> {
        let path = self.closed_path(hdc, false)?;
        let dc = self.dc(hdc).expect("dc").clone();
        let pen = self.pen_draw(&dc);
        if pen.null {
            return Err(err::CAN_NOT_COMPLETE);
        }
        let s = pen.stroke(&dc);
        let mut wide = Path::default();
        for (pts, closed) in path.figures()? {
            let room = MAX_POINTS - wide.points.len();
            for outline in raster::widen(&pts, closed, &s, room).ok_or(err::NOT_ENOUGH_MEMORY)? {
                wide.add_polyline(&outline, true);
            }
        }
        self.dc_mut(hdc).expect("dc").more.path = PathState::Closed(Arc::new(wide));
        Ok(())
    }

    /// StrokePath, FillPath and StrokeAndFillPath: the path is used up;
    /// filling closes its open figures (Learn).
    pub fn draw_closed_path(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        stroke: bool,
        fill: bool,
    ) -> Result<(), Failed> {
        self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let mut figures = self.closed_path(hdc, true)?.figures()?;
        if fill {
            figures.iter_mut().for_each(|f| f.1 = true);
        }
        let dc = self.dc(hdc).expect("dc").clone();
        self.draw_figures(hdc, mem, frames, &dc, &figures, stroke, fill)
    }

    /// The device region a closed path encloses by the DC's fill mode, its
    /// open figures closed; the path is used up. An empty path encloses no
    /// region, not an empty one, and that sets no error. Learn does not say
    /// so; it is known only from how Wine 11.23 behaves (D1310).
    fn path_region(&mut self, hdc: Handle) -> Result<Region, Failed> {
        let path = self.closed_path(hdc, true)?;
        let winding = self.dc(hdc).expect("dc").poly_fill == 2;
        if path.points.is_empty() {
            return Err(0);
        }
        let polys = path.figures()?;
        let at = |v: f64| xform::round(v.floor()).clamp(region::MIN_COORD, region::MAX_COORD - 1);
        let bounds = polys.iter().flat_map(|f| &f.0).fold(Rect::default(), |a, p| {
            let (x, y) = (at(p.0), at(p.1));
            a.union(&Rect::new(x, y, x + 1, y + 1))
        });
        polygons(polys.iter().map(|f| f.0.as_slice()), winding, bounds)
    }

    /// PathToRegion.
    pub fn path_to_region(&mut self, hdc: Handle) -> Result<Handle, Failed> {
        let r = self.path_region(hdc)?;
        self.add(Object::Region(r))
    }

    /// SelectClipPath with a RGN_* mode; another is
    /// ERROR_INVALID_PARAMETER and keeps the path. An empty path fails and
    /// leaves the clip as it was ([`Gdi::path_region`]).
    pub fn select_clip_path(&mut self, hdc: Handle, mode: i32) -> Result<(), Failed> {
        self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if !(RGN_AND..=RGN_COPY).contains(&mode) {
            return Err(err::INVALID_PARAMETER);
        }
        let h = self.path_to_region(hdc)?;
        let done = self.select_clip(hdc, h, mode).map(|_| ());
        let _ = self.delete_object(h);
        done
    }

    /// GetPath: the points in logical units, rounded, and their types.
    #[allow(clippy::type_complexity)]
    pub fn path_points(&mut self, hdc: Handle) -> Result<(Vec<(i32, i32)>, Vec<u8>), Failed> {
        let p = self.closed_path(hdc, false)?;
        let inv = self.dc(hdc).expect("dc").map.matrix().invert().ok_or(err::CAN_NOT_COMPLETE)?;
        let pts = p.points.iter().map(|&(x, y)| {
            let q = inv.apply(x, y);
            (xform::round(q.0), xform::round(q.1))
        });
        Ok((pts.collect(), p.types.clone()))
    }
}
