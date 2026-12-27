//! The blit engine: a destination surface, an optional source mapped onto
//! it, a brush and a ROP, clipped to a list of rectangles.
//!
//! A source is first gathered into owned memory in the destination's raw
//! format, then applied. So a blit within one bitmap behaves as if the
//! source were copied first (run r1, bitblt-overlap-*), and a source in
//! guest memory is read once, by guarded copies.

use crate::format::{
    Bits, Fault, GuestBits, Layout, Pixel, dither_mono, read_row, read_row_into, write_row, write_row_with,
};
use crate::rect::Rect;
use crate::rop;
use crate::stretch;
use guest_mem::CopyRun;
use std::sync::Arc;

/// A bitmap to draw on.
pub struct Surface<'a> {
    pub layout: Layout,
    pub pixel: &'a Pixel,
    pub bits: &'a mut dyn Bits,
}

impl std::fmt::Debug for Surface<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Surface({:?}, {:?})", self.layout, self.pixel)
    }
}

/// A bitmap to read.
pub struct Source<'a> {
    pub layout: Layout,
    pub pixel: &'a Pixel,
    pub bits: &'a dyn Bits,
}

impl std::fmt::Debug for Source<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Source({:?}, {:?})", self.layout, self.pixel)
    }
}

/// What a drawing operation paints with: the null brush, a solid colour
/// (RGB, dithered on a monochrome bitmap), a pen's colour (the nearest
/// colour, never dithered: D438), or a pattern (a hatch or bitmap brush,
/// D438) repeating from an origin in surface coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Brush {
    Null,
    Solid(u32),
    Pen(u32),
    Pattern(Arc<Pattern>, (i32, i32)),
}

impl Brush {
    /// The same brush on a surface whose coordinates are the DC's moved by
    /// (`dx`, `dy`): a pattern keeps its place on the DC.
    pub fn moved(&self, dx: i32, dy: i32) -> Brush {
        match self {
            Brush::Pattern(p, (x, y)) => Brush::Pattern(p.clone(), (x.saturating_add(dx), y.saturating_add(dy))),
            b => b.clone(),
        }
    }
}

/// A brush's pattern: `width` by `height` RGB cells, row by row; `None`
/// leaves the pixel alone (a hatch's background in TRANSPARENT mode).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub width: u32,
    pub height: u32,
    pub cells: Vec<Option<u32>>,
}

/// SetStretchBltMode's modes: how the source pixels a shrunk destination
/// pixel covers combine (Learn, SetStretchBltMode).
pub mod stretch_mode {
    /// AND of the pixels (the default).
    pub const BLACKONWHITE: u8 = 1;
    /// OR of the pixels.
    pub const WHITEONBLACK: u8 = 2;
    /// One of them, the others deleted.
    pub const COLORONCOLOR: u8 = 3;
    /// Their average (D438: a box filter, Windows' halftone pattern is not
    /// reproduced).
    pub const HALFTONE: u8 = 4;
}

/// Which source pixels each destination pixel takes: for destination
/// rectangle `dest`, columns and rows of source coordinates (more than one
/// when shrinking: they are ANDed, the BLACKONWHITE mode).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub dest: Rect,
    pub cols: Axis,
    pub rows: Axis,
    /// How a group of source pixels combines ([`stretch_mode`]).
    pub mode: u8,
}

/// One axis of a [`Plan`]: for each destination pixel in order, the group
/// of source coordinates it takes. Stored flat (D741): a plan whose groups
/// are single coordinates, a copy's, is one list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Axis {
    /// Every group's coordinates, group after group.
    coords: Vec<i32>,
    /// Where each group ends in `coords`; `None` when each is one
    /// coordinate.
    ends: Option<Vec<usize>>,
}

impl Axis {
    /// One coordinate per destination pixel.
    pub fn singles(coords: Vec<i32>) -> Axis {
        Axis { coords, ends: None }
    }

    /// These groups, in order.
    pub fn groups<G: IntoIterator<Item = i32>>(groups: impl IntoIterator<Item = G>) -> Axis {
        let (mut coords, mut ends) = (Vec::new(), Vec::new());
        for g in groups {
            coords.extend(g);
            ends.push(coords.len());
        }
        if ends.iter().enumerate().all(|(i, &e)| e == i + 1) {
            Axis::singles(coords)
        } else {
            Axis { coords, ends: Some(ends) }
        }
    }

    /// How many destination pixels.
    pub fn len(&self) -> usize {
        self.ends.as_ref().map_or(self.coords.len(), Vec::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Pixel `i`'s group.
    pub fn get(&self, i: usize) -> &[i32] {
        match &self.ends {
            None => &self.coords[i..i + 1],
            Some(e) => &self.coords[if i == 0 { 0 } else { e[i - 1] }..e[i]],
        }
    }

    /// The groups in order.
    pub fn iter(&self) -> impl Iterator<Item = &[i32]> {
        (0..self.len()).map(|i| self.get(i))
    }

    /// Every coordinate, group after group.
    pub fn coords_mut(&mut self) -> &mut [i32] {
        &mut self.coords
    }

    /// Pixels `lo..hi`.
    pub fn part(&self, lo: usize, hi: usize) -> AxisPart<'_> {
        assert!(lo <= hi && hi <= self.len());
        AxisPart { axis: self, lo, hi }
    }
}

/// Some pixels of an [`Axis`].
#[derive(Clone, Copy, Debug)]
pub struct AxisPart<'a> {
    axis: &'a Axis,
    lo: usize,
    hi: usize,
}

impl<'a> AxisPart<'a> {
    pub fn len(&self) -> usize {
        self.hi - self.lo
    }

    pub fn is_empty(&self) -> bool {
        self.hi == self.lo
    }

