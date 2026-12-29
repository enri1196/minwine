//! P10's functions (D1310).

use super::ext::dcb;
use super::path::{PT_BEZIERTO, PT_CLOSEFIGURE, PT_LINETO, PT_MOVETO};
use super::shapes::{Close, Shape, ps};
use super::*;
use crate::xform::Matrix;
use guest_mem::VecMemory;
use nt_types::window::gdi_ext as sel;

const SCREEN: Rect = Rect { left: 0, top: 0, right: 1024, bottom: 768 };

/// A memory DC over a 32 bpp bitmap of `n` by `n`, white.
fn white(g: &mut Gdi, m: &VecMemory, n: i32) -> Handle {
    let dc = g.create_compatible_dc(0, 7).unwrap();
    let bm = g.create_bitmap(n, n, 1, 32, None).unwrap();
    g.select(dc, bm).unwrap();
    g.pat_blt(dc, m, &NoFrames, 0, 0, n, n, rop::WHITENESS).unwrap();
    dc
}

/// The pixels of a DC's bitmap that are not white, rows from the top.
fn dark(g: &mut Gdi, m: &VecMemory, dc: Handle, n: i32) -> Vec<String> {
    let bits = g.bitmap_bits(m, g.dc(dc).unwrap().bitmap, Some(u32::MAX)).unwrap().1;
    let row = |r: &[u8]| r.as_chunks::<4>().0.iter().map(|p| if p[..3] == [0xFF; 3] { '.' } else { '#' }).collect();
    bits.chunks(4 * n as usize).map(row).collect()
}

fn rects(g: &Gdi, h: Handle) -> Vec<Rect> {
    g.region(h).unwrap().rects().to_vec()
}

#[test]
fn a_bitmap_is_copied_as_a_device_bitmap_of_either_depth() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let deep = g.create_bitmap(3, 2, 1, 32, None).unwrap();
    let (black, white) = ([0u8; 4], [0xFF, 0xFF, 0xFF, 0x80]);
    let rows = [white, black, white, black, black, white].concat();
    g.set_bitmap_bits(deep, &rows);
    assert_eq!(g.device_copy(&m, deep, false), Some(rows));
    assert_eq!(g.device_copy(&m, deep, true), Some(vec![0xA0, 0, 0x20, 0]));
    assert_eq!(g.device_copy(&m, 0, true), None);
}

#[test]
fn regions_are_made_moved_compared_and_read() {
    let mut g = Gdi::new();
    let tri = g.create_poly_rgn(&[vec![(0, 0), (4, 0), (0, 4)]], 1).unwrap();
    assert_eq!(rects(&g, tri), [(0, 0, 4), (1, 0, 3), (2, 0, 2), (3, 0, 1)].map(|(y, l, r)| Rect::new(l, y, r, y + 1)));
    // Two squares, one in the other: a hole by ALTERNATE, none by WINDING.
    let sq = |a: i32, b: i32| vec![(a, a), (b, a), (b, b), (a, b)];
    let alternate = g.create_poly_rgn(&[sq(0, 9), sq(3, 6)], 1).unwrap();
    let winding = g.create_poly_rgn(&[sq(0, 9), sq(3, 6)], 2).unwrap();
    assert!(!g.region(alternate).unwrap().contains(4, 4));
    assert_eq!(rects(&g, winding), [Rect::new(0, 0, 9, 9)]);
    for polys in [vec![], vec![vec![(1, 1)]], vec![sq(0, 1 << 28)]] {
        assert_eq!(g.create_poly_rgn(&polys, 1), Err(err::INVALID_PARAMETER));
    }
    for mode in [0, 3] {
        assert_eq!(g.create_poly_rgn(&[sq(0, 9)], mode), Err(0));
    }

    g.set_rect_rgn(tri, Rect::new(5, 6, 1, 2)).unwrap();
    assert_eq!(rects(&g, tri), [Rect::new(1, 2, 5, 6)]);
    assert_eq!(g.set_rect_rgn(tri, Rect::new(0, 0, i32::MAX, 1)), Err(err::INVALID_PARAMETER));
    assert_eq!(g.set_rect_rgn(0x1234, Rect::default()), Err(err::INVALID_HANDLE));
    assert_eq!(g.offset_rgn(tri, -1, 10), Ok(region::SIMPLEREGION));
    assert_eq!(rects(&g, tri), [Rect::new(0, 12, 4, 16)]);
    assert_eq!(g.offset_rgn(tri, i32::MAX, 0), Err(err::INVALID_PARAMETER));
    assert_eq!(g.offset_rgn(0, 1, 1), Err(err::INVALID_HANDLE));

    // RGNDATA: 32 bytes of header, then RECTs.
    let data = g.region_data(alternate).unwrap();
    let word = |i: usize| i32::from_le_bytes(data[4 * i..4 * i + 4].try_into().unwrap());
    let n = g.region(alternate).unwrap().rects().len() as i32;
    assert_eq!((0..8).map(word).collect::<Vec<_>>(), [32, 1, n, 16 * n, 0, 0, 9, 9]);
    assert_eq!(data.len() as i32, 32 + 16 * n);
    assert_eq!(g.region_data(0x1234), Err(err::INVALID_HANDLE));

    let parts = rects(&g, alternate);
    let again = g.ext_create_region(None, &parts).unwrap();
    assert_eq!(rects(&g, again), parts);
    let scale = Matrix { m11: 2.0, m22: 3.0, dx: 1.0, ..Matrix::IDENTITY };
    let scaled = g.ext_create_region(Some(scale), &[Rect::new(1, 1, 3, 2)]).unwrap();
    assert_eq!(rects(&g, scaled), [Rect::new(3, 3, 7, 6)]);
    // A quarter turn is not axis aligned but still a rectangle.
    let turn = Matrix { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0, dx: 10.0, dy: 0.0 };
    let turned = g.ext_create_region(Some(turn), &[Rect::new(0, 0, 4, 2)]).unwrap();
    assert_eq!(rects(&g, turned), [Rect::new(8, 0, 10, 4)]);
    let far = [Rect::new(0, 0, 1 << 28, 1)];
    assert_eq!(g.ext_create_region(None, &far), Err(err::INVALID_PARAMETER));
    assert_eq!(g.ext_create_region(Some(scale), &far), Err(err::INVALID_PARAMETER));
    // Overlapping, turned and mirrored: one union, without the one whose
    // corners are in the wrong order.
    let two = [Rect::new(0, 0, 4, 2), Rect::new(0, 1, 3, 5), Rect::new(9, 9, 5, 5)];
    let both = g.ext_create_region(Some(Matrix { m11: 0.0, m12: 1.0, m21: 1.0, m22: 0.0, dx: 0.0, dy: 0.0 }), &two);
    assert_eq!(rects(&g, both.unwrap()), [Rect::new(0, 0, 5, 3), Rect::new(0, 3, 2, 4)]);
    let none = g.ext_create_region(None, &[]).unwrap();
    assert_eq!(g.region(none).unwrap().kind(), region::NULLREGION);
}

/// The ellipses and rounded rectangles of run 51923981536.
#[test]
fn round_regions_are_those_of_windows() {
    let mut g = Gdi::new();
    let round10 = "4,0,5,1 1,1,7,2 1,2,8,4 0,4,9,5 1,5,8,7 1,7,7,8 4,8,5,9";
    for (w, h, cw, ch, want) in [
        (10, 10, 10, 10, round10),
        (10, 10, 30, 30, round10),
        (11, 7, 11, 7, "4,0,6,1 1,1,9,5 4,5,6,6"),
        (3, 3, 3, 3, ""),
        (1, 1, 1, 1, ""),
        (20, 12, 20, 12, "8,0,11,1 4,1,15,2 2,2,17,3 1,3,18,5 0,5,19,6 1,6,18,8 2,8,17,9 4,9,15,10 8,10,11,11"),
        (20, 12, 8, 6, "3,0,16,1 1,1,18,2 0,2,19,9 1,9,18,10 3,10,16,11"),
    ] {
        for (r, b, l, t) in [(w, h, 0, 0), (0, 0, w, h)] {
            let h = g.create_round_rgn(l, t, r, b, cw, ch).unwrap();
            let got: Vec<String> =
                rects(&g, h).iter().map(|r| format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)).collect();
            assert_eq!(got.join(" "), want, "{w} by {b}, {cw} by {ch}");
        }
    }
}

