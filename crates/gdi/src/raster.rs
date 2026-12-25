//! Rasterizing lines and shapes into pixel rows (D438), in device
//! coordinates. A pixel is the integer point it is named by:
//!
//! - cosmetic lines step along their major axis and take the nearest pixel
//!   on the minor axis, a tie going to the smaller coordinate, and leave
//!   out their last point (Learn, LineTo: "draws a line from the current
//!   position up to, but not including, the specified point"; the tie rule
//!   is what Wine 11.22's DIB engine draws, which `gdi_draw` records);
//! - filled areas (polygons, wide strokes) take the pixels inside, a pixel
//!   on a left or top edge in and on a right or bottom edge out, so a
//!   polygon of corners (0,0) and (10,10) fills 10 by 10 pixels;
//! - ellipses and rounded rectangles are the pixels within the shape
//!   through the outermost pixels' points, half a pixel beyond.
//!
//! Every function draws only within `limit` (the clip's bounds), so a
//! shape far larger than the surface costs what its visible part does.

use crate::rect::Rect;
use crate::region::{Bands, MAX_RECTS, Region, TooLarge};
use std::collections::BTreeMap;

/// Pixel rows: row `y` covers spans `[x0, x1)`.
pub type Rows = BTreeMap<i32, Vec<(i32, i32)>>;

pub fn add_span(rows: &mut Rows, y: i32, x0: i32, x1: i32) {
    if x0 < x1 {
        rows.entry(y).or_default().push((x0, x1));
    }
}

pub fn region(rows: &Rows) -> Region {
    Region::from_rows(rows)
}

/// `num / den` (den > 0) to the nearest integer, a half going down.
fn div_nearest(num: i64, den: i64) -> i64 {
    (2 * num + den - 1).div_euclid(2 * den)
}

/// The indices `i` in `0..n` with `start + i * step` in `[lo, hi)`.
fn index_range(start: i64, step: i64, lo: i64, hi: i64, n: i64) -> (i64, i64) {
    let (a, b) = if step > 0 { (lo - start, hi - start) } else { (start - hi + 1, start - lo + 1) };
    (a.max(0), b.min(n))
}

/// The pixels of a cosmetic line from `p0` toward `p1`, its last point left
/// out, within `limit`: `f(x, y, i)` with `i` the pixel's index along the
/// line (styles count it).
pub fn line(p0: (i32, i32), p1: (i32, i32), limit: Rect, f: &mut dyn FnMut(i32, i32, u64)) {
    let (x0, y0) = (i64::from(p0.0), i64::from(p0.1));
    let (dx, dy) = (i64::from(p1.0) - x0, i64::from(p1.1) - y0);
    let (adx, ady) = (dx.abs(), dy.abs());
    let n = adx.max(ady);
    if n == 0 || limit.is_empty() {
        return;
    }
    let (l, t, r, b) = (i64::from(limit.left), i64::from(limit.top), i64::from(limit.right), i64::from(limit.bottom));
    if adx >= ady {
        let sx = dx.signum();
        let (lo, hi) = index_range(x0, sx, l, r, n);
        for i in lo..hi {
            let y = y0 + div_nearest(i * dy, adx);
            if y >= t && y < b {
                f((x0 + i * sx) as i32, y as i32, i as u64);
            }
        }
    } else {
        let sy = dy.signum();
        let (lo, hi) = index_range(y0, sy, t, b, n);
        for i in lo..hi {
            let x = x0 + div_nearest(i * dx, ady);
            if x >= l && x < r {
                f(x as i32, (y0 + i * sy) as i32, i as u64);
            }
        }
    }
}

/// The smallest integer at or above `v` (a hair of rounding error below an
/// integer counts as the integer).
fn ceil(v: f64) -> i64 {
    (v - 1e-7).ceil() as i64
}

fn clamp_i32(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// What making a region may take: rectangles in it, and edges looked at over
/// all its bands. What takes more is refused when it gets there, so neither
/// the memory nor the time goes further.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    pub rects: usize,
    pub steps: u64,
}

