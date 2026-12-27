//! Glyph data for gdi32 (D439): GetGlyphIndicesW's cmap lookup,
//! GetGlyphOutlineW's metrics, bitmaps and outlines, and
//! GetOutlineTextMetricsW's OUTLINETEXTMETRICW, all for a realized
//! [`Font`]. Outlines come from skrifa (the glyf, CFF or CFF2 table), hinted
//! by the font's own instructions unless GGO_UNHINTED asks otherwise (no
//! automatic hinting: Windows' rasterizer runs a font's instructions or none);
//! bitmaps are those outlines filled by zeno, the rasterizer swash uses for
//! text output, with the non-zero rule TrueType outlines are drawn with.
//!
//! Windows' rules followed (Learn, GetGlyphOutlineW, GLYPHMETRICS, MAT2,
//! TTPOLYGONHEADER, TTPOLYCURVE, OUTLINETEXTMETRICW):
//! - GLYPHMETRICS is in device units: the black box is the smallest
//!   rectangle of whole pixels holding the outline (its control points),
//!   its origin the box's top-left with y up from the baseline;
//! - the MAT2 maps (x, y) to (eM11 x + eM21 y, eM12 x + eM22 y);
//! - GGO_BITMAP rows are 1 bpp, GGO_GRAYn_BITMAP rows a byte per pixel with
//!   n² + 1 levels, both DWORD-aligned, from the top;
//! - GGO_NATIVE gives each contour as a TTPOLYGONHEADER and TTPOLYCURVE
//!   records of 16.16 points, closed implicitly back to its start.

use crate::{Engine, Font, Layout};
use cosmic_text::fontdb;
use cosmic_text::skrifa::outline::{DrawSettings, HintingInstance, HintingOptions, OutlinePen};
use cosmic_text::skrifa::raw::TableProvider;
use cosmic_text::skrifa::{self, GlyphId, MetadataProvider, instance::Location, instance::LocationRef, instance::Size};
use nt_types::abi::{self, Fixed, OutlineTextMetricW, Panose, Plain, PointFx, TtPolyCurveHead, TtPolygonHeader};
use zeno::{Command, Mask, Point};

/// GGO_GLYPH_INDEX: uChar is a glyph index.
pub const GGO_GLYPH_INDEX: u32 = 0x80;
/// GGO_UNHINTED: the outline as designed, scaled.
pub const GGO_UNHINTED: u32 = 0x100;
/// TT_POLYGON_TYPE: TTPOLYGONHEADER's only type.
const TT_POLYGON_TYPE: u32 = 24;
const TT_PRIM_LINE: u16 = 1;
const TT_PRIM_QSPLINE: u16 = 2;
const TT_PRIM_CSPLINE: u16 = 3;
/// The slant of a simulated italic, as cosmic-text draws one for text
/// output (D385): 14 degrees.
const FAKE_ITALIC_DEGREES: f64 = 14.0;

/// What GetGlyphOutlineW returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphFormat {
    /// GGO_METRICS: GLYPHMETRICS only.
    Metrics,
    /// GGO_BITMAP: 1 bpp.
    Bitmap,
    /// GGO_GRAY2_BITMAP, GGO_GRAY4_BITMAP, GGO_GRAY8_BITMAP: the highest
    /// level (4, 16 or 64).
    Gray(u8),
    /// GGO_NATIVE: the outline's own curves.
    Native,
    /// GGO_BEZIER: lines and cubic Béziers.
    Bezier,
}

/// A GetGlyphOutlineW request read from its uFormat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphRequest {
    pub format: GlyphFormat,
    pub by_index: bool,
    pub unhinted: bool,
}

impl GlyphRequest {
    /// uFormat's request; `None` for a format GetGlyphOutlineW refuses
    /// (GDI_ERROR): any bit beyond the seven formats and the two flags.
    pub fn from_ggo(f: u32) -> Option<GlyphRequest> {
        let format = match f & !(GGO_GLYPH_INDEX | GGO_UNHINTED) {
            0 => GlyphFormat::Metrics,
            1 => GlyphFormat::Bitmap,
            2 => GlyphFormat::Native,
            3 => GlyphFormat::Bezier,
            4 => GlyphFormat::Gray(4),
            5 => GlyphFormat::Gray(16),
            6 => GlyphFormat::Gray(64),
            _ => return None,
        };
        Some(GlyphRequest { format, by_index: f & GGO_GLYPH_INDEX != 0, unhinted: f & GGO_UNHINTED != 0 })
    }
}

