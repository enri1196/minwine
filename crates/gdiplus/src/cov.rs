//! Coverage on GDI+'s pixel grid (D744). PixelOffsetMode is GDI+'s
//! default, None: pixel centres have integer coordinates (Learn,
//! `PixelOffsetMode`), so pixel (i, j) is the square from (i − 0.5,
//! j − 0.5) to (i + 0.5, j + 0.5). Anti-aliased coverage is the covered
//! fraction of that square, 0 to 255: exact for an axis-aligned rectangle,
//! zeno's for any other polygon. Without anti-aliasing a rectangle takes
//! the pixels whose centres it contains (left and top edges in, right and
//! bottom out), and a polygon the pixels it covers at least half of
//! (inferred: GDI+'s aliased sampling is not documented).

use gdi::rect::Rect;
use zeno::{Command, Mask, Point};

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

/// The closed polygon through `pts` (non-zero winding), within `limit`.
pub fn polygon(pts: &[Pt], aa: bool, limit: Rect) -> Cov {
    if pts.len() < 3 || pts.iter().any(|p| !(p.0.is_finite() && p.1.is_finite())) {
        return Cov::empty();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in pts {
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
    let mut path = Vec::with_capacity(pts.len() + 1);
    path.push(Command::MoveTo(at(pts[0])));
    for &p in &pts[1..] {
        path.push(Command::LineTo(at(p)));
    }
    path.push(Command::Close);
    let (w, h) = ((r - l) as u32, (b - t) as u32);
    let (alpha, _) = Mask::new(&path[..]).size(w, h).render();
    let mut c = Cov::from_alpha(l, t, w as i32, h as i32, alpha);
    if !aa {
        c.threshold();
    }
    c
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

#[cfg(test)]
mod tests;