    pub fn get(&self, i: usize) -> &'a [i32] {
        self.axis.get(self.lo + i)
    }

    pub fn iter(&self) -> impl Iterator<Item = &'a [i32]> + use<'a> {
        let (axis, lo, hi) = (self.axis, self.lo, self.hi);
        (lo..hi).map(move |i| axis.get(i))
    }

    /// Their coordinates, group after group.
    pub fn coords(&self) -> &'a [i32] {
        let a = self.axis;
        match &a.ends {
            None => &a.coords[self.lo..self.hi],
            Some(_) if self.lo == self.hi => &a.coords[..0],
            Some(e) => &a.coords[if self.lo == 0 { 0 } else { e[self.lo - 1] }..e[self.hi - 1]],
        }
    }

    /// Whether each pixel takes one coordinate.
    pub fn singles(&self) -> bool {
        self.axis.ends.is_none()
    }
}

impl Plan {
    /// BitBlt: the same size, source at `(sx, sy)`; a negative width or
    /// height moves both rectangles' origins (run r1,
    /// bitblt-negative-width), it does not mirror.
    pub fn copy(x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32) -> Plan {
        Plan::copy_in(&Reach::ALL, (x, y, w, h), (sx, sy))
    }

    /// [`Plan::copy`] for what `reach` leaves of the destination.
    pub fn copy_in(reach: &Reach, (x, y, w, h): (i32, i32, i32, i32), (sx, sy): (i32, i32)) -> Plan {
        let whole = Plan::copied(x, y, w, h);
        let dest = part(whole, reach);
        let from = |s: i32, n: i32| if n < 0 { s.saturating_add(n) } else { s };
        let axis = |lo: i32, hi: i32, off: i64| {
            let at = |i: i32| (i64::from(i) + off).clamp(i32::MIN.into(), i32::MAX.into()) as i32;
            // Where neither end is beyond the numbers nothing between is.
            let (first, last) = (i64::from(lo) + off, i64::from(hi) + off);
            Axis::singles(match (i32::try_from(first), i32::try_from(last)) {
                (Ok(first), Ok(last)) => (first..last).collect(),
                _ => (lo..hi).map(at).collect(),
            })
        };
        Plan {
            dest,
            cols: axis(dest.left, dest.right, i64::from(from(sx, w)) - i64::from(whole.left)),
            rows: axis(dest.top, dest.bottom, i64::from(from(sy, h)) - i64::from(whole.top)),
            mode: stretch_mode::BLACKONWHITE,
        }
    }

    /// Where [`Plan::copy`] copies to.
    pub fn copied(x: i32, y: i32, w: i32, h: i32) -> Rect {
        let axis = |at: i32, n: i32| {
            let start = if n < 0 { at.saturating_add(n) } else { at };
            (start, start.saturating_add(n.saturating_abs()))
        };
        let ((l, r), (t, b)) = (axis(x, w), axis(y, h));
        Rect::new(l, t, r, b)
    }

    /// The same plan with stretch mode `mode`.
    pub fn with_mode(mut self, mode: u8) -> Plan {
        self.mode = mode;
        self
    }

    /// StretchBlt (`one_pixel_rule`) and StretchDIBits: a negative extent
    /// covers the pixels before its origin plus the origin itself (run r1,
    /// stretch-2: `x = 9, w = -7` covers 3..=9), and a negative extent on
    /// one side only mirrors: the source is read reversed through the
    /// general mapping (run r2, stretch-*-mirror-*). StretchBlt's
    /// one-pixel-difference rule of [`crate::stretch::axis`] holds for an
    /// axis that is not mirrored: horizontally always (run r3,
    /// stretch2d-*), vertically unless the width shrinks by more than one
    /// pixel (run r2 stretch-col-3/5, r3 stretch2d-1x4-* and -8x2-7x1 keep
    /// it; run r1 stretch-6, 8 to 5 wide, maps 4 rows to 3 generally).
    /// StretchDIBits maps generally on both axes (run r3,
    /// stretchdib-groups-*).
    #[allow(clippy::too_many_arguments)]
    pub fn stretch(x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32, sw: i32, sh: i32, one_pixel_rule: bool) -> Plan {
        Plan::stretch_in(&Reach::ALL, (x, y, w, h), (sx, sy, sw, sh), one_pixel_rule)
    }

    /// [`Plan::stretch`] for what `reach` leaves of the destination and the
    /// source.
    pub fn stretch_in(
        reach: &Reach,
        (x, y, w, h): (i32, i32, i32, i32),
        (sx, sy, sw, sh): (i32, i32, i32, i32),
        one_pixel_rule: bool,
    ) -> Plan {
        if w == 0 || h == 0 || sw == 0 || sh == 0 {
            return Plan { dest: Rect::new(x, y, x, y), cols: Axis::default(), rows: Axis::default(), mode: 1 };
        }
        // The width shrinking by more than one pixel (the ANDing path)
        // turns the vertical rule off.
        let shrinks_x = w.unsigned_abs() + 1 < sw.unsigned_abs();
        let (to, from) = (&reach.to, &reach.from);
        let (l, r, cols) = axis_plan((x, w), (sx, sw), one_pixel_rule, (to.left, to.right), (from.left, from.right));
        let rule = one_pixel_rule && !shrinks_x;
        let (t, b, rows) = axis_plan((y, h), (sy, sh), rule, (to.top, to.bottom), (from.top, from.bottom));
        Plan { dest: Rect::new(l, t, r, b), cols, rows, mode: 1 }
    }

    /// The same plan reading a source moved by (`dx`, `dy`): a window DC's
    /// coordinates onto its top-level frame.
    pub fn source_moved(&self, dx: i32, dy: i32) -> Plan {
        let shift = |v: &Axis, d: i32| {
            let mut v = v.clone();
            v.coords_mut().iter_mut().for_each(|c| *c = c.saturating_add(d));
            v
        };
        Plan { dest: self.dest, cols: shift(&self.cols, dx), rows: shift(&self.rows, dy), mode: self.mode }
    }
}