/// MAT2: eM11, eM12, eM21, eM22.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat2 {
    pub m11: f64,
    pub m12: f64,
    pub m21: f64,
    pub m22: f64,
}

impl Mat2 {
    pub const IDENTITY: Mat2 = Mat2 { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0 };

    /// From MAT2's four FIXED values as 16.16 integers.
    pub fn from_fixed(v: [i32; 4]) -> Mat2 {
        let f = |x: i32| f64::from(x) / 65536.0;
        Mat2 { m11: f(v[0]), m12: f(v[1]), m21: f(v[2]), m22: f(v[3]) }
    }

    fn apply(&self, (x, y): P) -> P {
        (self.m11 * x + self.m21 * y, self.m12 * x + self.m22 * y)
    }
}

/// GLYPHMETRICS's values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlyphMetrics {
    pub black_box: (u32, u32),
    pub origin: (i32, i32),
    pub cell_inc: (i16, i16),
}

impl GlyphMetrics {
    /// GLYPHMETRICS's 20 bytes.
    pub fn to_bytes(&self) -> [u8; 20] {
        let g = abi::GlyphMetrics {
            black_box_x: self.black_box.0,
            black_box_y: self.black_box.1,
            glyph_origin: abi::Point { x: self.origin.0, y: self.origin.1 },
            cell_inc_x: self.cell_inc.0,
            cell_inc_y: self.cell_inc.1,
        };
        let mut b = [0u8; 20];
        g.write_to(&mut b);
        b
    }
}

/// A glyph as GetGlyphOutlineW returns it: its metrics and the buffer of
/// the format asked for (empty for GGO_METRICS and for a glyph with no
/// outline, such as the space).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glyph {
    pub metrics: GlyphMetrics,
    pub data: Vec<u8>,
}

type P = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seg<T> {
    Line(T),
    Quad(T, T),
    Cubic(T, T, T),
}

impl<T: Copy> Seg<T> {
    fn end(&self) -> T {
        match *self {
            Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => p,
        }
    }

    fn map<U>(&self, f: impl Fn(T) -> U) -> Seg<U> {
        match *self {
            Seg::Line(p) => Seg::Line(f(p)),
            Seg::Quad(c, p) => Seg::Quad(f(c), f(p)),
            Seg::Cubic(a, b, p) => Seg::Cubic(f(a), f(b), f(p)),
        }
    }

