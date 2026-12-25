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

/// The most rectangles a region is made of by combining others (D1310). A
/// few columns and rows of small regions combine to their product, so
/// without it a program could have the host allocate without bound. The
/// number is minwine's own: Windows' limit has not been observed.
pub const MAX_RECTS: usize = 1 << 20;

/// The most rectangles a region has that a drawing makes on a surface of
/// `area`: one for each of its pixels, so no drawing is refused, and what the
/// host holds is a small multiple of what the program already has. An area no
/// surface can have (a DC without one has the range of all coordinates) has
/// [`MAX_RECTS`].
fn most_on(area: &Rect) -> usize {
    /// The pixels of the largest bitmap, `dib::MAX_BYTES` at 1 bpp.
    const LARGEST: i64 = crate::dib::MAX_BYTES as i64 * 8;
    let side = |a: i32, b: i32| (i64::from(b) - i64::from(a)).max(0);
    let pixels = side(area.left, area.right).saturating_mul(side(area.top, area.bottom));
    if pixels > LARGEST { MAX_RECTS } else { MAX_RECTS.max(pixels as usize) }
}

/// A region would have more than [`MAX_RECTS`] rectangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// `ERROR_NOT_ENOUGH_MEMORY`.
impl From<TooLarge> for u32 {
    fn from(_: TooLarge) -> u32 {
        8
    }
}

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

    pub fn union(&self, o: &Region) -> Result<Region, TooLarge> {
        combine(self, o, |a, b| a || b, MAX_RECTS)
    }

    pub fn intersect(&self, o: &Region) -> Result<Region, TooLarge> {
        self.intersect_within(o, MAX_RECTS)
    }

    fn intersect_within(&self, o: &Region, max: usize) -> Result<Region, TooLarge> {
        // One rectangle each: what nearly every draw asks of its clip.
        if let ([a], [b]) = (&self.rects[..], &o.rects[..]) {
            let r = Rect::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom));
            return Ok(if r.left < r.right && r.top < r.bottom { Region { rects: vec![r] } } else { Region::new() });
        }
        combine(self, o, |a, b| a && b, max)
    }

    pub fn subtract(&self, o: &Region) -> Result<Region, TooLarge> {
        combine(self, o, |a, b| a && !b, MAX_RECTS)
    }

    /// CombineRgn's RGN_XOR.
    pub fn xor(&self, o: &Region) -> Result<Region, TooLarge> {
        combine(self, o, |a, b| a != b, MAX_RECTS)
    }

    // The same for drawing within `area` ([`most_on`]).

    pub fn union_on(&self, o: &Region, area: &Rect) -> Result<Region, TooLarge> {
        combine(self, o, |a, b| a || b, most_on(area))
    }

    pub fn intersect_on(&self, o: &Region, area: &Rect) -> Result<Region, TooLarge> {
        self.intersect_within(o, most_on(area))
    }

    pub fn subtract_on(&self, o: &Region, area: &Rect) -> Result<Region, TooLarge> {
        combine(self, o, |a, b| a && !b, most_on(area))
    }

    /// The union of the regions `f` gives for `items`: of each half, then of
    /// the two, so a list of many costs far less than one by one, and only
    /// one region for each halving is held at a time.
    pub fn union_of<T>(items: &[T], f: &impl Fn(&T) -> Region) -> Result<Region, TooLarge> {
        Region::union_of_max(items, f, MAX_RECTS)
    }

    /// [`Region::union_of`] for drawing within `area`.
    pub fn union_of_on<T>(items: &[T], f: &impl Fn(&T) -> Region, area: &Rect) -> Result<Region, TooLarge> {
        Region::union_of_max(items, f, most_on(area))
    }

    fn union_of_max<T>(items: &[T], f: &impl Fn(&T) -> Region, max: usize) -> Result<Region, TooLarge> {
        match items {
            [] => Ok(Region::new()),
            [one] => Ok(f(one)),
            _ => {
                let (a, b) = items.split_at(items.len() / 2);
                let (a, b) = (Region::union_of_max(a, f, max)?, Region::union_of_max(b, f, max)?);
                combine(&a, &b, |a, b| a || b, max)
            }
        }
    }

    /// A region of pixel rows: row `y` covers the spans `[x0, x1)` given
    /// for it, in any order and overlapping (D438's rasterizer).
    pub fn from_rows(rows: &std::collections::BTreeMap<i32, Vec<(i32, i32)>>) -> Region {
        let (mut out, mut band) = (Bands::default(), Vec::<(i32, i32)>::new());
        // No rectangle holds the last row there is, whose end is past an i32.
        for (&y, spans) in rows.range(..i32::MAX) {
            let mut s: Vec<(i32, i32)> = spans.iter().copied().filter(|&(a, b)| a < b).collect();
            s.sort_unstable();
            band.clear();
            for (a, b) in s {
                match band.last_mut() {
                    Some(last) if a <= last.1 => last.1 = last.1.max(b),
                    _ => band.push((a, b)),
                }
            }
            out.push(y, y + 1, &band);
        }
        out.region()
    }

    /// The part within one rectangle. It has no more rectangles than the
    /// region itself, so it is never refused.
    pub fn intersect_rect(&self, r: Rect) -> Region {
        self.intersect_within(&Region::from_rect(r), usize::MAX).expect("no limit")
    }

    pub fn union_rect(&self, r: Rect) -> Result<Region, TooLarge> {
        self.union(&Region::from_rect(r))
    }
}

