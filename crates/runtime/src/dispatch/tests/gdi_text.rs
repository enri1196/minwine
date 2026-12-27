//! P10 (D1310): the mapping selectors of GDI_DC and the width, kerning and
//! extent selectors of GDI_TEXT, and text in a path, through the gate's
//! decoding. The font is the m11_b_p10_fonts case's own
//! (tools/gdi/make_test_fonts.py --kern): at a 16-pixel em A is 11 pixels
//! wide with its ink from 2 to 9, B 10, the space 4, and a missing character 8.
use super::*;
use guest_mem::GuestPtr;
use nt_types::abi::{Abc, AbcFloat, KerningPair, LogFontW, Plain, Point, XForm};
use nt_types::window::{self as op, WindowCall, WindowResult, gdi_dc as d, gdi_ext as x, gdi_ext::text as t, gdi_text};

const FONT: &[u8] = include_bytes!("../../../../../tests/conformance/m11_b_p10_fonts/minwine-kern.ttf");
const BAD: u64 = 16;

struct Dc {
    t: T,
    hdc: u64,
}

impl Dc {
    /// A memory DC with the font selected, 16 pixels high.
    fn new(name: &str) -> Dc {
        let t = T::new(name);
        assert_eq!(lock(&t.rt.fonts).add_font(FONT.to_vec(), false), 1);
        let mut f = LogFontW { height: -16, weight: 400, ..LogFontW::default() };
        for (to, c) in f.face_name.iter_mut().zip("Minwine Kern".encode_utf16()) {
            *to = c;
        }
        let hdc = {
            let mut g = lock(&t.rt.gdi);
            let hdc = g.create_compatible_dc(0, 1).unwrap();
            let font = g.create_font(&f).unwrap();
            g.select(hdc, font).unwrap();
            hdc
        };
        Dc { t, hdc }
    }

    /// The bridge's value and Win32 error; the DC goes after the selector.
    fn ask(&self, operation: u32, selector: u64, args: &[u64]) -> (u64, u32) {
        self.on(self.hdc, operation, selector, args)
    }

    fn on(&self, hdc: u64, operation: u32, selector: u64, args: &[u64]) -> (u64, u32) {
        let (at, out) = (self.t.page + 0x400, self.t.page + 0x500);
        let mut call = WindowCall::default();
        call.args[..2].copy_from_slice(&[selector, hdc]);
        call.args[2..2 + args.len()].copy_from_slice(args);
        self.t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
        let st = self.t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(operation), at, out]));
        assert_eq!(st, NtStatus::SUCCESS);
        let r = self.t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
        (r.value, r.error)
    }

    fn put<P: Plain>(&self, at: u64, v: &[P]) {
        for (i, v) in v.iter().enumerate() {
            self.t.mem.write_pod(GuestPtr::new(at + (i * P::SIZE) as u64), v).unwrap();
        }
    }

    fn get<P: Plain>(&self, at: u64, n: usize) -> Vec<P> {
        (0..n).map(|i| self.t.mem.read_pod(GuestPtr::<P>::new(at + (i * P::SIZE) as u64)).unwrap()).collect()
    }

    /// A unit is `h` by `v` pixels.
    fn scale(&self, h: i32, v: i32) {
        self.scale_from((1, 1), (h, v));
    }

    /// `units` are `pixels`.
    fn scale_from(&self, units: (i32, i32), pixels: (i32, i32)) {
        let mut g = lock(&self.t.rt.gdi);
        let screen = gdi::objects::Display::plain(1024, 768, 60);
        g.dc_state(self.hdc, gdi::objects::dc::state::MAP_MODE, Some(8), screen).unwrap();
        g.dc_extent(self.hdc, true, gdi::objects::dc::Extent::Set(units.0, units.1)).unwrap();
        g.dc_extent(self.hdc, false, gdi::objects::dc::Extent::Set(pixels.0, pixels.1)).unwrap();
    }
}