    fn points(&self) -> impl Iterator<Item = T> {
        let v: [Option<T>; 3] = match *self {
            Seg::Line(p) => [Some(p), None, None],
            Seg::Quad(c, p) => [Some(c), Some(p), None],
            Seg::Cubic(a, b, p) => [Some(a), Some(b), Some(p)],
        };
        v.into_iter().flatten()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Contour<T> {
    start: T,
    segs: Vec<Seg<T>>,
}

/// skrifa's path, contour by contour, each closed implicitly: a last line
/// back to the start is dropped, as GGO_NATIVE leaves it out.
#[derive(Default)]
struct Pen {
    contours: Vec<Contour<P>>,
}

impl Pen {
    fn push(&mut self, s: Seg<P>) {
        if let Some(c) = self.contours.last_mut() {
            c.segs.push(s);
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(Contour { start: (f64::from(x), f64::from(y)), segs: Vec::new() });
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(Seg::Line((f64::from(x), f64::from(y))));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.push(Seg::Quad((f64::from(cx), f64::from(cy)), (f64::from(x), f64::from(y))));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let f = |a: f32, b: f32| (f64::from(a), f64::from(b));
        self.push(Seg::Cubic(f(ax, ay), f(bx, by), f(x, y)));
    }
    fn close(&mut self) {
        if let Some(c) = self.contours.last_mut()
            && let Some(Seg::Line(p)) = c.segs.last()
            && *p == c.start
        {
            c.segs.pop();
        }
    }
}

/// A 16.16 point.
type F = (i32, i32);

fn fixed(v: f64) -> i32 {
    (v * 65536.0).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

fn floor16(v: i32) -> i32 {
    v.div_euclid(65536)
}

/// The nearest integer, halves upwards.
fn round16(v: i32) -> i32 {
    (i64::from(v) + 32768).div_euclid(65536) as i32
}

/// The nearest integer, halves downwards.
fn round16_down(v: i32) -> i32 {
    (i64::from(v) + 32767).div_euclid(65536) as i32
}

fn ceil16(v: i32) -> i32 {
    (i64::from(v) + 65535).div_euclid(65536) as i32
}

/// The glyph of `code` in the face, or its default glyph: the glyph of
/// tmDefaultChar, else glyph 0.
fn glyph_of(f: &skrifa::FontRef, code: u32, default_char: u16) -> GlyphId {
    let map = f.charmap();
    map.map(code).or_else(|| map.map(u32::from(default_char))).unwrap_or(GlyphId::new(0))
}

pub(crate) fn num_glyphs(f: &skrifa::FontRef) -> u32 {
    f.maxp().map_or(0, |m| u32::from(m.num_glyphs()))
}

/// The glyph `g` of a face of `n`, or glyph 0 past its last.
pub(crate) fn existing(g: u16, n: u32) -> GlyphId {
    GlyphId::new(if u32::from(g) < n { g.into() } else { 0 })
}

/// Whether the face has scalable outlines (glyf, CFF or CFF2): GDI's
/// outline functions fail for a bitmap-only face.
fn has_outlines(f: &skrifa::FontRef) -> bool {
    f.outline_glyphs().format().is_some()
}

/// Where a variable face has the weight `weight`, as text output draws it; a
/// face without that axis has one place only.
pub(crate) fn location(f: &skrifa::FontRef, weight: u16) -> Location {
    f.axes().location([("wght", f32::from(weight))])
}

/// The face's own instructions at `ppem`, if it has any.
fn hinting(f: &skrifa::FontRef, ppem: f32, at: LocationRef) -> Option<HintingInstance> {
    let options = HintingOptions { engine: skrifa::outline::Engine::Interpreter, ..HintingOptions::default() };
    HintingInstance::new(&f.outline_glyphs(), Size::new(ppem), at, options).ok()
}

/// Glyph `gid`'s contours at `ppem`, by the instructions `hinting` when
/// there are any, and its advance in pixels.
fn draw(
    f: &skrifa::FontRef,
    gid: GlyphId,
    ppem: f32,
    at: LocationRef,
    hinting: Option<&HintingInstance>,
) -> Option<(Vec<Contour<P>>, f64)> {
    let outlines = f.outline_glyphs();
    let size = Size::new(ppem);
    let mut adv = f64::from(f.glyph_metrics(size, at).advance_width(gid).unwrap_or(0.0));
    let mut pen = Pen::default();
    let Some(glyph) = outlines.get(gid) else {
        // A glyph with no outline (the space): its advance only.
        return Some((Vec::new(), adv));
    };
    let drawn = match hinting {
        Some(h) if h.is_enabled() => glyph.draw(DrawSettings::hinted(h, false), &mut pen),
        _ => glyph.draw(DrawSettings::unhinted(size, at), &mut pen),
    };
    let m = drawn.ok()?;
    if let Some(a) = m.advance_width {
        adv = f64::from(a);
    }
    pen.contours.retain(|c| !c.segs.is_empty());
    Some((pen.contours, adv))
}

/// How far an outline leans for each unit up: a simulated italic, as text
/// output draws one, when the face has none.
fn slant(f: &Font, italic_face: bool) -> f64 {
    if f.italic && !italic_face { FAKE_ITALIC_DEGREES.to_radians().tan() } else { 0.0 }
}

/// The contours leaning by `slant`, then through `m`, in 16.16 pixels.
fn transformed(contours: &[Contour<P>], slant: f64, m: &Mat2) -> Vec<Contour<F>> {
    let to_device = |(x, y): P| {
        let (x, y) = m.apply((x + y * slant, y));
        (fixed(x), fixed(y))
    };
    contours
        .iter()
        .map(|c| Contour { start: to_device(c.start), segs: c.segs.iter().map(|s| s.map(to_device)).collect() })
        .collect()
}

/// The box around the contours' points: left, bottom, right, top. `None`
/// without contours.
fn point_box(contours: &[Contour<F>]) -> Option<(i32, i32, i32, i32)> {
    let points = contours.iter().flat_map(|c| std::iter::once(c.start).chain(c.segs.iter().flat_map(|s| s.points())));
    points.fold(None, |b, (x, y)| {
        Some(b.map_or((x, y, x, y), |(l, bt, r, t): (i32, i32, i32, i32)| (l.min(x), bt.min(y), r.max(x), t.max(y))))
    })
}

/// The whole pixels that hold the contours: left, bottom, right, top.
/// `None` without contours.
fn pixel_box(contours: &[Contour<F>]) -> Option<(i32, i32, i32, i32)> {
    let (l, b, r, t) = point_box(contours)?;
    Some((floor16(l), floor16(b), ceil16(r), ceil16(t)))
}

/// A line or a cubic Bézier curve to its last point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Line(P),
    Bezier(P, P, P),
}

/// A closed figure, in pixels from the top left of the text's first cell, y
/// down.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub start: P,
    pub curves: Vec<Curve>,
}

impl Figure {
    /// The figure `by` times as wide about the origin, then moved.
    pub fn placed(&self, by: f64, dx: f64, dy: f64) -> Figure {
        let to = |(x, y): P| (x * by + dx, y + dy);
        let curve = |c: &Curve| match *c {
            Curve::Line(p) => Curve::Line(to(p)),
            Curve::Bezier(a, b, p) => Curve::Bezier(to(a), to(b), to(p)),
        };
        Figure { start: to(self.start), curves: self.curves.iter().map(curve).collect() }
    }

    pub fn rect(l: i32, t: i32, r: i32, b: i32) -> Figure {
        let p = |x: i32, y: i32| (f64::from(x), f64::from(y));
        Figure { start: p(l, t), curves: vec![Curve::Line(p(r, t)), Curve::Line(p(r, b)), Curve::Line(p(l, b))] }
    }
}

/// Text as outlines: its glyphs' figures, then the underline and the
/// strikeout as rectangles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub glyphs: Vec<Figure>,
    pub lines: Vec<Figure>,
}

impl Engine {
    /// The face of `f` with `g` over its data; also whether the face is
    /// italic itself (else an italic is simulated).
    pub(crate) fn with_face<R>(&mut self, f: &Font, g: impl FnOnce(&skrifa::FontRef, bool) -> Option<R>) -> Option<R> {
        let db = self.system().db();
        let italic_face = db.face(f.id)?.style != fontdb::Style::Normal;
        db.with_face_data(f.id, |data, index| g(&skrifa::FontRef::from_index(data, index).ok()?, italic_face))?
    }