/// What a plan need not look beyond: where the destination can be drawn on,
/// and where the source has pixels. A program may ask for 2 billion pixels
/// each way of which a bitmap has a hundred; only these are planned.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub to: Rect,
    pub from: Rect,
}

impl Reach {
    pub const ALL: Reach = {
        let all = Rect { left: i32::MIN, top: i32::MIN, right: i32::MAX, bottom: i32::MAX };
        Reach { to: all, from: all }
    };
}

/// The part of `whole` in `reach`; an empty one is at `whole`'s origin.
fn part(whole: Rect, reach: &Reach) -> Rect {
    let r = whole.intersect(&reach.to);
    if r.is_empty() { Rect::new(whole.left, whole.top, whole.left, whole.top) } else { r }
}

/// One axis of a stretch: destination start and end, and the source
/// coordinates of each destination pixel in order, all within the two
/// ranges.
fn axis_plan(
    (d, dn): (i32, i32),
    (s, sn): (i32, i32),
    one_pixel_rule: bool,
    to: (i32, i32),
    from: (i32, i32),
) -> (i32, i32, Axis) {
    let forward = |at: i32, n: i32| {
        if n < 0 { (at.saturating_add(n).saturating_add(1), n.saturating_neg(), true) } else { (at, n, false) }
    };
    let ((dstart, dlen, drev), (sstart, slen, srev)) = (forward(d, dn), forward(s, sn));
    let mirror = drev != srev;
    let (start, end) = (dstart.max(to.0), dstart.saturating_add(dlen).min(to.1));
    if start >= end {
        return (dstart, dstart, Axis::default());
    }
    // Indices along the two, and back.
    let index = |v: i64, n: i32| v.clamp(0, n.into()) as u32;
    let (d0, s0, last) = (i64::from(dstart), i64::from(sstart), i64::from(sstart) + i64::from(slen));
    let part = index(i64::from(start) - d0, dlen)..index(i64::from(end) - d0, dlen);
    let (lo, hi) = (i64::from(from.0), i64::from(from.1));
    let source = if mirror { (last - hi, last - lo) } else { (lo - s0, hi - s0) };
    let source = index(source.0, slen)..index(source.1, slen);
    // [`stretch::axis`] with the rule, [`stretch::general`] without, flat.
    let (coords, ends) = stretch::flat(slen as u32, dlen as u32, !mirror && one_pixel_rule, part, source);
    let at = |i: u32| if mirror { last - 1 - i64::from(i) } else { s0 + i64::from(i) };
    let coords = coords.into_iter().map(|i| at(i).clamp(i32::MIN.into(), i32::MAX.into()) as i32).collect();
    (start, end, Axis { coords, ends })
}

/// A source gathered in the destination's raw format over `area`.
#[derive(Clone, Debug)]
pub struct Gathered {
    pub area: Rect,
    pub vals: Vec<u32>,
    /// `None`: every pixel has a source value.
    pub present: Option<Vec<bool>>,
}

/// A source for a draw: values in the destination's raw format, or the
/// bytes of a same-format copy ([`gather_rows`]).
#[derive(Debug)]
pub enum Gather {
    Vals(Gathered),
    Rows(Rows),
}

/// A same-format copy's source bytes (D741): `area`'s rows in order, each
/// `row_bytes` long, as the destination stores them.
#[derive(Debug)]
pub struct Rows {
    pub area: Rect,
    pub pixel_bytes: usize,
    pub row_bytes: usize,
    /// At least `area.height() * row_bytes` bytes (a reused buffer may be
    /// longer).
    pub bytes: Vec<u8>,
}

/// The offset (source minus destination) by which `plan` maps every
/// destination pixel to one source pixel: a copy, or a stretch to the same
/// size that does not mirror. `None` for any other mapping.
pub fn copy_offset(plan: &Plan) -> Option<(i32, i32)> {
    fn axis(groups: &Axis, start: i32) -> Option<i32> {
        let all = groups.part(0, groups.len());
        if !all.singles() {
            return None;
        }
        let coords = all.coords();
        let off = i64::from(*coords.first()?) - i64::from(start);
        let ok = coords.iter().enumerate().all(|(i, &c)| i64::from(c) == i64::from(start) + off + i as i64);
        i32::try_from(off).ok().filter(|_| ok)
    }
    Some((axis(&plan.cols, plan.dest.left)?, axis(&plan.rows, plan.dest.top)?))
}

/// The part of a source bitmap a same-format copy takes ([`copied_part`]):
/// `area` of the destination comes from `from` of the source.
#[derive(Clone, Copy, Debug)]
pub struct CopiedPart {
    pub area: Rect,
    from: Rect,
    pixel_bytes: usize,
    row_bytes: usize,
}

/// What a SRCCOPY through `plan` copies as bytes (D741), when the source and
/// destination formats are the same and of whole bytes per pixel, `plan`
/// copies ([`copy_offset`]) and every pixel of `area` (a part of `plan.dest`)
/// has its source inside the source bitmap: then [`gather`] would convert
/// nothing and leave no pixel absent, and its rows' bytes are the
/// destination's. `None` where these do not hold.
pub fn copied_part(plan: &Plan, layout: &Layout, src: &Pixel, dst: &Pixel, area: Rect) -> Option<CopiedPart> {
    let pixel_bytes = match dst.bpp() {
        b @ (8 | 16 | 24 | 32) => b as usize / 8,
        _ => return None,
    };
    if src != dst {
        return None;
    }
    let area = area.intersect(&plan.dest);
    if area.is_empty() {
        return None;
    }
    let (ox, oy) = copy_offset(plan)?;
    let from = Rect::new(
        area.left.checked_add(ox)?,
        area.top.checked_add(oy)?,
        area.right.checked_add(ox)?,
        area.bottom.checked_add(oy)?,
    );
    if from.intersect(&layout.bounds()) != from {
        return None;
    }
    Some(CopiedPart { area, from, pixel_bytes, row_bytes: area.width() as usize * pixel_bytes })
}