impl Work {
    /// Drawing: its `limit` is the surface's, and bounds it.
    pub const DRAWING: Work = Work { rects: usize::MAX, steps: u64::MAX };
    /// A region a program makes, whose coordinates are up to 2^28 apart:
    /// 16 MiB of rectangles.
    pub const REGION: Work = Work { rects: MAX_RECTS, steps: 1 << 26 };
}

/// A side of a polygon, from its upper end.
struct Edge {
    at: (f64, f64),
    dx: f64,
    dy: f64,
    /// 1 when it goes down, -1 when it goes up.
    dir: i32,
    /// Its first pixel on the current row, up to the row `until`.
    x: i32,
    until: i64,
    /// The rows it crosses, `[from, to)`.
    from: i64,
    to: i64,
}

impl Edge {
    fn new(a: (f64, f64), b: (f64, f64)) -> Option<Edge> {
        if a.1 == b.1 || !(a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()) {
            return None;
        }
        let (lo, hi, dir) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
        let (from, to) = (lo.1.ceil() as i64, hi.1.ceil() as i64);
        Some(Edge { at: lo, dx: hi.0 - lo.0, dy: hi.1 - lo.1, dir, x: 0, until: i64::MIN, from, to })
    }

    /// Its first pixel on row `y`, within `limit`.
    fn pixel(&self, y: i64, limit: &Rect) -> i32 {
        let x = self.at.0 + (y as f64 - self.at.1) * self.dx / self.dy;
        ceil(x).clamp(i64::from(limit.left), i64::from(limit.right)) as i32
    }
}

/// What takes the bands of [`sweep`]; `false` ends it.
type Take<'a> = dyn FnMut(i32, i32, &[(i32, i32)]) -> bool + 'a;

/// Fill polygons (each closed implicitly) by the even-odd rule (ALTERNATE)
/// or the nonzero winding rule (WINDING), from the top: `band` gets rows
/// `[y0, y1)` that all cover the same spans, sorted and not touching.
/// `false` when `band` ended it or it took more than `steps`.
fn sweep<'a>(
    polys: impl Iterator<Item = &'a [(f64, f64)]>,
    winding: bool,
    limit: Rect,
    mut steps: u64,
    band: &mut Take,
) -> bool {
    let mut edges: Vec<Edge> = Vec::new();
    let mut ymax = f64::NEG_INFINITY;
    for p in polys {
        for (i, &a) in p.iter().enumerate() {
            let b = p[(i + 1) % p.len()];
            if let Some(e) = Edge::new(a, b) {
                ymax = ymax.max(a.1).max(b.1);
                edges.push(e);
            }
        }
    }
    if edges.is_empty() || limit.is_empty() {
        return true;
    }
    edges.sort_unstable_by_key(|e| e.from);
    let bottom = ceil(ymax).min(i64::from(limit.bottom));
    let mut y = i64::from(limit.top);
    // Those that cross row `y`, and the first that starts below it.
    let (mut active, mut next) = (Vec::<usize>::new(), 0);
    let (mut xs, mut spans) = (Vec::<(i32, i32)>::new(), Vec::<(i32, i32)>::new());
    loop {
        if active.is_empty() {
            let Some(e) = edges.get(next) else { return true };
            y = y.max(e.from);
        }
        if y >= bottom {
            return true;
        }
        while edges.get(next).is_some_and(|e| e.from <= y) {
            if edges[next].to > y {
                active.push(next);
            }
            next += 1;
        }
        let Some(left) = steps.checked_sub(active.len() as u64 + 1) else { return false };
        steps = left;
        // The rows down to where an edge starts, ends or moves by a pixel
        // are equal: only the pixels the edges are on count, not their order
        // within one.
        let mut end = edges.get(next).map_or(bottom, |e| e.from.min(bottom));
        xs.clear();
        for &i in &active {
            let e = &mut edges[i];
            if e.until <= y {
                e.x = e.pixel(y, &limit);
                e.until = next_change(y, e.to, |y| e.pixel(y, &limit));
            }
            end = end.min(e.until);
            xs.push((e.x, e.dir));
        }
        xs.sort_unstable();
        spans.clear();
        let mut count = 0;
        for (k, w) in xs.windows(2).enumerate() {
            count += w[0].1;
            let inside = if winding { count != 0 } else { k % 2 == 0 };
            let (a, b) = (w[0].0, w[1].0);
            if inside && a < b {
                match spans.last_mut() {
                    Some(last) if last.1 == a => last.1 = b,
                    _ => spans.push((a, b)),
                }
            }
        }
        if !spans.is_empty() && !band(y as i32, end as i32, &spans) {
            return false;
        }
        y = end;
        active.retain(|&i| edges[i].to > y);
    }
}