    /// GetGlyphIndicesW: each UTF-16 unit's glyph in `f`'s face; a unit the
    /// face lacks gets 0xFFFF when `mark` (GGI_MARK_NONEXISTING_GLYPHS),
    /// else the default glyph. `None` without the face.
    pub fn glyph_indices(&mut self, f: &Font, text: &[u16], mark: bool) -> Option<Vec<u16>> {
        let default_char = f.metrics.default_char;
        self.with_face(f, |face, _| {
            let map = face.charmap();
            let default = glyph_of(face, u32::from(default_char), default_char).to_u32() as u16;
            Some(
                text.iter()
                    .map(|&u| map.map(u).map_or(if mark { 0xFFFF } else { default }, |g| g.to_u32() as u16))
                    .collect(),
            )
        })
    }

    /// GetGlyphOutlineW for `code` (a character, or a glyph index with
    /// GGO_GLYPH_INDEX) in `f` under `m`. `None` is GDI_ERROR: a glyph index
    /// past the face's glyphs, or a face without outlines.
    pub fn glyph(&mut self, f: &Font, code: u32, req: GlyphRequest, m: Mat2) -> Option<Glyph> {
        let (ppem, default_char, weight) = (f.size, f.metrics.default_char, f.weight);
        let (contours, adv, italic_face) = self.with_face(f, |face, italic_face| {
            if !has_outlines(face) {
                return None;
            }
            let gid = if req.by_index {
                (code < num_glyphs(face)).then(|| GlyphId::new(code))?
            } else {
                glyph_of(face, code, default_char)
            };
            let at = location(face, weight);
            let hints = if req.unhinted { None } else { hinting(face, ppem, (&at).into()) };
            let (c, a) = draw(face, gid, ppem, (&at).into(), hints.as_ref())?;
            Some((c, a, italic_face))
        })?;
        // A simulated italic slants the outline as text output does; then
        // the MAT2.
        let contours = transformed(&contours, slant(f, italic_face), &m);
        let (ax, ay) = m.apply((adv.round(), 0.0));
        let cell_inc = (ax.round() as i16, (-ay.round()) as i16);
        let Some((left, bottom, right, top)) = pixel_box(&contours) else {
            // No outline: a 1x1 black box at the origin and no bits (what
            // Wine 11.22 answers for the space).
            let metrics = GlyphMetrics { black_box: (1, 1), origin: (0, 0), cell_inc };
            return Some(Glyph { metrics, data: Vec::new() });
        };

        let (w, h) = ((right - left).max(1), (top - bottom).max(1));
        let metrics = GlyphMetrics { black_box: (w as u32, h as u32), origin: (left, top), cell_inc };
        let data = match req.format {
            GlyphFormat::Metrics => Vec::new(),
            GlyphFormat::Bitmap | GlyphFormat::Gray(_) => bitmap(&contours, req.format, left, top, w as u32, h as u32),
            GlyphFormat::Native => records(&contours, false),
            GlyphFormat::Bezier => records(&contours, true),
        };
        Some(Glyph { metrics, data })
    }

