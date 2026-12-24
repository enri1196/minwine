//! Regions as y-x banded rectangle lists, the form Windows keeps: bands of
//! equal top and bottom sorted top to bottom, each band's rectangles sorted
//! left to right, disjoint and not touching, and two touching bands never
//! with the same spans (they are one band). So equal areas have equal
//! lists, and the rectangle count gives `NULLREGION`, `SIMPLEREGION` or
//! `COMPLEXREGION` as Windows reports them (run r1, update-two: two
//! invalidated rectangles are a complex region).

use crate::rect::Rect;

pub const ERROR: i32 = 0;
pub const NULLREGION: i32 = 1;
pub const SIMPLEREGION: i32 = 2;
pub const COMPLEXREGION: i32 = 3;

/// The coordinate range CreateRectRgn accepts (run r1, rgn-huge: the
/// full 32-bit range is ERROR_INVALID_PARAMETER; Windows keeps region
/// coordinates in 28 bits).
pub const MIN_COORD: i32 = -(1 << 27);
pub const MAX_COORD: i32 = (1 << 27) - 1;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    rects: Vec<Rect>,
}

impl Region {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_rect(r: Rect) -> Self {
        let r = r.normalized();
        if r.is_empty() { Self::default() } else { Self { rects: vec![r] } }
    }

    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// NULLREGION, SIMPLEREGION or COMPLEXREGION.
    pub fn kind(&self) -> i32 {
        match self.rects.len() {
            0 => NULLREGION,
            1 => SIMPLEREGION,
            _ => COMPLEXREGION,
        }
    }

    /// The bounding rectangle (empty for an empty region).
    pub fn bounds(&self) -> Rect {
        self.rects.iter().fold(Rect::default(), |a, r| a.union(r))
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.rects.iter().any(|r| r.contains(x, y))
    }

    pub fn offset(&self, dx: i32, dy: i32) -> Region {
        Region { rects: self.rects.iter().map(|r| r.offset(dx, dy)).collect() }
    }

    pub fn union(&self, o: &Region) -> Region {
        combine(self, o, |a, b| a || b)
    }

    pub fn intersect(&self, o: &Region) -> Region {
        combine(self, o, |a, b| a && b)
    }

    pub fn subtract(&self, o: &Region) -> Region {
        combine(self, o, |a, b| a && !b)
    }

    /// CombineRgn's RGN_XOR.
    pub fn xor(&self, o: &Region) -> Region {
        combine(self, o, |a, b| a != b)
    }

    /// A region of pixel rows: row `y` covers the spans `[x0, x1)` given
    /// for it, in any order and overlapping (D438's rasterizer).
    pub fn from_rows(rows: &std::collections::BTreeMap<i32, Vec<(i32, i32)>>) -> Region {
        let mut out: Vec<Rect> = Vec::new();
        type Band = (usize, i32, Vec<(i32, i32)>);
        let mut prev: Option<Band> = None;
        // No rectangle holds the last row there is, whose end is past an i32.
        for (&y, spans) in rows.range(..i32::MAX) {
            let mut s: Vec<(i32, i32)> = spans.iter().copied().filter(|&(a, b)| a < b).collect();
            s.sort_unstable();
            let mut band: Vec<(i32, i32)> = Vec::with_capacity(s.len());
            for (a, b) in s {
                match band.last_mut() {
                    Some(last) if a <= last.1 => last.1 = last.1.max(b),
                    _ => band.push((a, b)),
                }
            }
            if band.is_empty() {
                prev = None;
                continue;
            }
            if let Some((start, bottom, ref pspans)) = prev
                && bottom == y
                && *pspans == band
            {
                for r in &mut out[start..] {
                    r.bottom = y + 1;
                }
                prev = Some((start, y + 1, band));
                continue;
            }
            let start = out.len();
            out.extend(band.iter().map(|&(l, r)| Rect::new(l, y, r, y + 1)));
            prev = Some((start, y + 1, band));
        }
        Region { rects: out }
    }

    pub fn intersect_rect(&self, r: Rect) -> Region {
        self.intersect(&Region::from_rect(r))
    }

    pub fn union_rect(&self, r: Rect) -> Region {
        self.union(&Region::from_rect(r))
    }
}

