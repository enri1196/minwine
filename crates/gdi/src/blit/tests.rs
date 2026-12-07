//! D741's fast paths against the generic blit they replace: the gather and
//! apply below are the algorithms as they were before D741 (a map of source
//! rows, a conversion and a brush value per pixel, every pixel through the
//! ROP), and every fast path must give the same pixels, the same changed
//! rectangle and the same errors on varied formats, plans, ROPs, brushes
//! and clips.

use super::*;
use crate::format::{MASKS_555, dib_stride};
use std::collections::HashMap;

/// xorshift64*: varied, repeatable inputs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u64) as i32
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// Every format the engine has, a palette shorter than its depth and
/// channels wider than 8 bits included.
fn formats(rng: &mut Rng) -> Vec<Pixel> {
    let table = |rng: &mut Rng, n: usize| (0..n).map(|_| rng.next() as u32 & 0xFF_FFFF).collect::<Vec<_>>();
    vec![
        Pixel::Mono,
        Pixel::Indexed { bpp: 1, table: vec![0, 0xFF_FFFF] },
        Pixel::Indexed { bpp: 4, table: table(rng, 16) },
        Pixel::Indexed { bpp: 8, table: table(rng, 256) },
        Pixel::Indexed { bpp: 8, table: table(rng, 20) },
        Pixel::masks(16, MASKS_555),
        Pixel::masks(16, [0xF800, 0x7E0, 0x1F]),
        Pixel::Rgb24,
        Pixel::Rgb32,
        Pixel::masks(32, [0xFF, 0xFF00, 0xFF_0000]),
        Pixel::masks(32, [0x3FF0_0000, 0xF_FC00, 0x3FF]),
    ]
}

fn layout(rng: &mut Rng, pixel: &Pixel) -> Layout {
    let (width, height) = (rng.range(1, 23) as u32, rng.range(1, 17) as u32);
    Layout { width, height, stride: dib_stride(width, pixel.bpp()).unwrap(), top_down: rng.below(2) == 0 }
}

/// A copy, a stretch (growing, shrinking, mirrored, either rule) or an
/// empty plan, partly outside the source now and then, in any stretch mode.
fn plan(rng: &mut Rng, src: &Layout) -> Plan {
    let (sw, sh) = (src.width as i32, src.height as i32);
    let p = match rng.below(4) {
        0 => Plan::copy(
            rng.range(-6, 20),
            rng.range(-6, 20),
            rng.range(-8, 30),
            rng.range(-8, 20),
            rng.range(-4, sw),
            rng.range(-4, sh),
        ),
        1 => Plan::copy(rng.range(-3, 10), rng.range(-3, 10), sw, sh, 0, 0),
        _ => Plan::stretch(
            rng.range(-6, 20),
            rng.range(-6, 20),
            rng.range(-30, 30),
            rng.range(-20, 20),
            rng.range(-4, sw),
            rng.range(-4, sh),
            rng.range(-sw - 4, sw + 4),
            rng.range(-sh - 4, sh + 4),
            rng.below(2) == 0,
        ),
    };
    p.with_mode(rng.range(1, 4) as u8)
}

fn brush(rng: &mut Rng) -> Brush {
    match rng.below(6) {
        0 => Brush::Null,
        1 => Brush::Solid(rng.next() as u32 & 0xFF_FFFF),
        2 => Brush::Pen(rng.next() as u32 & 0xFF_FFFF),
        3 => Brush::Pattern(Arc::new(Pattern { width: 0, height: 0, cells: Vec::new() }), (0, 0)),
        _ => {
            let (width, height) = (rng.range(1, 8) as u32, rng.range(1, 8) as u32);
            let gaps = rng.below(2) == 0;
            let cells = (0..width * height)
                .map(|_| if gaps && rng.below(3) == 0 { None } else { Some(rng.next() as u32 & 0xFF_FFFF) })
                .collect();
            Brush::Pattern(Arc::new(Pattern { width, height, cells }), (rng.range(-9, 9), rng.range(-9, 9)))
        }
    }
}

fn clip(rng: &mut Rng) -> Vec<Rect> {
    (0..rng.range(0, 3))
        .map(|_| {
            let (l, t) = (rng.range(-5, 20), rng.range(-5, 16));
            Rect::new(l, t, l + rng.range(0, 25), t + rng.range(0, 20))
        })
        .collect()
}