#[test]
fn p10_transforms_cross_the_bridge() {
    let c = Dc::new("window-p10-transforms");
    let at = c.t.page + 0x1000;
    let twice = XForm { m11: 2.0, m12: 0.0, m21: 0.0, m22: 2.0, dx: 1.0, dy: -1.0 };
    let one = XForm { m11: 1.0, m22: 1.0, dx: 0.0, dy: 0.0, ..twice };
    c.scale(3, 3);
    c.put(at, &[Point { x: 1, y: -2 }]);
    assert_eq!(c.ask(op::GDI_DC, x::LP_TO_DP, &[at, 1]), (1, 0));
    assert_eq!(c.get::<Point>(at, 1), [Point { x: 3, y: -6 }]);
    assert_eq!(c.ask(op::GDI_DC, x::LP_TO_DP, &[0, 0]), (1, 0), "no points");
    assert_eq!(c.ask(op::GDI_DC, x::LP_TO_DP, &[BAD, 1]), (0, 998));
    assert_eq!(c.ask(op::GDI_DC, x::LP_TO_DP, &[at, u64::MAX]), (0, 87));
    assert_eq!(c.on(0x1234, op::GDI_DC, x::LP_TO_DP, &[at, 1]), (0, 6));

    c.put(at, &[twice]);
    assert_eq!(c.ask(op::GDI_DC, x::MODIFY_WORLD, &[2, at]), (0, 0), "GM_COMPATIBLE");
    let screen = gdi::objects::Display::plain(1024, 768, 60);
    lock(&c.t.rt.gdi).dc_state(c.hdc, gdi::objects::dc::state::GRAPHICS_MODE, Some(2), screen).unwrap();
    assert_eq!(c.ask(op::GDI_DC, x::MODIFY_WORLD, &[2, 0]), (0, 0));
    assert_eq!(c.ask(op::GDI_DC, x::MODIFY_WORLD, &[2, BAD]), (0, 998));
    assert_eq!(c.ask(op::GDI_DC, x::MODIFY_WORLD, &[3, at]), (1, 0));
    assert_eq!(c.ask(op::GDI_DC, x::GET_TRANSFORM, &[x::WORLD_TO_PAGE, at + 64]), (1, 0));
    assert_eq!(c.get::<XForm>(at + 64, 1), [twice]);
    assert_eq!(c.ask(op::GDI_DC, x::GET_TRANSFORM, &[x::WORLD_TO_PAGE, BAD]), (0, 998));
    assert_eq!(c.ask(op::GDI_DC, x::MODIFY_WORLD, &[1, BAD]), (1, 0), "the identity reads nothing");
    assert_eq!(c.ask(op::GDI_DC, x::GET_TRANSFORM, &[x::WORLD_TO_PAGE, at + 64]), (1, 0));
    assert_eq!(c.get::<XForm>(at + 64, 1), [one]);

    // CombineTransform has no DC: its first slot is where the answer goes.
    assert_eq!(c.on(at + 64, op::GDI_DC, x::COMBINE_XFORM, &[at, at]), (1, 0));
    assert_eq!(c.get::<XForm>(at + 64, 1), [XForm { m11: 4.0, m22: 4.0, dx: 3.0, dy: -3.0, ..twice }]);
    assert_eq!(c.on(BAD, op::GDI_DC, x::COMBINE_XFORM, &[at, at]), (0, 998));
    assert_eq!(c.on(at, op::GDI_DC, x::COMBINE_XFORM, &[at, BAD]), (0, 998));
}