    /// The left edge and the width of each glyph's black box in `f`, as
    /// GetCharABCWidths' A and B: its edges rounded to the nearest pixel
    /// (native run 51923981536, D1404), where GetGlyphOutline's box holds the
    /// whole glyph; a glyph without an outline has a box of one pixel, and one
    /// past the last is glyph 0. `None` for a face without outlines, whose
    /// glyphs have no such box here.
    pub fn black_boxes(&mut self, f: &Font, glyphs: &[u16]) -> Option<Vec<(i32, i32)>> {
        self.with_face(f, |face, italic_face| {
            if !has_outlines(face) {
                return None;
            }
            let at = location(face, f.weight);
            let (hints, slant) = (hinting(face, f.size, (&at).into()), slant(f, italic_face));
            let n = num_glyphs(face);
            let black_box = |&g: &u16| {
                let gid = existing(g, n);
                let c = draw(face, gid, f.size, (&at).into(), hints.as_ref()).map_or_else(Vec::new, |d| d.0);
                let c = transformed(&c, slant, &Mat2::IDENTITY);
                point_box(&c).map_or((0, 1), |(l, _, r, _)| {
                    let l = round16_down(l);
                    (l, (round16(r) - l).max(1))
                })
            };
            Some(glyphs.iter().map(black_box).collect())
        })
    }

