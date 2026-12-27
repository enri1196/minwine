//! An enhanced metafile played on a Windows metafile's DC (P11, D1312;
//! GetWinMetaFileBits, and PlayEnhMetaFile with such a DC). A WMF has no world
//! transform, no curves, no paths and no blending: coordinates go through the
//! world transform here, curves and paths become polygons, and what else has
//! no record is drawn on white and recorded as a bitmap. Objects are made
//! when something is drawn with them, scaled as it is, and stay to the end.

use crate::imports::{self as k, ProcessHeap};
use crate::picture::{Bytes, Canvas, List, Picture, SRCCOPY, append, list, owned, push, round, transform, zeroed};
use crate::ptr;
use crate::record::{
    CLOCKWISE, GM_ADVANCED, OBJ_BRUSH, OBJ_FONT, OBJ_PEN, R2, Recorder, describe, dword, host, host_ok, i, object, pt,
    region_data,
};
use crate::{raw, s};
use metafile::emf::{ETO_CLIPPED, ETO_OPAQUE, ETO_PDY};
use metafile::op::{Arc, Ints, Object, Op, P, Point, Points, Poly, R, State, Text};
use metafile::{Fields, Writer, wmf_record};
use nt_types::narrow;
use nt_types::window::{self as op, gdi_dc as d, gdi_ext as x, gdi_text as t};

/// The indices of the pen, the brush and the font the records have selected.
type Selected = [Option<u32>; 3];

/// What the conversion remembers.
#[derive(Debug)]
pub struct Converted {
    /// The objects' indices and the records that made them.
    made: List<(u32, Bytes)>,
    selected: Selected,
    saved: List<Selected>,
    in_path: bool,
}

impl Converted {
    pub fn new() -> Converted {
        Converted { made: list(), selected: [None; 3], saved: list(), in_path: false }
    }
}

/// What a path is drawn with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Stroke,
    Fill,
    Both,
    /// Filled with the text colour.
    Text,
}

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// The most rectangles a clip is cut out with.
const MAX_CUTS: usize = 1000;
/// The most pixels, and the longest side, of a picture drawn for a record.
const MAX_RENDERED: f64 = (1u32 << 26) as f64;
const MAX_SIDE: f64 = 32767.0;
const NULL_PEN: Object = Object::Pen { style: 5, width: 0, color: 0 };

/// UTF-16 units in the ANSI code page.
pub fn to_ansi(units: &[u8], out: &mut Bytes) -> bool {
    if units.is_empty() {
        return true;
    }
    let Some(mut b) = zeroed(units.len()) else { return false };
    let mut n = 0u32;
    let (to, len) = (b.as_mut_ptr() as u64, units.len() as u32);
    let st = k::RtlUnicodeToMultiByteN(to, len, ptr::addr_of(&mut n), units.as_ptr() as u64, len);
    st == 0 && append(out, &b[..n as usize])
}

/// A LOGFONTW as a WMF's Font object, scaled: its bytes and how many.
pub fn font_a(lf: &[u8], sx: f64, sy: f64) -> Option<([u8; 50], usize)> {
    let f = Fields(lf);
    let mut w = Writer::new(ProcessHeap::new());
    let scaled = |v: i32, by: f64| {
        let n = word(round(f64::from(v) * by));
        // 0 asks for the default size.
        if n == 0 { v.signum() } else { n }
    };
    w.words(&[scaled(f.i32(0)?, sy), scaled(f.i32(4)?, sx), f.i32(8)?, f.i32(12)?, f.i32(16)?]).put(lf.get(20..28)?);
    let face = lf.get(28..92)?;
    let units = face.as_chunks::<2>().0.iter().position(|u| *u == [0, 0]).unwrap_or(32);
    let mut name = list();
    if !to_ansi(&face[..2 * units], &mut name) || w.failed() {
        return None;
    }
    let mut b = [0; 50];
    b[..18].copy_from_slice(w.bytes().get(..18)?);
    let n = name.len().min(31);
    b[18..18 + n].copy_from_slice(&name[..n]);
    Some((b, 18 + n + 1))
}

/// The nearest value a word holds.
fn word(v: i32) -> i32 {
    v.clamp(i16::MIN.into(), i16::MAX.into())
}