/// A region gathered band by band from the top: a band that touches the
/// one before it and has the same spans makes that one longer.
#[derive(Debug, Default)]
pub struct Bands {
    rects: Vec<Rect>,
    /// Where the last band starts in `rects`.
    start: usize,
}

impl Bands {
    /// How many rectangles there are.
    pub fn count(&self) -> usize {
        self.rects.len()
    }

    /// Rows `y0` to `y1` (left out) cover `spans`: sorted, not empty, not
    /// touching each other.
    pub fn push(&mut self, y0: i32, y1: i32, spans: &[(i32, i32)]) {
        let last = &self.rects[self.start..];
        if last.first().is_some_and(|r| r.bottom == y0)
            && last.len() == spans.len()
            && last.iter().zip(spans).all(|(r, &(a, b))| r.left == a && r.right == b)
        {
            self.rects[self.start..].iter_mut().for_each(|r| r.bottom = y1);
        } else if !spans.is_empty() {
            self.start = self.rects.len();
            self.rects.extend(spans.iter().map(|&(l, r)| Rect::new(l, y0, r, y1)));
        }
    }

    pub fn region(self) -> Region {
        Region { rects: self.rects }
    }
}

/// The spans where `op(in a, in b)` holds, of two bands' rectangles.
fn combine_spans(a: &[Rect], b: &[Rect], op: &impl Fn(bool, bool) -> bool, out: &mut Vec<(i32, i32)>) {
    out.clear();
    // Edge `i` of a band: its rectangles' left and right sides in turn.
    let edge = |s: &[Rect], i: usize| s.get(i / 2).map(|r| if i.is_multiple_of(2) { r.left } else { r.right });
    let (mut i, mut j, mut from) = (0, 0, None);
    while let Some(x) = [edge(a, i), edge(b, j)].into_iter().flatten().min() {
        i += usize::from(edge(a, i) == Some(x));
        j += usize::from(edge(b, j) == Some(x));
        // Past an odd number of edges is inside.
        match (op(i % 2 == 1, j % 2 == 1), from) {
            (true, None) => from = Some(x),
            (false, Some(l)) => {
                out.push((l, x));
                from = None;
            }
            _ => {}
        }
    }
}