/// The spans of `reg` over the band `[y0, y1)` (which no band boundary of
/// `reg` crosses).
fn spans(reg: &Region, y0: i32, y1: i32) -> Vec<(i32, i32)> {
    reg.rects.iter().filter(|r| r.top <= y0 && r.bottom >= y1).map(|r| (r.left, r.right)).collect()
}

fn inside(spans: &[(i32, i32)], x: i32) -> bool {
    spans.iter().any(|&(l, r)| x >= l && x < r)
}

/// The region where `op(in a, in b)` holds, banded.
fn combine(a: &Region, b: &Region, op: impl Fn(bool, bool) -> bool) -> Region {
    let mut ys: Vec<i32> = a.rects.iter().chain(&b.rects).flat_map(|r| [r.top, r.bottom]).collect();
    ys.sort_unstable();
    ys.dedup();
    let mut out: Vec<Rect> = Vec::new();
    // The previous band: its start index in `out`, its bottom, its spans.
    type Band = (usize, i32, Vec<(i32, i32)>);
    let mut prev: Option<Band> = None;
    for w in ys.windows(2) {
        let (y0, y1) = (w[0], w[1]);
        let (sa, sb) = (spans(a, y0, y1), spans(b, y0, y1));
        let mut xs: Vec<i32> = sa.iter().chain(&sb).flat_map(|&(l, r)| [l, r]).collect();
        xs.sort_unstable();
        xs.dedup();
        let mut band: Vec<(i32, i32)> = Vec::new();
        for x in xs.windows(2) {
            if op(inside(&sa, x[0]), inside(&sb, x[0])) {
                match band.last_mut() {
                    Some(last) if last.1 == x[0] => last.1 = x[1],
                    _ => band.push((x[0], x[1])),
                }
            }
        }
        if band.is_empty() {
            prev = None;
            continue;
        }
        // A band touching the previous one with the same spans extends it.
        if let Some((start, bottom, ref pspans)) = prev
            && bottom == y0
            && *pspans == band
        {
            for r in &mut out[start..] {
                r.bottom = y1;
            }
            prev = Some((start, y1, band));
            continue;
        }
        let start = out.len();
        out.extend(band.iter().map(|&(l, r)| Rect::new(l, y0, r, y1)));
        prev = Some((start, y1, band));
    }
    Region { rects: out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_rectangles_are_complex_and_validating_one_leaves_a_simple_region() {
        // Run r1: update-one, update-two, update-validated-one.
        let one = Region::from_rect(Rect::new(2, 3, 6, 7));
        assert_eq!(one.kind(), SIMPLEREGION);
        let two = one.union_rect(Rect::new(10, 8, 14, 11));
        assert_eq!(two.kind(), COMPLEXREGION);
        assert_eq!(two.bounds(), Rect::new(2, 3, 14, 11));
        let left = two.subtract(&Region::from_rect(Rect::new(2, 3, 6, 7)));
        assert_eq!(left.rects(), &[Rect::new(10, 8, 14, 11)]);
        assert_eq!(left.subtract(&left).kind(), NULLREGION);
    }

    #[test]
    fn touching_bands_merge_and_equal_areas_have_equal_lists() {
        let a = Region::from_rect(Rect::new(0, 0, 4, 2)).union_rect(Rect::new(0, 2, 4, 5));
        assert_eq!(a.rects(), &[Rect::new(0, 0, 4, 5)]);
        let l = Region::from_rect(Rect::new(0, 0, 22, 16)).subtract(&Region::from_rect(Rect::new(0, 0, 16, 12)));
        // A grown window's new area: an L, two bands (run r1, resize-grow-update-plain: rgn 3).
        assert_eq!(l.rects(), &[Rect::new(16, 0, 22, 12), Rect::new(0, 12, 22, 16)]);
        assert_eq!(l.kind(), COMPLEXREGION);
        let b = Region::from_rect(Rect::new(0, 0, 2, 2)).union_rect(Rect::new(2, 0, 4, 2));
        assert_eq!(b.rects(), &[Rect::new(0, 0, 4, 2)]);
        assert!(l.contains(17, 1) && !l.contains(1, 1));
    }
}