fn mapped(m: &[f32; 6], p: P) -> P {
    let m = m.map(f64::from);
    let (px, py) = (f64::from(p.0), f64::from(p.1));
    (word(round(px * m[0] + py * m[2] + m[4])), word(round(px * m[1] + py * m[3] + m[5])))
}

fn upright(m: &[f32; 6]) -> bool {
    m[1] == 0.0 && m[2] == 0.0
}

impl Recorder {
    fn converted(&mut self) -> &mut Converted {
        self.converting.get_or_insert_with(Converted::new)
    }

    fn world(&self) -> [f32; 6] {
        transform(self.hdc, x::WORLD_TO_PAGE).unwrap_or(IDENTITY)
    }

    /// Run `f` without the world transform.
    fn unturned<T>(&self, f: impl FnOnce() -> T) -> T {
        let (mut was, mut none) = (self.world(), IDENTITY);
        host(&[d::WORLD, self.hdc, ptr::addr_of(&mut none)]);
        let v = f();
        host(&[d::WORLD, self.hdc, ptr::addr_of(&mut was)]);
        v
    }

    /// The call when it needs more than its own record; `None` for the
    /// others, whose record [`Recorder::emit_converted`] writes.
    pub fn convert(&mut self, operation: u32, a: &[u64]) -> Option<R2> {
        use x::path as p;
        let in_path = self.converted().in_path;
        let upright = upright(&self.world());
        let how = match (operation, a[0]) {
            (op::GDI_SELECT, _) => return Some(raw(operation, a)),
            (op::GDI_DC, x::PATH) => match a[2] {
                p::STROKE | p::FILL | p::STROKE_AND_FILL => {
                    self.converted().in_path = false;
                    return Some(self.outline(match a[2] {
                        p::STROKE => How::Stroke,
                        p::FILL => How::Fill,
                        _ => How::Both,
                    }));
                }
                what => {
                    let r = raw(operation, a);
                    if r.0 != 0 {
                        match what {
                            p::BEGIN => self.converted().in_path = true,
                            p::END | p::ABORT => self.converted().in_path = false,
                            p::SELECT_CLIP => self.clip(),
                            _ => {}
                        }
                    }
                    return Some(r);
                }
            },
            (op::GDI_DC, d::SELECT_CLIP | d::CLIP_RECT | x::OFFSET_CLIP | x::SET_META) => {
                let r = raw(operation, a);
                if r.0 != 0 {
                    self.clip();
                }
                return Some(r);
            }
            (op::GDI_DC, d::RGN_PAINT) => {
                let r = raw(operation, a);
                if r.0 != 0 {
                    self.region(a, upright);
                }
                return Some(r);
            }
            // The records keep their own mapping, and colours are RGB.
            (op::GDI_DC, d::WORLD | x::MODIFY_WORLD | d::EXTENT | d::SELECT_PALETTE | d::REALIZE)
            | (op::GDI_DC, x::SELECT_COLOR_SPACE | x::COLOR_ADJUST | x::VALUE) => return Some(raw(operation, a)),
            (op::GDI_DC, d::STATE) if matches!(a[2], 3..=7) => return Some(raw(operation, a)),
            (op::GDI_DC, d::POINT) if a[2] != 4 => return Some(raw(operation, a)),
            (op::GDI_DC, d::ALPHA | d::TRANSPARENT | d::GRADIENT | d::MASK_BLT | x::PLG_BLT) => {
                return Some(self.render(operation, a));
            }
            (op::GDI_BLT | op::GDI_STRETCH_DIBITS | op::GDI_SET_DIBITS, _) if !upright => {
                return Some(self.render(operation, a));
            }
            (op::GDI_DC, x::BEZIER | x::POLYLINE_TO | x::POLY_DRAW | x::ARC_TO | x::ANGLE_ARC) => How::Stroke,
            (op::GDI_DC, x::POLY_POLY) if a[5] == 0 => How::Stroke,
            (op::GDI_DC, d::ARC) if a[2] == 0 && !upright => How::Stroke,
            (op::GDI_DC, d::ARC | d::SHAPE) if !upright => How::Both,
            (op::GDI_PATBLT, _) if !upright => return Some(self.render(operation, a)),
            (op::GDI_TEXT, t::OUT) => {
                let m = self.world();
                if upright && m[0] > 0.0 && m[3] > 0.0 {
                    if in_path {
                        return Some(raw(operation, a));
                    }
                    return None;
                }
                How::Text
            }
            (op::GDI_DC, d::POLY | d::LINE_TO | d::ARC | d::SHAPE | x::POLY_POLY) if in_path => {
                return Some(raw(operation, a));
            }
            _ => return None,
        };
        if in_path {
            return Some(raw(operation, a));
        }
        let before = self.position();
        host(&[x::PATH, self.hdc, p::BEGIN]);
        let r = raw(operation, a);
        host(&[x::PATH, self.hdc, p::END]);
        if r.0 == 0 {
            host(&[x::PATH, self.hdc, p::ABORT]);
            return Some(r);
        }
        let drawn = self.outline(how);
        // The polygons do not move the records' position.
        let now = self.position();
        if now != before {
            self.emit_converted(&Op::Point(Point::MoveTo, now));
        }
        Some(if drawn.0 != 0 { r } else { drawn })
    }