#[test]
fn p10_widths_and_kerning_cross_the_bridge() {
    let c = Dc::new("window-p10-widths");
    let (at, codes) = (c.t.page + 0x1000, c.t.page + 0x1800);
    let widths = |args: &[u64]| c.ask(op::GDI_TEXT, t::CHAR_WIDTHS, args);
    assert_eq!(widths(&[u64::from(b'@'), 3, 0, at, 0]), (1, 0));
    assert_eq!(c.get::<i32>(at, 3), [8, 11, 10]);
    c.put(codes, &[2u16, 1, 0xFFFF]);
    assert_eq!(widths(&[0, 3, codes, at, t::WIDTH_GLYPHS]), (1, 0));
    // A glyph past the last is glyph 0 (run 51923981536, D1404).
    assert_eq!(c.get::<i32>(at, 3), [11, 4, 8]);
    assert_eq!(widths(&[u64::from(b'A'), 1, 0, at, t::WIDTH_ABC]), (1, 0));
    assert_eq!(c.get::<Abc>(at, 1), [Abc { a: 2, b: 7, c: 2 }]);
    assert_eq!(widths(&[u64::from(b'A'), 1, 0, at, t::WIDTH_ABC | t::WIDTH_FLOAT]), (1, 0));
    assert_eq!(c.get::<AbcFloat>(at, 1), [AbcFloat { a: 2.0, b: 7.0, c: 2.0 }]);
    // Three pixels to a unit: 30 pixels are 10 units.
    c.scale(3, 3);
    assert_eq!(widths(&[u64::from(b'B'), 1, 0, at, t::WIDTH_FLOAT]), (1, 0));
    assert_eq!(c.get::<f32>(at, 1), [10.0 / 16.0]);
    // Run 51923981536 (D1404): two and a half units to a pixel, then two and a
    // half pixels to a unit.
    c.scale_from((5, 5), (2, 2));
    let all = |kind: u64| assert_eq!(widths(&[0, 5, 0, at, kind | t::WIDTH_GLYPHS]), (1, 0));
    all(0);
    assert_eq!(c.get::<i32>(at, 5), [8, 5, 10, 10, 10]);
    all(t::WIDTH_FLOAT);
    assert_eq!(c.get::<f32>(at, 5), [0.46875, 0.3125, 0.625, 0.625, 0.625]);
    all(t::WIDTH_ABC);
    let abc = |v: [(i32, u32, i32); 5]| v.map(|(a, b, c)| Abc { a, b, c });
    assert_eq!(c.get::<Abc>(at, 5), abc([(0, 8, 0), (0, 3, 2), (3, 5, 2), (0, 8, 2), (0, 10, 0)]));
    c.scale_from((2, 2), (5, 5));
    all(0);
    assert_eq!(c.get::<i32>(at, 5), [8, 4, 11, 10, 11]);
    all(t::WIDTH_ABC);
    assert_eq!(c.get::<Abc>(at, 5), abc([(1, 6, 1), (0, 0, 4), (2, 7, 2), (1, 8, 1), (1, 9, 1)]));
    c.scale(1, 1);
    assert_eq!(c.ask(op::GDI_TEXT, t::WIDTH_INFO, &[at]), (1, 0));
    assert_eq!(c.get::<i32>(at, 3), [1, 1, 4]);
    assert_eq!(widths(&[0, 0, 0, BAD, 0]), (1, 0), "none asked for, none written");
    assert_eq!(widths(&[u64::from(b'A'), 1, 0, BAD, 0]), (0, 998));
    assert_eq!(widths(&[0, 1, BAD, at, 0]), (0, 998));
    assert_eq!(widths(&[0xFFFF, 2, 0, at, 0]), (0, 87));
    assert_eq!(widths(&[0xFFFF, 2, 0, at, t::WIDTH_FLOAT]), (0, 87));
    assert_eq!(widths(&[0xFFFF, 2, 0, at, t::WIDTH_ABC]), (1, 0));
    assert_eq!(widths(&[0x1_0041, 1, 0, at, t::WIDTH_ABC | t::WIDTH_FLOAT]), (1, 0));
    assert_eq!(widths(&[0, 0xFFFF_FFFF, 0, at, 0]), (0, 87));
    assert_eq!(widths(&[0, 0xFFFF_FFFF, codes, at, 0]), (0, 87));
    assert_eq!(c.on(0x1234, op::GDI_TEXT, t::CHAR_WIDTHS, &[65, 1, 0, at, 0]), (0, 87));

    let kerning = |args: &[u64]| c.ask(op::GDI_TEXT, t::KERNING, args);
    assert_eq!(kerning(&[0, 0]), (4, 0));
    assert_eq!(kerning(&[0, at]), (0, 87));
    assert_eq!(kerning(&[5, BAD]), (0, 998));
    c.put(at, &[KerningPair::default(); 5]);
    assert_eq!(kerning(&[2, at]), (2, 0));
    let pair = |(first, second, amount)| KerningPair { first, second, amount };
    let pairs = [(0x20, 0x41, -1), (0x41, 0x42, -2), (0x41, 0x416, 3), (0x42, 0x41, 1), (0, 0, 0)].map(pair);
    assert_eq!(c.get::<KerningPair>(at, 3), [pairs[0], pairs[1], pairs[4]]);
    assert_eq!(kerning(&[9, at]), (4, 0));
    assert_eq!(c.get::<KerningPair>(at, 5), pairs);
    assert_eq!(c.on(0x1234, op::GDI_TEXT, t::KERNING, &[0, 0]), (0, 6));
}