/// The ROPs a program uses most, and any other.
fn rop(rng: &mut Rng) -> u8 {
    const NAMED: [u8; 10] = [0xCC, 0xF0, 0x00, 0xFF, 0x55, 0x66, 0x5A, 0x88, 0xEE, 0x33];
    if rng.below(3) == 0 { rng.next() as u8 } else { NAMED[rng.below(NAMED.len() as u64) as usize] }
}

/// [`gather`] as it was before D741.
fn reference_gather(plan: &Plan, src: &Source, dst: &Pixel, area: Rect) -> Result<Gathered, Fault> {
    let area = area.intersect(&plan.dest);
    let (w, h) = (area.width().max(0) as usize, area.height().max(0) as usize);
    let mut vals = vec![0u32; w * h];
    let mut present = vec![true; w * h];
    let mut all = true;
    if w == 0 || h == 0 {
        return Ok(Gathered { area, vals, present: None });
    }
    let sb = src.layout.bounds();
    let bpp = src.pixel.bpp();
    let c0 = (area.left - plan.dest.left) as usize;
    let r0 = (area.top - plan.dest.top) as usize;
    let cols: Vec<&[i32]> = (0..w).map(|i| plan.cols.get(c0 + i)).collect();
    let rows: Vec<&[i32]> = (0..h).map(|j| plan.rows.get(r0 + j)).collect();
    let (mut cmin, mut cmax) = (i32::MAX, i32::MIN);
    for &c in cols.iter().copied().flatten() {
        if c >= sb.left && c < sb.right {
            cmin = cmin.min(c);
            cmax = cmax.max(c);
        }
    }
    let mut cache: HashMap<i32, Vec<u32>> = HashMap::new();
    for (j, rg) in rows.iter().enumerate() {
        for &r in rg.iter() {
            if r >= sb.top && r < sb.bottom && cmin <= cmax && !cache.contains_key(&r) {
                let row = read_row(src.bits, &src.layout, bpp, r as u32, cmin as u32, cmax as u32 + 1)?;
                cache.insert(r, row);
            }
        }
        for (i, cg) in cols.iter().enumerate() {
            let mut acc: Option<u32> = None;
            let mut sum = [0u64; 4];
            for &r in rg.iter() {
                let Some(row) = cache.get(&r) else { continue };
                for &c in cg.iter() {
                    if c >= sb.left && c < sb.right {
                        let v = row[(c - cmin) as usize];
                        acc = Some(match (acc, plan.mode) {
                            (None, _) => v,
                            (Some(a), stretch_mode::WHITEONBLACK) => a | v,
                            (Some(a), stretch_mode::COLORONCOLOR | stretch_mode::HALFTONE) => a,
                            (Some(a), _) => a & v,
                        });
                        if plan.mode == stretch_mode::HALFTONE {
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
                Some(_) if plan.mode == stretch_mode::HALFTONE && sum[3] > 1 => {
                    let n = sum[3];
                    let ch = |s: u64| ((s + n / 2) / n) as u32;
                    vals[k] = dst.encode(ch(sum[0]) << 16 | ch(sum[1]) << 8 | ch(sum[2]));
                }
                Some(v) => vals[k] = convert(src.pixel, dst, v),
                None => {
                    present[k] = false;
                    all = false;
                }
            }
        }
    }
    Ok(Gathered { area, vals, present: (!all).then_some(present) })
}

/// [`apply`] as it was before D741.
fn reference_apply(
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
    let bounds = dst.layout.bounds();
    let bpp = dst.pixel.bpp();
    let mask = dst.pixel.raw_mask();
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
        for y in part.top..part.bottom {
            let d = if rop::uses_destination(r) || gaps || src.is_some_and(|g| g.present.is_some()) {
                read_row(dst.bits, &dst.layout, bpp, y as u32, x0, x1)?
            } else {
                vec![0; (x1 - x0) as usize]
            };
            let mut out = d.clone();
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
                    match brush_raw(dst.pixel, brush, x, y) {
                        Some(p) => p,
                        None => continue,
                    }
                } else {
                    0
                };
                *o = rop::apply(r, p, s, d[i]) & mask;
            }
            write_row(dst.bits, &dst.layout, bpp, y as u32, x0, &out)?;
        }
    }
    Ok(changed)
}

