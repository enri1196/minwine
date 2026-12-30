//! Coverage on GDI+'s pixel grid (D744). PixelOffsetMode is GDI+'s
//! default, None: pixel centres have integer coordinates (Learn,
//! `PixelOffsetMode`), so pixel (i, j) is the square from (i − 0.5,
//! j − 0.5) to (i + 0.5, j + 0.5). Anti-aliased coverage is the covered
//! fraction of that square, 0 to 255: exact for an axis-aligned rectangle,
//! zeno's for any other polygon. Without anti-aliasing a rectangle takes
//! the pixels whose centres it contains (left and top edges in, right and
//! bottom out), and a polygon the pixels it covers at least half of
//! (inferred: GDI+'s aliased sampling is not documented).
//!
//! D746 adds shapes in world units drawn through a mapping (the graphics'
//! world transform, page scale and the DC's own mapping): rectangles,
//! ellipses (polygons within 0.01 device pixel, through zeno), stroked lines and stroked
//! rectangle outlines, a pen's width in world units transformed with the
//! geometry or in device pixels.

use gdi::rect::Rect;
use gdi::xform::Matrix;
use zeno::{Command, Fill, Mask, Point};

/// Coverage (0 to 255) of the pixels of `area`, row by row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cov {
    pub area: Rect,
    pub alpha: Vec<u8>,
}

impl Cov {
    /// No pixel covered.
    pub fn empty() -> Cov {
        Cov::default()
    }

    /// `alpha`, `width` by `height` pixels from (`left`, `top`).
    pub fn from_alpha(left: i32, top: i32, width: i32, height: i32, alpha: Vec<u8>) -> Cov {
        debug_assert_eq!(alpha.len(), (width.max(0) * height.max(0)) as usize);
        Cov { area: Rect::new(left, top, left + width, top + height), alpha }
    }

    pub fn is_empty(&self) -> bool {
        self.area.is_empty()
    }

    /// The coverage of pixel (`x`, `y`), 0 outside the area.
    pub fn get(&self, x: i32, y: i32) -> u8 {
        if !self.area.contains(x, y) {
            return 0;
        }
        let k = (y - self.area.top) as usize * self.area.width() as usize + (x - self.area.left) as usize;
        self.alpha[k]
    }

    /// Full where at least half covered, else none: the aliased rule.
    pub fn threshold(&mut self) {
        for a in &mut self.alpha {
            *a = if *a >= 128 { 255 } else { 0 };
        }
    }

    /// Nothing outside `r`.
    pub fn clip_to(&mut self, r: Rect) {
        let w = self.area.width();
        for y in self.area.top..self.area.bottom {
            for x in self.area.left..self.area.right {
                if !r.contains(x, y) {
                    self.alpha[((y - self.area.top) * w + (x - self.area.left)) as usize] = 0;
                }
            }
        }
    }
}

/// A point in device pixels.
pub type Pt = (f64, f64);

/// The pixels a span of device coordinates may touch: those whose squares
/// meet it, within `lo..hi`.
fn pixels(a: f64, b: f64, lo: i32, hi: i32) -> (i32, i32) {
    let first = (a + 0.5).floor().max(f64::from(lo)).min(f64::from(hi));
    let end = (b + 0.5).ceil().max(f64::from(lo)).min(f64::from(hi));
    (first as i32, end.max(first) as i32)
}

/// How much of pixel `i`'s square (i − 0.5 to i + 0.5) lies in `a..b`.
fn overlap(i: i32, a: f64, b: f64) -> f64 {
    let (l, r) = (f64::from(i) - 0.5, f64::from(i) + 0.5);
    (r.min(b) - l.max(a)).clamp(0.0, 1.0)
}