/// Regions with a rectangle for each of 2^27 rows are refused; the ones
/// that only are tall are made.
#[test]
fn regions_have_a_range_and_a_size() {
    let mut g = Gdi::new();
    let (min, max) = (region::MIN_COORD, region::MAX_COORD);
    let tall = |w: i32| vec![(0, 0), (w, 0), (0, max)];
    assert_eq!(g.create_poly_rgn(&[tall(max)], 1), Err(err::NOT_ENOUGH_MEMORY));
    let slim = g.create_poly_rgn(&[tall(4)], 1).unwrap();
    assert_eq!(rects(&g, slim).len(), 4);
    assert_eq!(g.create_round_rgn(0, 0, max, max, max, max), Err(err::NOT_ENOUGH_MEMORY));
    let whole = g.create_round_rgn(min, min, max, max, 0, 0).unwrap();
    assert_eq!(rects(&g, whole), [Rect::new(min, min, max - 1, max - 1)]);
    for (l, r) in [(i32::MIN, i32::MIN), (i32::MIN, i32::MIN + 1), (0, max + 1), (min - 1, 0), (i32::MIN, i32::MAX)] {
        assert_eq!(g.create_round_rgn(l, 0, r, 9, 3, 3), Err(err::INVALID_PARAMETER), "{l} {r}");
        assert_eq!(g.create_round_rgn(0, l, 9, r, 3, 3), Err(err::INVALID_PARAMETER), "{l} {r}");
    }
    let half = Matrix { m11: 0.7, m12: 0.7, m21: -0.7, m22: 0.7, ..Matrix::IDENTITY };
    let big = [Rect::new(0, 0, 1 << 26, 1 << 26)];
    assert_eq!(g.ext_create_region(Some(half), &big), Err(err::NOT_ENOUGH_MEMORY));
    let many = vec![Rect::new(0, 0, 1, 1); (1 << 20) + 1];
    assert_eq!(g.ext_create_region(None, &many), Err(err::NOT_ENOUGH_MEMORY));
}

/// `n` columns (or rows) two apart, one pixel thick.
fn lines(g: &mut Gdi, n: i32, columns: bool) -> Handle {
    let line = |i: i32| if columns { Rect::new(i, 0, i + 1, 2 * n) } else { Rect::new(0, i, 2 * n, i + 1) };
    let r: Vec<Rect> = (0..n).map(|i| line(2 * i)).collect();
    g.ext_create_region(None, &r).unwrap()
}

/// A frame of `n` by `n` for window DCs.
struct Square(i32, std::cell::RefCell<Vec<u8>>);

impl Frames for Square {
    fn frame(&self, _: u64, f: &mut dyn FnMut(&mut Surface) -> Result<Rect, Fault>) -> Option<Result<Rect, Fault>> {
        let mut bits = self.1.borrow_mut();
        let n = self.0 as u32;
        let layout = Layout { width: n, height: n, stride: 4 * n, top_down: true };
        Some(f(&mut Surface { layout, pixel: &Pixel::Rgb32, bits: &mut *bits }))
    }
}

/// The colours (RGB) of a memory DC's 32 bpp bitmap, `n` pixels a row.
fn shown(g: &Gdi, dc: Handle, n: i32) -> Vec<Vec<u32>> {
    let Store::Owned(v) = &g.bitmap(g.dc(dc).unwrap().bitmap).unwrap().store else { panic!("owned bits") };
    colours(v, n)
}

fn colours(bits: &[u8], n: i32) -> Vec<Vec<u32>> {
    let row = |r: &[u8]| r.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p) & 0xFF_FFFF).collect();
    bits.chunks(4 * n as usize).map(row).collect()
}

/// Every pixel is `want`'s.
fn is(rows: &[Vec<u32>], what: &str, want: impl Fn(i32, i32) -> u32) {
    for (y, r) in rows.iter().enumerate() {
        for (x, &c) in r.iter().enumerate() {
            assert_eq!(c, want(x as i32, y as i32), "{what} at {x}, {y}");
        }
    }
}

/// A monochrome bitmap of `n` by `n`, 1 where `on`.
fn mono(g: &mut Gdi, n: i32, on: impl Fn(i32, i32) -> bool) -> Handle {
    let stride = (n as usize).div_ceil(16) * 2;
    let mut bits = vec![0u8; stride * n as usize];
    for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))).filter(|&(x, y)| on(x, y)) {
        bits[y as usize * stride + x as usize / 8] |= 0x80 >> (x % 8);
    }
    g.create_bitmap(n, n, 1, 1, Some(&bits)).unwrap()
}

const WHITE: u32 = 0xFF_FFFF;

/// Many columns with many rows make more than [`region::MAX_RECTS`]: every
/// call that makes such a region for the program fails, and what it was to
/// change stays.
#[test]
fn a_combination_past_the_limit_changes_nothing() {
    const N: i32 = 1030;
    const FULL: Failed = err::NOT_ENOUGH_MEMORY;
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let (cols, rows) = (lines(&mut g, N, true), lines(&mut g, N, false));
    let all_cols = rects(&g, cols);
    let out = g.create_rect_rgn(1, 2, 3, 4).unwrap();
    for mode in [dc::RGN_AND, dc::RGN_OR, dc::RGN_XOR, dc::RGN_DIFF] {
        assert_eq!(g.combine_rgn(out, cols, rows, mode), Err(FULL), "{mode}");
        assert_eq!(rects(&g, out), [Rect::new(1, 2, 3, 4)], "{mode}");
        assert_eq!(g.combine_rgn(cols, cols, rows, mode), Err(FULL), "{mode}");
    }
    assert_eq!(rects(&g, cols), all_cols);

    let dc = white(&mut g, &m, 8);
    g.select_clip(dc, cols, dc::RGN_COPY).unwrap();
    for mode in [dc::RGN_AND, dc::RGN_OR, dc::RGN_XOR, dc::RGN_DIFF] {
        assert_eq!(g.select_clip(dc, rows, mode), Err(FULL), "{mode}");
    }
    assert_eq!(g.set_meta(dc), Ok(region::COMPLEXREGION));
    g.select_clip(dc, rows, dc::RGN_COPY).unwrap();
    assert_eq!(g.random_region(dc, out, 3), Err(FULL));
    assert_eq!(g.set_meta(dc), Err(FULL));
    assert_eq!(rects(&g, out), [Rect::new(1, 2, 3, 4)]);
    assert_eq!(g.random_region(dc, out, 2), Ok(true));
    assert_eq!(rects(&g, out), all_cols, "the meta region stays");
    assert_eq!(g.random_region(dc, out, 1), Ok(true));
    assert_eq!(rects(&g, out), rects(&g, rows), "and the clip");
}

/// Drawing is bounded by its surface, not by that limit: what a clip, a
/// visible region, a mask or a fill leaves of it is drawn pixel by pixel.
#[test]
fn drawing_within_many_rectangles_draws_them_all() {
    const N: i32 = 1030;
    const S: i32 = 2 * N;
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let (cols, rows) = (lines(&mut g, N, true), lines(&mut g, N, false));
    let red = g.create_brush(0xFF).unwrap();

    let both = |x: i32, y: i32| x % 2 == 0 && y % 2 == 0;

    // The regions of a drawing through a clip.
    let dc = white(&mut g, &m, S);
    g.select_clip(dc, cols, dc::RGN_COPY).unwrap();
    g.region_paint(dc, &m, &NoFrames, areas::paint::FILL, rows, red, (0, 0)).unwrap();
    is(&shown(&g, dc, S), "FillRgn", |x, y| if both(x, y) { 0xFF_0000 } else { WHITE });
    g.region_paint(dc, &m, &NoFrames, areas::paint::INVERT, rows, 0, (0, 0)).unwrap();
    g.region_paint(dc, &m, &NoFrames, areas::paint::FRAME, rows, red, (1, 1)).unwrap();
    is(&shown(&g, dc, S), "FrameRgn", |x, y| if both(x, y) { 0xFF_0000 } else { WHITE });

    // The clip and the meta region, and what they leave.
    g.set_meta(dc).unwrap();
    assert_eq!(g.select_clip(dc, rows, dc::RGN_COPY), Ok(region::COMPLEXREGION));
    g.pat_blt(dc, &m, &NoFrames, 0, 0, S, S, rop::BLACKNESS).unwrap();
    is(&shown(&g, dc, S), "PatBlt", |x, y| if both(x, y) { 0 } else { WHITE });
    assert_eq!(g.clip_box(dc, &NoFrames, SCREEN), Ok((region::COMPLEXREGION, Rect::new(0, 0, S - 1, S - 1))));
    assert_eq!(g.rect_visible(dc, Rect::new(0, 0, S, S), &NoFrames, SCREEN), Ok(true));
    assert_eq!(g.rect_visible(dc, Rect::new(1, 0, 2, S), &NoFrames, SCREEN), Ok(false));

    // ExtFloodFill around as many red pixels, the others all connected.
    let dc = white(&mut g, &m, S);
    g.select_clip(dc, cols, dc::RGN_COPY).unwrap();
    g.region_paint(dc, &m, &NoFrames, areas::paint::FILL, rows, red, (0, 0)).unwrap();
    g.select_clip(dc, 0, dc::RGN_COPY).unwrap();

    let blue = g.create_brush(0xFF_0000).unwrap();
    g.select(dc, blue).unwrap();
    g.flood_fill(dc, &m, &NoFrames, (1, 1), WHITE, 1).unwrap();
    is(&shown(&g, dc, S), "ExtFloodFill", |x, y| if both(x, y) { 0xFF_0000 } else { 0xFF });

    // A window DC, whose visible region changes under its clip.
    let frame = Square(S, vec![7; 4 * (S * S) as usize].into());
    let dc = g.window_dc(0x4d57_0000_0002_0001, None, false, 7).unwrap();
    g.select_clip(dc, cols, dc::RGN_COPY).unwrap();
    let visible = g.region(rows).cloned();
    g.set_vis(dc, visible);
    assert_eq!(g.clip_box(dc, &frame, SCREEN).unwrap().0, region::COMPLEXREGION);
    g.pat_blt(dc, &m, &frame, 0, 0, S, S, rop::BLACKNESS).unwrap();
    is(&colours(&frame.1.borrow(), S), "a window", |x, y| if both(x, y) { 0 } else { 0x07_0707 });
    let src = white(&mut g, &m, S);
    let mask = mono(&mut g, S, |x, y| (x + y) % 4 == 0);
    let corners = [(0, 0), (S, 0), (0, S)];
    g.plg_blt(&m, &frame, dc, corners, src, (0, 0, S, S), mask, (0, 0)).unwrap();
    is(&colours(&frame.1.borrow(), S), "PlgBlt", |x, y| match (both(x, y), (x + y) % 4) {
        (true, 0) => WHITE,
        (true, _) => 0,
        _ => 0x07_0707,
    });
}