/// Fill polygons (each closed implicitly) by the even-odd rule
/// (ALTERNATE) or the nonzero winding rule (WINDING).
pub fn polygon(polys: &[Vec<(f64, f64)>], winding: bool, limit: Rect, rows: &mut Rows) {
    sweep(polys.iter().map(Vec::as_slice), winding, limit, u64::MAX, &mut |y0, y1, spans| {
        for y in y0..y1 {
            spans.iter().for_each(|&(a, b)| add_span(rows, y, a, b));
        }
        true
    });
}

/// [`polygon`] as a region, unless it takes more than `work`.
pub fn polygon_region<'a>(
    polys: impl Iterator<Item = &'a [(f64, f64)]>,
    winding: bool,
    limit: Rect,
    work: Work,
) -> Option<Region> {
    let mut out = Bands::default();
    let done = sweep(polys, winding, limit, work.steps, &mut |y0, y1, spans| {
        out.push(y0, y1, spans);
        out.count() <= work.rects
    });
    done.then(|| out.region())
}

/// The first row after `y` and before `end` where `f` is not what it is at
/// `y`, else `end`. `f` changes one way only over these rows, so a long run
/// of equal ones takes few looks.
fn next_change<T: PartialEq>(y: i64, end: i64, f: impl Fn(i64) -> T) -> i64 {
    let now = f(y);
    let (mut same, mut other, mut step) = (y, end, 1);
    while same + step < end {
        if f(same + step) != now {
            other = same + step;
            break;
        }
        same += step;
        step *= 2;
    }
    while other - same > 1 {
        let mid = same + (other - same) / 2;
        if f(mid) == now { same = mid } else { other = mid }
    }
    other
}

/// The bands of [`rounded`]: each its rows `[y0, y1)` and its span.
fn rounded_bands(
    (l, t, r, b): (f64, f64, f64, f64),
    (rx, ry): (f64, f64),
    e: f64,
    limit: Rect,
    band: &mut dyn FnMut(i32, i32, (i32, i32)) -> bool,
) -> bool {
    let (l, t, r, b) = (l - e, t - e, r + e, b + e);
    if r < l || b < t {
        return true;
    }
    let rx = (rx + e).clamp(0.0, (r - l) / 2.0);
    let ry = (ry + e).clamp(0.0, (b - t) / 2.0);
    let y0 = (t - 1e-7).ceil().max(f64::from(limit.top)) as i64;
    let y1 = (b + 1e-7).floor().min(f64::from(limit.bottom) - 1.0) as i64 + 1;
    if y0 >= y1 {
        return true;
    }
    let span = |y: i64| {
        let yf = y as f64;
        let dy = if yf < t + ry {
            t + ry - yf
        } else if yf > b - ry {
            yf - (b - ry)
        } else {
            0.0
        };
        let inset = if dy > 0.0 && ry > 0.0 {
            let q = 1.0 - (dy / ry) * (dy / ry);
            if q < 0.0 {
                return None;
            }
            rx - rx * q.sqrt()
        } else {
            0.0
        };
        let a = ((l + inset) - 1e-7).ceil().max(f64::from(limit.left));
        let z = ((r - inset) + 1e-7).floor().min(f64::from(limit.right) - 1.0);
        (a <= z).then_some((a as i32, z as i32 + 1))
    };
    // The upper corners' rows, the straight sides' and the lower corners':
    // over each of the three the span only grows or only shrinks.
    let upper = ((t + ry).ceil() as i64).clamp(y0, y1);
    let lower = ((b - ry).floor() as i64 + 1).clamp(upper, y1);
    for (mut y, end) in [(y0, upper), (upper, lower), (lower, y1)] {
        while y < end {
            let next = next_change(y, end, span);
            if span(y).is_some_and(|s| !band(y as i32, next as i32, s)) {
                return false;
            }
            y = next;
        }
    }
    true
}

