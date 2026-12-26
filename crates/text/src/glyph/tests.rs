//! The glyph functions over the gdi_glyph case's own fonts
//! (tools/gdi/make_test_fonts.py): every coordinate lands on a whole pixel
//! at a 16-pixel em, so the expected values are exact. They are also what
//! Wine 11.22 answers for these fonts (the case's goldens).

use super::*;
use crate::{Engine, LogFont};

const TEST: &[u8] = include_bytes!("../../../../tests/conformance/gdi_glyph/minwine-test.ttf");
const PAIR: &[u8] = include_bytes!("../../../../tests/conformance/gdi_glyph/minwine-pair.ttc");

fn lf(face: &str, height: i32, weight: i32) -> LogFont {
    LogFont { height, weight, face: face.encode_utf16().collect(), ..LogFont::default() }
}

fn engine() -> Engine {
    let mut e = Engine::default();
    assert_eq!(e.add_font(TEST.to_vec(), false), 1);
    assert_eq!(e.add_font(PAIR.to_vec(), true), 2);
    e
}

fn req(format: u32) -> GlyphRequest {
    GlyphRequest::from_ggo(format).expect("a format")
}

fn metrics(e: &mut Engine, f: &Font, code: u32, format: u32, m: Mat2) -> Option<GlyphMetrics> {
    e.glyph(f, code, req(format), m).map(|g| g.metrics)
}

fn gm(black_box: (u32, u32), origin: (i32, i32), cell_inc: (i16, i16)) -> GlyphMetrics {
    GlyphMetrics { black_box, origin, cell_inc }
}

/// 16.16 points of whole pixels.
fn px(v: &[(i32, i32)]) -> Vec<u8> {
    v.iter().flat_map(|&(x, y)| [(x << 16).to_le_bytes(), (y << 16).to_le_bytes()]).flatten().collect()
}