#[test]
fn p10_spacing_moves_text_and_its_extents() {
    let c = Dc::new("window-p10-spacing");
    let (at, text, glyphs) = (c.t.page + 0x1000, c.t.page + 0x1800, c.t.page + 0x1900);
    c.put(text, &[0x41u16, 0x20, 0x41]);
    c.put(glyphs, &[2u16, 1, 2]);
    // The fit within 20 units, the ends, and the size.
    let extents = |selector, from| {
        c.put(at, &[-1i32; 6]);
        let v = c.ask(op::GDI_TEXT, selector, &[from, 3, 20, at, at + 4, at + 16]);
        assert_eq!(v, (1, 0));
        c.get::<i32>(at, 6)
    };
    let value = |which, args: [u64; 3]| c.ask(op::GDI_DC, x::VALUE, &[which, args[0], args[1], args[2]]);
    let both = |want: [i32; 6]| {
        assert_eq!(extents(gdi_text::EXTENT, text), want);
        assert_eq!(extents(t::EXTENT_GLYPHS, glyphs), want);
    };
    // The ends past the fit are left as they are.
    both([2, 11, 15, -1, 26, 18]);
    assert_eq!(value(x::VALUE_CHAR_EXTRA, [1, 3, 0]), (d::OK, 0));
    both([1, 14, -1, -1, 35, 18]);
    // A unit of two pixels: twice the pixels, the same units.
    c.scale(2, 2);
    both([1, 14, -1, -1, 35, 18]);
    // Five pixels across and two down: the glyphs keep the shape of their
    // height, and only the extra and the measure follow the unit (D1418).
    c.scale(5, 2);
    both([3, 7, 12, 19, 19, 18]);
    c.scale(1, 1);
    assert_eq!(value(x::VALUE_CHAR_EXTRA, [1, 0, 0]), (d::OK | 3, 0));
    assert_eq!(value(x::VALUE_JUSTIFY, [1, 4, 1]), (d::OK | 1, 0));
    both([2, 11, 19, -1, 30, 18]);
    assert_eq!(value(x::VALUE_JUSTIFY, [0, 0, 0]), (0, 87), "it is only set");
    assert_eq!(value(x::VALUE_JUSTIFY, [1, 0, 0]), (d::OK | 1, 0));
    both([2, 11, 15, -1, 26, 18]);
    // All the ends without a fit, and no text has no size.
    for selector in [gdi_text::EXTENT, t::EXTENT_GLYPHS] {
        let from = if selector == gdi_text::EXTENT { text } else { glyphs };
        assert_eq!(c.ask(op::GDI_TEXT, selector, &[from, 3, 20, 0, at, at + 12]), (1, 0));
        assert_eq!(c.get::<i32>(at, 5), [11, 15, 26, 26, 18]);
        assert_eq!(c.ask(op::GDI_TEXT, selector, &[from, 0, 20, at, at + 4, at + 16]), (1, 0));
        assert_eq!(c.get::<i32>(at, 6), [0, 15, 26, 26, 0, 0]);
    }
    assert_eq!(c.on(0x1234, op::GDI_TEXT, gdi_text::EXTENT, &[text, 3, 0, 0, 0, at]), (0, 87));
    let bad = |selector, args: &[u64]| c.ask(op::GDI_TEXT, selector, args);
    assert_eq!(bad(t::EXTENT_GLYPHS, &[BAD, 1, 0, 0, 0, at]), (0, 998));
    assert_eq!(bad(t::EXTENT_GLYPHS, &[glyphs, 1 << 40, 0, 0, 0, at]), (0, 87));
    assert_eq!(bad(t::EXTENT_GLYPHS, &[glyphs, 1, 0, 0, 0, BAD]), (0, 998));
    assert_eq!(c.on(0x1234, op::GDI_TEXT, t::EXTENT_GLYPHS, &[glyphs, 1, 0, 0, 0, at]), (0, 6));
}