/// A rounded rectangle whose outermost points are `l..=r` by `t..=b`
/// grown by `e`, with corner radii `rx`, `ry` (grown by `e` too); an
/// ellipse when the radii are half the size. The pixels on or within it.
#[allow(clippy::too_many_arguments)]
pub fn rounded(l: f64, t: f64, r: f64, b: f64, rx: f64, ry: f64, e: f64, limit: Rect, rows: &mut Rows) {
    rounded_bands((l, t, r, b), (rx, ry), e, limit, &mut |y0, y1, (a, z)| {
        (y0..y1).for_each(|y| add_span(rows, y, a, z));
        true
    });
}

/// [`rounded`] as a region, unless it takes more than `work`.
pub fn rounded_region(
    size: (f64, f64, f64, f64),
    radii: (f64, f64),
    e: f64,
    limit: Rect,
    work: Work,
) -> Option<Region> {
    let mut out = Bands::default();
    let done = rounded_bands(size, radii, e, limit, &mut |y0, y1, s| {
        out.push(y0, y1, &[s]);
        out.count() <= work.rects
    });
    done.then(|| out.region())
}

/// The pixels of `rows` with a 4-neighbour outside: a one-pixel outline
/// of a filled shape, made for drawing within `limit`.
pub fn boundary(rows: &Rows, limit: &Rect) -> Result<Region, TooLarge> {
    let r = region(rows);
    let mut inner = r.clone();
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        inner = inner.intersect_on(&r.offset(dx, dy), limit)?;
    }
    r.subtract_on(&inner, limit)
}

/// End caps of geometric pens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Round,
    Square,
    Flat,
}

/// Joins of geometric pens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    Round,
    Bevel,
    Miter,
}

/// A wide pen's outline: width in device units, caps, joins and the miter
/// limit (SetMiterLimit's default 10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f64,
    pub cap: Cap,
    pub join: Join,
    pub miter: f64,
}

fn disk(c: (f64, f64), radius: f64, limit: Rect, rows: &mut Rows) {
    let y0 = ceil(c.1 - radius).max(i64::from(limit.top));
    let y1 = ceil(c.1 + radius).min(i64::from(limit.bottom));
    for y in y0..y1 {
        let dy = y as f64 - c.1;
        let q = radius * radius - dy * dy;
        if q < 0.0 {
            continue;
        }
        let h = q.sqrt();
        let a = ceil(c.0 - h).max(i64::from(limit.left));
        let b = ceil(c.0 + h).min(i64::from(limit.right));
        add_span(rows, y as i32, clamp_i32(a), clamp_i32(b));
    }
}