    /// The DC's current position.
    fn position(&self) -> P {
        let mut p = [0i32; 2];
        host(&[d::GET_POINT, self.hdc, 4, ptr::addr_of(&mut p)]);
        (p[0], p[1])
    }

    /// Draw the DC's path, whose curves become lines.
    fn outline(&mut self, how: How) -> R2 {
        const CLOSE: u8 = 1;
        const MOVE_TO: u8 = 6;
        let hdc = self.hdc;
        let r = raw(op::GDI_DC, &[x::PATH, hdc, x::path::FLATTEN]);
        if r.0 == 0 {
            return r;
        }
        let n = host_ok(&[x::GET_PATH, hdc, 0, 0, 0]).unwrap_or(0) as usize;
        let (Some(mut points), Some(mut types)) = (zeroed(8 * n), zeroed(n)) else {
            self.w.fail();
            return r;
        };
        if n > 0 {
            let (p, t) = (points.as_mut_ptr() as u64, types.as_mut_ptr() as u64);
            self.unturned(|| host(&[x::GET_PATH, hdc, p, t, n as u64]));
        }
        host(&[x::PATH, hdc, x::path::ABORT]);
        let all = Points::new(&points, false);
        let (mut words, mut counts) = (list::<u8>(), list::<u8>());
        for p in all.iter() {
            let p = (word(p.0), word(p.1));
            let both = [(p.0 as i16).to_le_bytes(), (p.1 as i16).to_le_bytes()];
            if !append(&mut words, both.as_flattened()) {
                self.w.fail();
            }
        }
        self.dress(how);
        let mut start = 0;
        while start < n {
            let end = (start + 1..n).find(|&j| types[j] & !CLOSE == MOVE_TO).unwrap_or(n);
            let figure = &words[4 * start..4 * end];
            if how == How::Stroke {
                let closed = types[end - 1] & CLOSE != 0;
                let mut line = owned(figure).unwrap_or_else(list);
                if closed {
                    append(&mut line, &figure[..4]);
                }
                if line.len() > 4 {
                    wmf_record(&mut self.w, &Op::Poly(Poly::Line, Points::new(&line, true)));
                }
            } else if end - start > 1 && !append(&mut counts, &((end - start) as u16).to_le_bytes()) {
                self.w.fail();
            }
            start = end;
        }
        if how != How::Stroke && !counts.is_empty() {
            // Figures of one point have no polygon.
            let single = |j: usize| types[j] & !CLOSE == MOVE_TO && (j + 1 == n || types[j + 1] & !CLOSE == MOVE_TO);
            let mut kept = list::<u8>();
            for j in (0..n).filter(|&j| !single(j)) {
                append(&mut kept, &words[4 * j..4 * j + 4]);
            }
            if kept.len() / 4 > usize::from(u16::MAX) || counts.len() / 2 > usize::from(u16::MAX) {
                self.w.fail();
            }
            const WINDING: u32 = 2;
            let mode = host_ok(&[d::STATE, hdc, 2, 0, 0]).unwrap_or(1);
            let turn = |w: &mut Writer<_>, m| {
                if how == How::Text && mode != WINDING {
                    wmf_record(w, &Op::State(State::PolyFill, m));
                }
            };
            turn(&mut self.w, WINDING);
            let polygons =
                Op::PolyPoly { closed: true, counts: Ints::new(&counts, true), points: Points::new(&kept, true) };
            wmf_record(&mut self.w, &polygons);
            turn(&mut self.w, mode);
        }
        r
    }