/// [`copied_part`]'s bytes, where it applies: every row is read into the
/// buffer from `buf` (a reused one, grown when short) before anything is
/// drawn, so unreadable bits draw nothing, as with [`gather`].
pub fn gather_rows(
    plan: &Plan,
    src: &Source,
    dst: &Pixel,
    area: Rect,
    buf: impl FnOnce() -> Vec<u8>,
) -> Option<Result<Rows, Fault>> {
    let part = copied_part(plan, &src.layout, src.pixel, dst, area)?;
    Some(read_part(&part, &src.layout, src.bits, buf()))
}

fn read_part(part: &CopiedPart, layout: &Layout, bits: &dyn Bits, mut buf: Vec<u8>) -> Result<Rows, Fault> {
    let CopiedPart { area, from, pixel_bytes, row_bytes } = *part;
    let need = row_bytes * area.height() as usize;
    if buf.len() < need {
        buf.resize(need, 0);
    }
    let at = from.left as u64 * pixel_bytes as u64;
    for (j, y) in (from.top..from.bottom).enumerate() {
        bits.read(layout.row(y as u32) + at, &mut buf[j * row_bytes..(j + 1) * row_bytes])?;
    }
    Ok(Rows { area, pixel_bytes, row_bytes, bytes: buf })
}

/// A same-format copy whose source is still in guest memory (D1063): copied
/// straight to a destination there ([`GuestCopy::draw`]) or read like
/// [`gather_rows`] ([`GuestCopy::read`]).
#[derive(Clone, Copy, Debug)]
pub struct GuestCopy<'a> {
    pub part: CopiedPart,
    pub layout: Layout,
    pub bits: GuestBits<'a>,
}

impl GuestCopy<'_> {
    pub fn read(&self, buf: Vec<u8>) -> Result<Rows, Fault> {
        read_part(&self.part, &self.layout, &self.bits, buf)
    }

    /// [`put_rows`] onto `dst`, without the buffer: each clipped row, in the
    /// same order. `None` (nothing drawn) where that could differ from
    /// reading the whole source first, which [`GuestMemory::copy_direct`]
    /// decides, or where a row lies outside its bitmap's bits.
    ///
    /// [`GuestMemory::copy_direct`]: guest_mem::GuestMemory::copy_direct
    pub fn draw(&self, dst: &GuestBits, layout: &Layout, area: Rect, clip: &[Rect]) -> Option<Result<Rect, Fault>> {
        let CopiedPart { area: whole, from, pixel_bytes, row_bytes } = self.part;
        let pb = pixel_bytes as u64;
        let (dx, dy) = (from.left - whole.left, from.top - whole.top);
        let bounds = layout.bounds();
        let mut runs: Vec<CopyRun> = Vec::with_capacity(whole.height() as usize);
        let mut changed = Rect::default();
        for c in clip {
            let part = area.intersect(c).intersect(&bounds).intersect(&whole);
            if part.is_empty() {
                continue;
            }
            changed = changed.union(&part);
            let len = part.width() as usize * pixel_bytes;
            for y in part.top..part.bottom {
                let run = CopyRun {
                    dst: dst.addr(layout.row(y as u32) + part.left as u64 * pb, len).ok()?,
                    src: self.bits.addr(self.layout.row((y + dy) as u32) + (part.left + dx) as u64 * pb, len).ok()?,
                    len,
                };
                match runs.last_mut() {
                    // Rows that follow each other in both are one run.
                    Some(r) if r.dst + r.len as u64 == run.dst && r.src + r.len as u64 == run.src => r.len += len,
                    _ => runs.push(run),
                }
            }
        }
        if runs.is_empty() {
            return None;
        }
        // The rows [`GuestCopy::read`] reads, clipped or not, and what lies
        // between them.
        let (a, b) = (self.layout.row(from.top as u32), self.layout.row(from.bottom as u32 - 1));
        let len = a.abs_diff(b) + row_bytes as u64;
        let start = self.bits.addr(a.min(b) + from.left as u64 * pb, usize::try_from(len).ok()?).ok()?;
        Some(dst.mem.copy_direct((start, len), &runs)?.map(|()| changed).map_err(|_| Fault))
    }
}

/// [`apply`] of SRCCOPY with a source gathered by [`gather_rows`]: each
/// clipped row's bytes are written as they are (D741).
///
/// When the rows are the whole surface, top-down at its stride, and one
/// clip rectangle holds it, every byte would be replaced: owned bits then
/// take the rows' buffer whole, and `rows` keeps the bits it replaced
/// ([`Bits::swap_whole`]).
pub fn put_rows(dst: &mut Surface, area: Rect, clip: &[Rect], rows: &mut Rows) -> Result<Rect, Fault> {
    debug_assert_eq!(dst.pixel.bpp() as usize, rows.pixel_bytes * 8);
    let bounds = dst.layout.bounds();
    let pb = rows.pixel_bytes;
    let whole = rows.area == bounds
        && area.intersect(&bounds) == bounds
        && clip.iter().any(|c| c.intersect(&bounds) == bounds)
        && dst.layout.top_down
        && dst.layout.stride as usize == rows.row_bytes;
    if whole {
        rows.bytes.truncate(dst.layout.size() as usize);
        if dst.bits.swap_whole(&mut rows.bytes) {
            return Ok(bounds);
        }
    }
    let mut changed = Rect::default();
    for c in clip {
        let part = area.intersect(c).intersect(&bounds).intersect(&rows.area);
        if part.is_empty() {
            continue;
        }
        changed = changed.union(&part);
        let n = part.width() as usize * pb;
        let at = part.left as u64 * pb as u64;
        for y in part.top..part.bottom {
            let k = (y - rows.area.top) as usize * rows.row_bytes + (part.left - rows.area.left) as usize * pb;
            dst.bits.write(dst.layout.row(y as u32) + at, &rows.bytes[k..k + n])?;
        }
    }
    Ok(changed)
}