/// A coverage fraction as 0 to 255, rounded to nearest.
fn level(f: f64) -> u8 {
    (f * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// The rectangle from (`x0`, `y0`) to (`x1`, `y1`) (either order), within
/// `limit`.
pub fn rect(x0: f64, y0: f64, x1: f64, y1: f64, aa: bool, limit: Rect) -> Cov {
    let (x0, x1) = (x0.min(x1), x0.max(x1));
    let (y0, y1) = (y0.min(y1), y0.max(y1));
    if !(x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite()) || x0 == x1 || y0 == y1 {
        return Cov::empty();
    }
    if !aa {
        // Centres in [x0, x1) x [y0, y1).
        let c = |v: f64, lo: i32, hi: i32| v.ceil().clamp(f64::from(lo), f64::from(hi)) as i32;
        let (l, r) = (c(x0, limit.left, limit.right), c(x1, limit.left, limit.right));
        let (t, b) = (c(y0, limit.top, limit.bottom), c(y1, limit.top, limit.bottom));
        if l >= r || t >= b {
            return Cov::empty();
        }
        return Cov::from_alpha(l, t, r - l, b - t, vec![255; ((r - l) * (b - t)) as usize]);
    }
    let (l, r) = pixels(x0, x1, limit.left, limit.right);
    let (t, b) = pixels(y0, y1, limit.top, limit.bottom);
    if l >= r || t >= b {
        return Cov::empty();
    }
    let cols: Vec<f64> = (l..r).map(|i| overlap(i, x0, x1)).collect();
    let mut alpha = Vec::with_capacity(((r - l) * (b - t)) as usize);
    for j in t..b {
        let oy = overlap(j, y0, y1);
        alpha.extend(cols.iter().map(|ox| level(ox * oy)));
    }
    Cov::from_alpha(l, t, r - l, b - t, alpha)
}

/// How far outside the pixels it draws a polygon is given to zeno as it is
/// (D1356). zeno walks every row and column that an edge crosses, so a line to
/// a point 2^31 pixels away took it more than a minute, and its 32-bit
/// arithmetic overflows for an edge of 32768 or more of them.
const REACH: f64 = 4096.0;

/// The part of `poly` whose first coordinate is at or past `bound`, in the
/// direction of `sign` (Sutherland and Hodgman's clipping): what lies on that
/// side is wound as before.
fn past(poly: &[Pt], bound: f64, sign: f64) -> Vec<Pt> {
    let depth = |p: Pt| (p.0 - bound) * sign;
    let mut out = Vec::with_capacity(poly.len() + 4);
    let Some(&last) = poly.last() else { return out };
    let mut a = last;
    for &b in poly {
        let (da, db) = (depth(a), depth(b));
        if (da < 0.0) != (db < 0.0) {
            out.push((bound, a.1 + (b.1 - a.1) * (da / (da - db))));
        }
        if db >= 0.0 {
            out.push(b);
        }
        a = b;
    }
    out
}

/// The part of `poly` between `lo` and `hi` in its first coordinate, with its
/// coordinates swapped: twice clips both and puts them back.
fn between(poly: &[Pt], lo: f64, hi: f64) -> Vec<Pt> {
    past(&past(poly, lo, 1.0), hi, -1.0).into_iter().map(|(x, y)| (y, x)).collect()
}

/// The closed polygons through `polys`, filled together by the non-zero
/// rule, within `limit`.
pub fn polygons(polys: &[&[Pt]], aa: bool, limit: Rect) -> Cov {
    filled(polys, Fill::NonZero, aa, limit)
}

/// The closed polygon through `pts` by a `FillMode` (D1623): the winding rule,
/// or the alternate one.
pub fn polygon_by(pts: &[Pt], winding: bool, aa: bool, limit: Rect) -> Cov {
    filled(&[pts], if winding { Fill::NonZero } else { Fill::EvenOdd }, aa, limit)
}

fn filled(polys: &[&[Pt]], rule: Fill, aa: bool, limit: Rect) -> Cov {
    let polys: Vec<&[Pt]> = polys.iter().copied().filter(|p| p.len() >= 3).collect();
    let all = || polys.iter().flat_map(|p| p.iter());
    if polys.is_empty() || all().any(|p| !(p.0.is_finite() && p.1.is_finite())) {
        return Cov::empty();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in all() {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let (l, r) = pixels(x0, x1, limit.left, limit.right);
    let (t, b) = pixels(y0, y1, limit.top, limit.bottom);
    if l >= r || t >= b {
        return Cov::empty();
    }
    // Mask pixel (u, v) is the square from (u, v) to (u + 1, v + 1): the
    // device pixel (l + u, t + v), whose square starts half a pixel before.
    let at = |(x, y): Pt| Point::new((x + 0.5 - f64::from(l)) as f32, (y + 0.5 - f64::from(t)) as f32);
    let (left, right) = (f64::from(l) - REACH, f64::from(r) + REACH);
    let (top, bottom) = (f64::from(t) - REACH, f64::from(b) + REACH);
    let far = x0 < left || x1 > right || y0 < top || y1 > bottom;
    let cut: Vec<Vec<Pt>> =
        polys.iter().filter(|_| far).map(|p| between(&between(p, left, right), top, bottom)).collect();
    let near = polys.iter().copied().filter(|_| !far).chain(cut.iter().map(Vec::as_slice));
    let mut path = Vec::new();
    for p in near.filter(|p| p.len() >= 3) {
        path.push(Command::MoveTo(at(p[0])));
        path.extend(p[1..].iter().map(|&q| Command::LineTo(at(q))));
        path.push(Command::Close);
    }
    let (w, h) = ((r - l) as u32, (b - t) as u32);
    let (alpha, _) = Mask::new(&path[..]).style(rule).size(w, h).render();
    let mut c = Cov::from_alpha(l, t, w as i32, h as i32, alpha);
    if !aa {
        c.threshold();
    }
    c
}

/// The closed polygon through `pts` (non-zero winding), within `limit`.
pub fn polygon(pts: &[Pt], aa: bool, limit: Rect) -> Cov {
    if pts.len() < 3 {
        return Cov::empty();
    }
    polygons(&[pts], aa, limit)
}

/// The segment from `p1` to `p2` stroked `width` device pixels wide (at
/// least one) with flat caps, within `limit`. A segment of no length draws
/// nothing (inferred).
pub fn line(p1: Pt, p2: Pt, width: f64, aa: bool, limit: Rect) -> Cov {
    let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 || !len.is_finite() {
        return Cov::empty();
    }
    let half = width.max(1.0) / 2.0;
    let (nx, ny) = (-dy / len * half, dx / len * half);
    let quad = [(p1.0 + nx, p1.1 + ny), (p2.0 + nx, p2.1 + ny), (p2.0 - nx, p2.1 - ny), (p1.0 - nx, p1.1 - ny)];
    polygon(&quad, aa, limit)
}

/// A rectangle in world units: left, top, width, height.
pub type Rf = (f64, f64, f64, f64);

/// A pen's width (D746): in world units, transformed with the geometry
/// (a pen of unit World), or in device pixels (any other unit, converted
/// by the resolution already). 0 is one device pixel either way (Learn).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    World(f64),
    Device(f64),
}

/// The rectangle from (`x`, `y`) to (`x + w`, `y + h`) in world units
/// through `m`: exact when `m` keeps axes, by zeno otherwise. A width or
/// height of 0 or less draws nothing.
pub fn fill_rect((x, y, w, h): Rf, m: &Matrix, aa: bool, limit: Rect) -> Cov {
    if !(w > 0.0 && h > 0.0) {
        return Cov::empty();
    }
    let c = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(px, py)| m.apply(px, py));
    if m.axis_aligned() { rect(c[0].0, c[0].1, c[2].0, c[2].1, aa, limit) } else { polygon(&c, aa, limit) }
}

/// How far an ellipse's polygon may stray inside the ellipse, in device
/// pixels.
const ELLIPSE_TOLERANCE: f64 = 0.01;

/// The ellipse inscribed in the rectangle from (`x`, `y`) to (`x + w`,
/// `y + h`) in world units, through `m` (D746): a polygon on the ellipse
/// with enough vertices to stay within [`ELLIPSE_TOLERANCE`] device pixels
/// of it, transformed exactly. A width or height of 0 or less, or a
/// mapping that flattens it, draws nothing.
pub fn ellipse((x, y, w, h): Rf, m: &Matrix, aa: bool, limit: Rect) -> Cov {
    if !(w > 0.0 && h > 0.0) || m.determinant() == 0.0 {
        return Cov::empty();
    }
    let (rx, ry) = (w / 2.0, h / 2.0);
    let (cx, cy) = (x + rx, y + ry);
    // The largest device radius is at most the sum of the mapped semi-axes.
    let r = (rx * m.m11).hypot(rx * m.m12) + (ry * m.m21).hypot(ry * m.m22);
    if !r.is_finite() {
        return Cov::empty();
    }
    let step = if r > ELLIPSE_TOLERANCE { (1.0 - ELLIPSE_TOLERANCE / r).acos() * 2.0 } else { 1.0 };
    let n = ((std::f64::consts::TAU / step).ceil() as usize).clamp(16, 1 << 14);
    let pts: Vec<Pt> = (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            m.apply(cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect();
    polygon(&pts, aa, limit)
}

/// The quad of the segment `a` to `b` stroked `half` either side, its ends
/// extended by `ext` along it; `None` for a segment of no length.
fn quad(a: Pt, b: Pt, half: f64, ext: f64) -> Option<[Pt; 4]> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 || !len.is_finite() {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (a, b) = ((a.0 - ux * ext, a.1 - uy * ext), (b.0 + ux * ext, b.1 + uy * ext));
    let (nx, ny) = (-uy * half, ux * half);
    Some([(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)])
}

/// How wide a world-unit stroke of `half` either side of the direction
/// (`dx`, `dy`) comes out in device pixels through `m`'s linear part.
fn device_width(m: &Matrix, dx: f64, dy: f64, half: f64) -> f64 {
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        return 0.0;
    }
    let (nx, ny) = (-dy / len * half, dx / len * half);
    let d = (dx * m.m11 + dy * m.m21, dx * m.m12 + dy * m.m22);
    let v = (nx * m.m11 + ny * m.m21, nx * m.m12 + ny * m.m22);
    let dl = (d.0 * d.0 + d.1 * d.1).sqrt();
    if dl == 0.0 { 0.0 } else { 2.0 * (d.0 * v.1 - d.1 * v.0).abs() / dl }
}

/// The segment from `p1` to `p2` (world units) through `m`, stroked with
/// flat caps (D744, D746): a World width is built in world space and
/// transformed, a device width around the mapped segment; under one device
/// pixel it draws one pixel wide. A segment of no length draws nothing.
pub fn stroke(p1: Pt, p2: Pt, width: Width, m: &Matrix, aa: bool, limit: Rect) -> Cov {
    let (d1, d2) = (m.apply(p1.0, p1.1), m.apply(p2.0, p2.1));
    match width {
        Width::World(w) if w > 0.0 => {
            let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
            if device_width(m, dx, dy, w / 2.0) < 1.0 {
                return line(d1, d2, 1.0, aa, limit);
            }
            match quad(p1, p2, w / 2.0, 0.0) {
                Some(q) => polygon(&q.map(|(x, y)| m.apply(x, y)), aa, limit),
                None => Cov::empty(),
            }
        }
        Width::World(_) => line(d1, d2, 1.0, aa, limit),
        Width::Device(w) => line(d1, d2, w, aa, limit),
    }
}

/// `outer` less `inner`, pixel by pixel (`inner` inside `outer`).
fn minus(mut outer: Cov, inner: &Cov) -> Cov {
    let w = outer.area.width();
    for y in outer.area.top..outer.area.bottom {
        for x in outer.area.left..outer.area.right {
            let k = ((y - outer.area.top) * w + (x - outer.area.left)) as usize;
            outer.alpha[k] = outer.alpha[k].saturating_sub(inner.get(x, y));
        }
    }
    outer
}

/// The outline of the rectangle from (`x`, `y`) to (`x + w`, `y + h`)
/// (world units) through `m`, the pen centred on its edges with mitred
/// corners (D746): the outer rectangle grown by half the width less the
/// inner one shrunk by it. Exact when `m` keeps axes; otherwise the four
/// edges, each extended by half the width, filled together. A negative
/// width or height draws nothing.
pub fn frame((x, y, w, h): Rf, width: Width, m: &Matrix, aa: bool, limit: Rect) -> Cov {
    if !(w >= 0.0 && h >= 0.0) {
        return Cov::empty();
    }
    let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    // Half the stroke either side of each edge, in device pixels along each
    // device axis when `m` keeps axes.
    let (hx, hy, world_half) = match width {
        Width::World(pw) if pw > 0.0 => {
            let half = pw / 2.0;
            ((half * m.m11.abs()).max(0.5), (half * m.m22.abs()).max(0.5), Some(half))
        }
        Width::World(_) => (0.5, 0.5, None),
        Width::Device(pw) => (pw.max(1.0) / 2.0, pw.max(1.0) / 2.0, None),
    };
    if m.axis_aligned() {
        let (a, b) = (m.apply(x, y), m.apply(x + w, y + h));
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let outer = rect(x0 - hx, y0 - hy, x1 + hx, y1 + hy, aa, limit);
        if outer.is_empty() || x1 - x0 <= 2.0 * hx || y1 - y0 <= 2.0 * hy {
            return outer;
        }
        let inner = rect(x0 + hx, y0 + hy, x1 - hx, y1 - hy, aa, limit);
        return minus(outer, &inner);
    }
    let det = m.determinant().abs().sqrt();
    let (outer, inner) = match world_half {
        // The rectangles in world space, mitred by construction, mapped.
        Some(half) if 2.0 * half * det >= 1.0 => {
            let grow = |d: f64| [(x - d, y - d), (x + w + d, y - d), (x + w + d, y + h + d), (x - d, y + h + d)];
            let o = grow(half).map(|(px, py)| m.apply(px, py));
            let i = (w > 2.0 * half && h > 2.0 * half).then(|| grow(-half).map(|(px, py)| m.apply(px, py)));
            (o, i)
        }
        // The mapped parallelogram offset by the device width, mitred.
        _ => {
            let d = corners.map(|(px, py)| m.apply(px, py));
            let half = hx.max(0.5);
            match offset(&d, half) {
                Some(o) => (o, offset(&d, -half)),
                None => return Cov::empty(),
            }
        }
    };
    match inner {
        Some(mut i) => {
            // The hole runs the other way round.
            i.reverse();
            polygons(&[&outer[..], &i[..]], aa, limit)
        }
        None => polygon(&outer, aa, limit),
    }
}

/// The convex quadrilateral `p` with each edge moved `d` outward (inward
/// for a negative `d`), corners mitred; `None` when it is degenerate or an
/// inward move turns it inside out.
fn offset(p: &[Pt; 4], d: f64) -> Option<[Pt; 4]> {
    let area: f64 = (0..4).map(|i| p[i].0 * p[(i + 1) % 4].1 - p[(i + 1) % 4].0 * p[i].1).sum::<f64>() / 2.0;
    if area == 0.0 || !area.is_finite() {
        return None;
    }
    // Outward is to the right of each edge for a positive (y-down
    // clockwise) area.
    let side = if area > 0.0 { -1.0 } else { 1.0 };
    let line = |i: usize| -> Option<(Pt, Pt)> {
        let (a, b) = (p[i], p[(i + 1) % 4]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len == 0.0 {
            return None;
        }
        let (nx, ny) = (dy / len * d * -side, -dx / len * d * -side);
        Some(((a.0 + nx, a.1 + ny), (dx, dy)))
    };
    let mut out = [(0.0, 0.0); 4];
    for (i, o) in out.iter_mut().enumerate() {
        let ((a, u), (b, v)) = (line((i + 3) % 4)?, line(i)?);
        let den = u.0 * v.1 - u.1 * v.0;
        if den == 0.0 {
            return None;
        }
        let t = ((b.0 - a.0) * v.1 - (b.1 - a.1) * v.0) / den;
        *o = (a.0 + u.0 * t, a.1 + u.1 * t);
    }
    // Inside out: the area changed sign or the edges reversed.
    let new: f64 = (0..4).map(|i| out[i].0 * out[(i + 1) % 4].1 - out[(i + 1) % 4].0 * out[i].1).sum::<f64>() / 2.0;
    let same = (0..4).all(|i| {
        let (e, f) = (
            (p[(i + 1) % 4].0 - p[i].0, p[(i + 1) % 4].1 - p[i].1),
            (out[(i + 1) % 4].0 - out[i].0, out[(i + 1) % 4].1 - out[i].1),
        );
        e.0 * f.0 + e.1 * f.1 > 0.0
    });
    (new * area > 0.0 && same).then_some(out)
}

#[cfg(test)]
mod tests;