fn contour(start: (i32, i32), curves: &[(u16, &[(i32, i32)])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (kind, pts) in curves {
        body.extend_from_slice(&kind.to_le_bytes());
        body.extend_from_slice(&(pts.len() as u16).to_le_bytes());
        body.extend(px(pts));
    }
    let mut out = Vec::new();
    out.extend_from_slice(&(16 + body.len() as u32).to_le_bytes());
    out.extend_from_slice(&24u32.to_le_bytes());
    out.extend(px(&[start]));
    out.extend(body);
    out
}

#[test]
fn added_fonts_are_counted_realized_and_enumerated() {
    let mut e = Engine::default();
    assert_eq!(e.add_font(b"not a font at all".to_vec(), false), 0);
    assert_eq!(e.add_font(TEST.to_vec(), false), 1);
    assert_eq!(e.add_font(TEST.to_vec(), false), 1, "added again: the same face");
    assert_eq!(e.add_font(PAIR.to_vec(), true), 2, "a collection's two faces");
    assert_eq!(e.enumerate(Some("Minwine Test"), None).len(), 1);
    assert!(e.enumerate(Some("Minwine Pair"), None).is_empty(), "FR_NOT_ENUM");
    assert!(e.enumerate(None, None).iter().all(|f| String::from_utf16_lossy(&f.log.face) != "Minwine Pair"));
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    assert_eq!(f.family, "Minwine Test");
    let m = f.metrics;
    assert_eq!((m.height, m.ascent, m.descent, m.internal_leading, m.external_leading), (18, 14, 4, 2, 1));
    assert_eq!(m.ave_char_width, 8);
    // The collection's faces by weight, though not enumerable.
    let bold = e.realize(&lf("Minwine Pair", -16, 700)).unwrap();
    let regular = e.realize(&lf("Minwine Pair", -16, 400)).unwrap();
    assert_eq!((bold.family.as_str(), bold.metrics.weight), ("Minwine Pair", 700));
    assert_ne!(bold.id, regular.id);
}

#[test]
fn a_font_added_after_a_realization_is_realized() {
    let mut e = Engine::default();
    let before = e.realize(&lf("Minwine Test", -16, 400));
    assert!(before.is_none_or(|f| f.family != "Minwine Test"));
    e.add_font(TEST.to_vec(), false);
    assert_eq!(e.realize(&lf("Minwine Test", -16, 400)).unwrap().family, "Minwine Test");
}

/// GetCharABCWidths' A and B are GetGlyphOutline's black box.
#[test]
fn black_boxes_are_the_glyphs() {
    let mut e = engine();
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    assert_eq!(e.black_boxes(&f, &[1, 2, 3, 4, 99]).unwrap(), [(0, 1), (2, 7), (1, 8), (1, 9), (0, 1)]);
    let leaning = Font { italic: true, ..f.clone() };
    for g in 0..6u16 {
        for f in [&f, &leaning] {
            let m = metrics(&mut e, f, g.into(), GGO_GLYPH_INDEX, Mat2::IDENTITY).unwrap();
            assert_eq!(e.black_boxes(f, &[g]).unwrap(), [(m.origin.0, m.black_box.0 as i32)]);
        }
    }
}

/// The outline of text is where the text is drawn, y down from the top of
/// the cell (the ascent is 14 pixels).
#[test]
fn outlines_of_text() {
    let mut e = engine();
    let mut f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    f.spacing.extra = 1;
    let text: Vec<u16> = "A B".encode_utf16().collect();
    let (l, o) = e.outline(&f, &text);
    assert_eq!(l.width, 28);
    assert_eq!(o.glyphs.iter().map(|g| g.0).collect::<Vec<_>>(), [(0, 12), (12, 17), (17, 28)]);
    let [a, space, b] = &o.glyphs[..] else { panic!("three glyphs") };
    assert!(space.1.is_empty() && o.lines.is_empty());
    let line = |x: f64, y: f64| Curve::Line((x, y));
    assert_eq!(a.1, [Figure { start: (2.0, 14.0), curves: vec![line(2.0, 4.0), line(9.0, 4.0), line(9.0, 14.0)] }]);
    // B's two quadratic curves are the same cubic ones.
    let [arch] = &b.1[..] else { panic!("one contour") };
    assert_eq!(arch.start, (18.0, 14.0));
    let Curve::Bezier(p, q, end) = arch.curves[0] else { panic!("a curve") };
    let near = |a: P, b: P| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
    assert!(near(p, (18.0, 14.0 - 20.0 / 3.0)) && near(end, (22.0, 4.0)));
    assert!(near(q, (22.0 - 8.0 / 3.0, 4.0)));
    let moved = arch.placed(2.0, 10.0, -4.0);
    assert_eq!(moved.start, (46.0, 10.0));
    // An underline is a rectangle.
    let under = LogFont { underline: true, ..lf("Minwine Test", -16, 400) };
    let f = e.realize(&under).unwrap();
    let (_, o) = e.outline(&f, &text);
    assert_eq!((o.lines.len(), o.lines[0].start), (1, (0.0, 16.0)));
}

#[test]
fn glyph_indices() {
    let mut e = engine();
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    let s: Vec<u16> = "ABC Z\u{a0}".encode_utf16().collect();
    assert_eq!(e.glyph_indices(&f, &s, false).unwrap(), [2, 3, 4, 1, 0, 1]);
    assert_eq!(e.glyph_indices(&f, &s, true).unwrap(), [2, 3, 4, 1, 0xFFFF, 1]);
    assert!(e.glyph_indices(&f, &[], false).unwrap().is_empty());
}

#[test]
fn glyph_metrics() {
    let mut e = engine();
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    let id = Mat2::IDENTITY;
    assert_eq!(metrics(&mut e, &f, 'A' as u32, 0, id), Some(gm((7, 10), (2, 10), (11, 0))));
    assert_eq!(metrics(&mut e, &f, 'B' as u32, 0, id), Some(gm((8, 10), (1, 10), (10, 0))));
    assert_eq!(metrics(&mut e, &f, 'C' as u32, 0, id), Some(gm((9, 10), (1, 10), (11, 0))));
    assert_eq!(metrics(&mut e, &f, ' ' as u32, 0, id), Some(gm((1, 1), (0, 0), (4, 0))), "no outline");
    assert_eq!(metrics(&mut e, &f, 0xA0, 0, id), Some(gm((1, 1), (0, 0), (4, 0))));
    // A missing character is the default glyph, .notdef here.
    assert_eq!(metrics(&mut e, &f, 'Z' as u32, 0, id), Some(gm((6, 10), (1, 10), (8, 0))));
    assert_eq!(metrics(&mut e, &f, 5, GGO_GLYPH_INDEX, id), Some(gm((8, 8), (1, 8), (10, 0))));
    assert_eq!(metrics(&mut e, &f, 99, GGO_GLYPH_INDEX, id), None, "past the face's glyphs");
    assert_eq!(metrics(&mut e, &f, 'A' as u32, GGO_UNHINTED, id), Some(gm((7, 10), (2, 10), (11, 0))));
    let twice = Mat2 { m11: 2.0, m22: 2.0, ..id };
    assert_eq!(metrics(&mut e, &f, 'A' as u32, 0, twice), Some(gm((14, 20), (4, 20), (22, 0))));
    // A quarter turn: (x, y) to (-y, x); the advance points up, which is
    // negative in device units.
    let quarter = Mat2 { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0 };
    assert_eq!(metrics(&mut e, &f, 'A' as u32, 0, quarter), Some(gm((10, 7), (-10, 9), (0, -11))));
    let big = e.realize(&lf("Minwine Test", -32, 400)).unwrap();
    assert_eq!(metrics(&mut e, &big, 'A' as u32, 0, id), Some(gm((14, 20), (4, 20), (22, 0))));
    let bold = e.realize(&lf("Minwine Pair", -16, 700)).unwrap();
    assert_eq!(metrics(&mut e, &bold, 'A' as u32, 0, id), Some(gm((9, 10), (2, 10), (13, 0))));
    // A simulated italic slants the outline, not the advance.
    let mut it = lf("Minwine Test", -16, 400);
    it.italic = true;
    let it = e.realize(&it).unwrap();
    let m = metrics(&mut e, &it, 'A' as u32, 0, id).unwrap();
    assert!(m.black_box.0 > 7 && m.black_box.1 == 10 && m.cell_inc == (11, 0), "{m:?}");
}

#[test]
fn formats() {
    assert_eq!(GlyphRequest::from_ggo(0x40), None);
    assert_eq!(GlyphRequest::from_ggo(7), None);
    let r = GlyphRequest::from_ggo(6 | GGO_GLYPH_INDEX | GGO_UNHINTED).unwrap();
    assert_eq!((r.format, r.by_index, r.unhinted), (GlyphFormat::Gray(64), true, true));
}

#[test]
fn native_and_bezier_outlines() {
    let mut e = engine();
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    let id = Mat2::IDENTITY;
    let native = |e: &mut Engine, c: u32, fmt: u32, m: Mat2| e.glyph(&f, c, req(fmt), m).unwrap().data;
    assert_eq!(native(&mut e, 'A' as u32, 2, id), contour((2, 0), &[(1, &[(2, 10), (9, 10), (9, 0)])]));
    assert_eq!(native(&mut e, 'B' as u32, 2, id), contour((1, 0), &[(2, &[(1, 10), (9, 10), (9, 0)])]));
    let c = native(&mut e, 'C' as u32, 2, id);
    let mut want = contour((1, 0), &[(1, &[(1, 10), (10, 10), (10, 0)])]);
    want.extend(contour((8, 2), &[(1, &[(8, 8), (3, 8), (3, 2)])]));
    assert_eq!(c, want);
    assert!(native(&mut e, ' ' as u32, 2, id).is_empty());
    let quarter = Mat2 { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0 };
    assert_eq!(native(&mut e, 'A' as u32, 2, quarter), contour((0, 2), &[(1, &[(-10, 2), (-10, 9), (0, 9)])]));
    // GGO_BEZIER: lines stay; each quadratic is its exact cubic.
    assert_eq!(native(&mut e, 'A' as u32, 3, id), contour((2, 0), &[(1, &[(2, 10), (9, 10), (9, 0)])]));
    let b = native(&mut e, 'B' as u32, 3, id);
    let fx = |v: f64| (v * 65536.0).round() as i32;
    let pts: Vec<(i32, i32)> = b[20..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|p| (i32::from_le_bytes(p[..4].try_into().unwrap()), i32::from_le_bytes(p[4..].try_into().unwrap())))
        .collect();
    assert_eq!(&b[16..20], &[3, 0, 6, 0], "one TT_PRIM_CSPLINE of two cubics");
    assert_eq!(
        pts,
        [
            (fx(1.0), fx(10.0 * 2.0 / 3.0)),
            (fx(5.0 - 4.0 * 2.0 / 3.0), fx(10.0)),
            (fx(5.0), fx(10.0)),
            (fx(5.0 + 4.0 * 2.0 / 3.0), fx(10.0)),
            (fx(9.0), fx(10.0 * 2.0 / 3.0)),
            (fx(9.0), 0),
        ]
    );
}

#[test]
fn bitmaps() {
    let mut e = engine();
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    let id = Mat2::IDENTITY;
    let a = e.glyph(&f, 'A' as u32, req(1), id).unwrap().data;
    assert_eq!(a.len(), 40, "10 rows of one DWORD");
    assert!(a.chunks(4).all(|r| r == [0xFE, 0, 0, 0]), "{a:x?}");
    for (fmt, top) in [(4, 4u8), (5, 16), (6, 64)] {
        let g = e.glyph(&f, 'A' as u32, req(fmt), id).unwrap().data;
        assert_eq!(g.len(), 80, "rows of 8 bytes");
        assert!(g.chunks(8).all(|r| r[..7].iter().all(|&v| v == top) && r[7] == 0), "{fmt}: {g:?}");
    }
    let c = e.glyph(&f, 'C' as u32, req(6), id).unwrap().data;
    assert_eq!(c.len(), 120);
    for y in 0..10 {
        for x in 0..9 {
            let hole = (2..7).contains(&x) && (2..8).contains(&y);
            assert_eq!(c[y * 12 + x], if hole { 0 } else { 64 }, "({x}, {y})");
        }
    }
    // The arch: inside its box, symmetric, full at the bottom.
    let b = e.glyph(&f, 'B' as u32, req(6), id).unwrap().data;
    for y in 0..10 {
        for x in 0..8 {
            assert!((i32::from(b[y * 8 + x]) - i32::from(b[y * 8 + 7 - x])).abs() <= 1, "({x}, {y}) {b:?}");
        }
    }
    assert!(b[9 * 8..9 * 8 + 8].iter().all(|&v| v >= 63), "{b:?}");
    assert!(e.glyph(&f, ' ' as u32, req(1), id).unwrap().data.is_empty());
    let twice = Mat2 { m11: 2.0, m22: 2.0, ..id };
    assert_eq!(e.glyph(&f, 'A' as u32, req(1), twice).unwrap().data.len(), 80);
}

#[test]
fn outline_text_metrics() {
    let mut e = engine();
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    let o = e.outline_metrics(&f).unwrap();
    let d = |at: usize| i32::from_le_bytes(o[at..at + 4].try_into().unwrap());
    let q = |at: usize| u64::from_le_bytes(o[at..at + 8].try_into().unwrap()) as usize;
    assert_eq!(o.len(), 362);
    assert_eq!(d(0), 362, "otmSize counts the strings");
    assert_eq!(&o[4..64], &f.metrics.to_w());
    assert_eq!(&o[65..75], &[2, 11, 5, 2, 2, 2, 2, 2, 2, 4]);
    assert_eq!([d(76), d(80), d(84), d(88), d(92), d(96)], [0x40, 8, 1, 0, 0, 1024]);
    assert_eq!([d(100), d(104), d(108), d(112), d(116)], [12, -4, 2, 10, 7]);
    assert_eq!([d(120), d(124), d(128), d(132)], [1, 10, 10, 0], "the font box");
    assert_eq!([d(136), d(140), d(144), d(148)], [14, -4, 1, 8]);
    assert_eq!([d(152), d(156), d(160), d(164)], [10, 9, 0, 2]);
    assert_eq!([d(168), d(172), d(176), d(180)], [10, 9, 0, 7]);
    assert_eq!([d(184), d(188), d(192), d(196)], [1, 5, 1, -2]);
    let s = |at: usize| {
        let units: Vec<u16> =
            o[at..].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).take_while(|&c| c != 0).collect();
        String::from_utf16(&units).unwrap()
    };
    assert_eq!((q(200), s(q(200))), (232, "Minwine Test".into()));
    assert_eq!((q(216), s(q(216))), (258, "Regular".into()));
    assert_eq!((q(208), s(q(208))), (274, "Minwine Test Full".into()));
    assert_eq!((q(224), s(q(224))), (310, "Minwine Test Unique 1.000".into()));
    let bold = e.realize(&lf("Minwine Pair", -16, 700)).unwrap();
    let o = e.outline_metrics(&bold).unwrap();
    assert_eq!(o.len(), 354);
    let mut it = lf("Minwine Test", -16, 700);
    it.italic = true;
    let it = e.realize(&it).unwrap();
    let o = e.outline_metrics(&it).unwrap();
    assert_eq!(i32::from_le_bytes(o[76..80].try_into().unwrap()), 0x61, "simulated italic and bold bits");
}