/// SetTextAlign's TA_UPDATECP: text is at the current position, whatever point
/// it is given, and moves it by its advance, in a path as well.
#[test]
fn p11_text_moves_the_current_position() {
    const TA_UPDATECP: u64 = 1;
    let c = Dc::new("window-p11-updatecp");
    let (at, text, dx) = (c.t.page + 0x1000, c.t.page + 0x1800, c.t.page + 0x1900);
    c.put(text, &[0x41u16, 0x20, 0x41]);
    c.put(dx, &[5i32, 6, 7]);
    let align = |v: u64| c.ask(op::GDI_TEXT, gdi_text::STATE, &[3, 1, TA_UPDATECP | v]);
    let from = |x: u64, y: u64| assert_eq!(c.ask(op::GDI_DC, d::POINT, &[4, x, y, 0]).0, 1);
    let out = |dx, n: u64| assert_eq!(c.ask(op::GDI_TEXT, gdi_text::OUT, &[900, 900, 0, 0, text, n, dx]), (1, 0));
    let now = || {
        assert_eq!(c.ask(op::GDI_DC, d::GET_POINT, &[4, at]).0, 1);
        (c.get::<i32>(at, 2)[0], c.get::<i32>(at, 2)[1])
    };
    from(10, 20);
    out(0, 3);
    assert_eq!(now(), (10, 20), "not without the flag");
    align(0);
    out(0, 3);
    assert_eq!(now(), (36, 20), "26 units, as it is measured");
    out(dx, 3);
    assert_eq!(now(), (54, 20), "lpDx's sum");
    out(0, 0);
    assert_eq!(now(), (54, 20), "no text");
    align(2);
    out(0, 3);
    assert_eq!(now(), (28, 20), "TA_RIGHT: where it begins");
    align(6);
    out(0, 3);
    assert_eq!(now(), (28, 20), "TA_CENTER");
    align(0);
    c.scale(5, 2);
    out(0, 3);
    assert_eq!(now(), (38, 20), "52 pixels in units of five");
    assert_eq!(c.ask(op::GDI_DC, x::PATH, &[x::path::BEGIN]).0, 1);
    out(0, 3);
    assert_eq!(now(), (48, 20), "in a path");
    from(i32::MAX as u64, 0);
    out(0, 3);
    assert_eq!(now(), (i32::MAX, 0));
}