    /// `[RGN_PAINT, hdc, how, region, brush, width, height]`: FillRgn,
    /// FrameRgn, PaintRgn or InvertRgn as the region's rectangles: a WMF's
    /// regions do not scale with it.
    fn region(&mut self, a: &[u64], upright: bool) {
        const AND: u64 = 1;
        const COPY: u64 = 5;
        const DIFF: u64 = 4;
        const PATCOPY: u32 = 0x00F0_0021;
        const DSTINVERT: u32 = 0x0055_0009;
        const R2_NOT: u32 = 6;
        const COPYPEN: u32 = 13;
        let (how, frame) = (a[2], a[2] == 1);
        let new = || raw(op::GDI_RECT_RGN, &[0, 0, 0, 0]).0;
        let made = if frame { [new(), new()] } else { [0; 2] };
        if frame {
            // What is no farther from the outside than the frame is wide.
            let ([inner, moved], (w, h)) = (made, pt(&a[5..]));
            host(&[d::COMBINE, inner, a[3], 0, COPY]);
            for (x, y) in [(w, 0), (w.saturating_neg(), 0), (0, h), (0, h.saturating_neg())] {
                host(&[d::COMBINE, moved, a[3], 0, COPY]);
                host(&[x::OFFSET_RGN, moved, s(x), s(y)]);
                host(&[d::COMBINE, inner, inner, moved, AND]);
            }
            host(&[d::COMBINE, inner, a[3], inner, DIFF]);
        }
        let data = region_data(if frame { made[0] } else { a[3] });
        for h in made.into_iter().filter(|&h| h != 0) {
            crate::DeleteObject(narrow(h));
        }
        let Some(b) = data else { return self.w.fail() };
        if how < 2 {
            self.fill_with(Ok(a[4]));
        }
        if !upright {
            self.wear(0, &NULL_PEN);
        }
        if how == 2 {
            self.dress(How::Fill);
        }
        let m = self.world();
        let mode = host_ok(&[d::STATE, self.hdc, 0, 0, 0]).unwrap_or(COPYPEN);
        let turn = |w: &mut Writer<_>, to| wmf_record(w, &Op::State(State::Rop2, to));
        if !upright {
            turn(&mut self.w, if how == 3 { R2_NOT } else { COPYPEN });
        }
        for c in b.get(32..).unwrap_or(&[]).as_chunks::<16>().0 {
            let r = [0, 4, 8, 12].map(|at| dword(c, at) as i32);
            let p = |x, y| mapped(&m, (x, y));
            if upright {
                let (from, to) = (p(r[0], r[1]), p(r[2], r[3]));
                let rop = if how == 3 { DSTINVERT } else { PATCOPY };
                let area = [0, from.0, from.1, to.0 - from.0, to.1 - from.1].map(s);
                let blt = [area[0], area[1], area[2], area[3], area[4], rop.into()];
                wmf_record(&mut self.w, &Op::Blt(crate::record::pattern_blt(&blt)));
            } else {
                let mut words = list();
                for p in [p(r[0], r[1]), p(r[2], r[1]), p(r[2], r[3]), p(r[0], r[3])] {
                    append(&mut words, &(p.0 as i16).to_le_bytes());
                    append(&mut words, &(p.1 as i16).to_le_bytes());
                }
                wmf_record(&mut self.w, &Op::Poly(Poly::Polygon, Points::new(&words, true)));
            }
        }
        if !upright {
            turn(&mut self.w, mode);
        }
    }

    // ------------------------------------------------------------ objects

    /// Have `o` selected in the records, `which` of the three it is.
    fn wear(&mut self, which: usize, o: &Object) {
        let mut w = Writer::new(ProcessHeap::new());
        if !wmf_record(&mut w, &Op::Create(None, *o)) || w.failed() {
            return self.w.fail();
        }
        let known = self.converted().made.iter().find(|m| m.1[..] == *w.bytes()).map(|m| m.0);
        let n = match known {
            Some(n) => n,
            None => {
                // No handle has this value.
                let Some(n) = self.reserve(u64::MAX - 3) else { return self.w.fail() };
                self.w.copy(w.bytes());
                if !push(&mut self.converted().made, (n, w.into_bytes())) {
                    return self.w.fail();
                }
                n
            }
        };
        if self.converted().selected[which] != Some(n) {
            self.converted().selected[which] = Some(n);
            wmf_record(&mut self.w, &Op::Select(n));
        }
    }