/// Bits whose row at byte offset `bad` and after cannot be read.
struct Unreadable {
    bits: Vec<u8>,
    bad: u64,
}

impl Bits for Unreadable {
    fn read(&self, at: u64, buf: &mut [u8]) -> Result<(), Fault> {
        if at + buf.len() as u64 > self.bad {
            return Err(Fault);
        }
        self.bits.read(at, buf)
    }
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), Fault> {
        self.bits.write(at, data)
    }
}

fn same_gather(a: &Result<Gathered, Fault>, b: &Result<Gathered, Fault>) -> bool {
    match (a, b) {
        (Ok(a), Ok(b)) => a.area == b.area && a.vals == b.vals && a.present == b.present,
        (Err(a), Err(b)) => a == b,
        _ => false,
    }
}

#[test]
fn gather_equals_the_generic_gather() {
    let mut rng = Rng(0x00D7_4100_0000_0001);
    for round in 0..3000 {
        let fs = formats(&mut rng);
        let sp = &fs[rng.below(fs.len() as u64) as usize];
        let dp = &fs[rng.below(fs.len() as u64) as usize];
        let sl = layout(&mut rng, sp);
        let bits = rng.bytes(sl.size() as usize);
        let p = plan(&mut rng, &sl);
        let area = if rng.below(3) == 0 {
            let (l, t) = (rng.range(-8, 20), rng.range(-8, 20));
            Rect::new(l, t, l + rng.range(0, 30), t + rng.range(0, 20))
        } else {
            p.dest
        };
        let src = Source { layout: sl, pixel: sp, bits: &bits };
        let (a, b) = (gather(&p, &src, dp, area), reference_gather(&p, &src, dp, area));
        assert!(same_gather(&a, &b), "round {round}: {sp:?} to {dp:?}, {p:?}");
        // A source that faults part way faults both ways.
        let un = Unreadable { bits: bits.clone(), bad: rng.below(sl.size() + 1) };
        let src = Source { layout: sl, pixel: sp, bits: &un };
        let (a, b) = (gather(&p, &src, dp, area), reference_gather(&p, &src, dp, area));
        assert!(same_gather(&a, &b), "round {round} (fault): {sp:?} to {dp:?}, {p:?}");
    }
}

#[test]
fn apply_equals_the_generic_apply() {
    let mut rng = Rng(0x00D7_4100_0000_0002);
    for round in 0..3000 {
        let fs = formats(&mut rng);
        let sp = &fs[rng.below(fs.len() as u64) as usize];
        let dp = &fs[rng.below(fs.len() as u64) as usize];
        let (sl, dl) = (layout(&mut rng, sp), layout(&mut rng, dp));
        let sbits = rng.bytes(sl.size() as usize);
        let dbits = rng.bytes(dl.size() as usize);
        let p = plan(&mut rng, &sl);
        let r = rop(&mut rng);
        let b = brush(&mut rng);
        let cl = clip(&mut rng);
        let src = Source { layout: sl, pixel: sp, bits: &sbits };
        let g = if rop::uses_source(r) { Some(reference_gather(&p, &src, dp, p.dest).unwrap()) } else { None };
        let (mut x, mut y) = (dbits.clone(), dbits.clone());
        let a = apply(&mut Surface { layout: dl, pixel: dp, bits: &mut x }, p.dest, &cl, r, &b, g.as_ref());
        let e = reference_apply(&mut Surface { layout: dl, pixel: dp, bits: &mut y }, p.dest, &cl, r, &b, g.as_ref());
        assert_eq!(a, e, "round {round}: rop {r:#x}, {b:?}, {dp:?}");
        assert!(x == y, "round {round}: rop {r:#x}, {b:?}, {sp:?} to {dp:?}, {p:?}");
    }
}