/// A world transform is any six FLOATs that can be inverted, a font any
/// height, a spacing any number: nothing a width, an extent, a kerning pair
/// or text is made of may stop the host.
#[test]
fn p10_no_scale_height_or_spacing_overflows() {
    let c = Dc::new("window-p10-scales");
    let (at, text) = (c.t.page + 0x1000, c.t.page + 0x1800);
    c.put(text, &[0x41u16, 0x20, 0x42, 0x20]);
    let screen = gdi::objects::Display::plain(1024, 768, 60);
    lock(&c.t.rt.gdi).dc_state(c.hdc, gdi::objects::dc::state::GRAPHICS_MODE, Some(2), screen).unwrap();
    let sizes = [f32::NAN, f32::INFINITY, 1e-45, 1e-30, 1e-9, 0.01, 1.0, 1e4, 1e9, 1e30, f32::MAX];
    let all = |what: &str| {
        for flags in [0, t::WIDTH_FLOAT, t::WIDTH_ABC, t::WIDTH_ABC | t::WIDTH_FLOAT] {
            let v = c.ask(op::GDI_TEXT, t::CHAR_WIDTHS, &[u64::from(b'A'), 2, 0, at, flags]);
            assert_eq!(v, (1, 0), "{what} {flags}");
        }
        assert_eq!(c.ask(op::GDI_TEXT, t::KERNING, &[9, at]), (4, 0), "{what}");
        for (selector, units) in [(gdi_text::EXTENT, text), (t::EXTENT_GLYPHS, text)] {
            assert_eq!(c.ask(op::GDI_TEXT, selector, &[units, 4, 20, at, at + 4, at + 32]), (1, 0), "{what}");
        }
    };
    for v in sizes.into_iter().chain(sizes.map(|v| -v)) {
        for m in [(v, v), (v, 1.0), (1.0, v)] {
            let m = XForm { m11: m.0, m12: 0.0, m21: 0.0, m22: m.1, dx: v, dy: -v };
            c.put(at, &[m]);
            // One that is refused leaves the last one there.
            c.ask(op::GDI_DC, x::MODIFY_WORLD, &[1, 0]);
            c.ask(op::GDI_DC, x::MODIFY_WORLD, &[3, at]);
            for path in [false, true] {
                if path {
                    lock(&c.t.rt.gdi).begin_path(c.hdc).unwrap();
                }
                let v = c.ask(op::GDI_TEXT, gdi_text::OUT, &[1, 2, 0, 0, text, 4, 0]);
                assert!(v == (1, 0) || (v == (0, 8) && !path), "{m:?} {path} {v:?}");
            }
            lock(&c.t.rt.gdi).abort_path(c.hdc).unwrap();
            for extra in [0i32, 7, i32::MIN, i32::MAX] {
                let raw = extra as i64 as u64;
                c.ask(op::GDI_DC, x::VALUE, &[x::VALUE_CHAR_EXTRA, 1, raw]);
                for breaks in [1i32, -1, i32::MIN, i32::MAX] {
                    c.ask(op::GDI_DC, x::VALUE, &[x::VALUE_JUSTIFY, 1, raw, breaks as i64 as u64]);
                    all(&format!("{m:?} {extra} {breaks}"));
                }
            }
        }
    }
    c.ask(op::GDI_DC, x::MODIFY_WORLD, &[1, 0]);
    for height in [i32::MIN, -i32::MAX, -(1 << 24), -5000, -1, 0, 1, 1 << 24, i32::MAX] {
        let lf = LogFontW { height, weight: 400, ..LogFontW::default() };
        let mut g = lock(&c.t.rt.gdi);
        let font = g.create_font(&lf).unwrap();
        g.select(c.hdc, font).unwrap();
        drop(g);
        assert_eq!(c.ask(op::GDI_TEXT, gdi_text::METRICS, &[at, 0]), (1, 0), "{height}");
        let v = c.ask(op::GDI_TEXT, gdi_text::EXTENT, &[text, 4, 20, at, at + 4, at + 32]);
        assert_eq!(v, (1, 0), "{height}");
        for path in [false, true] {
            if path {
                lock(&c.t.rt.gdi).begin_path(c.hdc).unwrap();
            }
            let v = c.ask(op::GDI_TEXT, gdi_text::OUT, &[1, 2, 0, 0, text, 1, 0]);
            // A glyph is one mask, so its size has an end; an outline's has none.
            let drawn = path || height.unsigned_abs() <= 1 << 14;
            assert_eq!(v, if drawn { (1, 0) } else { (0, 8) }, "{height} {path}");
        }
        lock(&c.t.rt.gdi).abort_path(c.hdc).unwrap();
        for flags in [0, t::WIDTH_FLOAT, t::WIDTH_ABC, t::WIDTH_ABC | t::WIDTH_FLOAT] {
            let v = c.ask(op::GDI_TEXT, t::CHAR_WIDTHS, &[u64::from(b'A'), 2, 0, at, flags]);
            assert_eq!(v, (1, 0), "{height} {flags}");
        }
    }
}