    /// Have the pen and the brush `how` needs selected.
    fn dress(&mut self, how: How) {
        let m = self.world();
        let current = |kind| host(&[d::CURRENT_OBJECT, self.hdc, kind]);
        let color = |which| host_ok(&[d::STATE, self.hdc, which, 0, 0]).unwrap_or(0);
        let (pen, brush, pen_color, brush_color) = (current(OBJ_PEN), current(OBJ_BRUSH), color(6), color(5));
        let stock = |n: u64| raw(op::GDI_STOCK, &[n]).0;
        if matches!(how, How::Stroke | How::Both) {
            // Lines are as wide as the picture is large.
            let area = f64::from(m[0]) * f64::from(m[3]) - f64::from(m[1]) * f64::from(m[2]);
            let by = root(area.abs());
            let wide = |w: i64| word(round(w as f64 * by)).max(i32::from(w > 0));
            let own = pen == stock(19);
            let done = describe(pen, false, |o| {
                self.wear(
                    0,
                    &match *o {
                        Object::Pen { style, .. } if own => Object::Pen { style, width: 0, color: pen_color },
                        Object::Pen { style, width, color } => Object::Pen { style, width: wide(width.into()), color },
                        Object::ExtPen { style, width, color, .. } => {
                            /// PS_GEOMETRIC, PS_STYLE_MASK and PS_USERSTYLE.
                            const GEOMETRIC: u32 = 0x1_0000;
                            const STYLE: u32 = 0xF;
                            const DASH: u32 = 1;
                            // A WMF's pens have the first seven styles.
                            let line = Some(style & STYLE).filter(|&s| s <= 6).unwrap_or(DASH);
                            let width = if style & GEOMETRIC != 0 { wide(width.into()) } else { 0 };
                            Object::Pen { style: line, width, color }
                        }
                        _ => NULL_PEN,
                    },
                );
            });
            if done.is_none() {
                self.w.fail();
            }
        } else {
            self.wear(0, &NULL_PEN);
        }
        match how {
            How::Stroke => {}
            How::Text => {
                let color = raw(op::GDI_TEXT, &[t::STATE, self.hdc, 0, 0, 0]).0 as u32;
                self.wear(1, &Object::Brush { style: 0, color, hatch: 0 });
            }
            _ => self.fill_with(if brush == stock(18) { Err(brush_color) } else { Ok(brush) }),
        }
    }

    /// Have the brush, or one of the colour, selected.
    fn fill_with(&mut self, brush: Result<u64, u32>) {
        let done = match brush {
            Ok(h) => describe(h, false, |o| self.wear(1, o)),
            Err(color) => {
                self.wear(1, &Object::Brush { style: 0, color, hatch: 0 });
                Some(())
            }
        };
        if done.is_none() {
            self.w.fail();
        }
    }

    // ------------------------------------------------------------ records