/// Convert a source raw value to the destination's raw value.
fn convert(src: &Pixel, dst: &Pixel, raw: u32) -> u32 {
    if src == dst {
        return raw & dst.raw_mask();
    }
    dst.encode(src.decode(raw))
}

/// [`convert`] for one gather (D741): the same format is a mask, and a
/// source of at most 8 bpp keeps each value's conversion in a table, so a
/// palette's nearest colour is searched once per index: filled as values
/// are met, or whole up front ([`Converter::fill`]) for a gather large
/// enough to pay for it.
struct Converter<'a> {
    src: &'a Pixel,
    dst: &'a Pixel,
    /// `Some(mask)`: the formats are the same.
    same: Option<u32>,
    table: Vec<u32>,
    filled: Vec<bool>,
    /// Every entry of `table` is filled.
    full: bool,
}

impl<'a> Converter<'a> {
    fn new(src: &'a Pixel, dst: &'a Pixel) -> Converter<'a> {
        let same = (src == dst).then(|| dst.raw_mask());
        let n = if same.is_none() && src.bpp() <= 8 { 1 << src.bpp() } else { 0 };
        Converter { src, dst, same, table: vec![0; n], filled: vec![false; n], full: false }
    }

    /// Fill the whole table when converting `pixels` values costs more
    /// than filling it: a palette destination searches its colours for
    /// each entry.
    fn fill_for(&mut self, pixels: usize) {
        let search = match self.dst {
            Pixel::Indexed { table, .. } => table.len().max(1),
            _ => 1,
        };
        if self.table.is_empty() || self.full || pixels < self.table.len() * search {
            return;
        }
        for raw in 0..self.table.len() {
            if !self.filled[raw] {
                self.table[raw] = convert(self.src, self.dst, raw as u32);
            }
        }
        self.full = true;
    }

    fn get(&mut self, raw: u32) -> u32 {
        if let Some(m) = self.same {
            return raw & m;
        }
        let i = raw as usize;
        if i >= self.table.len() {
            return convert(self.src, self.dst, raw);
        }
        if !self.full && !self.filled[i] {
            self.table[i] = convert(self.src, self.dst, raw);
            self.filled[i] = true;
        }
        self.table[i]
    }

    /// Append `from`'s values at `at` (each an index into `from`),
    /// converted.
    fn extend(&mut self, from: &[u32], at: impl Iterator<Item = usize>, vals: &mut Vec<u32>) {
        match self.same {
            Some(m) => vals.extend(at.map(|i| from[i] & m)),
            None if self.full => {
                let t = &self.table;
                vals.extend(at.map(|i| t[from[i] as usize]));
            }
            None => at.for_each(|i| {
                let v = self.get(from[i]);
                vals.push(v);
            }),
        }
    }
}

/// Mark pixel `k` of `n` absent, making the mask at the first.
fn absent(present: &mut Option<Vec<bool>>, n: usize, k: usize) {
    present.get_or_insert_with(|| vec![true; n])[k] = false;
}

/// Gather the source pixels `plan` maps onto `area` (a part of
/// `plan.dest`), in `dst`'s format. Source pixels outside the source
/// bitmap are absent: those destination pixels are left alone (run r1,
/// bitblt-src-outside).
pub fn gather(plan: &Plan, src: &Source, dst: &Pixel, area: Rect) -> Result<Gathered, Fault> {
    let area = area.intersect(&plan.dest);
    let (w, h) = (area.width().max(0) as usize, area.height().max(0) as usize);
    if w == 0 || h == 0 {
        return Ok(Gathered { area, vals: Vec::new(), present: None });
    }
    let sb = src.layout.bounds();
    let cols = plan.cols.part((area.left - plan.dest.left) as usize, (area.right - plan.dest.left) as usize);
    let rows = plan.rows.part((area.top - plan.dest.top) as usize, (area.bottom - plan.dest.top) as usize);
    // The source columns needed, read once per source row.
    let (mut cmin, mut cmax) = (i32::MAX, i32::MIN);
    for &c in cols.coords() {
        if c >= sb.left && c < sb.right {
            cmin = cmin.min(c);
            cmax = cmax.max(c);
        }
    }
    let mut conv = Converter::new(src.pixel, dst);
    conv.fill_for(w * h);
    let mut present = None;
    let vals = if cols.singles() && rows.singles() {
        gather_single(src, &mut conv, cols.coords(), rows.coords(), (cmin, cmax), &mut present)?
    } else {
        let mut vals = vec![0u32; w * h];
        gather_groups(plan.mode, src, &mut conv, cols, rows, (cmin, cmax), &mut vals, &mut present)?;
        vals
    };
    Ok(Gathered { area, vals, present })
}