/// Text in an open path: its outlines, each closed by a line, after the
/// text's cell when the background is OPAQUE or ETO_OPAQUE's rectangle; at
/// lpDx's advances, to which the character extra adds; as large as a unit is
/// (run 51923981536, D1404).
#[test]
fn p10_text_in_a_path_is_its_outlines() {
    let c = Dc::new("window-p10-text-path");
    let (units, dx) = (c.t.page + 0x1800, c.t.page + 0x1900);
    c.put(units, &[0x41u16, 0x41]);
    c.put(dx, &[20i32, 20]);
    let rect = std::cell::Cell::new(0u64);
    let path = |mode: u32, options: u64, n: u64, dx: u64| {
        {
            let mut g = lock(&c.t.rt.gdi);
            g.text_state(c.hdc, gdi::objects::text::state::BK_MODE, Some(mode)).unwrap();
            g.begin_path(c.hdc).unwrap();
        }
        let v = c.ask(op::GDI_TEXT, gdi_text::OUT, &[1, 2, options, rect.get(), units, n, dx]);
        let mut g = lock(&c.t.rt.gdi);
        g.end_path(c.hdc).unwrap();
        (v, g.path_points(c.hdc).unwrap().0)
    };
    let a = |x: i32| [(x + 2, 16), (x + 2, 6), (x + 9, 6), (x + 9, 16), (x + 2, 16)];
    assert_eq!(path(1, 0, 2, 0), ((1, 0), [a(1), a(12)].concat()));
    assert_eq!(path(1, 0, 2, dx), ((1, 0), [a(1), a(21)].concat()));
    let cell = [(1, 2), (23, 2), (23, 20), (1, 20)];
    assert_eq!(path(2, 0, 2, 0), ((1, 0), [&cell[..], &a(1), &a(12)].concat()));
    assert_eq!(path(1, 0, 0, 0), ((1, 0), vec![]));
    let at = c.t.page + 0x1A00;
    c.put(at, &[0i32, 0, 60, 30]);
    rect.set(at);
    let whole = [(0, 0), (60, 0), (60, 30), (0, 30)];
    const OPAQUE: u64 = 2;
    const CLIPPED: u64 = 4;
    assert_eq!(path(2, OPAQUE, 1, 0), ((1, 0), [&whole[..], &a(1)].concat()));
    assert_eq!(path(1, OPAQUE, 0, 0), ((1, 0), whole.to_vec()));
    assert_eq!(path(2, CLIPPED, 1, 0), ((1, 0), vec![]));
    rect.set(0);
    let extra = |v: i32| c.ask(op::GDI_DC, x::VALUE, &[x::VALUE_CHAR_EXTRA, 1, v as u64]);
    extra(-3);
    assert_eq!(path(1, 0, 2, dx), ((1, 0), [a(1), a(18)].concat()));
    extra(0);
    // Advances no device has end where its coordinates do.
    c.put(dx, &[i32::MAX, i32::MAX]);
    assert_eq!(path(1, 0, 2, dx).1[5], (1 + 2 + text::MAX_PEN, 16));
    c.put(dx, &[20i32, 20]);
    assert_eq!(path(1, 0x10, 1, 0), ((0, 50), vec![]), "ETO_GLYPH_INDEX");
    // Three pixels to a unit across, two down: the glyphs are two thirds as wide in
    // logical units, lpDx's advances as they are (D1418).
    c.scale(3, 2);
    let narrow = |l: i32, r: i32| [(l, 16), (l, 6), (r, 6), (r, 16), (l, 16)];
    assert_eq!(path(1, 0, 2, dx), ((1, 0), [narrow(2, 7), narrow(22, 27)].concat()));
}