    /// Write the record of `op` in page coordinates.
    pub fn emit_converted(&mut self, op: &Op) {
        let m = self.world();
        let p = |p: P| mapped(&m, p);
        let advanced = self.mode() == GM_ADVANCED;
        // Both formats' boxes: a WMF's has its far edges outside.
        let boxed = |r: &R| {
            let (a, b) = (mapped(&m, (r[0], r[1])), mapped(&m, (r[2], r[3])));
            let more = i32::from(advanced);
            [a.0.min(b.0), a.1.min(b.1), word(a.0.max(b.0) + more), word(a.1.max(b.1) + more)]
        };
        let sized = |at: P, size: P| {
            let (a, b) = (p(at), p((at.0.saturating_add(size.0), at.1.saturating_add(size.1))));
            (a, (word(b.0 - a.0), word(b.1 - a.1)))
        };
        match op {
            Op::State(
                State::BkColor
                | State::TextColor
                | State::BkMode
                | State::Rop2
                | State::PolyFill
                | State::StretchMode
                | State::TextAlign,
                _,
            ) => {
                wmf_record(&mut self.w, op);
            }
            Op::Save => {
                let now = self.converted().selected;
                if !push(&mut self.converted().saved, now) {
                    self.w.fail();
                }
                wmf_record(&mut self.w, op);
            }
            Op::Restore(n) => {
                for _ in 0..n.unsigned_abs() {
                    if let Some(s) = self.converted().saved.pop() {
                        self.converted().selected = s;
                    }
                }
                wmf_record(&mut self.w, op);
            }
            Op::Point(Point::MoveTo, at) => {
                wmf_record(&mut self.w, &Op::Point(Point::MoveTo, p(*at)));
            }
            Op::LineTo(to) => {
                self.dress(How::Stroke);
                wmf_record(&mut self.w, &Op::LineTo(p(*to)));
            }
            Op::Rectangle(r) => self.shape(&Op::Rectangle(boxed(r))),
            Op::Ellipse(r) => self.shape(&Op::Ellipse(boxed(r))),
            Op::RoundRect(r, c) => {
                let c = (round(f64::from(c.0) * f64::from(m[0].abs())), round(f64::from(c.1) * f64::from(m[3].abs())));
                self.shape(&Op::RoundRect(boxed(r), (word(c.0), word(c.1))));
            }
            Op::Arc(kind @ (Arc::Arc | Arc::Chord | Arc::Pie), r, from, to) => {
                // A WMF's arcs go counterclockwise.
                let (from, to) = if self.way() == CLOCKWISE { (to, from) } else { (from, to) };
                self.shape(&Op::Arc(*kind, boxed(r), p(*from), p(*to)));
            }
            Op::Poly(kind @ (Poly::Line | Poly::Polygon), points) => {
                let Some(b) = self.words(&m, points) else { return };
                self.shape(&Op::Poly(*kind, Points::new(&b, true)));
            }
            Op::PolyPoly { closed: true, counts, points } => {
                let Some(b) = self.words(&m, points) else { return };
                self.shape(&Op::PolyPoly { closed: true, counts: *counts, points: Points::new(&b, true) });
            }
            Op::SetPixel(at, color) => {
                wmf_record(&mut self.w, &Op::SetPixel(p(*at), *color));
            }
            Op::FloodFill { at, color, mode } => {
                self.dress(How::Fill);
                wmf_record(&mut self.w, &Op::FloodFill { at: p(*at), color: *color, mode: *mode });
            }
            Op::Blt(b) => {
                let (at, size) = sized(b.at, b.size);
                self.dress(How::Fill);
                wmf_record(&mut self.w, &Op::Blt(metafile::op::Blt { at, size, ..*b }));
            }
            Op::StretchDib { at, size, from, from_size, rop, dib } => {
                let (at, size) = sized(*at, *size);
                let op = Op::StretchDib { at, size, from: *from, from_size: *from_size, rop: *rop, dib: *dib };
                self.dress(How::Fill);
                wmf_record(&mut self.w, &op);
            }
            Op::SetDibits { at, from, size, start, lines, dib } => {
                let op =
                    Op::SetDibits { at: p(*at), from: *from, size: *size, start: *start, lines: *lines, dib: *dib };
                wmf_record(&mut self.w, &op);
            }
            Op::Text(text) => self.text_converted(&m, text),
            // Comments are the other format's, and the rest is not called.
            _ => {}
        }
    }

    fn shape(&mut self, op: &Op) {
        self.dress(if matches!(op, Op::Arc(Arc::Arc, ..) | Op::Poly(Poly::Line, _)) { How::Stroke } else { How::Both });
        wmf_record(&mut self.w, op);
    }

    /// The points in page coordinates, a word each.
    fn words(&mut self, m: &[f32; 6], points: &Points) -> Option<Bytes> {
        let mut b = list();
        for p in points.iter() {
            let p = mapped(m, p);
            let both = [(p.0 as i16).to_le_bytes(), (p.1 as i16).to_le_bytes()];
            if !append(&mut b, both.as_flattened()) {
                self.w.fail();
                return None;
            }
        }
        if points.len() > usize::from(u16::MAX) {
            self.w.fail();
            return None;
        }
        Some(b)
    }