/// FrameRgn's border made only as far as the surface goes is the part there
/// of the whole one.
#[test]
fn a_border_on_a_part_is_part_of_the_border() {
    let far = Rect::new(region::MIN_COORD, region::MIN_COORD, region::MAX_COORD, region::MAX_COORD);
    let parts = [(0, 0, 30, 9), (4, 9, 8, 40), (12, 12, 13, 13), (20, 5, 45, 31), (22, 16, 24, 50)];
    let reg = Region::union_of(&parts, &|&(l, t, r, b)| Region::from_rect(Rect::new(l, t, r, b))).unwrap();
    for (w, h) in [(1, 1), (3, 1), (2, 7), (60, 60)] {
        let whole = areas::border(&reg, w, h, &far).unwrap();
        for part in
            [Rect::new(3, 3, 25, 20), Rect::new(23, 0, 24, 60), Rect::new(-9, -9, 6, 6), Rect::new(70, 0, 80, 9)]
        {
            assert_eq!(areas::border(&reg, w, h, &part).unwrap(), whole.intersect_rect(part), "{w} {h} {part:?}");
        }
    }
}

/// MaskBlt with a checkerboard mask of 1450 by 1450 pixels: more parts than
/// [`region::MAX_RECTS`].
#[test]
fn a_checkerboard_masks_every_pixel() {
    const N: i32 = 1450;
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let mask = mono(&mut g, N, |x, y| (x + y) % 2 == 0);
    let src = white(&mut g, &m, N);
    let red = g.create_brush(0xFF).unwrap();
    g.fill_rect(src, &m, &NoFrames, Rect::new(0, 0, N, N / 2), red).unwrap();
    let from = |y: i32| if y < N / 2 { 0xFF_0000 } else { WHITE };
    let frame = Square(N, vec![7; 4 * (N * N) as usize].into());
    let window = g.window_dc(0x4d57_0000_0002_0001, None, false, 7).unwrap();
    let dc = white(&mut g, &m, N);
    g.pat_blt(dc, &m, &NoFrames, 0, 0, N, N, rop::BLACKNESS).unwrap();
    let blt =
        |g: &mut Gdi, dc, size, rop4| g.mask_blt(&m, &frame, dc, (0, 0, size, size), src, (0, 0), mask, (0, 0), rop4);
    // SRCCOPY where the mask is 1; the destination is kept, then inverted.
    for dc in [dc, window] {
        blt(&mut g, dc, N, 0xAA00_0000 | rop::SRCCOPY).unwrap();
    }
    is(&shown(&g, dc, N), "kept", |x, y| if (x + y) % 2 == 0 { from(y) } else { 0 });
    is(&colours(&frame.1.borrow(), N), "a window", |x, y| if (x + y) % 2 == 0 { from(y) } else { 0x07_0707 });
    blt(&mut g, dc, N, 0x5500_0000 | rop::SRCCOPY).unwrap();
    is(&shown(&g, dc, N), "inverted", |x, y| if (x + y) % 2 == 0 { from(y) } else { WHITE });
    assert_eq!(g.dc(dc).unwrap().clip, None);

    // Through a clip of columns, at twice the size.
    g.pat_blt(dc, &m, &NoFrames, 0, 0, N, N, rop::BLACKNESS).unwrap();
    let cols = lines(&mut g, N / 2, true);
    g.select_clip(dc, cols, dc::RGN_COPY).unwrap();
    g.dc_mut(dc).unwrap().map.world = Matrix { m11: 2.0, m22: 2.0, ..Matrix::IDENTITY };
    blt(&mut g, dc, N, 0xAA00_0000 | rop::SRCCOPY).unwrap();
    is(
        &shown(&g, dc, N),
        "twice the size",
        |x, y| {
            if x % 2 == 0 && (x / 2 + y / 2) % 2 == 0 { from(y / 2) } else { 0 }
        },
    );
    assert_eq!(g.region(cols), g.dc(dc).unwrap().clip.as_ref(), "the clip stays");

    // Onto itself, a pixel over: both operations take the source as it was.
    let own = white(&mut g, &m, 8);
    let stripe = g.create_brush(0).unwrap();
    g.fill_rect(own, &m, &NoFrames, Rect::new(2, 0, 3, 8), stripe).unwrap();
    let columns = mono(&mut g, 8, |x, _| x % 2 == 0);
    let copy = 0xCC00_0000 | rop::SRCCOPY;
    g.mask_blt(&m, &NoFrames, own, (1, 0, 7, 8), own, (0, 0), columns, (0, 0), copy).unwrap();
    is(&shown(&g, own, 8), "onto itself", |x, _| if x == 3 { 0 } else { WHITE });
}

/// Which mask pixel a pixel shows, under mappings of every kind: the one
/// whose area on the device holds it.
#[test]
fn a_mask_follows_the_mapping() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 40);
    let turn = |a: f64, s: f64| Matrix {
        m11: a.cos() * s,
        m12: a.sin() * s,
        m21: -a.sin() * s,
        m22: a.cos() * s,
        dx: 17.0,
        dy: 15.0,
    };
    let aligned = |m11, m22| Matrix { m11, m22, dx: 20.0, dy: 20.0, ..Matrix::IDENTITY };
    let quarter = Matrix { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0, dx: 20.0, dy: 3.0 };
    let sheared = Matrix { m11: 1.5, m12: 0.0, m21: 0.7, m22: 1.2, dx: 9.0, dy: 8.0 };
    let maps = [
        aligned(1.0, 1.0),
        aligned(-1.0, 1.0),
        aligned(1.7, -0.6),
        aligned(0.3, 2.5),
        quarter,
        turn(0.4, 1.0),
        turn(2.5, 2.3),
        sheared,
    ];
    let (w, h) = (7, 5);
    let on: Vec<bool> = (0..w * h).map(|k| k * k % 7 < 3).collect();
    let area = Rect::new(0, 0, 40, 40);
    for world in maps {
        g.dc_mut(dc).unwrap().map.world = world;
        let d = g.dc(dc).unwrap();
        let got = Gdi::mask_on(d, area, Rect::sized(w, h).offset(2, -1), &on);
        let mut want = vec![None; 40 * 40];
        for (k, &v) in on.iter().enumerate() {
            let (x, y) = (2 + k as i32 % w, k as i32 / w - 1);
            for r in g.device_area(d, Rect::new(x, y, x + 1, y + 1)).intersect_rect(area).rects() {
                for (x, y) in (r.top..r.bottom).flat_map(|y| (r.left..r.right).map(move |x| (x, y))) {
                    want[(y * 40 + x) as usize] = Some(v);
                }
            }
        }
        assert!(want.iter().flatten().count() > 5, "{world:?}");
        assert_eq!(got, want, "{world:?}");
    }
}

/// Shapes with millions of rows, of which a small window shows a few: they
/// are made as far as the window goes, not refused.
#[test]
fn a_shape_far_larger_than_its_window_draws() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let frame = Square(16, vec![0xFF; 16 * 16 * 4].into());
    let dc = g.window_dc(0x4d57_0000_0002_0001, None, false, 7).unwrap();
    let red = g.create_brush(0xFF).unwrap();
    g.select(dc, red).unwrap();
    let px = |f: &Square, x: usize, y: usize| f.1.borrow()[(y * 16 + x) * 4..][..3].to_vec();
    let far = 4_000_000;
    g.shape(dc, &m, &frame, Rect::new(-far, -far, far, far), Shape::Ellipse).unwrap();
    assert_eq!((px(&frame, 0, 0), px(&frame, 15, 15)), (vec![0, 0, 0xFF], vec![0, 0, 0xFF]));
    let green = g.create_brush(0xFF00).unwrap();
    g.select(dc, green).unwrap();
    g.poly(dc, &m, &frame, &[(-far, -far), (far, -far), (0, far)], true).unwrap();
    assert_eq!((px(&frame, 0, 0), px(&frame, 15, 15)), (vec![0, 0xFF, 0], vec![0, 0xFF, 0]));
    // Its edge still shows where it crosses the window.
    g.shape(dc, &m, &frame, Rect::new(8, -far, far, far), Shape::Ellipse).unwrap();
    assert_eq!(px(&frame, 7, 0), [0, 0xFF, 0]);
}