/// The test font with its glyf table renamed: a face without outlines.
fn without_outlines() -> Vec<u8> {
    let mut b = TEST.to_vec();
    let n = usize::from(u16::from_be_bytes([b[4], b[5]]));
    let at = (0..n).map(|i| 12 + 16 * i).find(|&at| &b[at..at + 4] == b"glyf").expect("a glyf table");
    b[at..at + 4].copy_from_slice(b"glyX");
    b
}

#[test]
fn a_face_without_outlines_has_no_glyph_data() {
    let mut e = Engine::default();
    assert_eq!(e.add_font(without_outlines(), false), 1);
    let f = e.realize(&lf("Minwine Test", -16, 400)).unwrap();
    assert_eq!(f.family, "Minwine Test");
    assert_eq!(e.outline_metrics(&f), None);
    assert_eq!(e.glyph(&f, 'A' as u32, req(0), Mat2::IDENTITY), None);
}

/// An installed (hinted) face: every format is well formed.
#[test]
fn an_installed_face_gives_well_formed_glyphs() {
    let mut e = Engine::default();
    assert!(e.has_fonts(), "the host has no fonts installed");
    let f = e.realize(&lf("Segoe UI", -13, 400)).unwrap();
    for c in ['A', 'g', '@', 'O', ' '] {
        let m = e.glyph(&f, c as u32, req(0), Mat2::IDENTITY).unwrap().metrics;
        let (w, h) = (m.black_box.0 as usize, m.black_box.1 as usize);
        let bits = e.glyph(&f, c as u32, req(1), Mat2::IDENTITY).unwrap().data;
        let gray = e.glyph(&f, c as u32, req(6), Mat2::IDENTITY).unwrap().data;
        if c == ' ' {
            assert!(bits.is_empty() && gray.is_empty());
            continue;
        }
        assert_eq!(bits.len(), w.div_ceil(32) * 4 * h, "{c}");
        assert_eq!(gray.len(), ((w + 3) & !3) * h, "{c}");
        assert!(gray.iter().all(|&v| v <= 64) && gray.iter().any(|&v| v > 32), "{c}");
        for fmt in [2, 3, 2 | GGO_UNHINTED] {
            let d = e.glyph(&f, c as u32, req(fmt), Mat2::IDENTITY).unwrap().data;
            let mut at = 0;
            while at < d.len() {
                let cb = u32::from_le_bytes(d[at..at + 4].try_into().unwrap()) as usize;
                assert_eq!(u32::from_le_bytes(d[at + 4..at + 8].try_into().unwrap()), 24);
                let mut k = at + 16;
                while k < at + cb {
                    let kind = u16::from_le_bytes([d[k], d[k + 1]]);
                    let n = usize::from(u16::from_le_bytes([d[k + 2], d[k + 3]]));
                    assert!((1..=3).contains(&kind) && n > 0, "{c} {fmt}");
                    if kind == 3 {
                        assert_eq!(n % 3, 0);
                    }
                    k += 4 + 8 * n;
                }
                assert_eq!(k, at + cb, "{c} {fmt}: records fill the contour");
                at += cb;
            }
            assert_eq!(at, d.len());
        }
    }
    assert!(e.outline_metrics(&f).is_some_and(|o| o.len() > OTM_SIZE));
}