    /// Text along the axes, in a font scaled as the picture is; each advance
    /// ends where the scaled text's does.
    fn text_converted(&mut self, m: &[f32; 6], t: &Text) {
        let (sx, sy) = (f64::from(m[0]), f64::from(m[3]));
        let font = host(&[d::CURRENT_OBJECT, self.hdc, OBJ_FONT]);
        let Some((b, n)) = object(font).and_then(|b| font_a(&b, sx, sy)) else { return self.w.fail() };
        self.wear(2, &Object::FontA(&b[..n]));
        let rect = if t.options & (ETO_OPAQUE | ETO_CLIPPED) != 0 {
            let (a, b) = (mapped(m, (t.rect[0], t.rect[1])), mapped(m, (t.rect[2], t.rect[3])));
            [a.0, a.1, b.0, b.1]
        } else {
            [0; 4]
        };
        let mut dx = list();
        if let Some(given) = t.dx {
            let pairs = t.options & ETO_PDY != 0;
            let (mut ends, mut last) = ([0i64; 2], [0i32; 2]);
            for (j, v) in given.iter().enumerate() {
                let axis = usize::from(pairs && j % 2 == 1);
                ends[axis] += i64::from(v);
                let end = round(ends[axis] as f64 * if axis == 1 { sy } else { sx });
                append(&mut dx, &(end.wrapping_sub(last[axis])).to_le_bytes());
                last[axis] = end;
            }
        }
        let dx = (!dx.is_empty()).then(|| Ints::new(&dx, false));
        wmf_record(&mut self.w, &Op::Text(Text { at: mapped(m, t.at), rect, dx, ..*t }));
    }

    // ------------------------------------------------------------ clipping and pictures

    /// Records for the clip as it is now: none, then the rectangle around it,
    /// then what is cut out of that. In page coordinates, unlike a region.
    fn clip(&mut self) {
        /// GetRandomRgn's clip and metaregion together, and RGN_DIFF.
        const API: u64 = 3;
        const DIFF: u64 = 4;
        const COPY: u32 = 5;
        wmf_record(&mut self.w, &Op::SelectClip(None, COPY));
        let new = || raw(op::GDI_RECT_RGN, &[0, 0, 0, 0]).0;
        let (clip, rest) = (new(), new());
        if host_ok(&[x::RANDOM_RGN, self.hdc, clip, API]) == Some(1) {
            let mut r: R = [0; 4];
            host(&[d::RGN_BOX, clip, ptr::addr_of(&mut r)]);
            host(&[x::SET_RECT_RGN, rest, s(r[0]), s(r[1]), s(r[2]), s(r[3])]);
            host(&[d::COMBINE, rest, rest, clip, DIFF]);
            let around = self.on_page(r);
            wmf_record(&mut self.w, &Op::IntersectClip(around));
            match region_data(rest) {
                Some(b) if dword(&b, 8) as usize <= MAX_CUTS => {
                    for c in b.get(32..).unwrap_or(&[]).as_chunks::<16>().0 {
                        let r = [0, 4, 8, 12].map(|at| dword(c, at) as i32);
                        let r = self.on_page(r);
                        wmf_record(&mut self.w, &Op::ExcludeClip(r));
                    }
                }
                _ => self.w.fail(),
            }
        }
        for h in [clip, rest] {
            crate::DeleteObject(narrow(h));
        }
    }

    /// A device rectangle in page coordinates.
    fn on_page(&self, mut r: R) -> R {
        let at = ptr::addr_of(&mut r);
        self.unturned(|| host(&[d::DP_TO_LP, self.hdc, at, 2]));
        r.map(word)
    }