#[test]
fn same_format_copies_equal_gather_and_apply() {
    let mut rng = Rng(0x00D7_4100_0000_0003);
    let mut taken = 0;
    for round in 0..4000 {
        let fs = formats(&mut rng);
        let sp = &fs[rng.below(fs.len() as u64) as usize];
        // The same format mostly, so that most rounds take the copy.
        let dp = if rng.below(4) == 0 { &fs[rng.below(fs.len() as u64) as usize] } else { sp };
        let (sl, dl) = (layout(&mut rng, sp), layout(&mut rng, dp));
        let sbits = rng.bytes(sl.size() as usize);
        let dbits = rng.bytes(dl.size() as usize);
        let p = match rng.below(3) {
            // Inside the source, so the copy applies.
            0 => {
                let (w, h) = (rng.range(1, sl.width as i32), rng.range(1, sl.height as i32));
                let (sx, sy) = (rng.range(0, sl.width as i32 - w), rng.range(0, sl.height as i32 - h));
                Plan::copy(rng.range(-6, 20), rng.range(-6, 16), w, h, sx, sy)
            }
            _ => plan(&mut rng, &sl),
        };
        let cl = clip(&mut rng);
        // Now and then a source that faults part way.
        let bad = if rng.below(4) == 0 { rng.below(sl.size() + 1) } else { u64::MAX };
        let un = Unreadable { bits: sbits.clone(), bad };
        let src = Source { layout: sl, pixel: sp, bits: &un };
        let Some(rows) = gather_rows(&p, &src, dp, p.dest, || vec![0xEE; rng.below(64) as usize]) else {
            // It declines exactly where it would differ: another format, a
            // depth below a byte, a plan that is no copy, a source part
            // outside the bitmap.
            let g = gather(&p, &src, dp, p.dest);
            let whole = dp.bpp() >= 8 && sp == dp && copy_offset(&p).is_some();
            let absent = g.as_ref().map_or(true, |g| g.present.is_some());
            assert!(!whole || absent || p.dest.is_empty(), "round {round}");
            continue;
        };
        let g = reference_gather(&p, &src, dp, p.dest);
        let (Ok(mut rows), Ok(g)) = (rows, g.as_ref()) else {
            assert!(g.is_err(), "round {round}: both fault");
            continue;
        };
        taken += 1;
        assert!(g.present.is_none(), "round {round}");
        let (mut x, mut y) = (dbits.clone(), dbits.clone());
        let a = put_rows(&mut Surface { layout: dl, pixel: dp, bits: &mut x }, p.dest, &cl, &mut rows);
        let e = reference_apply(
            &mut Surface { layout: dl, pixel: dp, bits: &mut y },
            p.dest,
            &cl,
            0xCC,
            &Brush::Null,
            Some(g),
        );
        assert_eq!(a, e, "round {round}");
        assert!(x == y, "round {round}: {sp:?}, {p:?}");
    }
    assert!(taken > 500, "the copy was taken {taken} times");
}

/// Bits that refuse [`Bits::swap_whole`], as guest memory does.
struct NoSwap(Vec<u8>);

impl Bits for NoSwap {
    fn read(&self, at: u64, buf: &mut [u8]) -> Result<(), Fault> {
        self.0.read(at, buf)
    }
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), Fault> {
        self.0.write(at, data)
    }
}