/// [`gather`] where each destination pixel takes one source pixel (a copy,
/// or a stretch that does not shrink): nothing combines, the stretch mode
/// changes nothing, and the values are made row after row (D741): each
/// column's place in the source row is worked out once, a row of
/// ascending neighbouring columns converts as a run, and a destination row
/// taking the same source row as the one above repeats its values.
fn gather_single(
    src: &Source,
    conv: &mut Converter,
    cols: &[i32],
    rows: &[i32],
    (cmin, cmax): (i32, i32),
    present: &mut Option<Vec<bool>>,
) -> Result<Vec<u32>, Fault> {
    let (w, n) = (cols.len(), cols.len() * rows.len());
    let sb = src.layout.bounds();
    let bpp = src.pixel.bpp();
    // Each column's offset in a source row read from `cmin`; `None` outside
    // the source.
    let at: Vec<Option<usize>> =
        cols.iter().map(|&c| (c >= sb.left && c < sb.right).then(|| (c - cmin) as usize)).collect();
    let inside = at.iter().all(Option::is_some);
    let offsets: Vec<usize> = if inside { at.iter().flatten().copied().collect() } else { Vec::new() };
    let run = inside && offsets.iter().enumerate().all(|(i, &o)| o == offsets[0] + i);
    let mut vals = Vec::with_capacity(n);
    let (mut scratch, mut row) = (Vec::new(), Vec::new());
    // The source row the last destination row took, and where its values
    // start.
    let mut prev: Option<(i32, usize)> = None;
    for (j, &r) in rows.iter().enumerate() {
        if r < sb.top || r >= sb.bottom || cmin > cmax {
            vals.resize(vals.len() + w, 0);
            (j * w..(j + 1) * w).for_each(|k| absent(present, n, k));
            continue;
        }
        let start = vals.len();
        match prev {
            Some((p, from)) if p == r => vals.extend_from_within(from..from + w),
            _ => {
                read_row_into(
                    src.bits,
                    &src.layout,
                    bpp,
                    r as u32,
                    cmin as u32,
                    cmax as u32 + 1,
                    &mut scratch,
                    &mut row,
                )?;
                if run && conv.same == Some(u32::MAX) {
                    vals.extend_from_slice(&row[offsets[0]..offsets[0] + w]);
                } else if inside {
                    conv.extend(&row, offsets.iter().copied(), &mut vals);
                } else {
                    for &o in &at {
                        let v = o.map_or(0, |o| conv.get(row[o]));
                        vals.push(v);
                    }
                }
                prev = Some((r, start));
            }
        }
        if !inside {
            for (i, o) in at.iter().enumerate() {
                if o.is_none() {
                    absent(present, n, j * w + i);
                }
            }
        }
    }
    Ok(vals)
}

/// [`gather`] where a destination pixel may take a group of source pixels
/// (a shrinking stretch), combined by the stretch mode.
#[allow(clippy::too_many_arguments)]
fn gather_groups(
    mode: u8,
    src: &Source,
    conv: &mut Converter,
    cols: AxisPart,
    rows: AxisPart,
    (cmin, cmax): (i32, i32),
    vals: &mut [u32],
    present: &mut Option<Vec<bool>>,
) -> Result<(), Fault> {
    let (w, n) = (cols.len(), vals.len());
    let sb = src.layout.bounds();
    let bpp = src.pixel.bpp();
    // Each source row needed, read once, kept by its offset from the first.
    let (mut rmin, mut rmax) = (i32::MAX, i32::MIN);
    for &r in rows.coords() {
        if r >= sb.top && r < sb.bottom {
            rmin = rmin.min(r);
            rmax = rmax.max(r);
        }
    }
    let mut cache: Vec<Option<Vec<u32>>> =
        if rmin <= rmax { vec![None; (i64::from(rmax) - i64::from(rmin) + 1) as usize] } else { Vec::new() };
    let mut scratch = Vec::new();
    for (j, rg) in rows.iter().enumerate() {
        for &r in rg {
            if r >= sb.top && r < sb.bottom && cmin <= cmax && cache[(r - rmin) as usize].is_none() {
                let mut row = Vec::new();
                read_row_into(
                    src.bits,
                    &src.layout,
                    bpp,
                    r as u32,
                    cmin as u32,
                    cmax as u32 + 1,
                    &mut scratch,
                    &mut row,
                )?;
                cache[(r - rmin) as usize] = Some(row);
            }
        }
        for (i, cg) in cols.iter().enumerate() {
            let mut acc: Option<u32> = None;
            // HALFTONE: channel sums and the count.
            let mut sum = [0u64; 4];
            for &r in rg {
                if r < sb.top || r >= sb.bottom {
                    continue;
                }
                let Some(row) = &cache[(r - rmin) as usize] else { continue };
                for &c in cg {
                    if c >= sb.left && c < sb.right {
                        let v = row[(c - cmin) as usize];
                        acc = Some(match (acc, mode) {
                            (None, _) => v,
                            (Some(a), stretch_mode::WHITEONBLACK) => a | v,
                            (Some(a), stretch_mode::COLORONCOLOR | stretch_mode::HALFTONE) => a,
                            (Some(a), _) => a & v,
                        });
                        if mode == stretch_mode::HALFTONE {
                            let rgb = src.pixel.decode(v);
                            sum[0] += u64::from(rgb >> 16 & 0xFF);
                            sum[1] += u64::from(rgb >> 8 & 0xFF);
                            sum[2] += u64::from(rgb & 0xFF);
                            sum[3] += 1;
                        }
                    }
                }
            }
            let k = j * w + i;
            match acc {
                Some(_) if mode == stretch_mode::HALFTONE && sum[3] > 1 => {
                    let n = sum[3];
                    let ch = |s: u64| ((s + n / 2) / n) as u32;
                    vals[k] = conv.dst.encode(ch(sum[0]) << 16 | ch(sum[1]) << 8 | ch(sum[2]));
                }
                Some(v) => vals[k] = conv.get(v),
                None => absent(present, n, k),
            }
        }
    }
    Ok(())
}