    /// A call a WMF has no record for, drawn on white and recorded as a
    /// bitmap. The rest of the picture under it is not to be had.
    fn render(&mut self, operation: u32, a: &[u64]) -> R2 {
        let v;
        // What was covered before is not this call's.
        self.area();
        let (at, size) = match (operation, a[0]) {
            (op::GDI_DC, d::GRADIENT | x::PLG_BLT) => {
                // Their points are looked at when they draw.
                let n = if a[0] == x::PLG_BLT { 3 } else { a[3].min(1 << 20) };
                let each = if a[0] == x::PLG_BLT { 8 } else { 16 };
                if a[2] == 0 || n == 0 {
                    return (0, crate::picture::ERROR_INVALID_PARAMETER);
                }
                let b = ptr::bytes(a[2], n as usize * each);
                let points = b.chunks_exact(each).map(|c| (dword(c, 0) as i32, dword(c, 4) as i32));
                let mut points = {
                    let mut l = list();
                    let _ = points.take_while(|&p| push(&mut l, p)).count();
                    l
                };
                if a[0] == x::PLG_BLT && points.len() == 3 {
                    let far = |f: fn(P) -> i32| f(points[1]).saturating_add(f(points[2])).saturating_sub(f(points[0]));
                    let p = (far(|p| p.0), far(|p| p.1));
                    push(&mut points, p);
                }
                self.cover(&mut points);
                ((0, 0), (0, 0))
            }
            (op::GDI_DC, d::MASK_BLT) => (pt(&a[3..]), (i(a[2]), (a[2] >> 32) as i32)),
            (op::GDI_DC, _) => (pt(&a[2..]), pt(&a[4..])),
            (op::GDI_STRETCH_DIBITS, _) => {
                v = ptr::GuestPtr::<op::StretchDibits>::new(a[0]).read();
                ((i(v.x), i(v.y)), (i(v.width), i(v.height)))
            }
            _ => (pt(&a[1..]), pt(&a[3..])),
        };
        if size != (0, 0) {
            self.cover_area(at, size);
        }
        let Some(mut area) = self.area() else { return (1, 0) };
        if size == (0, 0) {
            // The far edges are not drawn on.
            (area[2], area[3]) = ((area[2] - 1).max(area[0] + 1), (area[3] - 1).max(area[1] + 1));
        }
        // A picture of more pixels than any page has is drawn coarser.
        let sides = [0, 1].map(|n| f64::from(area[n + 2]) - f64::from(area[n]));
        let fine = (root(MAX_RENDERED / (sides[0] * sides[1])).min(1.0)).min(MAX_SIDE / sides[0].max(sides[1]));
        let [w, h] = sides.map(|side| if fine < 1.0 { ((side * fine) as i32).max(1) } else { side as i32 });
        let Some(mut c) = Canvas::new(w, h, false) else { return (0, crate::picture::ERROR_NOT_ENOUGH_MEMORY) };
        c.fill(0xFF);
        let mut m = transform(self.hdc, x::WORLD_TO_DEVICE).unwrap_or(IDENTITY);
        m[4] -= area[0] as f32;
        m[5] -= area[1] as f32;
        if fine < 1.0 {
            for (n, v) in m.iter_mut().enumerate() {
                *v *= (f64::from([w, h][n % 2]) / sides[n % 2]) as f32;
            }
        }
        host(&[d::STATE, c.hdc, 3, 1, GM_ADVANCED.into()]);
        host(&[d::WORLD, c.hdc, ptr::addr_of(&mut m)]);
        for n in 0..3 {
            let v = raw(op::GDI_TEXT, &[t::STATE, self.hdc, n, 0, 0]).0;
            raw(op::GDI_TEXT, &[t::STATE, c.hdc, n, 1, v]);
        }
        let brush = host(&[d::CURRENT_OBJECT, self.hdc, OBJ_BRUSH]);
        let before = crate::SelectObject(narrow(c.hdc), narrow(brush));
        let r = self.redirected(operation, a, c.hdc);
        crate::SelectObject(narrow(c.hdc), narrow(before));
        if r.0 == 0 {
            return r;
        }
        let picture = Picture::of(c);
        let to = self.on_page(area);
        if let Some(dib) = picture.dib() {
            wmf_record(
                &mut self.w,
                &Op::StretchDib {
                    at: (to[0], to[1]),
                    size: (word(to[2] - to[0]), word(to[3] - to[1])),
                    from: (0, 0),
                    from_size: (w, h),
                    rop: SRCCOPY,
                    dib,
                },
            );
        }
        r
    }

    /// The call with `hdc` for its DC.
    fn redirected(&self, operation: u32, a: &[u64], hdc: u64) -> R2 {
        let mut b = [0u64; 12];
        b[..a.len()].copy_from_slice(a);
        if operation == op::GDI_STRETCH_DIBITS {
            let v = op::StretchDibits { hdc, ..ptr::GuestPtr::<op::StretchDibits>::new(a[0]).read() };
            let mut v = v;
            return raw(operation, &[ptr::addr_of(&mut v)]);
        }
        b[usize::from(operation == op::GDI_DC)] = hdc;
        raw(operation, &b[..a.len()])
    }
}

/// The square root, by Newton's method: there is none without `std`.
fn root(v: f64) -> f64 {
    if v <= 0.0 {
        return 0.0;
    }
    let mut r = if v > 1.0 { v } else { 1.0 };
    for _ in 0..1100 {
        let n = 0.5 * (r + v / r);
        if n >= r {
            break;
        }
        r = n;
    }
    r
}