    /// `text` as outlines, where [`Engine::render`] draws it, and its layout.
    /// A glyph that is only a picture has no figures.
    pub fn outline(&mut self, f: &Font, text: &[u16]) -> (Layout, Outline) {
        self.system();
        let (buffer, pens, layout) = self.shape(f, text);
        let glyphs: Vec<_> = buffer.layout_runs().flat_map(|r| r.glyphs.to_vec()).collect();
        let base = f64::from(f.metrics.ascent);
        let mut out = Outline::default();
        for (i, g) in glyphs.iter().enumerate() {
            // The face may be another one that has the character.
            let face = Font { id: g.font_id, ..f.clone() };
            let figures: Option<Vec<Figure>> = self.with_face(&face, |r, italic_face| {
                let at = location(r, f.weight);
                let hints = hinting(r, f.size, (&at).into());
                let (c, _) = draw(r, GlyphId::new(u32::from(g.glyph_id)), f.size, (&at).into(), hints.as_ref())?;
                let slant = slant(f, italic_face);
                let (x0, y0) = (f64::from(pens[i]) + f64::from(f.size * g.x_offset), f64::from(f.size * g.y_offset));
                let to = |(x, y): P| (x0 + x + y * slant, base - y0 - y);
                Some(c.iter().map(|c| figure(c, to)).collect())
            });
            out.glyphs.extend(figures.unwrap_or_default());
        }
        let base = f.metrics.ascent;
        let tops = [f.underline.map(|(p, h)| (base + p, h)), f.strikeout.map(|(p, h)| (base - p, h))];
        out.lines = tops.into_iter().flatten().map(|(y, h)| Figure::rect(0, y, layout.width, y + h)).collect();
        (layout, out)
    }
}

/// A contour through `to`, its quadratic curves as the cubic ones they are.
/// A last line goes back to where it starts (native run 51923981536, D1404).
fn figure(c: &Contour<P>, to: impl Fn(P) -> P) -> Figure {
    let mut cur = to(c.start);
    let mut out = Figure { start: cur, curves: Vec::with_capacity(c.segs.len()) };
    for s in &c.segs {
        let s = s.map(&to);
        out.curves.push(match s {
            Seg::Line(p) => Curve::Line(p),
            Seg::Quad(q, p) => {
                let third = |a: P| (a.0 + (q.0 - a.0) * 2.0 / 3.0, a.1 + (q.1 - a.1) * 2.0 / 3.0);
                Curve::Bezier(third(cur), third(p), p)
            }
            Seg::Cubic(a, b, p) => Curve::Bezier(a, b, p),
        });
        cur = s.end();
    }
    if cur != out.start {
        out.curves.push(Curve::Line(out.start));
    }
    out
}

/// The contours filled into a `w` x `h` coverage mask whose top-left is
/// (`left`, `top`) in pixels, y up; then as GGO_BITMAP (a pixel at least
/// half covered is set) or GGO_GRAYn_BITMAP (coverage scaled to the levels,
/// rounded), DWORD-aligned rows from the top.
fn bitmap(contours: &[Contour<F>], format: GlyphFormat, left: i32, top: i32, w: u32, h: u32) -> Vec<u8> {
    let pt = |(x, y): F| {
        Point::new((f64::from(x) / 65536.0 - f64::from(left)) as f32, (f64::from(top) - f64::from(y) / 65536.0) as f32)
    };
    let mut path = Vec::new();
    for c in contours {
        path.push(Command::MoveTo(pt(c.start)));
        for s in &c.segs {
            path.push(match *s {
                Seg::Line(p) => Command::LineTo(pt(p)),
                Seg::Quad(a, p) => Command::QuadTo(pt(a), pt(p)),
                Seg::Cubic(a, b, p) => Command::CurveTo(pt(a), pt(b), pt(p)),
            });
        }
        path.push(Command::Close);
    }
    let (alpha, _) = Mask::new(&path[..]).size(w, h).render();
    let (w, h) = (w as usize, h as usize);
    match format {
        GlyphFormat::Gray(levels) => {
            let pitch = (w + 3) & !3;
            let mut out = vec![0u8; pitch * h];
            for y in 0..h {
                for x in 0..w {
                    let a = u32::from(alpha[y * w + x]);
                    out[y * pitch + x] = ((a * u32::from(levels) + 127) / 255) as u8;
                }
            }
            out
        }
        _ => {
            let pitch = w.div_ceil(32) * 4;
            let mut out = vec![0u8; pitch * h];
            for y in 0..h {
                for x in 0..w {
                    if alpha[y * w + x] >= 128 {
                        out[y * pitch + x / 8] |= 0x80 >> (x % 8);
                    }
                }
            }
            out
        }
    }
}

/// A cubic from `p0` through the quadratic control `c` to `p1`, exactly
/// (each control two thirds of the way to `c`).
fn elevate(p0: F, c: F, p1: F) -> (F, F) {
    let third = |a: i32, b: i32| a + ((f64::from(b) - f64::from(a)) * 2.0 / 3.0).round() as i32;
    ((third(p0.0, c.0), third(p0.1, c.1)), (third(p1.0, c.0), third(p1.1, c.1)))
}

/// Whether `p` is the midpoint of `a` and `b`, within the 16.16 rounding of
/// each.
fn implied(a: F, p: F, b: F) -> bool {
    (2 * i64::from(p.0) - i64::from(a.0) - i64::from(b.0)).abs() <= 2
        && (2 * i64::from(p.1) - i64::from(a.1) - i64::from(b.1)).abs() <= 2
}

/// The TTPOLYGONHEADER and TTPOLYCURVE records of the contours: GGO_NATIVE
/// keeps lines, quadratic splines (consecutive quadratics through implied
/// on-curve midpoints in one TT_PRIM_QSPLINE) and cubics; GGO_BEZIER
/// (`bezier`) turns each quadratic into its exact cubic.
fn records(contours: &[Contour<F>], bezier: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for c in contours {
        // The segments as GGO_BEZIER wants them: quadratics raised.
        let mut segs = Vec::with_capacity(c.segs.len());
        let mut cur = c.start;
        for s in &c.segs {
            segs.push(match *s {
                Seg::Quad(q, p) if bezier => {
                    let (a, b) = elevate(cur, q, p);
                    Seg::Cubic(a, b, p)
                }
                other => other,
            });
            cur = s.end();
        }
        let at = out.len();
        let pfx = |(x, y): F| PointFx { x: Fixed::from_bits(x), y: Fixed::from_bits(y) };
        let put = |out: &mut Vec<u8>, v: &dyn Fn(&mut [u8]), size: usize| {
            let n = out.len();
            out.resize(n + size, 0);
            v(&mut out[n..]);
        };
        // The header's `cb` is written once the contour's curves are.
        let mut header = TtPolygonHeader { cb: 0, dw_type: TT_POLYGON_TYPE, pfx_start: pfx(c.start) };
        put(&mut out, &|b| header.write_to(b), TtPolygonHeader::SIZE);
        let mut i = 0;
        while i < segs.len() {
            let mut pts: Vec<F> = Vec::new();
            let kind = match segs[i] {
                Seg::Line(_) => {
                    while let Some(Seg::Line(p)) = segs.get(i) {
                        pts.push(*p);
                        i += 1;
                    }
                    TT_PRIM_LINE
                }
                Seg::Cubic(..) => {
                    while let Some(Seg::Cubic(a, b, p)) = segs.get(i) {
                        pts.extend([*a, *b, *p]);
                        i += 1;
                    }
                    TT_PRIM_CSPLINE
                }
                Seg::Quad(..) => {
                    while let Some(Seg::Quad(q, p)) = segs.get(i) {
                        pts.push(*q);
                        i += 1;
                        match segs.get(i) {
                            Some(Seg::Quad(next, _)) if implied(*q, *p, *next) => {}
                            _ => {
                                pts.push(*p);
                                break;
                            }
                        }
                    }
                    TT_PRIM_QSPLINE
                }
            };
            let head = TtPolyCurveHead { w_type: kind, cpfx: pts.len() as u16 };
            put(&mut out, &|b| head.write_to(b), TtPolyCurveHead::SIZE);
            for p in pts {
                put(&mut out, &|b| pfx(p).write_to(b), PointFx::SIZE);
            }
        }
        header.cb = (out.len() - at) as u32;
        header.write_to(&mut out[at..]);
    }
    out
}

/// OUTLINETEXTMETRICW's size on x64 without its strings.
pub const OTM_SIZE: usize = core::mem::size_of::<OutlineTextMetricW>();

impl Engine {
    /// GetOutlineTextMetricsW's buffer for `f`: OUTLINETEXTMETRICW (its
    /// TEXTMETRICW `f`'s metrics), then the family (name ID 1), style (2),
    /// face (4, the full name) and full (3, the unique identifier) names,
    /// each NUL-terminated UTF-16, their offsets in the four name members
    /// (the order and placement Wine 11.22 answers). `None` for a face
    /// without outlines.
    pub fn outline_metrics(&mut self, f: &Font) -> Option<Vec<u8>> {
        let (s, m, family) = (f.size, f.metrics, f.family.clone());
        self.with_face(f, |face, _| {
            if !has_outlines(face) {
                return None;
            }
            let head = face.head().ok()?;
            let hhea = face.hhea().ok()?;
            let os2 = face.os2().ok();
            let post = face.post().ok();
            let scale = f64::from(s) / f64::from(head.units_per_em().max(1));
            let px = |v: i32| (f64::from(v) * scale).round() as i32;
            let o = |g: fn(&skrifa::raw::tables::os2::Os2) -> i16| os2.as_ref().map_or(0, |t| i32::from(g(t)));
            let name =
                |id: skrifa::string::StringId| face.localized_strings(id).english_or_first().map(|s| s.to_string());
            let family_name = name(skrifa::string::StringId::FAMILY_NAME).unwrap_or(family);
            let style = name(skrifa::string::StringId::SUBFAMILY_NAME).unwrap_or_default();
            let face_name = name(skrifa::string::StringId::FULL_NAME).unwrap_or_else(|| family_name.clone());
            let full = name(skrifa::string::StringId::UNIQUE_ID).unwrap_or_else(|| face_name.clone());

            // fsSelection with the italic and bold bits of the font as
            // realized, simulated or not (Wine 11.22's answer).
            let mut sel = os2.as_ref().map_or(0, |t| u32::from(t.fs_selection().bits()));
            if m.italic {
                sel |= 1;
            }
            if m.weight >= 700 {
                sel |= 0x20;
            }
            let mut panose = Panose::default();
            if let Some(t) = &os2 {
                let p = t.panose_10();
                let n = p.len().min(10);
                panose.bytes[..n].copy_from_slice(&p[..n]);
            }
            let angle = post.as_ref().map_or(0.0, |p| p.italic_angle().to_f64());
            let (under_pos, under_size) = post.as_ref().map_or((0, 0), |p| {
                (i32::from(p.underline_position().to_i16()), i32::from(p.underline_thickness().to_i16()))
            });
            let point = |x: i32, y: i32| abi::Point { x: px(x), y: px(y) };
            let mut otm = OutlineTextMetricW {
                text_metrics: m.to_text_metric_w(),
                panose_number: panose,
                fs_selection: sel,
                fs_type: os2.as_ref().map_or(0, |t| i32::from(t.fs_type())) as u32,
                char_slope_rise: i32::from(hhea.caret_slope_rise()),
                char_slope_run: i32::from(hhea.caret_slope_run()),
                italic_angle: (angle * 10.0).round() as i32,
                em_square: u32::from(head.units_per_em()),
                ascent: px(o(|t| t.s_typo_ascender())),
                descent: px(o(|t| t.s_typo_descender())),
                line_gap: px(o(|t| t.s_typo_line_gap())) as u32,
                cap_em_height: px(os2.as_ref().and_then(|t| t.s_cap_height()).map_or(0, i32::from)) as u32,
                x_height: px(os2.as_ref().and_then(|t| t.sx_height()).map_or(0, i32::from)) as u32,
                font_box: abi::Rect {
                    left: px(i32::from(head.x_min())),
                    top: px(i32::from(head.y_max())),
                    right: px(i32::from(head.x_max())),
                    bottom: px(i32::from(head.y_min())),
                },
                mac_ascent: px(i32::from(hhea.ascender().to_i16())),
                mac_descent: px(i32::from(hhea.descender().to_i16())),
                mac_line_gap: px(i32::from(hhea.line_gap().to_i16())) as u32,
                minimum_ppem: u32::from(head.lowest_rec_ppem()),
                subscript_size: point(o(|t| t.y_subscript_x_size()), o(|t| t.y_subscript_y_size())),
                subscript_offset: point(o(|t| t.y_subscript_x_offset()), o(|t| t.y_subscript_y_offset())),
                superscript_size: point(o(|t| t.y_superscript_x_size()), o(|t| t.y_superscript_y_size())),
                superscript_offset: point(o(|t| t.y_superscript_x_offset()), o(|t| t.y_superscript_y_offset())),
                strikeout_size: px(o(|t| t.y_strikeout_size())) as u32,
                strikeout_position: px(o(|t| t.y_strikeout_position())),
                underscore_size: px(under_size),
                underscore_position: px(under_pos),
                ..OutlineTextMetricW::default()
            };
            // The names after the structure, in this order, each member
            // the offset of its string.
            let mut names = Vec::new();
            for (slot, text) in [
                (&mut otm.family_name, &family_name),
                (&mut otm.style_name, &style),
                (&mut otm.face_name, &face_name),
                (&mut otm.full_name, &full),
            ] {
                *slot = (OTM_SIZE + names.len()) as u64;
                for u in text.encode_utf16().chain([0]) {
                    names.extend_from_slice(&u.to_le_bytes());
                }
            }
            otm.size = (OTM_SIZE + names.len()) as u32;
            let mut b = vec![0u8; OTM_SIZE];
            otm.write_to(&mut b);
            b.extend_from_slice(&names);
            Some(b)
        })
    }
}

#[cfg(test)]
mod tests;