#[test]
fn a_meta_region_bounds_the_clip() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 8);
    let out = g.create_rect_rgn(0, 0, 1, 1).unwrap();
    assert_eq!(g.random_region(dc, out, 1), Ok(false));
    assert_eq!(g.random_region(dc, out, 2), Ok(false));
    g.clip_rect(dc, Rect::new(1, 1, 5, 5), false).unwrap();
    assert_eq!(g.set_meta(dc), Ok(region::SIMPLEREGION));
    assert_eq!(g.random_region(dc, out, 1), Ok(false), "the clip went");
    assert_eq!(g.random_region(dc, out, 2), Ok(true));
    assert_eq!(rects(&g, out), [Rect::new(1, 1, 5, 5)]);
    g.clip_rect(dc, Rect::new(3, 0, 8, 8), false).unwrap();
    assert_eq!(g.random_region(dc, out, 3), Ok(true));
    assert_eq!(rects(&g, out), [Rect::new(3, 1, 5, 5)]);
    // Drawing stays within both; SYSRGN knows neither.
    g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::BLACKNESS).unwrap();
    assert_eq!(dark(&mut g, &m, dc, 8)[..2], ["........", "...##..."]);
    g.system_region(dc, out, (10, 20), &NoFrames, SCREEN).unwrap();
    assert_eq!(rects(&g, out), [Rect::new(10, 20, 18, 28)]);
    assert_eq!(g.offset_clip(dc, 1, 0), Ok(region::SIMPLEREGION));
    assert_eq!(g.offset_clip(dc, 100, 0), Ok(region::NULLREGION));
    assert_eq!(g.random_region(dc, out, 9), Ok(false));
    assert_eq!(g.random_region(dc, dc, 2), Err(err::INVALID_HANDLE));
    assert_eq!(g.random_region(0x1234, out, 1), Err(err::INVALID_HANDLE));
    assert_eq!(g.set_meta(0x1234), Err(err::INVALID_HANDLE));
    assert_eq!(g.offset_clip(0x1234, 0, 0), Err(err::INVALID_HANDLE));
}

#[test]
fn values_bounds_and_adjustments_are_kept() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 8);
    assert_eq!(g.dc_value(dc, sel::VALUE_ARC_DIRECTION, Some(2)), Ok(1));
    assert_eq!(g.dc_value(dc, sel::VALUE_ARC_DIRECTION, Some(3)), Err(err::INVALID_PARAMETER));
    assert_eq!(g.dc_value(dc, sel::VALUE_ARC_DIRECTION, None), Ok(2));
    assert_eq!(g.dc_value(dc, sel::VALUE_MITER, Some(2.5f32.to_bits())).map(f32::from_bits), Ok(10.0));
    for bad in [0.5, f32::NAN, -3.0] {
        assert_eq!(g.dc_value(dc, sel::VALUE_MITER, Some(bad.to_bits())), Err(err::INVALID_PARAMETER));
    }
    assert_eq!(g.dc_value(dc, 99, None), Err(err::INVALID_PARAMETER));
    assert_eq!(g.dc_value(0x1234, 0, None), Err(err::INVALID_HANDLE));

    let a = g.color_adjustment(dc, None).unwrap();
    assert_eq!((a.size, a.red_gamma, a.reference_white), (24, 10000, 10000));
    let set = ColorAdjustmentOf { contrast: 50, ..a };
    assert_eq!(g.color_adjustment(dc, Some(set)), Ok(set));
    for bad in [
        ColorAdjustmentOf { size: 20, ..a },
        ColorAdjustmentOf { contrast: 101, ..a },
        ColorAdjustmentOf { red_gamma: 2499, ..a },
        ColorAdjustmentOf { reference_black: 4001, ..a },
        ColorAdjustmentOf { reference_white: 5999, ..a },
    ] {
        assert_eq!(g.color_adjustment(dc, Some(bad)), Err(err::INVALID_PARAMETER));
    }
    assert_eq!(g.color_adjustment(dc, None), Ok(set));

    assert_eq!(g.set_bounds(dc, None, dcb::ENABLE), Ok(dcb::DISABLE | dcb::RESET));
    assert_eq!(g.get_bounds(dc, 0), Ok((Rect::default(), dcb::RESET)));
    g.pat_blt(dc, &m, &NoFrames, 2, 3, 100, 2, rop::BLACKNESS).unwrap();
    assert_eq!(g.get_bounds(dc, 0), Ok((Rect::new(2, 3, 8, 5), dcb::SET)));
    let more = Rect::new(0, 0, 1, 1);
    assert_eq!(g.set_bounds(dc, Some(more), dcb::ACCUMULATE | dcb::DISABLE), Ok(dcb::ENABLE | dcb::SET));
    g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::BLACKNESS).unwrap();
    assert_eq!(g.get_bounds(dc, dcb::RESET), Ok((Rect::new(0, 0, 8, 5), dcb::SET)));
    assert_eq!(g.get_bounds(dc, 0).unwrap().1, dcb::RESET);
    // Once reset, there is no 0, 0 in it (run 52106714478).
    let far = Rect::new(3, 4, 8, 9);
    assert_eq!(g.set_bounds(dc, Some(far), dcb::ACCUMULATE), Ok(dcb::DISABLE | dcb::RESET));
    assert_eq!(g.get_bounds(dc, dcb::RESET), Ok((far, dcb::SET)));
    assert_eq!(g.set_bounds(dc, None, dcb::ENABLE | dcb::DISABLE), Err(err::INVALID_PARAMETER));
    assert_eq!(g.get_bounds(0x1234, 0), Err(err::INVALID_HANDLE));
    assert_eq!(g.set_bounds(0x1234, None, 0), Err(err::INVALID_HANDLE));

    // A 16-colour bitmap shows the nearest of its colours.
    let mono = g.create_bitmap(4, 4, 1, 1, None).unwrap();
    assert_eq!(g.nearest_color(dc, 0x0012_3456), Ok(0x0012_3456));
    g.select(dc, mono).unwrap();
    assert_eq!(g.nearest_color(dc, 0xFF_FFFF), Ok(0xFF_FFFF));
    assert_eq!(g.nearest_color(dc, 0), Ok(0));
    assert_eq!(g.nearest_color(0x1234, 0), Err(err::INVALID_HANDLE));
}

use nt_types::abi::ColorAdjustment as ColorAdjustmentOf;

#[test]
fn a_path_collects_figures_and_is_used_up() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 16);
    assert_eq!(g.end_path(dc), Err(err::CAN_NOT_COMPLETE));
    assert_eq!(g.close_figure(dc), Err(err::CAN_NOT_COMPLETE));
    assert_eq!(g.path_points(dc), Err(err::CAN_NOT_COMPLETE));
    assert_eq!(g.begin_path(0x1234), Err(err::INVALID_HANDLE));

    g.begin_path(dc).unwrap();
    g.move_to(dc, 2, 2).unwrap();
    g.line_to(dc, &m, &NoFrames, 10, 2).unwrap();
    g.line_to(dc, &m, &NoFrames, 10, 10).unwrap();
    g.close_figure(dc).unwrap();
    g.poly(dc, &m, &NoFrames, &[(1, 1), (3, 3)], false).unwrap();
    // The current position is where LineTo left it, not Polyline's.
    g.polyline_to(dc, &m, &NoFrames, &[(4, 5)]).unwrap();
    assert_eq!(g.path_points(dc), Err(err::CAN_NOT_COMPLETE), "still open");
    g.end_path(dc).unwrap();
    let (pts, types) = g.path_points(dc).unwrap();
    assert_eq!(pts, [(2, 2), (10, 2), (10, 10), (1, 1), (3, 3), (10, 10), (4, 5)]);
    let l = PT_LINETO;
    assert_eq!(types, [PT_MOVETO, l, l | PT_CLOSEFIGURE, PT_MOVETO, l, PT_MOVETO, l]);
    assert!(dark(&mut g, &m, dc, 16).iter().all(|r| !r.contains('#')), "nothing was drawn");
    g.draw_closed_path(dc, &m, &NoFrames, true, false).unwrap();
    assert!(dark(&mut g, &m, dc, 16)[2].starts_with("..########"));
    assert_eq!(g.draw_closed_path(dc, &m, &NoFrames, true, false), Err(err::CAN_NOT_COMPLETE));
    g.begin_path(dc).unwrap();
    g.abort_path(dc).unwrap();
    assert_eq!(g.end_path(dc), Err(err::CAN_NOT_COMPLETE));
}

