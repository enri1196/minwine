//! GdiGradientFill's colours (M9 Task 46, D737): rectangles interpolated
//! across or down, triangles interpolated barycentrically, as 32-bit
//! values (`0x00RRGGBB`) over an area with the pixels each mesh element
//! covers. Learn gives the modes and says a triangle's interior need not be
//! pixel-perfect; the exact pixels and rounding here are minwine's
//! (inferred, D737).

use crate::blit::Gathered;
use crate::rect::Rect;
use std::ops::{Add, Div, Mul, Sub};

/// A vertex on the device: its position and 16-bit channels (TRIVERTEX's
/// red, green and blue; alpha is not drawn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vertex {
    pub x: i32,
    pub y: i32,
    pub rgb: [u16; 3],
}

/// `0x00RRGGBB` from 16-bit channels, each the high byte of its value.
fn pack(c: [u32; 3]) -> u32 {
    ((c[0] >> 8).min(255) << 16) | ((c[1] >> 8).min(255) << 8) | (c[2] >> 8).min(255)
}

/// `a` to `b` at `i` of `n` steps, rounded to nearest.
fn lerp(a: u16, b: u16, i: i64, n: i64) -> u32 {
    ((i64::from(a) * (n - i) + i64::from(b) * i + n / 2) / n) as u32
}

/// The most pixels one element is drawn over: a bound on the memory a
/// call takes, far above any surface.
const MAX_PIXELS: i64 = 1 << 28;

fn blank(area: Rect) -> Option<Gathered> {
    if area.is_empty() || i64::from(area.width()) * i64::from(area.height()) > MAX_PIXELS {
        return None;
    }
    let n = area.width() as usize * area.height() as usize;
    Some(Gathered { area, vals: vec![0; n], present: Some(vec![false; n]) })
}

/// A GRADIENT_RECT between `a` and `b`, inside `limit`: the pixels from the
/// smaller to the larger corner, the larger excluded; the colour is the
/// left vertex's at the left edge moving to the right vertex's (`vertical`
/// false), or the top's moving to the bottom's.
pub fn rect(a: Vertex, b: Vertex, vertical: bool, limit: Rect) -> Option<Gathered> {
    let full = Rect::new(a.x, a.y, b.x, b.y).normalized();
    let area = full.intersect(&limit);
    let mut g = blank(area)?;
    let a_first = if vertical { a.y <= b.y } else { a.x <= b.x };
    let (first, last) = if a_first { (a, b) } else { (b, a) };
    // Any i32 may be a corner, so their distances take more.
    let step = |from: i32, to: i32| i64::from(to) - i64::from(from);
    let n = if vertical { step(full.top, full.bottom) } else { step(full.left, full.right) };
    let w = area.width() as usize;
    for y in area.top..area.bottom {
        for x in area.left..area.right {
            let i = if vertical { step(full.top, y) } else { step(full.left, x) };
            let c = [0, 1, 2].map(|k| lerp(first.rgb[k], last.rgb[k], i, n));
            let at = (y - area.top) as usize * w + (x - area.left) as usize;
            g.vals[at] = pack(c);
            if let Some(p) = g.present.as_mut() {
                p[at] = true;
            }
        }
    }
    Some(g)
}