/// The area a wide pen covers along `points` (closed: back to the first),
/// each part filled once, so a ROP applies to every pixel once.
pub fn stroke(points: &[(f64, f64)], closed: bool, s: &Stroke, limit: Rect, rows: &mut Rows) {
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(points.len() + 1);
    for &p in points {
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    if closed && pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    let h = s.width / 2.0;
    if pts.len() == 1 {
        if s.cap == Cap::Round {
            disk(pts[0], h, limit, rows);
        } else if s.cap == Cap::Square {
            let p = pts[0];
            polygon(
                &[vec![(p.0 - h, p.1 - h), (p.0 + h, p.1 - h), (p.0 + h, p.1 + h), (p.0 - h, p.1 + h)]],
                false,
                limit,
                rows,
            );
        }
        return;
    }
    let n = pts.len();
    let segs = if closed { n } else { n - 1 };
    let dir = |i: usize| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        ((b.0 - a.0) / len, (b.1 - a.1) / len)
    };
    let mut polys: Vec<Vec<(f64, f64)>> = Vec::new();
    for i in 0..segs {
        let (mut a, mut b) = (pts[i], pts[(i + 1) % n]);
        let u = dir(i);
        let nrm = (-u.1 * h, u.0 * h);
        if !closed && s.cap == Cap::Square {
            if i == 0 {
                a = (a.0 - u.0 * h, a.1 - u.1 * h);
            }
            if i == segs - 1 {
                b = (b.0 + u.0 * h, b.1 + u.1 * h);
            }
        }
        polys.push(vec![
            (a.0 + nrm.0, a.1 + nrm.1),
            (b.0 + nrm.0, b.1 + nrm.1),
            (b.0 - nrm.0, b.1 - nrm.1),
            (a.0 - nrm.0, a.1 - nrm.1),
        ]);
    }
    // Joins at the vertices between two segments.
    let joins: Vec<usize> = if closed { (0..n).collect() } else { (1..n - 1).collect() };
    for v in joins {
        let p = pts[v];
        let (u1, u2) = (dir((v + n - 1) % n), dir(v % n));
        match s.join {
            Join::Round => disk(p, h, limit, rows),
            Join::Bevel | Join::Miter => {
                for sign in [1.0, -1.0] {
                    let n1 = (-u1.1 * h * sign, u1.0 * h * sign);
                    let n2 = (-u2.1 * h * sign, u2.0 * h * sign);
                    let (p1, p2) = ((p.0 + n1.0, p.1 + n1.1), (p.0 + n2.0, p.1 + n2.1));
                    let cross = u1.0 * u2.1 - u1.1 * u2.0;
                    let mut poly = vec![p, p1, p2];
                    if s.join == Join::Miter && cross.abs() > 1e-12 {
                        // p1 + t * u1 = p2 + k * u2.
                        let t = ((p2.0 - p1.0) * u2.1 - (p2.1 - p1.1) * u2.0) / cross;
                        let m = (p1.0 + t * u1.0, p1.1 + t * u1.1);
                        let len = ((m.0 - p.0).powi(2) + (m.1 - p.1).powi(2)).sqrt();
                        if t >= 0.0 && len <= s.miter * h {
                            poly = vec![p, p1, m, p2];
                        }
                    }
                    polys.push(poly);
                }
            }
        }
    }
    if !closed && s.cap == Cap::Round {
        disk(pts[0], h, limit, rows);
        disk(pts[n - 1], h, limit, rows);
    }
    for p in polys {
        polygon(&[p], true, limit, rows);
    }
}