/// LPtoDP, ModifyWorldTransform and GetTransform over one mapping.
#[test]
fn transforms_change_and_answer() {
    let mut g = Gdi::new();
    let dc = g.create_compatible_dc(0, 7).unwrap();
    let screen = Display::plain(1024, 768, 60);
    let twice = Matrix { m11: 2.0, m22: 2.0, dx: 1.0, dy: -1.0, ..Matrix::IDENTITY };
    let turn = Matrix { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0, dx: 5.0, dy: 7.0 };
    assert_eq!(g.modify_world(dc, 2, Some(twice)), Err(0), "GM_COMPATIBLE");
    g.dc_state(dc, dc::state::GRAPHICS_MODE, Some(2), screen).unwrap();
    for bad in [(0, Some(twice)), (5, Some(twice)), (2, None), (3, None)] {
        assert_eq!(g.modify_world(dc, bad.0, bad.1), Err(0));
    }
    assert_eq!(g.modify_world(dc, 2, Some(Matrix { m11: 0.0, ..Matrix::IDENTITY })), Err(0), "singular");
    let world = |g: &Gdi| g.get_transform(dc, sel::WORLD_TO_PAGE).unwrap();
    assert_eq!(world(&g), Matrix::IDENTITY);
    g.modify_world(dc, 2, Some(turn)).unwrap();
    g.modify_world(dc, 2, Some(twice)).unwrap();
    assert_eq!(world(&g), twice.then(&turn), "before it");
    g.modify_world(dc, 1, None).unwrap();
    g.modify_world(dc, 3, Some(turn)).unwrap();
    g.modify_world(dc, 3, Some(twice)).unwrap();
    assert_eq!(world(&g), turn.then(&twice), "after it");
    g.modify_world(dc, 4, Some(turn)).unwrap();
    assert_eq!(world(&g), turn, "in its place");
    g.modify_world(dc, 3, Some(twice)).unwrap();

    g.dc_point(dc, dc::point::VIEWPORT_ORG, 10, 20).unwrap();
    let get = |which| g.get_transform(dc, which);
    assert_eq!(get(sel::PAGE_TO_DEVICE), Ok(Matrix { dx: 10.0, dy: 20.0, ..Matrix::IDENTITY }));
    assert_eq!(get(sel::WORLD_TO_DEVICE).unwrap(), world(&g).then(&get(sel::PAGE_TO_DEVICE).unwrap()));
    let back = get(sel::DEVICE_TO_WORLD).unwrap();
    // Out of range, only the origins are left (run 51923981536).
    let far = 1 << 26;
    assert_eq!(g.lp_to_dp(dc, &[(0, far)]), Ok(vec![(21 - (1 << 27), 33)]));
    assert_eq!(g.lp_to_dp(dc, &[(0, i32::MIN), (1, 0)]), Ok(vec![(21, 33), (21, 35)]));
    // (1, 0) turns to (5, 8), doubles to (11, 15) and moves to (21, 35).
    assert_eq!(g.lp_to_dp(dc, &[(1, 0), (0, 0)]), Ok(vec![(21, 35), (21, 33)]));
    assert_eq!(back.apply(21.0, 35.0), (1.0, 0.0));
    assert_eq!(get(0x999), Err(0));

    assert_eq!(g.lp_to_dp(0x1234, &[]), Err(err::INVALID_HANDLE));
    assert_eq!(g.modify_world(0x1234, 1, None), Err(err::INVALID_HANDLE));
    assert_eq!(g.get_transform(0x1234, sel::WORLD_TO_PAGE), Err(0));
}

/// SetTextCharacterExtra and SetTextJustification, which SaveDC keeps.
#[test]
fn text_spacing_is_a_dcs() {
    let mut g = Gdi::new();
    let dc = g.create_compatible_dc(0, 7).unwrap();
    assert_eq!(g.dc_value(dc, sel::VALUE_CHAR_EXTRA, Some(-3i32 as u32)), Ok(0));
    g.set_justification(dc, 70_000, 2).unwrap();
    assert_eq!(g.text_spacing(dc), Ok((-3, (70_000, 2))));
    g.save_dc(dc).unwrap();
    assert_eq!(g.dc_value(dc, sel::VALUE_CHAR_EXTRA, Some(5)), Ok(-3i32 as u32));
    g.set_justification(dc, 0, 0).unwrap();
    assert_eq!(g.text_spacing(dc), Ok((5, (0, 0))));
    g.restore_dc(dc, -1).unwrap();
    assert_eq!(g.text_spacing(dc), Ok((-3, (70_000, 2))));
    assert_eq!(g.text_spacing(0x1234), Err(err::INVALID_HANDLE));
    assert_eq!(g.set_justification(0x1234, 1, 1), Err(err::INVALID_HANDLE));
}

/// A shape's path starts at its right side and goes the arc direction.
#[test]
fn shapes_become_figures() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 32);
    let path = |g: &mut Gdi, shape: Shape| {
        g.begin_path(dc).unwrap();
        g.shape(dc, &m, &NoFrames, Rect::new(0, 0, 21, 11), shape).unwrap();
        g.end_path(dc).unwrap();
        g.path_points(dc).unwrap()
    };
    let (pts, types) = path(&mut g, Shape::Rectangle);
    assert_eq!(pts, [(20, 0), (0, 0), (0, 10), (20, 10)]);
    assert_eq!(types[3], PT_LINETO | PT_CLOSEFIGURE);
    let (pts, types) = path(&mut g, Shape::Ellipse);
    assert_eq!((pts.len(), pts[0], pts[3], pts[6], pts[9], pts[12]), (13, (20, 5), (10, 0), (0, 5), (10, 10), (20, 5)));
    assert_eq!((types[1], types[12]), (PT_BEZIERTO, PT_BEZIERTO | PT_CLOSEFIGURE));
    let (pts, _) = path(&mut g, Shape::RoundRect(8, 4));
    assert_eq!((pts.len(), pts[0], pts[3], pts[4], pts[7]), (16, (20, 2), (16, 0), (4, 0), (0, 2)));
    // An arc's rays start at the centre of the whole rectangle, which is a
    // point only when its sides are even.
    let arc = |g: &mut Gdi, close| {
        g.begin_path(dc).unwrap();
        let shape = Shape::Arc(close, (100, 5), (10, -100));
        g.shape(dc, &m, &NoFrames, Rect::new(0, 0, 20, 10), shape).unwrap();
        g.end_path(dc).unwrap();
        g.path_points(dc).unwrap().0
    };
    let pts = arc(&mut g, Close::Pie);
    assert_eq!(pts, [(19, 5), pts[1], pts[2], (10, 0), (10, 5)]);
    g.dc_value(dc, sel::VALUE_ARC_DIRECTION, Some(2)).unwrap();
    let pts = arc(&mut g, Close::Open);
    assert_eq!((pts.len(), pts[0], pts[3], pts[6], pts[9]), (10, (19, 5), (10, 9), (0, 5), (10, 0)));
    let (pts, _) = path(&mut g, Shape::Rectangle);
    assert_eq!(pts, [(20, 10), (0, 10), (0, 0), (20, 0)]);
    g.abort_path(dc).unwrap();
    // In GM_ADVANCED the arc direction is one in logical space: a mirroring
    // transform turns the arcs with everything else.
    let world = |g: &mut Gdi, m| {
        g.dc_state(dc, dc::state::GRAPHICS_MODE, Some(2), Display::plain(1024, 768, 60)).unwrap();
        g.set_world(dc, m).unwrap();
    };
    g.dc_value(dc, sel::VALUE_ARC_DIRECTION, Some(1)).unwrap();
    world(&mut g, Matrix::IDENTITY);
    let arc = Shape::Arc(Close::Open, (100, 5), (10, -100));
    let (pts, _) = path(&mut g, arc);
    assert_eq!((pts.len(), pts[0].0, pts[3].1), (7, 21, 0), "just over a quarter, upwards");
    world(&mut g, Matrix { m22: -1.0, dy: 20.0, ..Matrix::IDENTITY });
    let (flipped, _) = path(&mut g, arc);
    assert_eq!(flipped, pts, "the same in logical units");
    // Outside a path the direction turns Arc's sector around.
    let hand = |g: &mut Gdi, dir: u32, a, b| {
        let dc = white(g, &m, 16);
        g.dc_value(dc, sel::VALUE_ARC_DIRECTION, Some(dir)).unwrap();
        g.shape(dc, &m, &NoFrames, Rect::new(0, 0, 16, 16), Shape::Arc(Close::Pie, a, b)).unwrap();
        dark(g, &m, dc, 16)
    };
    assert_eq!(hand(&mut g, 1, (99, 8), (8, -99)), hand(&mut g, 2, (8, -99), (99, 8)));
    let advanced = |g: &mut Gdi, dir: u32| {
        let dc = white(g, &m, 16);
        g.dc_state(dc, dc::state::GRAPHICS_MODE, Some(2), Display::plain(1024, 768, 60)).unwrap();
        g.dc_value(dc, sel::VALUE_ARC_DIRECTION, Some(dir)).unwrap();
        g.shape(dc, &m, &NoFrames, Rect::new(0, 0, 15, 15), Shape::Arc(Close::Pie, (99, 8), (8, -99))).unwrap();
        dark(g, &m, dc, 16)
    };
    let (quarter, rest) = (advanced(&mut g, 1), advanced(&mut g, 2));
    assert!(quarter[12].starts_with("...............") && rest[12].contains('#'));
}

/// The path as the probe prints it: M, L or B, z where a figure closes.
fn listed(g: &mut Gdi, dc: Handle) -> String {
    let (pts, types) = g.path_points(dc).unwrap();
    let one = |((x, y), t): (&(i32, i32), &u8)| {
        let kind = match t & !PT_CLOSEFIGURE {
            PT_MOVETO => 'M',
            PT_LINETO => 'L',
            _ => 'B',
        };
        format!("{kind}{}{x},{y}", if t & PT_CLOSEFIGURE != 0 { "z" } else { "" })
    };
    pts.iter().zip(&types).map(one).collect::<Vec<_>>().join(" ")
}