/// A copy over the whole of a top-down destination hands it the rows'
/// buffer, and gets the old bits back; the pixels and the changed
/// rectangle are the generic path's, and bits that cannot be exchanged
/// are written row by row to the same result.
#[test]
fn a_whole_surface_copy_exchanges_the_buffers() {
    let mut rng = Rng(0x00D7_4100_0000_0005);
    let mut swapped = 0;
    for round in 0..2000 {
        let fs = formats(&mut rng);
        let pixel = &fs[rng.below(fs.len() as u64) as usize];
        if pixel.bpp() < 8 {
            continue;
        }
        let dl = Layout { top_down: rng.below(4) != 0, ..layout(&mut rng, pixel) };
        let sl = Layout {
            width: dl.width + rng.range(0, 5) as u32,
            height: dl.height + rng.range(0, 5) as u32,
            stride: 0,
            top_down: rng.below(2) == 0,
        };
        let sl = Layout { stride: dib_stride(sl.width, pixel.bpp()).unwrap(), ..sl };
        let sbits = rng.bytes(sl.size() as usize);
        let dbits = rng.bytes(dl.size() as usize);
        let (sx, sy) = (rng.range(0, (sl.width - dl.width) as i32), rng.range(0, (sl.height - dl.height) as i32));
        // Over the whole destination, now and then a little beyond it.
        let (x, y) = (-rng.range(0, 2), -rng.range(0, 2));
        let p = Plan::copy(x, y, dl.width as i32 - x, dl.height as i32 - y, sx + x, sy + y);
        let clip = match rng.below(3) {
            0 => vec![Rect::new(-9, -9, 999, 999)],
            1 => vec![Rect::new(0, 0, 3, 2), dl.bounds()],
            _ => vec![Rect::new(1, 0, dl.width as i32, dl.height as i32)],
        };
        let src = Source { layout: sl, pixel, bits: &sbits };
        // The rows of the area inside the destination, as `draw` gathers them.
        let area = p.dest.intersect(&dl.bounds());
        let Some(Ok(mut rows)) = gather_rows(&p, &src, pixel, area, || vec![7; rng.below(9) as usize]) else {
            panic!("round {round}: the copy applies");
        };
        let g = reference_gather(&p, &src, pixel, area).unwrap();
        let mut y = dbits.clone();
        let e = reference_apply(
            &mut Surface { layout: dl, pixel, bits: &mut y },
            area,
            &clip,
            0xCC,
            &Brush::Null,
            Some(&g),
        );
        let mut no = NoSwap(dbits.clone());
        let mut rows2 = Rows {
            area: rows.area,
            pixel_bytes: rows.pixel_bytes,
            row_bytes: rows.row_bytes,
            bytes: rows.bytes.clone(),
        };
        let b = put_rows(&mut Surface { layout: dl, pixel, bits: &mut no }, area, &clip, &mut rows2);
        let mut x = dbits.clone();
        let a = put_rows(&mut Surface { layout: dl, pixel, bits: &mut x }, area, &clip, &mut rows);
        assert_eq!((a, b), (e, e), "round {round}");
        assert!(x == y && no.0 == y, "round {round}: {pixel:?}");
        let whole = dl.top_down
            && dl.stride as usize == rows.row_bytes
            && clip.iter().any(|c| c.intersect(&dl.bounds()) == dl.bounds());
        if whole {
            assert_eq!(rows.bytes, dbits, "round {round}: the old bits come back");
            swapped += 1;
        }
    }
    assert!(swapped > 200, "exchanged {swapped} times");
}

#[test]
fn copy_offsets_and_flat_axes() {
    assert_eq!(copy_offset(&Plan::copy(3, 4, 5, 6, 10, 20)), Some((7, 16)));
    assert_eq!(copy_offset(&Plan::copy(3, 4, -5, -6, 10, 20)), Some((7, 16)));
    // The same size, not mirrored: a copy.
    assert_eq!(copy_offset(&Plan::stretch(0, 0, 8, 4, 2, 1, 8, 4, true)), Some((2, 1)));
    // Mirrored, grown or shrunk: not a copy.
    assert_eq!(copy_offset(&Plan::stretch(0, 0, -8, 4, 2, 1, 8, 4, true)), None);
    assert_eq!(copy_offset(&Plan::stretch(0, 0, 16, 4, 2, 1, 8, 4, true)), None);
    assert_eq!(copy_offset(&Plan::stretch(0, 0, 4, 4, 2, 1, 8, 4, true)), None);
    assert_eq!(copy_offset(&Plan::copy(0, 0, 0, 4, 0, 0)), None);
    // Groups of one coordinate are stored as singles; others keep their ends.
    let a = Axis::groups([vec![5], vec![6], vec![7]]);
    assert_eq!(a, Axis::singles(vec![5, 6, 7]));
    let g = Axis::groups([vec![1, 2], vec![], vec![3], vec![4, 5, 6]]);
    assert_eq!((g.len(), g.get(0), g.get(1), g.get(2), g.get(3)), (4, &[1, 2][..], &[][..], &[3][..], &[4, 5, 6][..]));
    assert_eq!(g.part(1, 4).coords(), &[3, 4, 5, 6]);
    assert_eq!(g.part(0, 2).coords(), &[1, 2]);
    assert_eq!(g.part(2, 2).coords(), &[] as &[i32]);
    assert!(!g.part(2, 3).singles() && a.part(0, 2).singles());
    assert_eq!(a.part(1, 3).iter().collect::<Vec<_>>(), [&[6][..], &[7][..]]);
}