/// The outlines a wide pen makes of `points` (WidenPath): one for an open
/// line, the two sides of a closed one. `None` when they take more than
/// `room` points.
pub fn widen(points: &[(f64, f64)], closed: bool, s: &Stroke, room: usize) -> Option<Vec<Vec<(f64, f64)>>> {
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for &p in points {
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    if closed && pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    let h = s.width / 2.0;
    if pts.len() < 2 {
        let Some(&p) = pts.first() else { return Some(Vec::new()) };
        let mut o = Vec::new();
        match s.cap {
            Cap::Round => {
                turn(p, (h, 0.0), (-h, 0.0), &mut o);
                turn(p, (-h, 0.0), (h, 0.0), &mut o);
            }
            Cap::Square => o.extend([(p.0 - h, p.1 - h), (p.0 + h, p.1 - h), (p.0 + h, p.1 + h), (p.0 - h, p.1 + h)]),
            Cap::Flat => return Some(Vec::new()),
        }
        return (o.len() <= room).then(|| vec![o]);
    }
    let mut back = pts.clone();
    back.reverse();
    if closed {
        let one = side(&pts, true, s, room)?;
        let other = side(&back, true, s, room - one.len())?;
        return Some(vec![one, other]);
    }
    let mut o = side(&pts, false, s, room)?;
    end_cap(&pts, s, &mut o);
    o.extend(side(&back, false, s, room.checked_sub(o.len())?)?);
    end_cap(&back, s, &mut o);
    (o.len() <= room).then(|| vec![o])
}

fn unit(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    ((b.0 - a.0) / len, (b.1 - a.1) / len)
}

/// The points of the arc around `c` from `c + a` clockwise (on the screen)
/// to `c + b`, within a quarter of a unit of it.
fn turn(c: (f64, f64), a: (f64, f64), b: (f64, f64), out: &mut Vec<(f64, f64)>) {
    let r = a.0.hypot(a.1);
    let from = a.1.atan2(a.0);
    let sweep = (b.1.atan2(b.0) - from).rem_euclid(std::f64::consts::TAU);
    let step = 2.0 * (1.0 - (0.25 / r).min(1.0)).acos();
    let n = (sweep / step).ceil().max(1.0) as u32;
    out.extend((0..=n).map(|k| {
        let t = from + sweep * f64::from(k) / f64::from(n);
        (c.0 + r * t.cos(), c.1 + r * t.sin())
    }));
}

/// The left side of a line, half the pen's width away, with its joins;
/// `None` when it takes more than `room` points.
fn side(pts: &[(f64, f64)], closed: bool, s: &Stroke, room: usize) -> Option<Vec<(f64, f64)>> {
    let (n, h) = (pts.len(), s.width / 2.0);
    let left = |u: (f64, f64)| (u.1 * h, -u.0 * h);
    let add = |p: (f64, f64), d: (f64, f64)| (p.0 + d.0, p.1 + d.1);
    let mut o = Vec::new();
    for i in 0..n {
        if o.len() > room {
            return None;
        }
        let p = pts[i];
        let (before, after) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
        if !closed && (i == 0 || i + 1 == n) {
            o.push(add(p, left(if i == 0 { unit(p, after) } else { unit(before, p) })));
            continue;
        }
        let (u1, u2) = (unit(before, p), unit(p, after));
        let (d1, d2) = (left(u1), left(u2));
        let (p1, p2) = (add(p, d1), add(p, d2));
        let cross = u1.0 * u2.1 - u1.1 * u2.0;
        let straight = cross.abs() < 1e-12;
        if straight && u1.0 * u2.0 + u1.1 * u2.1 > 0.0 {
            o.push(p1);
            continue;
        }
        // Where the two sides meet: `t` along the first from `p1`.
        let t = if straight { 0.0 } else { ((p2.0 - p1.0) * u2.1 - (p2.1 - p1.1) * u2.0) / cross };
        let meet = (p1.0 + t * u1.0, p1.1 + t * u1.1);
        let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        if !straight && cross < 0.0 {
            // The inside of the bend.
            if -t <= far(before, p) && -t <= far(after, p) {
                o.push(meet);
            } else {
                o.extend([p1, p, p2]);
            }
            continue;
        }
        match s.join {
            Join::Round => turn(p, d1, d2, &mut o),
            Join::Miter if !straight && far(meet, p) <= s.miter * h => o.push(meet),
            _ => o.extend([p1, p2]),
        }
    }
    (o.len() <= room).then_some(o)
}

/// The cap after the last point of `pts`, from its left side to its right.
fn end_cap(pts: &[(f64, f64)], s: &Stroke, o: &mut Vec<(f64, f64)>) {
    let (h, n) = (s.width / 2.0, pts.len());
    let (p, u) = (pts[n - 1], unit(pts[n - 2], pts[n - 1]));
    let d = (u.1 * h, -u.0 * h);
    match s.cap {
        Cap::Round => turn(p, d, (-d.0, -d.1), o),
        Cap::Square => {
            let e = (p.0 + u.0 * h, p.1 + u.1 * h);
            o.extend([(e.0 + d.0, e.1 + d.1), (e.0 - d.0, e.1 - d.1)]);
        }
        Cap::Flat => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Rect = Rect { left: -100, top: -100, right: 100, bottom: 100 };

    fn pixels(p0: (i32, i32), p1: (i32, i32)) -> Vec<(i32, i32)> {
        let mut v = Vec::new();
        line(p0, p1, ALL, &mut |x, y, _| v.push((x, y)));
        v
    }

    #[test]
    fn lines_leave_out_their_end_and_round_ties_down() {
        // What gdi_draw records (Wine 11.22's DIB engine).
        assert_eq!(pixels((1, 1), (9, 5)), [(1, 1), (2, 1), (3, 2), (4, 2), (5, 3), (6, 3), (7, 4), (8, 4)]);
        assert_eq!(pixels((9, 5), (1, 1)), [(9, 5), (8, 4), (7, 4), (6, 3), (5, 3), (4, 2), (3, 2), (2, 1)]);
        assert_eq!(pixels((1, 5), (9, 1))[..3], [(1, 5), (2, 4), (3, 4)]);
        assert_eq!(pixels((5, 9), (1, 1))[..3], [(5, 9), (4, 8), (4, 7)]);
        assert_eq!(pixels((0, 0), (3, 1)), [(0, 0), (1, 0), (2, 1)]);
        assert_eq!(pixels((3, 0), (0, 1)), [(3, 0), (2, 0), (1, 1)]);
        assert!(pixels((4, 4), (4, 4)).is_empty());
        let mut v = Vec::new();
        line((-1_000_000, 3), (1_000_000, 3), Rect::new(0, 0, 5, 5), &mut |x, y, _| v.push((x, y)));
        assert_eq!(v, [(0, 3), (1, 3), (2, 3), (3, 3), (4, 3)]);
    }

    #[test]
    fn polygons_fill_left_and_top_edges_by_either_rule() {
        let mut rows = Rows::new();
        polygon(&[vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]], false, ALL, &mut rows);
        assert_eq!(region(&rows).rects(), &[Rect::new(0, 0, 10, 10)]);
        // A square drawn twice the same way: even-odd empties it, winding
        // keeps it.
        let sq = vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        let (mut a, mut w) = (Rows::new(), Rows::new());
        polygon(&[sq.clone(), sq.clone()], false, ALL, &mut a);
        polygon(&[sq.clone(), sq], true, ALL, &mut w);
        assert!(region(&a).is_empty());
        assert_eq!(region(&w).rects(), &[Rect::new(0, 0, 4, 4)]);
    }

    /// One row of polygons by looking at every edge: what `sweep` has to
    /// give while it jumps over equal rows.
    fn row(polys: &[Vec<(f64, f64)>], winding: bool, limit: Rect, y: i32, rows: &mut Rows) {
        let yf = f64::from(y);
        let mut xs: Vec<(f64, i32)> = Vec::new();
        for p in polys {
            for (i, &a) in p.iter().enumerate() {
                let b = p[(i + 1) % p.len()];
                let (lo, hi, dir) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
                if yf >= lo.1 && yf < hi.1 {
                    xs.push((lo.0 + (yf - lo.1) * (hi.0 - lo.0) / (hi.1 - lo.1), dir));
                }
            }
        }
        xs.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut count = 0;
        for (k, w) in xs.windows(2).enumerate() {
            count += w[0].1;
            if if winding { count != 0 } else { k % 2 == 0 } {
                add_span(rows, y, ceil(w[0].0).max(-100) as i32, ceil(w[1].0).min(100) as i32);
            }
        }
        assert_eq!((limit.left, limit.right), (-100, 100));
    }

    #[test]
    fn jumping_over_equal_rows_gives_the_same_pixels() {
        let mut seed = 0x1234_5678u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        for round in 0..400 {
            // Whole corners, and quarters of a pixel; beyond the limit too.
            let part = if round % 2 == 0 { 1.0 } else { 4.0 };
            let polys: Vec<Vec<(f64, f64)>> = (0..1 + next(3))
                .map(|_| {
                    (0..2 + next(6))
                        .map(|_| (f64::from(next(260)) / part - 130.0, f64::from(next(260)) / part - 130.0))
                        .collect()
                })
                .collect();
            for winding in [false, true] {
                let (mut slow, mut fast) = (Rows::new(), Rows::new());
                (-100..100).for_each(|y| row(&polys, winding, ALL, y, &mut slow));
                polygon(&polys, winding, ALL, &mut fast);
                assert_eq!(region(&fast), region(&slow), "{polys:?} {winding}");
                let direct = polygon_region(polys.iter().map(Vec::as_slice), winding, ALL, Work::DRAWING);
                assert_eq!(direct, Some(region(&slow)), "{polys:?} {winding}");
            }
        }
        for (w, h, rx, ry) in [(1, 1, 0.0, 0.0), (9, 40, 4.5, 20.0), (60, 7, 3.0, 3.5), (33, 33, 5.0, 9.0)] {
            let size = (0.0, 0.0, f64::from(w), f64::from(h));
            let mut rows = Rows::new();
            rounded(size.0, size.1, size.2, size.3, rx, ry, 0.5, ALL, &mut rows);
            assert_eq!(rounded_region(size, (rx, ry), 0.5, ALL, Work::REGION), Some(region(&rows)));
        }
    }

    /// Shapes 2^27 units high: what is refused is refused at once, and what
    /// has few bands is made.
    #[test]
    fn tall_shapes_take_bounded_work() {
        let far = Rect::new(crate::region::MIN_COORD, crate::region::MIN_COORD, 1 << 26, crate::region::MAX_COORD);
        let h = f64::from(1 << 27) - 1.0;
        let make = |p: &[(f64, f64)], work| polygon_region(std::iter::once(p), false, far, work);
        let little = Work { rects: 100, steps: 1000 };
        // Four rectangles in 2^27 rows.
        let slim = make(&[(0.0, 0.0), (4.0, 0.0), (0.0, h)], little).unwrap();
        assert_eq!(slim.rects().iter().map(|r| r.right).collect::<Vec<_>>(), [4, 3, 2, 1]);
        // To where the corner is a hair (1e-7) wide.
        assert!(slim.rects()[0].top == 0 && slim.rects()[3].bottom > h as i32 - 5);
        // One for every row: past the rectangles, then past the steps.
        let wide = [(0.0, 0.0), (h / 2.0, 0.0), (0.0, h)];
        assert_eq!(make(&wide, little), None);
        assert_eq!(make(&wide, Work { rects: usize::MAX, steps: 1000 }), None);
        let few = make(&[(0.0, 0.0), (50.0, 0.0), (0.0, 50.0)], little).unwrap();
        assert_eq!(few.rects().len(), 50);
        let round = |rx: f64, work| rounded_region((0.0, 0.0, 2.0 * rx, h), (rx, h / 2.0), 0.5, far, work);
        assert_eq!(round(h / 8.0, little), None);
        let r = round(5.0, little).unwrap();
        assert!(r.rects().len() < 20 && r.contains(5, h as i32 / 2) && !r.contains(0, 0));
    }

    #[test]
    fn ellipses_fill_their_box_symmetrically() {
        let mut rows = Rows::new();
        rounded(1.0, 1.0, 10.0, 7.0, 4.5, 3.0, 0.5, ALL, &mut rows);
        let r = region(&rows);
        assert_eq!(r.bounds(), Rect::new(1, 1, 11, 8));
        for y in 1..8 {
            for x in 1..11 {
                assert_eq!(r.contains(x, y), r.contains(11 - x, y), "{x},{y}");
                assert_eq!(r.contains(x, y), r.contains(x, 8 - y), "{x},{y}");
            }
        }
        assert!(!r.contains(1, 1) && r.contains(5, 4));
        let b = boundary(&rows, &region(&rows).bounds()).unwrap();
        assert!(b.contains(1, 4) && b.contains(10, 4) && !b.contains(5, 4));
    }

    #[test]
    fn wide_strokes_are_as_wide_as_the_pen() {
        let mut rows = Rows::new();
        let s = Stroke { width: 3.0, cap: Cap::Flat, join: Join::Round, miter: 10.0 };
        stroke(&[(0.0, 5.0), (10.0, 5.0)], false, &s, ALL, &mut rows);
        assert_eq!(region(&rows).rects(), &[Rect::new(0, 4, 10, 7)]);
        let mut rows = Rows::new();
        let s = Stroke { width: 2.0, cap: Cap::Square, join: Join::Miter, miter: 10.0 };
        stroke(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true, &s, ALL, &mut rows);
        let r = region(&rows);
        assert_eq!(r.bounds(), Rect::new(-1, -1, 11, 11));
        assert!(r.contains(-1, -1) && !r.contains(5, 5));
    }
}