/// Paths, their widening and the pixels of small shapes, all of run
/// 51923981536.
#[test]
fn figures_are_those_of_windows() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 16);
    let f = &NoFrames;
    let path = |g: &mut Gdi, shape: Shape, dir: u32| {
        g.dc_value(dc, sel::VALUE_ARC_DIRECTION, Some(dir)).unwrap();
        g.begin_path(dc).unwrap();
        g.shape(dc, &m, f, Rect::new(10, 20, 50, 40), shape).unwrap();
        g.end_path(dc).unwrap();
        listed(g, dc)
    };
    let quarters = "M49,30 B49,24 B40,20 B30,20 B19,20 B10,24 B10,30 ";
    assert_eq!(path(&mut g, Shape::Ellipse, 1), format!("{quarters}B10,35 B19,39 B30,39 B40,39 B49,35 Bz49,30"));
    g.flatten_path(dc).unwrap();
    // The run has 48 where these two lines are at 47.46: open (D1404).
    assert_eq!(
        listed(&mut g, dc),
        "M49,30 L47,26 L43,23 L37,21 L30,20 L22,21 L16,23 L12,26 L10,30 L12,33 L16,36 L22,38 L30,39 L37,38 L43,36 \
         L47,33 Lz49,30"
    );
    let (a, b) = ((50, 30), (10, 35));
    let arc = |c| Shape::Arc(c, a, b);
    assert_eq!(path(&mut g, arc(Close::Open), 1), format!("{quarters}B10,31 B11,32 B12,34"));
    assert_eq!(path(&mut g, arc(Close::Pie), 1), format!("{quarters}B10,31 B11,32 B12,34 Lz30,30"));
    assert_eq!(path(&mut g, arc(Close::Chord), 1), format!("{quarters}B10,31 B11,32 Bz12,34"));
    assert_eq!(path(&mut g, arc(Close::Open), 2), "M49,30 B49,35 B40,39 B30,39 B22,39 B15,37 B12,34");
    assert_eq!(
        path(&mut g, Shape::Arc(Close::Open, a, a), 1),
        format!("{quarters}B10,35 B19,39 B30,39 B40,39 B49,35 B49,30 B49,30 B49,30 B49,30")
    );
    g.begin_path(dc).unwrap();
    g.move_to(dc, 1, 2).unwrap();
    g.angle_arc(dc, &m, f, (30, 30), 15, 30.0, 200.0).unwrap();
    g.end_path(dc).unwrap();
    assert_eq!(listed(&mut g, dc), "M1,2 L43,23 B40,18 B35,15 B30,15 B22,15 B15,22 B15,30 B15,34 B17,39 B20,42");

    for width in [1, 0] {
        let pen = g.create_pen(ps::SOLID, width, 0).unwrap();
        g.select(dc, pen).unwrap();
        g.begin_path(dc).unwrap();
        g.move_to(dc, 10, 10).unwrap();
        g.line_to(dc, &m, f, 40, 10).unwrap();
        g.end_path(dc).unwrap();
        g.widen_path(dc).unwrap();
        assert_eq!(listed(&mut g, dc), "M10,10 L10,10 L10,11 L40,11 L40,10 Lz40,10");
    }
    let style = ps::GEOMETRIC | ps::ENDCAP_FLAT | ps::JOIN_MITER;
    let pen = g.ext_create_pen(style, 4, (0, 0, 0), None).unwrap();
    g.select(dc, pen).unwrap();
    g.begin_path(dc).unwrap();
    g.shape(dc, &m, f, Rect::new(10, 10, 30, 30), Shape::Rectangle).unwrap();
    g.end_path(dc).unwrap();
    g.widen_path(dc).unwrap();
    assert_eq!(
        listed(&mut g, dc),
        "M10,8 L8,8 L8,10 L8,29 L8,31 L10,31 L29,31 L31,31 L31,29 L31,10 L31,8 Lz29,8 M29,12 L29,10 L27,10 L27,29 \
         L29,29 L29,27 L10,27 L10,29 L12,29 L12,10 L10,10 Lz10,12"
    );

    // In GM_COMPATIBLE after a world transform, and in GM_ADVANCED: 13 by 9
    // pixels. The run has only the first.
    let drawn = |g: &mut Gdi, h: i32, shape: Shape, advanced: bool| {
        let dc = white(g, &m, 16);
        let mode = |g: &mut Gdi, mode| {
            g.dc_state(dc, dc::state::GRAPHICS_MODE, Some(mode), Display::plain(1024, 768, 60)).unwrap();
        };
        mode(g, 2);
        if !advanced {
            g.set_world(dc, Matrix { m11: -1.0, dx: 60.0, ..Matrix::IDENTITY }).unwrap();
            g.set_world(dc, Matrix::IDENTITY).unwrap();
            mode(g, 1);
        }
        let brush = g.create_brush(0x80_8080).unwrap();
        g.select(dc, brush).unwrap();
        g.shape(dc, &m, f, Rect::new(0, 0, 12, h), shape).unwrap();
        let mut rows = Vec::new();
        for y in 0..=h {
            let one = |x| match g.pixel(dc, &m, f, x, y, None).unwrap() {
                0 => '#',
                0xFF_FFFF => '.',
                _ => 'o',
            };
            rows.push((0..12).map(one).collect::<String>());
        }
        rows.join(" ")
    };
    let drawn = |g: &mut Gdi, h: i32, shape: Shape| {
        let rows = drawn(g, h, shape, false);
        assert_eq!(drawn(g, h, shape, true), rows);
        rows
    };
    assert_eq!(
        drawn(&mut g, 8, Shape::Ellipse),
        ".....###.... ..###ooo###. .#ooooooooo# .#ooooooooo# #ooooooooooo .#ooooooooo# .#ooooooooo# ..###ooo###. \
         .....###...."
    );
    let empty = " ............".repeat(6);
    let quarter = |close| Shape::Arc(close, (12, 6), (6, 0));
    assert_eq!(
        drawn(&mut g, 12, quarter(Close::Pie)),
        format!("......###... ......#oo#.. ......#ooo#. ......#oooo# ......#ooooo ......#ooooo ......######{empty}")
    );
    assert_eq!(
        drawn(&mut g, 12, quarter(Close::Chord)),
        format!("......###... .......#o#.. ........#o#. .........#o# ..........#o ...........# ............{empty}")
    );
    assert_eq!(
        drawn(&mut g, 8, Shape::RoundRect(6, 6)),
        "..#########. .#ooooooooo# #ooooooooooo #ooooooooooo #ooooooooooo #ooooooooooo #ooooooooooo .#ooooooooo# \
         ..#########."
    );
}

/// SetBoundsRect counts the point 0, 0 in, drawing does not; an information
/// context takes drawing without showing it (run 51923981536).
#[test]
fn bounds_and_information_contexts_are_those_of_windows() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 24);
    assert_eq!(g.set_bounds(dc, None, 0), Ok(dcb::DISABLE | dcb::RESET));
    let (add, more) = (Rect::new(3, 4, 8, 9), Rect::new(1, 6, 2, 7));
    assert_eq!(g.set_bounds(dc, Some(add), dcb::ACCUMULATE | dcb::ENABLE), Ok(dcb::DISABLE | dcb::RESET));
    assert_eq!(g.set_bounds(dc, Some(more), dcb::ACCUMULATE), Ok(dcb::ENABLE | dcb::SET));
    assert_eq!(g.get_bounds(dc, dcb::RESET), Ok((Rect::new(0, 0, 8, 9), dcb::SET)));
    g.pat_blt(dc, &m, &NoFrames, 5, 6, 7, 8, rop::BLACKNESS).unwrap();
    assert_eq!(g.get_bounds(dc, 0), Ok((Rect::new(5, 6, 12, 14), dcb::SET)));

    let info = g.create_display_dc(7, true).unwrap();
    assert_eq!(g.object_type(info), Ok(3));
    assert_eq!(g.pat_blt(info, &m, &NoFrames, 0, 0, 0, 0, rop::PATCOPY), Ok(()));
    assert_eq!(g.pat_blt(info, &m, &NoFrames, 0, 0, 4, 4, rop::PATCOPY), Ok(()));
    assert_eq!(g.pixel(info, &m, &NoFrames, 0, 0, Some(0xFF)), Err(0));
    let display = g.create_display_dc(7, false).unwrap();
    assert_eq!(g.pixel(display, &m, &NoFrames, 0, 0, Some(0xFF)), Err(err::NOT_SUPPORTED));
}