/// The region where `op(in a, in b)` holds (nowhere outside both), banded:
/// one pass over both lists, so the time is that of their bands' spans. It
/// stops at the first band that takes it past `max` rectangles; a band has
/// at most as many as `a` and `b` together.
fn combine(a: &Region, b: &Region, op: impl Fn(bool, bool) -> bool, max: usize) -> Result<Region, TooLarge> {
    // How many rectangles the first band of a list has.
    let band = |r: &[Rect]| r.iter().take_while(|p| p.top == r[0].top).count();
    let (mut ra, mut rb) = (&a.rects[..], &b.rects[..]);
    let (mut na, mut nb) = (band(ra), band(rb));
    let (mut out, mut spans) = (Bands::default(), Vec::new());
    let mut y = i32::MIN;
    while let Some(top) = [ra.first(), rb.first()].into_iter().flatten().map(|r| r.top).min() {
        y = y.max(top);
        // A list's part of the rows from `y` on, and where that changes.
        let part = |r: &[Rect], n: usize| match r.first() {
            Some(f) if f.top <= y => (n, f.bottom),
            Some(f) => (0, f.top),
            None => (0, i32::MAX),
        };
        let ((ia, ya), (ib, yb)) = (part(ra, na), part(rb, nb));
        let end = ya.min(yb);
        combine_spans(&ra[..ia], &rb[..ib], &op, &mut spans);
        out.push(y, end, &spans);
        if out.count() > max {
            return Err(TooLarge);
        }
        y = end;
        for (r, n) in [(&mut ra, &mut na), (&mut rb, &mut nb)] {
            if r.first().is_some_and(|f| f.bottom <= y) {
                *r = &r[*n..];
                *n = band(r);
            }
        }
    }
    Ok(out.region())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_rectangles_are_complex_and_validating_one_leaves_a_simple_region() {
        // Run r1: update-one, update-two, update-validated-one.
        let one = Region::from_rect(Rect::new(2, 3, 6, 7));
        assert_eq!(one.kind(), SIMPLEREGION);
        let two = one.union_rect(Rect::new(10, 8, 14, 11)).unwrap();
        assert_eq!(two.kind(), COMPLEXREGION);
        assert_eq!(two.bounds(), Rect::new(2, 3, 14, 11));
        let left = two.subtract(&Region::from_rect(Rect::new(2, 3, 6, 7))).unwrap();
        assert_eq!(left.rects(), &[Rect::new(10, 8, 14, 11)]);
        assert_eq!(left.subtract(&left).unwrap().kind(), NULLREGION);
    }

    #[test]
    fn touching_bands_merge_and_equal_areas_have_equal_lists() {
        let a = Region::from_rect(Rect::new(0, 0, 4, 2)).union_rect(Rect::new(0, 2, 4, 5)).unwrap();
        assert_eq!(a.rects(), &[Rect::new(0, 0, 4, 5)]);
        let l =
            Region::from_rect(Rect::new(0, 0, 22, 16)).subtract(&Region::from_rect(Rect::new(0, 0, 16, 12))).unwrap();
        // A grown window's new area: an L, two bands (run r1, resize-grow-update-plain: rgn 3).
        assert_eq!(l.rects(), &[Rect::new(16, 0, 22, 12), Rect::new(0, 12, 22, 16)]);
        assert_eq!(l.kind(), COMPLEXREGION);
        let b = Region::from_rect(Rect::new(0, 0, 2, 2)).union_rect(Rect::new(2, 0, 4, 2)).unwrap();
        assert_eq!(b.rects(), &[Rect::new(0, 0, 4, 2)]);
        assert!(l.contains(17, 1) && !l.contains(1, 1));
    }

    /// Every pixel of regions of many rectangles, one by one.
    #[test]
    fn combining_holds_for_every_pixel() {
        let mut seed = 99u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) % n) as i32
        };
        for _ in 0..100 {
            let mut make = || {
                let mut r = Region::new();
                for _ in 0..next(9) {
                    let (x, y) = (next(20), next(20));
                    r = r.union_rect(Rect::new(x, y, x + 1 + next(8), y + 1 + next(8))).unwrap();
                }
                r
            };
            let (a, b) = (make(), make());
            type Op = fn(bool, bool) -> bool;
            let ops: [(Region, Op); 4] = [
                (a.union(&b).unwrap(), |a, b| a || b),
                (a.intersect(&b).unwrap(), |a, b| a && b),
                (a.subtract(&b).unwrap(), |a, b| a && !b),
                (a.xor(&b).unwrap(), |a, b| a != b),
            ];
            for (r, op) in ops {
                let mut rows = std::collections::BTreeMap::<i32, Vec<(i32, i32)>>::new();
                for (x, y) in (0..30).flat_map(|y| (0..30).map(move |x| (x, y))) {
                    if op(a.contains(x, y), b.contains(x, y)) {
                        rows.entry(y).or_default().push((x, x + 1));
                    }
                }
                assert_eq!(r, Region::from_rows(&rows), "{a:?} {b:?}");
            }
        }
    }

    /// `n` lines two apart, one pixel thick: columns, or rows.
    fn lines(n: i32, columns: bool) -> Region {
        let long = 2 * n;
        let rects = (0..n).map(|i| 2 * i);
        let rects: Vec<Rect> = if columns {
            rects.map(|x| Rect::new(x, 0, x + 1, long)).collect()
        } else {
            rects.map(|y| Rect::new(0, y, long, y + 1)).collect()
        };
        Region::union_of(&rects, &|&r| Region::from_rect(r)).unwrap()
    }

    #[test]
    fn combining_stops_at_its_limit() {
        let (c, r) = (lines(10, true), lines(10, false));
        assert_eq!((c.rects().len(), r.rects().len()), (10, 10));
        // A row each and the columns between them; a pixel where they cross.
        assert_eq!(combine(&c, &r, |a, b| a || b, 110).map(|r| r.rects().len()), Ok(110));
        assert_eq!(combine(&c, &r, |a, b| a || b, 109), Err(TooLarge));
        assert_eq!(combine(&c, &r, |a, b| a && b, 100).map(|r| r.rects().len()), Ok(100));
        assert_eq!(combine(&c, &r, |a, b| a && b, 99), Err(TooLarge));
        assert_eq!(combine(&c, &r, |a, b| a && !b, 99), Err(TooLarge));
        assert_eq!(combine(&c, &r, |a, b| a != b, 109), Err(TooLarge));
        // No more than the inputs is within it, whatever the order.
        assert_eq!(combine(&c, &c, |a, b| a || b, 10), Ok(c.clone()));
        assert_eq!(u32::from(TooLarge), 8);
    }

    /// Many columns with many rows: two small regions, a result past the
    /// limit however they are combined.
    #[test]
    fn many_columns_and_many_rows_are_refused() {
        let (c, r) = (lines(1500, true), lines(1500, false));
        assert_eq!((c.rects().len(), r.rects().len()), (1500, 1500));
        assert_eq!(c.union(&r), Err(TooLarge));
        assert_eq!(r.union(&c), Err(TooLarge));
        assert_eq!(c.intersect(&r), Err(TooLarge));
        assert_eq!(c.subtract(&r), Err(TooLarge));
        assert_eq!(r.subtract(&c), Err(TooLarge));
        assert_eq!(c.xor(&r), Err(TooLarge));
        // One rectangle is always possible, and 1000 of each fit.
        assert_eq!(c.intersect_rect(Rect::new(0, 0, 3000, 5)).rects().len(), 1500);
        assert_eq!(lines(1000, true).intersect(&lines(1000, false)).unwrap().rects().len(), 1_000_000);
    }
}