/// The raw brush value at surface `(x, y)` in `pixel`'s format: a solid
/// brush on a monochrome bitmap is dithered (run r2, mono-dither-*);
/// `None` where a pattern leaves the pixel alone.
pub fn brush_raw(pixel: &Pixel, brush: &Brush, x: i32, y: i32) -> Option<u32> {
    Some(match brush {
        Brush::Null => 0,
        Brush::Solid(rgb) => match pixel {
            Pixel::Mono => dither_mono(*rgb, x, y),
            p => p.encode(*rgb),
        },
        Brush::Pen(rgb) => pixel.encode(*rgb),
        Brush::Pattern(p, (ox, oy)) => {
            if p.width == 0 || p.height == 0 {
                return None;
            }
            let px = (i64::from(x) - i64::from(*ox)).rem_euclid(i64::from(p.width)) as usize;
            let py = (i64::from(y) - i64::from(*oy)).rem_euclid(i64::from(p.height)) as usize;
            pixel.encode(p.cells[py * p.width as usize + px]?)
        }
    })
}

/// A brush in one surface's format for one operation (D741): [`brush_raw`]
/// with the colour encoded once, or a pattern's cells encoded once.
enum Prepared<'a> {
    /// The same value everywhere.
    Constant(Option<u32>),
    /// A solid brush dithered on a monochrome surface.
    Dithered(u32),
    Cells {
        pattern: &'a Pattern,
        origin: (i32, i32),
        cells: Vec<Option<u32>>,
    },
}

impl<'a> Prepared<'a> {
    fn new(pixel: &Pixel, brush: &'a Brush) -> Prepared<'a> {
        match brush {
            Brush::Solid(rgb) if *pixel == Pixel::Mono => Prepared::Dithered(*rgb),
            Brush::Pattern(p, o) if p.width != 0 && p.height != 0 => Prepared::Cells {
                pattern: p,
                origin: *o,
                cells: p.cells.iter().map(|c| c.map(|rgb| pixel.encode(rgb))).collect(),
            },
            // The null brush, a solid colour, a pen's colour, an empty
            // pattern: one value.
            b => Prepared::Constant(brush_raw(pixel, b, 0, 0)),
        }
    }

    /// [`brush_raw`] at surface `(x, y)`.
    fn at(&self, x: i32, y: i32) -> Option<u32> {
        match self {
            Prepared::Constant(v) => *v,
            Prepared::Dithered(rgb) => Some(dither_mono(*rgb, x, y)),
            Prepared::Cells { pattern: p, origin: (ox, oy), cells } => {
                let px = (i64::from(x) - i64::from(*ox)).rem_euclid(i64::from(p.width)) as usize;
                let py = (i64::from(y) - i64::from(*oy)).rem_euclid(i64::from(p.height)) as usize;
                cells[py * p.width as usize + px]
            }
        }
    }
}

/// Apply `rop` over `area` ∩ each clip rectangle, with the gathered source
/// if the operation reads one. A null brush in an operation that reads the
/// pattern draws nothing (run r1, fill-null-brush).
pub fn apply(
    dst: &mut Surface,
    area: Rect,
    clip: &[Rect],
    r: u8,
    brush: &Brush,
    src: Option<&Gathered>,
) -> Result<Rect, Fault> {
    if rop::uses_pattern(r) && *brush == Brush::Null {
        return Ok(Rect::default());
    }
    let pattern = rop::uses_pattern(r);
    let gaps = pattern && matches!(brush, Brush::Pattern(p, _) if p.cells.iter().any(Option::is_none));
    let prepared = if pattern { Prepared::new(dst.pixel, brush) } else { Prepared::Constant(Some(0)) };
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let mask = dst.pixel.raw_mask();
    let read_dst = rop::uses_destination(r) || gaps || src.is_some_and(|g| g.present.is_some());
    // SRCCOPY from a source present everywhere: the gathered row, masked,
    // is the output (D741).
    let copy = match src {
        Some(g) if r == 0xCC && g.present.is_none() => Some(g),
        _ => None,
    };
    let (mut scratch, mut d, mut out) = (Vec::new(), Vec::new(), Vec::new());
    let mut changed = Rect::default();
    for c in clip {
        let part = area.intersect(c).intersect(&bounds);
        let part = match src {
            Some(g) => part.intersect(&g.area),
            None => part,
        };
        if part.is_empty() {
            continue;
        }
        changed = changed.union(&part);
        let (x0, x1) = (part.left as u32, part.right as u32);
        let n = (x1 - x0) as usize;
        for y in part.top..part.bottom {
            if let Some(g) = copy {
                let k = ((y - g.area.top) * g.area.width() + (part.left - g.area.left)) as usize;
                let row = &g.vals[k..k + n];
                let row = if mask == u32::MAX {
                    row
                } else {
                    out.clear();
                    out.extend(row.iter().map(|&v| v & mask));
                    &out
                };
                write_row_with(dst.bits, &dst.layout, bpp, y as u32, x0, row, &mut scratch)?;
                continue;
            }
            if read_dst {
                read_row_into(dst.bits, &dst.layout, bpp, y as u32, x0, x1, &mut scratch, &mut d)?;
            } else {
                d.clear();
                d.resize(n, 0);
            }
            out.clear();
            out.extend_from_slice(&d);
            for (i, o) in out.iter_mut().enumerate() {
                let x = part.left + i as i32;
                let s = match src {
                    Some(g) => {
                        let k = ((y - g.area.top) * g.area.width() + (x - g.area.left)) as usize;
                        if g.present.as_ref().is_some_and(|p| !p[k]) {
                            continue;
                        }
                        g.vals[k]
                    }
                    None => 0,
                };
                let p = if pattern {
                    match prepared.at(x, y) {
                        Some(p) => p,
                        None => continue,
                    }
                } else {
                    0
                };
                *o = rop::apply(r, p, s, d[i]) & mask;
            }
            write_row_with(dst.bits, &dst.layout, bpp, y as u32, x0, &out, &mut scratch)?;
        }
    }
    Ok(changed)
}

/// Coverage to blend a colour through (rendered text, M9 Task 26, D385):
/// `alpha` is `width * height` values (0 to 255) over the rectangle at
/// (`left`, `top`) in device coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Coverage<'a> {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub alpha: &'a [u8],
}