/// Curves count for the points they become, and an empty path is no region.
#[test]
fn paths_are_bounded_and_may_be_empty() {
    let mut p = super::path::Path::default();
    p.move_to((0.0, 0.0));
    p.curve_to((0.0, 1e6), (1e6, 1e6), (1e6, 0.0));
    let n = p.figures_within(1 << 20).unwrap()[0].0.len();
    assert!(n > 100);
    assert!(p.figures_within(n - 1).is_ok(), "the first point is the path's own");
    assert_eq!(p.figures_within(n - 2), Err(err::NOT_ENOUGH_MEMORY));
    p.curve_to((0.0, 1e6), (1e6, 1e6), (1e6, 0.0));
    assert_eq!(p.figures_within(n + 10), Err(err::NOT_ENOUGH_MEMORY), "over all curves");

    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 16);
    let empty = |g: &mut Gdi| {
        g.begin_path(dc).unwrap();
        g.end_path(dc).unwrap();
    };
    empty(&mut g);
    assert_eq!(g.path_to_region(dc), Err(0));
    assert_eq!(g.path_to_region(dc), Err(err::CAN_NOT_COMPLETE), "it was used up");
    g.clip_rect(dc, Rect::new(2, 2, 6, 6), false).unwrap();
    for mode in dc::RGN_AND..=dc::RGN_COPY {
        empty(&mut g);
        assert_eq!(g.select_clip_path(dc, mode), Err(0));
        assert_eq!(g.dc(dc).unwrap().clip, Some(Region::from_rect(Rect::new(2, 2, 6, 6))));
    }
    // A path the DC keeps is one that SaveDC's copy shares until it grows.
    g.begin_path(dc).unwrap();
    g.line_to(dc, &m, &NoFrames, 5, 5).unwrap();
    g.save_dc(dc).unwrap();
    g.line_to(dc, &m, &NoFrames, 9, 5).unwrap();
    g.restore_dc(dc, -1).unwrap();
    g.end_path(dc).unwrap();
    assert_eq!(g.path_points(dc).unwrap().0, [(0, 0), (5, 5)]);
}

#[test]
fn curves_draw_lines_and_move_the_position() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 16);
    let f = &NoFrames;
    // A straight Bézier is its line.
    g.poly_bezier(dc, &m, f, &[(0, 3), (4, 3), (8, 3), (12, 3)], false).unwrap();
    assert_eq!(dark(&mut g, &m, dc, 16)[3], "############....");
    assert_eq!(g.get_dc_point(dc, dc::point::MOVE_TO), Ok((0, 0)));
    g.poly_bezier(dc, &m, f, &[(0, 4), (0, 6), (0, 9)], true).unwrap();
    assert_eq!(g.get_dc_point(dc, dc::point::MOVE_TO), Ok((0, 9)));
    assert!(dark(&mut g, &m, dc, 16)[8].starts_with('#'));
    for (n, to) in [(3, false), (5, false), (0, true), (4, true)] {
        assert_eq!(g.poly_bezier(dc, &m, f, &vec![(0, 0); n], to), Err(err::INVALID_PARAMETER), "{n} {to}");
    }
    let (mv, ln, bz, cl) = (PT_MOVETO, PT_LINETO, PT_BEZIERTO, PT_CLOSEFIGURE);
    g.poly_draw(dc, &m, f, &[(2, 6), (6, 6), (6, 9)], &[mv, ln, ln | cl]).unwrap();
    assert_eq!(g.get_dc_point(dc, dc::point::MOVE_TO), Ok((6, 9)), "the last point given");
    for types in [&[ln, 8][..], &[bz, bz], &[bz, ln, bz], &[mv | cl]] {
        assert_eq!(g.poly_draw(dc, &m, f, &vec![(0, 0); types.len()], types), Err(err::INVALID_PARAMETER));
    }
    let sq = |a: i32, b: i32| vec![(a, a), (b, a), (b, b), (a, b)];
    let dc = white(&mut g, &m, 16);
    g.select(dc, g.stock(4)).unwrap();
    g.poly_poly(dc, &m, f, &[sq(0, 11), sq(3, 7)], true).unwrap();
    assert_eq!(dark(&mut g, &m, dc, 16)[5], "####...#####....");
    assert_eq!(g.poly_poly(dc, &m, f, &[vec![(0, 0)]], true), Err(err::INVALID_PARAMETER));
    assert_eq!(g.poly_poly(dc, &m, f, &[], false), Err(err::INVALID_PARAMETER));

    g.move_to(dc, 5, 5).unwrap();
    g.arc_to(dc, &m, f, Rect::new(0, 0, 11, 11), (99, 5), (5, -99)).unwrap();
    assert_eq!(g.get_dc_point(dc, dc::point::MOVE_TO), Ok((5, 0)));
    assert_eq!(g.arc_to(dc, &m, f, Rect::new(3, 0, 3, 11), (9, 5), (5, 0)), Err(0));
    // Counterclockwise from three o'clock to nine.
    g.angle_arc(dc, &m, f, (8, 8), 4, 0.0, 180.0).unwrap();
    assert_eq!(g.get_dc_point(dc, dc::point::MOVE_TO), Ok((4, 8)));
    assert_eq!(g.angle_arc(dc, &m, f, (8, 8), 4, f32::NAN, 1.0), Err(err::INVALID_PARAMETER));
    assert_eq!(g.angle_arc(0x1234, &m, f, (8, 8), 4, 0.0, 1.0), Err(err::INVALID_HANDLE));
}

#[test]
fn paths_fill_widen_flatten_and_become_regions() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let dc = white(&mut g, &m, 16);
    let line = |g: &mut Gdi, dc| {
        g.begin_path(dc).unwrap();
        g.move_to(dc, 2, 5).unwrap();
        g.line_to(dc, &m, &NoFrames, 10, 5).unwrap();
        g.end_path(dc).unwrap();
    };
    line(&mut g, dc);
    g.select(dc, g.stock(8)).unwrap();
    assert_eq!(g.widen_path(dc), Err(err::CAN_NOT_COMPLETE), "a pen that draws nothing");
    let flat = g.ext_create_pen(ps::GEOMETRIC | ps::ENDCAP_FLAT, 4, (0, 0, 0), None).unwrap();
    g.select(dc, flat).unwrap();
    g.widen_path(dc).unwrap();
    assert_eq!(g.path_points(dc).unwrap().0, [(2, 3), (2, 7), (10, 7), (10, 3)]);
    let r = g.path_to_region(dc).unwrap();
    assert_eq!(rects(&g, r), [Rect::new(2, 3, 10, 7)]);
    assert_eq!(g.path_to_region(dc), Err(err::CAN_NOT_COMPLETE));

    let round = g.ext_create_pen(ps::GEOMETRIC, 4, (0, 0, 0), None).unwrap();
    g.select(dc, round).unwrap();
    line(&mut g, dc);
    g.widen_path(dc).unwrap();
    let r = g.path_to_region(dc).unwrap();
    assert_eq!(g.region(r).unwrap().bounds(), Rect::new(1, 3, 12, 7));

    // A closed square's two sides, filled by WINDING, are a frame.
    let miter = g.ext_create_pen(ps::GEOMETRIC | ps::JOIN_MITER, 2, (0, 0, 0), None).unwrap();
    g.select(dc, miter).unwrap();
    g.dc_state(dc, dc::state::POLY_FILL, Some(2), Display::plain(1024, 768, 60)).unwrap();
    g.begin_path(dc).unwrap();
    g.poly(dc, &m, &NoFrames, &[(2, 2), (10, 2), (10, 10), (2, 10)], true).unwrap();
    g.end_path(dc).unwrap();
    g.widen_path(dc).unwrap();
    let r = g.path_to_region(dc).unwrap();
    let frame = g.region(r).unwrap();
    assert_eq!(frame.bounds(), Rect::new(1, 1, 11, 11));
    assert!(frame.contains(1, 1) && !frame.contains(5, 5) && frame.contains(5, 2));

    g.begin_path(dc).unwrap();
    g.shape(dc, &m, &NoFrames, Rect::new(0, 0, 13, 13), Shape::Ellipse).unwrap();
    g.end_path(dc).unwrap();
    g.flatten_path(dc).unwrap();
    let (pts, types) = g.path_points(dc).unwrap();
    assert!(pts.len() > 8 && types[1..].iter().all(|t| t & !PT_CLOSEFIGURE == PT_LINETO));
    assert_eq!(g.select_clip_path(dc, 9), Err(err::INVALID_PARAMETER));
    g.select_clip_path(dc, dc::RGN_COPY).unwrap();
    g.pat_blt(dc, &m, &NoFrames, 0, 0, 16, 16, rop::BLACKNESS).unwrap();
    let d = dark(&mut g, &m, dc, 16);
    assert!(d[0].starts_with('.') && d[6].starts_with("############."), "{d:#?}");

    // FillPath leaves the pen out; StrokeAndFillPath has both.
    let dc = white(&mut g, &m, 16);
    let red = g.create_brush(0xFF).unwrap();
    g.select(dc, red).unwrap();
    for (stroke, edge) in [(false, 0xFF), (true, 0)] {
        g.begin_path(dc).unwrap();
        for (i, p) in [(1, 1), (9, 1), (9, 9), (1, 9)].into_iter().enumerate() {
            if i == 0 { g.move_to(dc, p.0, p.1).map(|_| ()) } else { g.line_to(dc, &m, &NoFrames, p.0, p.1) }.unwrap();
        }
        g.end_path(dc).unwrap();
        g.draw_closed_path(dc, &m, &NoFrames, stroke, true).unwrap();
        assert_eq!(g.pixel(dc, &m, &NoFrames, 1, 5, None), Ok(edge));
        assert_eq!(g.pixel(dc, &m, &NoFrames, 5, 5, None), Ok(0xFF));
    }
}

