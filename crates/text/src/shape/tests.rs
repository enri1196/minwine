//! Shaping over the t46_usp10 case's own font (tools/gdi/make_test_fonts.py
//! --shape): at a 16-pixel em, 64 font units are one pixel, so every value
//! is exact. Glyphs: 0 .notdef, 1 space, 2 a, 3 e, 4 f, 5 i, 6 f_i, 7 x,
//! 8 one, 9 two, 10 the combining acute, 11 alef, 12 bet, 13 gimel.

use super::*;
use crate::LogFont;

const SHAPE: &[u8] = include_bytes!("../../../../tests/conformance/t46_usp10/minwine-shape.ttf");

fn engine_and_font() -> (Engine, Font) {
    let mut e = Engine::default();
    assert_eq!(e.add_font(SHAPE.to_vec(), false), 1);
    let lf = LogFont { height: -16, weight: 400, face: "Minwine Shape".encode_utf16().collect(), ..LogFont::default() };
    let f = e.realize(&lf).expect("realized");
    assert_eq!(f.family, "Minwine Shape");
    assert_eq!(f.size, 16.0);
    (e, f)
}

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn request<'a>(text: &'a [u16], script: &[u8; 4], rtl: bool) -> Request<'a> {
    Request {
        text,
        script: *script,
        rtl,
        link_before: false,
        link_after: false,
        inhibit_ligate: false,
        display_zwg: false,
    }
}

fn advances(r: &Run) -> Vec<i32> {
    r.placed.iter().map(|p| p.advance).collect()
}

#[test]
fn a_ligature_is_one_glyph_for_two_characters() {
    let (mut e, f) = engine_and_font();
    let t = u("fia");
    let r = e.shape_run(&f, &request(&t, b"Latn", false)).unwrap();
    assert_eq!(r.glyphs, [6, 2]);
    assert_eq!(r.sources, [0, 2]);
    assert_eq!(advances(&r), [9, 8]);
    assert_eq!(r.marks.as_deref(), Some(&[false, false][..]));
    // With ligatures turned off, two glyphs.
    let r = e.shape_run(&f, &Request { inhibit_ligate: true, ..request(&t, b"Latn", false) }).unwrap();
    assert_eq!(r.glyphs, [4, 5, 2]);
}

#[test]
fn a_combining_mark_is_placed_by_gpos() {
    let (mut e, f) = engine_and_font();
    let t = u("e\u{301}");
    let r = e.shape_run(&f, &request(&t, b"Latn", false)).unwrap();
    assert_eq!(r.glyphs, [3, 10]);
    assert_eq!(r.sources, [0, 1]);
    assert_eq!(r.marks.as_deref(), Some(&[false, true][..]));
    // The base's anchor (256, 704) over the mark's (-128, 640), from the
    // pen after the base (512): x -128 units, y +64.
    assert_eq!(r.placed[0], Placed { advance: 8, x_offset: 0, y_offset: 0 });
    assert_eq!(r.placed[1], Placed { advance: 0, x_offset: -2, y_offset: 1 });
}

#[test]
fn kerning_changes_the_advance() {
    let (mut e, f) = engine_and_font();
    let t = u("ae");
    let r = e.shape_run(&f, &request(&t, b"Latn", false)).unwrap();
    assert_eq!(advances(&r), [7, 8]);
}

#[test]
fn an_rtl_run_comes_back_in_visual_order() {
    let (mut e, f) = engine_and_font();
    let t = u("\u{5D0}\u{5D1}\u{5D2}");
    let r = e.shape_run(&f, &request(&t, b"Hebr", true)).unwrap();
    assert_eq!(r.glyphs, [13, 12, 11]);
    assert_eq!(r.sources, [2, 1, 0]);
    assert_eq!(advances(&r), [6, 11, 8]);
}

#[test]
fn a_missing_character_is_glyph_0_and_the_script_check_sees_it() {
    let (mut e, f) = engine_and_font();
    let t = u("x\u{633}");
    let r = e.shape_run(&f, &request(&t, b"Latn", false)).unwrap();
    assert_eq!(r.glyphs, [7, 0]);
    let arabic = |c: char| ('\u{600}'..='\u{6FF}').contains(&c);
    let hebrew = |c: char| ('\u{590}'..='\u{5FF}').contains(&c);
    assert_eq!(e.supports(&f, &u("\u{633}\u{644}"), arabic), Some(false));
    assert_eq!(e.supports(&f, &u("\u{5D0}\u{5EA}"), hebrew), Some(true), "one of two is enough");
    assert_eq!(e.supports(&f, &u("12"), arabic), Some(true), "no character of the script");
    assert_eq!(e.cmap(&f, &['a', '\u{633}', '\u{A0}']), Some(vec![Some(2), None, Some(1)]));
}

#[test]
fn zero_width_joiners_are_hidden_unless_shown() {
    let (mut e, f) = engine_and_font();
    let t = u("a\u{200D}e");
    let r = e.shape_run(&f, &request(&t, b"Latn", false)).unwrap();
    assert_eq!(r.glyphs, [2, 1, 3], "the space glyph stands for the joiner");
    assert_eq!(r.placed[1].advance, 0);
    let r = e.shape_run(&f, &Request { display_zwg: true, ..request(&t, b"Latn", false) }).unwrap();
    assert_eq!(r.glyphs, [2, 0, 3], "the face has no glyph for it: .notdef");
    assert_eq!(r.placed[1].advance, 8);
}

#[test]
fn metrics_are_whole_pixels_and_ink_extents() {
    let (mut e, f) = engine_and_font();
    let m = e.metrics(&f, &[2, 1, 10, 6]).unwrap();
    assert_eq!(m[0], Metric { advance: 8, exact: 8.0, ink: Some((1.0, 7.0)) });
    assert_eq!(m[1], Metric { advance: 4, exact: 4.0, ink: None });
    assert_eq!(m[2], Metric { advance: 0, exact: 0.0, ink: Some((-3.0, -1.0)) });
    assert_eq!(m[3].advance, 9);
}

#[test]
fn the_memo_answers_what_was_shaped() {
    let (mut e, f) = engine_and_font();
    let p = vec![Placed { advance: 7, x_offset: 0, y_offset: 0 }, Placed { advance: 8, x_offset: 0, y_offset: 0 }];
    e.remember_placed(&f, 0, &[2, 3], p.clone());
    assert_eq!(e.recall_placed(&f, 0, &[2, 3]), Some(p));
    assert_eq!(e.recall_placed(&f, 1, &[2, 3]), None, "another order");
    assert_eq!(e.recall_placed(&f, 0, &[3, 2]), None);
    for g in 0..PLACED_KEPT as u16 {
        e.remember_placed(&f, 0, &[100 + g], Vec::new());
    }
    assert_eq!(e.recall_placed(&f, 0, &[2, 3]), None, "pushed out");
    assert_eq!(e.recall_placed(&f, 0, &[100 + PLACED_KEPT as u16 - 1]), Some(Vec::new()));
}