/// Twice the signed area of `a`, `b`, `p` (positions doubled, so pixel
/// centres are integers).
fn edge<T: Wide>(a: (T, T), b: (T, T), p: (T, T)) -> T {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

/// Does a pixel centre exactly on edge `a`-`b` belong to the triangle? One
/// of two triangles sharing the edge takes it (they run it in opposite
/// directions).
fn owns<T: Wide>(a: (T, T), b: (T, T)) -> bool {
    b.1 > a.1 || (b.1 == a.1 && b.0 < a.0)
}

/// The integers a triangle is computed in: its colours take the coordinates'
/// product and 19 bits more.
trait Wide:
    Copy
    + Ord
    + From<i32>
    + From<u16>
    + TryInto<u32>
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
{
}
impl Wide for i64 {}
impl Wide for i128 {}

/// Vertices within this of 0 are computed in 64 bits.
const NEAR: u32 = 1 << 20;

/// A GRADIENT_TRIANGLE inside `limit`: the pixel centres inside it, each
/// coloured by its barycentric weights of the three vertices.
pub fn triangle(v: [Vertex; 3], limit: Rect) -> Option<Gathered> {
    let far = [limit.left, limit.top, limit.right, limit.bottom];
    let mut all = v.iter().flat_map(|p| [p.x, p.y]).chain(far);
    if all.all(|c| c.unsigned_abs() <= NEAR) { triangle_in::<i64>(v, limit) } else { triangle_in::<i128>(v, limit) }
}

fn triangle_in<T: Wide>(v: [Vertex; 3], limit: Rect) -> Option<Gathered> {
    let (zero, one, two) = (T::from(0i32), T::from(1i32), T::from(2i32));
    let d = |p: &Vertex| (two * p.x.into(), two * p.y.into());
    let (mut p0, mut p1, p2) = (d(&v[0]), d(&v[1]), d(&v[2]));
    let (mut c0, mut c1, c2) = (v[0].rgb, v[1].rgb, v[2].rgb);
    let mut area2 = edge(p0, p1, p2);
    if area2 == zero {
        return None;
    }
    if area2 < zero {
        (p0, p1) = (p1, p0);
        (c0, c1) = (c1, c0);
        area2 = zero - area2;
    }
    let xs = [v[0].x, v[1].x, v[2].x];
    let ys = [v[0].y, v[1].y, v[2].y];
    let bbox = Rect::new(
        *xs.iter().min().expect("three"),
        *ys.iter().min().expect("three"),
        xs.iter().max().expect("three").saturating_add(1),
        ys.iter().max().expect("three").saturating_add(1),
    );
    let area = bbox.intersect(&limit);
    let mut g = blank(area)?;
    let w = area.width() as usize;
    for y in area.top..area.bottom {
        for x in area.left..area.right {
            let p = (two * x.into() + one, two * y.into() + one);
            // Each weight belongs to the vertex opposite its edge.
            let (w0, w1, w2) = (edge(p1, p2, p), edge(p2, p0, p), edge(p0, p1, p));
            let inside = |e: T, a, b| e > zero || (e == zero && owns(a, b));
            if !(inside(w0, p1, p2) && inside(w1, p2, p0) && inside(w2, p0, p1)) {
                continue;
            }
            let c = [0, 1, 2].map(|k| {
                let s = w0 * c0[k].into() + w1 * c1[k].into() + w2 * c2[k].into();
                // A mean of three 16-bit values.
                ((s + area2 / two) / area2).try_into().unwrap_or(0)
            });
            let at = (y - area.top) as usize * w + (x - area.left) as usize;
            g.vals[at] = pack(c);
            if let Some(pr) = g.present.as_mut() {
                pr[at] = true;
            }
        }
    }
    Some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAR: Rect = Rect::new(-1000, -1000, 1000, 1000);

    fn v(x: i32, y: i32, r: u16, g: u16, b: u16) -> Vertex {
        Vertex { x, y, rgb: [r, g, b] }
    }

    fn at(g: &Gathered, x: i32, y: i32) -> Option<u32> {
        let i = ((y - g.area.top) * g.area.width() + (x - g.area.left)) as usize;
        g.present.as_ref().is_none_or(|p| p[i]).then(|| g.vals[i])
    }

    #[test]
    fn a_horizontal_rect_moves_from_the_left_colour_to_the_right() {
        let g = rect(v(0, 0, 0, 0, 0), v(4, 2, 0xff00, 0x8000, 0), false, FAR).unwrap();
        assert_eq!(g.area, Rect::new(0, 0, 4, 2));
        let row: Vec<u32> = (0..4).map(|x| at(&g, x, 1).unwrap()).collect();
        assert_eq!(row, [0x000000, 0x3f2000, 0x7f4000, 0xbf6000]);
        // Corners given the other way round draw the same.
        let h = rect(v(4, 2, 0xff00, 0x8000, 0), v(0, 0, 0, 0, 0), false, FAR).unwrap();
        assert_eq!(g.vals, h.vals);
    }

    #[test]
    fn a_vertical_rect_moves_from_top_to_bottom_and_meets_the_limit() {
        let g = rect(v(0, 0, 0, 0, 0xff00), v(3, 4, 0, 0, 0), true, Rect::new(1, 1, 10, 10)).unwrap();
        assert_eq!(g.area, Rect::new(1, 1, 3, 4));
        assert_eq!(at(&g, 1, 1), Some(0x0000bf));
        assert_eq!(at(&g, 2, 3), Some(0x00003f));
        assert!(rect(v(0, 0, 0, 0, 0), v(0, 5, 0, 0, 0), true, FAR).is_none(), "no width: nothing");
    }

    /// D1315: corners may be any i32.
    #[test]
    fn the_farthest_corners_draw_what_near_ones_do() {
        const M: i32 = i32::MAX;
        for vertical in [false, true] {
            let r =
                |n: i32| rect(v(-n, -n, 0, 0, 0), v(n, n, 0xff00, 0, 0), vertical, Rect::new(-2, -2, 2, 2)).unwrap();
            assert_eq!(r(M).vals, r(1 << 20).vals);
            let all =
                rect(v(i32::MIN, i32::MIN, 0, 0, 0), v(M, M, 0xff00, 0, 0), vertical, Rect::new(M - 1, M - 1, M, M));
            assert_eq!(all.unwrap().vals, [0xff0000], "all but the end");
        }
        let t = |n: i32| {
            let corners = [v(-n, -n, 0xff00, 0, 0), v(n, -n, 0, 0xff00, 0), v(-n, n, 0, 0, 0xff00)];
            triangle(corners, Rect::new(-9, -9, 1, 1)).unwrap()
        };
        assert_eq!((t(M).vals, t(M).present), (t(1 << 20).vals, t(1 << 20).present));
        assert!(triangle([v(i32::MIN, i32::MIN, 9, 9, 9), v(M, i32::MIN, 9, 9, 9), v(M, M, 9, 9, 9)], FAR).is_some());
    }

    #[test]
    fn triangles_sharing_an_edge_cover_each_pixel_once() {
        let (a, b, c, d) = (v(0, 0, 0, 0, 0), v(8, 0, 0, 0, 0), v(8, 8, 0, 0, 0), v(0, 8, 0, 0, 0));
        let t1 = triangle([a, b, c], FAR).unwrap();
        let t2 = triangle([a, c, d], FAR).unwrap();
        for y in 0..8 {
            for x in 0..8 {
                let n = [&t1, &t2].iter().filter(|t| t.area.contains(x, y) && at(t, x, y).is_some()).count();
                assert_eq!(n, 1, "pixel {x},{y}");
            }
        }
        assert!(triangle([a, b, v(4, 0, 0, 0, 0)], FAR).is_none(), "a flat triangle draws nothing");
    }

    #[test]
    fn a_triangle_interpolates_its_vertices() {
        let t = triangle([v(0, 0, 0xff00, 0, 0), v(64, 0, 0, 0xff00, 0), v(0, 64, 0, 0, 0xff00)], FAR).unwrap();
        // Near each vertex its own colour dominates; the order of the
        // vertices does not matter.
        let near = at(&t, 0, 0).unwrap();
        assert!(near >> 16 > 0xf0 && near & 0xff < 0x08, "{near:#x}");
        let mid = at(&t, 21, 21).unwrap();
        for sh in [0, 8, 16] {
            let ch = (mid >> sh) & 0xff;
            assert!((0x50..=0x5a).contains(&ch), "{mid:#x}");
        }
        let u = triangle([v(0, 64, 0, 0, 0xff00), v(64, 0, 0, 0xff00, 0), v(0, 0, 0xff00, 0, 0)], FAR).unwrap();
        assert_eq!(t.vals, u.vals);
        assert_eq!(t.present, u.present);
    }
}