/// Blend `rgb` through `cov` onto `dst`, clipped: each pixel moves from its
/// colour toward `rgb` by its coverage. A monochrome or palette surface
/// takes the colour where the coverage is at least half (its formats hold
/// no blend).
pub fn blend(dst: &mut Surface, cov: &Coverage, clip: &[Rect], rgb: u32) -> Result<Rect, Fault> {
    let area = Rect::new(cov.left, cov.top, cov.left.saturating_add(cov.width), cov.top.saturating_add(cov.height));
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let direct = matches!(dst.pixel, Pixel::Rgb24 | Pixel::Rgb32 | Pixel::Masks { .. });
    let mut changed = Rect::default();
    let mix = |d: u32, a: u32| -> u32 {
        let ch = |s: u32| -> u32 {
            let (c, t) = ((d >> s) & 0xFF, (rgb >> s) & 0xFF);
            ((c * (255 - a) + t * a + 127) / 255) << s
        };
        ch(16) | ch(8) | ch(0)
    };
    for c in clip {
        let part = area.intersect(c).intersect(&bounds);
        if part.is_empty() {
            continue;
        }
        let (x0, x1) = (part.left as u32, part.right as u32);
        let mut touched = false;
        for y in part.top..part.bottom {
            let row = (y - cov.top) as usize * cov.width as usize;
            let mut vals = read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?;
            let mut any = false;
            for (i, v) in vals.iter_mut().enumerate() {
                let a = u32::from(cov.alpha.get(row + (part.left - cov.left) as usize + i).copied().unwrap_or(0));
                if a == 0 {
                    continue;
                }
                any = true;
                *v = if direct {
                    dst.pixel.encode(mix(dst.pixel.decode(*v), a))
                } else if a >= 128 {
                    dst.pixel.encode(rgb)
                } else {
                    *v
                };
            }
            if any {
                write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &vals)?;
                touched = true;
            }
        }
        if touched {
            changed = changed.union(&part);
        }
    }
    Ok(changed)
}

/// GdiAlphaBlend's blend (D438), Learn's formulas on 8-bit channels: with
/// constant alpha only (`per_pixel` false) each channel, alpha included,
/// moves from the destination toward the source by `sca`/255; with
/// per-pixel alpha (AC_SRC_ALPHA, premultiplied source) the source scaled
/// by `sca`/255 is added to the destination scaled by one less the scaled
/// source alpha. `src` holds 32-bit ARGB values over its area. A
/// destination without an alpha channel blends its colour only.
pub fn alpha_blend(
    dst: &mut Surface,
    area: Rect,
    clip: &[Rect],
    src: &Gathered,
    sca: u32,
    per_pixel: bool,
) -> Result<Rect, Fault> {
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let argb = *dst.pixel == Pixel::Rgb32;
    let mut changed = Rect::default();
    let div = |v: u32| (v + 127) / 255;
    for c in clip {
        let part = area.intersect(c).intersect(&bounds).intersect(&src.area);
        if part.is_empty() {
            continue;
        }
        changed = changed.union(&part);
        let (x0, x1) = (part.left as u32, part.right as u32);
        for y in part.top..part.bottom {
            let mut row = read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?;
            for (i, v) in row.iter_mut().enumerate() {
                let x = part.left + i as i32;
                let k = ((y - src.area.top) * src.area.width() + (x - src.area.left)) as usize;
                if src.present.as_ref().is_some_and(|p| !p[k]) {
                    continue;
                }
                let s = src.vals[k];
                let d = if argb { *v } else { dst.pixel.decode(*v) };
                let ch = |w: u32, sh: u32| (w >> sh) & 0xFF;
                let mut out = 0u32;
                let sa = if per_pixel { div(ch(s, 24) * sca) } else { 0 };
                for sh in [0, 8, 16, 24] {
                    let (sc, dc) = (ch(s, sh), ch(d, sh));
                    let o =
                        if per_pixel { div(sc * sca) + div(dc * (255 - sa)) } else { div(sc * sca + dc * (255 - sca)) };
                    out |= o.min(255) << sh;
                }
                *v = if argb { out } else { dst.pixel.encode(out & 0xFFFFFF) };
            }
            write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &row)?;
        }
    }
    Ok(changed)
}

/// Write `src`'s present pixels, 32-bit `0xAARRGGBB` values, over `area`
/// under `clip`: GdiTransparentBlt's and GdiGradientFill's writes (D737).
/// A 32-bpp destination takes the alpha byte too when `keep_alpha`
/// (TransparentBlt "just copies the alpha value over"); otherwise the
/// colour is encoded in the destination's format.
pub fn put_argb(dst: &mut Surface, area: Rect, clip: &[Rect], src: &Gathered, keep_alpha: bool) -> Result<Rect, Fault> {
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let argb = *dst.pixel == Pixel::Rgb32;
    let mut changed = Rect::default();
    for c in clip {
        let part = area.intersect(c).intersect(&bounds).intersect(&src.area);
        if part.is_empty() {
            continue;
        }
        let (x0, x1) = (part.left as u32, part.right as u32);
        let mut touched = false;
        for y in part.top..part.bottom {
            let mut row = read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?;
            let mut any = false;
            for (i, v) in row.iter_mut().enumerate() {
                let x = part.left + i as i32;
                let k = ((y - src.area.top) * src.area.width() + (x - src.area.left)) as usize;
                if src.present.as_ref().is_some_and(|p| !p[k]) {
                    continue;
                }
                let s = src.vals[k];
                *v = if argb && keep_alpha { s } else { dst.pixel.encode(s & 0xFF_FFFF) };
                any = true;
            }
            if any {
                write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &row)?;
                touched = true;
            }
        }
        if touched {
            changed = changed.union(&part);
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests;