#[test]
fn palettes_change_and_bitmaps_take_bits() {
    let (mut g, m) = (Gdi::new(), VecMemory::new());
    let p = g.create_palette(vec![[1, 2, 3, 0], [4, 5, 6, 1], [250, 250, 250, 0]]).unwrap();
    assert_eq!(g.set_palette(p, 1, &[[9; 4]; 5], false), Ok(2));
    assert_eq!(g.palette_entries(p, 0, 9).unwrap().1, [[1, 2, 3, 0], [9; 4], [9; 4]]);
    assert_eq!(g.set_palette(p, 0, &[[7, 7, 7, 1]; 2], true), Ok(2), "entries covered");
    assert_eq!(g.palette_entries(p, 0, 9).unwrap().1, [[1, 2, 3, 0], [7, 7, 7, 1], [9; 4]]);
    assert_eq!(g.set_palette(p, 9, &[[0; 4]], false), Ok(0));
    assert_eq!(g.nearest_index(p, 0x00FF_FFFF), Ok(2));
    assert_eq!(g.nearest_index(p, 0x0100_0001), Ok(1));
    assert_eq!(g.nearest_index(p, 0x0100_0009), Err(err::INVALID_PARAMETER));
    g.resize_palette(p, 5).unwrap();
    assert_eq!(g.palette_entries(p, 3, 9).unwrap().1, [[0; 4]; 2]);
    assert_eq!(g.resize_palette(p, 0), Err(0));
    assert_eq!(g.resize_palette(p, 1025), Err(err::INVALID_PARAMETER));
    assert_eq!(g.set_palette(g.stock(15), 0, &[[0; 4]], false), Err(err::INVALID_HANDLE));
    assert_eq!(g.nearest_index(0x1234, 0), Err(err::INVALID_HANDLE));

    let b = g.create_bitmap(3, 2, 1, 8, None).unwrap();
    assert_eq!(g.put_bitmap_bits(&m, b, &[1, 2, 3, 0, 4, 5]), Ok(6));
    assert_eq!(g.bitmap_bits(&m, b, Some(99)).unwrap().1, [1, 2, 3, 0, 4, 5, 0, 0]);
    assert_eq!(g.put_bitmap_bits(&m, b, &[9; 99]), Ok(8));
    assert_eq!(g.put_bitmap_bits(&m, 0, &[9]), Err(err::INVALID_HANDLE));
    assert_eq!(g.bitmap_dimension(b, Some((30, 40))), Ok((0, 0)));
    assert_eq!(g.bitmap_dimension(b, None), Ok((30, 40)));
    assert_eq!(g.bitmap_dimension(0x1234, None), Err(err::INVALID_HANDLE));
}

#[test]
fn a_dib_brush_and_a_parallelogram() {
    let mut g = Gdi::new();
    // A packed 2 by 2 DIB of 8 bits with two colours, bottom row first.
    let mut dib = vec![0u8; 40];
    BitmapInfoHeader { size: 40, width: 2, height: 2, planes: 1, bit_count: 8, clr_used: 2, ..Default::default() }
        .write_to(&mut dib);
    dib.extend([0, 0, 255, 0, 255, 0, 0, 0]);
    dib.extend([1, 0, 0, 0, 0, 1, 0, 0]);
    let m = VecMemory::new();
    m.map(0x1000, dib.len());
    m.write(0x1000, &dib).unwrap();
    let brush = g.create_dib_brush(&m, 0x1000, None, 0).unwrap();
    let dc = white(&mut g, &m, 8);
    g.select(dc, brush).unwrap();
    g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::PATCOPY).unwrap();
    // COLORREFs: the first table entry is red, the second blue.
    let at = |g: &mut Gdi, dc, x, y| g.pixel(dc, &m, &NoFrames, x, y, None).unwrap();
    assert_eq!([at(&mut g, dc, 0, 0), at(&mut g, dc, 1, 0)], [0xFF, 0xFF_0000]);
    assert_eq!([at(&mut g, dc, 2, 1), at(&mut g, dc, 3, 1)], [0xFF_0000, 0xFF]);
    assert_eq!(g.object_bytes(brush, 16, true, false).unwrap().1[0], 5);
    assert_eq!(g.create_dib_brush(&m, 0, None, 0), Err(err::INVALID_PARAMETER));
    assert_eq!(g.create_dib_brush(&m, 0x1000, None, 7), Err(err::INVALID_PARAMETER));
    assert_eq!(g.create_dib_brush(&m, 0x1000, Some(0x9000_0000), 0), Err(err::NOACCESS));

    // DIB_PAL_COLORS: the table's WORDs 1 and 0 name entries of the palette
    // of the DC that is drawn on, as it is then.
    dib.truncate(40);
    dib.extend([1, 0, 0, 0]);
    dib.extend([1, 0, 0, 0, 0, 1, 0, 0]);
    m.write(0x1000, &dib).unwrap();
    let brush = g.create_dib_brush(&m, 0x1000, None, 1).unwrap();
    let dc = white(&mut g, &m, 8);
    g.select(dc, brush).unwrap();
    g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::PATCOPY).unwrap();
    // The default palette's: dark red and black.
    assert_eq!([at(&mut g, dc, 0, 0), at(&mut g, dc, 1, 0)], [0x80, 0]);
    let pal = g.create_palette(vec![[1, 2, 3, 0], [4, 5, 6, 0]]).unwrap();
    g.select_palette(dc, pal).unwrap();
    g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::PATCOPY).unwrap();
    assert_eq!([at(&mut g, dc, 0, 0), at(&mut g, dc, 1, 0)], [0x06_0504, 0x03_0201]);
    g.set_palette(pal, 0, &[[9, 9, 9, 0]], false).unwrap();
    g.pat_blt(dc, &m, &NoFrames, 0, 0, 8, 8, rop::PATCOPY).unwrap();
    assert_eq!(at(&mut g, dc, 1, 0), 0x09_0909);

    // A quarter turn: the source's top row becomes the right column.
    let src = white(&mut g, &m, 8);
    g.pat_blt(src, &m, &NoFrames, 0, 0, 4, 1, rop::BLACKNESS).unwrap();
    let to = white(&mut g, &m, 8);
    let f = &NoFrames;
    g.plg_blt(&m, f, to, [(4, 0), (4, 4), (0, 0)], src, (0, 0, 4, 4), 0, (0, 0)).unwrap();
    let d = dark(&mut g, &m, to, 8);
    assert_eq!(d[..5], ["....#...", "....#...", "....#...", "....#...", "........"]);
    // Straight, and through a mask of the left half.
    let to = white(&mut g, &m, 8);
    let mask = g.create_bitmap(8, 8, 1, 1, Some(&[0xC0, 0].repeat(8))).unwrap();
    g.plg_blt(&m, f, to, [(1, 1), (5, 1), (1, 5)], src, (0, 0, 4, 4), mask, (0, 0)).unwrap();
    assert_eq!(dark(&mut g, &m, to, 8)[..3], ["........", ".##.....", "........"]);
    // A mask that does not cover the source is refused, and nothing drawn.
    g.pat_blt(src, &m, &NoFrames, 0, 0, 8, 8, rop::BLACKNESS).unwrap();
    let small = g.create_bitmap(2, 2, 1, 1, Some(&[0x80, 0, 0, 0])).unwrap();
    let whole = [(0, 0), (5, 0), (0, 5)];
    for (mask, at) in [(small, (0, 0)), (mask, (4, 0)), (mask, (0, -1))] {
        let to = white(&mut g, &m, 8);
        let r = g.plg_blt(&m, f, to, whole, src, (0, 0, 5, 5), mask, at);
        assert_eq!(r, Err(err::INVALID_PARAMETER), "{at:?}");
        assert_eq!(dark(&mut g, &m, to, 8), ["........"; 8]);
    }
    // Skewed and mirrored, as the run has them.
    let (src, to) = (white(&mut g, &m, 32), white(&mut g, &m, 32));
    g.pat_blt(src, &m, f, 0, 0, 8, 4, rop::BLACKNESS).unwrap();
    g.plg_blt(&m, f, to, [(22, 0), (30, 0), (20, 4)], src, (0, 0, 8, 4), 0, (0, 0)).unwrap();
    let starts =
        |g: &mut Gdi, to| -> Vec<_> { dark(g, &m, to, 32)[..5].iter().map(|r| (r.find('#'), r.rfind('#'))).collect() };
    assert_eq!(
        starts(&mut g, to).iter().map(|s| s.0).collect::<Vec<_>>(),
        [Some(22), Some(22), Some(21), Some(21), None]
    );
    let to = white(&mut g, &m, 32);
    g.plg_blt(&m, f, to, [(28, 0), (20, 0), (28, 4)], src, (0, 0, 8, 4), 0, (0, 0)).unwrap();
    assert_eq!(starts(&mut g, to)[0], (Some(21), Some(28)));
    let flat = [(0, 0), (4, 0), (8, 0)];
    assert_eq!(g.plg_blt(&m, f, to, flat, src, (0, 0, 4, 4), 0, (0, 0)), Err(err::INVALID_PARAMETER));
    assert_eq!(g.plg_blt(&m, f, to, flat, src, (0, 0, 4, 4), src, (0, 0)), Err(err::INVALID_HANDLE));
    assert_eq!(g.plg_blt(&m, f, 0, flat, src, (0, 0, 4, 4), 0, (0, 0)), Err(err::INVALID_HANDLE));
}
