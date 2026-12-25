//! Operations as records, the inverse of the two `decode`s.

use crate::dib::Dib;
use crate::emf::{ETO_CLIPPED, ETO_OPAQUE, emr};
use crate::op::{Arc, Blt, BltKind, Chars, Image, Object, Op, P, PathOp, Point, Points, Poly, R, Rgn, State, Text};
use crate::wmf::meta;
use crate::{Fields, Writer};
use core::alloc::Allocator;

fn short(v: i32) -> bool {
    i16::try_from(v).is_ok()
}

fn low(w: &mut Writer<impl Allocator>, p: P) {
    w.i32(p.0).i32(p.1);
}

/// Points in 16 bits a coordinate when all fit, and which it was.
fn fits(points: &Points) -> bool {
    points.iter().all(|p| short(p.0) && short(p.1))
}

fn put_points(w: &mut Writer<impl Allocator>, points: &Points, small: bool) {
    for p in points.iter() {
        if small {
            w.words(&[p.0, p.1])
        } else {
            w.i32s(&[p.0, p.1])
        };
    }
}

/// A DIB at the record's end, its four offsets and sizes at `at`.
fn put_dib(w: &mut Writer<impl Allocator>, at: usize, d: &Dib) {
    let place = [(at, d.info), (at + 8, d.bits)];
    for (at, b) in place {
        w.align();
        let off = w.len() as u32;
        w.put(b).patch(at, off);
        w.patch(at + 4, b.len() as u32);
    }
}

fn emf_text(w: &mut Writer<impl Allocator>, bounds: R, t: &Text) {
    let (kind, chars) = match t.chars {
        Chars::Wide(b) => (emr::EXTTEXTOUTW, b),
        Chars::Ansi(b) | Chars::Low(b) => (emr::EXTTEXTOUTA, b),
    };
    w.emf(kind).i32s(&bounds).u32(t.mode).f32(t.scale.0).f32(t.scale.1);
    w.i32s(&[t.at.0, t.at.1]).u32(t.chars.len() as u32).u32(76).u32(t.options).i32s(&t.rect).u32(0).put(chars);
    if let Some(dx) = &t.dx {
        w.align();
        let off = w.len() as u32;
        w.patch(72, off);
        for v in dx.iter() {
            w.i32(v);
        }
    }
}

fn emf_blt(w: &mut Writer<impl Allocator>, bounds: R, b: &Blt) -> bool {
    let kind = match b.kind {
        BltKind::Blt if b.from_size == b.size || b.image.is_none() => emr::BITBLT,
        BltKind::Blt => emr::STRETCHBLT,
        BltKind::Mask => emr::MASKBLT,
        BltKind::Plg(_) => emr::PLGBLT,
        BltKind::Alpha => emr::ALPHABLEND,
        BltKind::Transparent => emr::TRANSPARENTBLT,
    };
    let image = match &b.image {
        Some(Image::Dib(d)) => Some(d),
        Some(Image::Ddb { .. }) => return false,
        None => None,
    };
    w.emf(kind).i32s(&bounds);
    if let BltKind::Plg(p) = b.kind {
        p.into_iter().for_each(|p| low(w, p));
        low(w, b.from);
        low(w, b.from_size);
    } else {
        low(w, b.at);
        low(w, b.size);
        w.u32(b.rop);
        low(w, b.from);
    }
    b.xform.iter().for_each(|&v| {
        w.f32(v);
    });
    w.u32(b.bk).u32(image.map_or(0, |d| d.usage));
    let at = w.len();
    w.i32s(&[0; 4]);
    if matches!(kind, emr::STRETCHBLT | emr::ALPHABLEND | emr::TRANSPARENTBLT) {
        low(w, b.from_size);
    }
    let mask_at = w.len();
    if matches!(kind, emr::MASKBLT | emr::PLGBLT) {
        let (p, usage) = b.mask.as_ref().map_or(((0, 0), 0), |(p, d)| (*p, d.usage));
        low(w, p);
        w.u32(usage).i32s(&[0; 4]);
    }
    if let Some(d) = image {
        put_dib(w, at, d);
    }
    if let Some((_, d)) = &b.mask {
        put_dib(w, mask_at + 12, d);
    }
    true
}

fn emf_object(w: &mut Writer<impl Allocator>, i: u32, o: &Object) -> bool {
    match o {
        Object::Pen { style, width, color } => {
            w.emf(emr::CREATEPEN).u32(i).u32(*style).i32(*width).i32(0).u32(*color);
        }
        Object::ExtPen { style, width, brush, color, hatch, dib, dashes } => {
            w.emf(emr::EXTCREATEPEN).u32(i).i32s(&[0; 4]).u32(*style).u32(*width).u32(*brush).u32(*color).u32(*hatch);
            w.u32(dashes.len() as u32);
            dashes.iter().for_each(|d| {
                w.i32(d);
            });
            if dashes.is_empty() {
                // EXTLOGPEN has one entry at least.
                w.u32(0);
            }
            if let Some(d) = dib {
                put_dib(w, 12, d);
            }
        }
        Object::Brush { style, color, hatch } => {
            w.emf(emr::CREATEBRUSHINDIRECT).u32(i).u32(*style).u32(*color).u32(*hatch);
        }
        Object::Pattern { image: Image::Dib(d), mono } => {
            w.emf(if *mono { emr::CREATEMONOBRUSH } else { emr::CREATEDIBPATTERNBRUSHPT });
            w.u32(i).u32(d.usage).i32s(&[0; 4]);
            put_dib(w, 16, d);
        }
        Object::FontW(b) => {
            w.emf(emr::EXTCREATEFONTINDIRECTW).u32(i).put(b);
        }
        Object::Palette(entries) => {
            w.emf(emr::CREATEPALETTE).u32(i).u16(0x300).u16((entries.len() / 4) as u16).put(entries);
        }
        Object::ColorSpace { wide, data } => {
            w.emf(if *wide { emr::CREATECOLORSPACEW } else { emr::CREATECOLORSPACE }).u32(i).put(data);
            if *wide {
                // dwFlags and cbData: no profile is attached.
                w.u32(0).u32(0);
            }
        }
        Object::Pattern { .. } | Object::FontA(_) | Object::Region(_) => return false,
    }
    true
}

fn data<'a>(r: &Rgn<'a>) -> Option<&'a [u8]> {
    match r {
        Rgn::Data(d) => Some(d),
        Rgn::Index(_) => None,
    }
}

/// Write `op` as an enhanced metafile's record; `bounds` is what it covers in
/// device units, for the records that have it. False, and nothing written,
/// for an operation the format has no record for.
pub fn emf_record(w: &mut Writer<impl Allocator>, op: &Op, bounds: R) -> bool {
    if !emf_body(w, op, bounds) {
        return false;
    }
    w.end_emf();
    true
}

fn emf_body(w: &mut Writer<impl Allocator>, op: &Op, bounds: R) -> bool {
    let plain = |w: &mut Writer<_>, kind: u32, v: &[i32]| {
        w.emf(kind).i32s(v);
    };
    match op {
        Op::Nothing | Op::Unknown | Op::Escape(..) | Op::Justify { .. } | Op::PolyText(_) => return false,
        Op::Comment(b) => {
            w.emf(emr::GDICOMMENT).u32(b.len() as u32).put(b);
        }
        Op::Save => plain(w, emr::SAVEDC, &[]),
        Op::Restore(n) => plain(w, emr::RESTOREDC, &[*n]),
        Op::State(s, v) => {
            let kind = match s {
                State::BkColor => emr::SETBKCOLOR,
                State::TextColor => emr::SETTEXTCOLOR,
                State::BkMode => emr::SETBKMODE,
                State::Rop2 => emr::SETROP2,
                State::PolyFill => emr::SETPOLYFILLMODE,
                State::StretchMode => emr::SETSTRETCHBLTMODE,
                State::TextAlign => emr::SETTEXTALIGN,
                State::MapMode => emr::SETMAPMODE,
                State::MapperFlags => emr::SETMAPPERFLAGS,
                State::Layout => emr::SETLAYOUT,
                State::MiterLimit => emr::SETMITERLIMIT,
                State::ArcDirection => emr::SETARCDIRECTION,
                State::IcmMode => emr::SETICMMODE,
                State::CharExtra | State::RelAbs => return false,
            };
            w.emf(kind).u32(*v);
        }
        Op::Point(k, p) => {
            let kind = match k {
                Point::WindowOrg => emr::SETWINDOWORGEX,
                Point::WindowExt => emr::SETWINDOWEXTEX,
                Point::ViewportOrg => emr::SETVIEWPORTORGEX,
                Point::ViewportExt => emr::SETVIEWPORTEXTEX,
                Point::BrushOrg => emr::SETBRUSHORGEX,
                Point::MoveTo => emr::MOVETOEX,
                Point::OffsetWindowOrg | Point::OffsetViewportOrg => return false,
            };
            plain(w, kind, &[p.0, p.1]);
        }
        Op::Scale { window, num, den } => {
            let kind = if *window { emr::SCALEWINDOWEXTEX } else { emr::SCALEVIEWPORTEXTEX };
            plain(w, kind, &[num.0, den.0, num.1, den.1]);
        }
        Op::World(x) => {
            w.emf(emr::SETWORLDTRANSFORM);
            x.iter().for_each(|&v| {
                w.f32(v);
            });
        }
        Op::ModifyWorld(x, mode) => {
            w.emf(emr::MODIFYWORLDTRANSFORM);
            x.iter().for_each(|&v| {
                w.f32(v);
            });
            w.u32(*mode);
        }
        Op::ColorAdjust(b) => {
            w.emf(emr::SETCOLORADJUSTMENT).put(b);
        }
        Op::ExcludeClip(r) => plain(w, emr::EXCLUDECLIPRECT, r),
        Op::IntersectClip(r) => plain(w, emr::INTERSECTCLIPRECT, r),
        Op::OffsetClip(p) => plain(w, emr::OFFSETCLIPRGN, &[p.0, p.1]),
        Op::MetaRgn => plain(w, emr::SETMETARGN, &[]),
        Op::SelectClip(rgn, mode) => {
            let d = match rgn {
                Some(r) => {
                    let Some(d) = data(r) else { return false };
                    d
                }
                None => &[],
            };
            w.emf(emr::EXTSELECTCLIPRGN).u32(d.len() as u32).u32(*mode).put(d);
        }
        Op::SelectClipPath(mode) => plain(w, emr::SELECTCLIPPATH, &[*mode as i32]),
        Op::Path(p) => match p {
            PathOp::Begin => plain(w, emr::BEGINPATH, &[]),
            PathOp::End => plain(w, emr::ENDPATH, &[]),
            PathOp::Close => plain(w, emr::CLOSEFIGURE, &[]),
            PathOp::Flatten => plain(w, emr::FLATTENPATH, &[]),
            PathOp::Widen => plain(w, emr::WIDENPATH, &[]),
            PathOp::Abort => plain(w, emr::ABORTPATH, &[]),
            PathOp::Fill => plain(w, emr::FILLPATH, &bounds),
            PathOp::Stroke => plain(w, emr::STROKEPATH, &bounds),
            PathOp::StrokeAndFill => plain(w, emr::STROKEANDFILLPATH, &bounds),
        },
        Op::LineTo(p) => plain(w, emr::LINETO, &[p.0, p.1]),
        Op::Rectangle(r) => plain(w, emr::RECTANGLE, r),
        Op::Ellipse(r) => plain(w, emr::ELLIPSE, r),
        Op::RoundRect(r, c) => {
            w.emf(emr::ROUNDRECT).i32s(r).i32s(&[c.0, c.1]);
        }
        Op::Arc(a, r, from, to) => {
            let kind = match a {
                Arc::Arc => emr::ARC,
                Arc::Chord => emr::CHORD,
                Arc::Pie => emr::PIE,
                Arc::To => emr::ARCTO,
            };
            w.emf(kind).i32s(r).i32s(&[from.0, from.1, to.0, to.1]);
        }
        Op::AngleArc { center, radius, start, sweep } => {
            w.emf(emr::ANGLEARC).i32s(&[center.0, center.1]).u32(*radius).f32(*start).f32(*sweep);
        }
        Op::Poly(kind, points) => {
            let small = fits(points);
            // The 16-bit records are 83 types on, in the same order.
            let kind = match kind {
                Poly::Bezier => emr::POLYBEZIER,
                Poly::Polygon => emr::POLYGON,
                Poly::Line => emr::POLYLINE,
                Poly::BezierTo => emr::POLYBEZIERTO,
                Poly::LineTo => emr::POLYLINETO,
            };
            w.emf(if small { kind + 83 } else { kind }).i32s(&bounds).u32(points.len() as u32);
            put_points(w, points, small);
        }
        Op::PolyPoly { closed, counts, points } => {
            let small = fits(points);
            let kind = if *closed { emr::POLYPOLYGON } else { emr::POLYPOLYLINE };
            w.emf(if small { kind + 83 } else { kind }).i32s(&bounds);
            w.u32(counts.len() as u32).u32(points.len() as u32);
            counts.iter().for_each(|c| {
                w.i32(c);
            });
            put_points(w, points, small);
        }
        Op::PolyDraw(points, types) => {
            let small = fits(points);
            w.emf(if small { emr::POLYDRAW16 } else { emr::POLYDRAW }).i32s(&bounds).u32(points.len() as u32);
            put_points(w, points, small);
            w.put(types);
        }
        Op::SetPixel(p, color) => {
            w.emf(emr::SETPIXELV).i32s(&[p.0, p.1]).u32(*color);
        }
        Op::FloodFill { at, color, mode } => {
            w.emf(emr::EXTFLOODFILL).i32s(&[at.0, at.1]).u32(*color).u32(*mode);
        }
        Op::FillRgn(r, brush) => {
            let Some(d) = data(r) else { return false };
            w.emf(emr::FILLRGN).i32s(&bounds).u32(d.len() as u32).u32(*brush).put(d);
        }
        Op::FrameRgn(r, brush, size) => {
            let Some(d) = data(r) else { return false };
            w.emf(emr::FRAMERGN).i32s(&bounds).u32(d.len() as u32).u32(*brush).i32s(&[size.0, size.1]).put(d);
        }
        Op::InvertRgn(r) | Op::PaintRgn(r) => {
            let Some(d) = data(r) else { return false };
            let kind = if matches!(op, Op::InvertRgn(_)) { emr::INVERTRGN } else { emr::PAINTRGN };
            w.emf(kind).i32s(&bounds).u32(d.len() as u32).put(d);
        }
        Op::Gradient { vertices, mesh, count, mode } => {
            w.emf(emr::GRADIENTFILL).i32s(&bounds).u32((vertices.len() / 16) as u32).u32(*count).u32(*mode);
            w.put(vertices).put(mesh);
        }
        Op::Text(t) => emf_text(w, bounds, t),
        Op::Blt(b) => return emf_blt(w, bounds, b),
        Op::SetDibits { at, from, size, start, lines, dib } => {
            w.emf(emr::SETDIBITSTODEVICE).i32s(&bounds).i32s(&[at.0, at.1, from.0, from.1, size.0, size.1]);
            w.i32s(&[0; 4]).u32(dib.usage).u32(*start).u32(*lines);
            put_dib(w, 48, dib);
        }
        Op::StretchDib { at, size, from, from_size, rop, dib } => {
            w.emf(emr::STRETCHDIBITS).i32s(&bounds).i32s(&[at.0, at.1, from.0, from.1, from_size.0, from_size.1]);
            w.i32s(&[0; 4]).u32(dib.usage).u32(*rop).i32s(&[size.0, size.1]);
            put_dib(w, 48, dib);
        }
        Op::Create(Some(i), o) => return emf_object(w, *i, o),
        Op::Create(None, _) => return false,
        Op::Select(i) => plain(w, emr::SELECTOBJECT, &[*i as i32]),
        Op::SelectPalette(i) => plain(w, emr::SELECTPALETTE, &[*i as i32]),
        Op::Delete(i) => plain(w, emr::DELETEOBJECT, &[*i as i32]),
        Op::SelectColorSpace(i) => plain(w, emr::SETCOLORSPACE, &[*i as i32]),
        Op::DeleteColorSpace(i) => plain(w, emr::DELETECOLORSPACE, &[*i as i32]),
        Op::RealizePalette => plain(w, emr::REALIZEPALETTE, &[]),
        Op::PaletteEntries { index: Some(i), start, entries, animate: false } => {
            w.emf(emr::SETPALETTEENTRIES).u32(*i).u32(*start).u32((entries.len() / 4) as u32).put(entries);
        }
        Op::ResizePalette(Some(i), n) => {
            w.emf(emr::RESIZEPALETTE).u32(*i).u32(*n);
        }
        Op::PaletteEntries { .. } | Op::ResizePalette(None, _) => return false,
    }
    true
}

/// Write `op` as a Windows metafile's record, as [`emf_record`] does. What
/// does not fit a word is cut to its low 16 bits: the caller has the values
/// in range.
pub fn wmf_record(w: &mut Writer<impl Allocator>, op: &Op) -> bool {
    if !wmf_body(w, op) {
        return false;
    }
    w.end_wmf();
    true
}

fn index(r: &Rgn) -> Option<i32> {
    match r {
        Rgn::Index(i) => Some(*i as i32),
        Rgn::Data(_) => None,
    }
}

fn wmf_blt(w: &mut Writer<impl Allocator>, b: &Blt) -> bool {
    let to = [b.size.1, b.size.0, b.at.1, b.at.0];
    let from = [b.from.1, b.from.0];
    if b.kind != BltKind::Blt {
        return false;
    }
    match &b.image {
        None => {
            w.wmf(meta::PATBLT).u32(b.rop).words(&to);
        }
        Some(Image::Dib(d)) => {
            if b.from_size == b.size {
                w.wmf(meta::DIBBITBLT).u32(b.rop);
            } else {
                w.wmf(meta::DIBSTRETCHBLT).u32(b.rop).words(&[b.from_size.1, b.from_size.0]);
            }
            w.words(&from).words(&to).put(d.info).put(d.bits);
        }
        Some(Image::Ddb { .. }) => return false,
    }
    true
}

fn wmf_body(w: &mut Writer<impl Allocator>, op: &Op) -> bool {
    let words = |w: &mut Writer<_>, kind: u16, v: &[i32]| {
        w.wmf(kind).words(v);
    };
    // A rectangle's four words, the last one first.
    let back = |r: &R| [r[3], r[2], r[1], r[0]];
    match op {
        Op::Comment(b) => {
            /// MFCOMMENT.
            const COMMENT: i32 = 15;
            w.wmf(meta::ESCAPE).words(&[COMMENT, b.len() as i32]).put(b);
        }
        Op::Escape(f, b) => {
            w.wmf(meta::ESCAPE).words(&[*f as i32, b.len() as i32]).put(b);
        }
        Op::Save => words(w, meta::SAVEDC, &[]),
        Op::Restore(n) => words(w, meta::RESTOREDC, &[*n]),
        Op::State(State::BkColor, v) => {
            w.wmf(meta::SETBKCOLOR).u32(*v);
        }
        Op::State(State::TextColor, v) => {
            w.wmf(meta::SETTEXTCOLOR).u32(*v);
        }
        Op::State(State::MapperFlags, v) => {
            w.wmf(meta::SETMAPPERFLAGS).u32(*v);
        }
        Op::State(s, v) => {
            let kind = match s {
                State::BkMode => meta::SETBKMODE,
                State::Rop2 => meta::SETROP2,
                State::PolyFill => meta::SETPOLYFILLMODE,
                State::StretchMode => meta::SETSTRETCHBLTMODE,
                State::TextAlign => meta::SETTEXTALIGN,
                State::MapMode => meta::SETMAPMODE,
                State::Layout => meta::SETLAYOUT,
                State::CharExtra => meta::SETTEXTCHAREXTRA,
                State::RelAbs => meta::SETRELABS,
                _ => return false,
            };
            words(w, kind, &[*v as i32]);
        }
        Op::Justify { extra, count } => words(w, meta::SETTEXTJUSTIFICATION, &[*count, *extra]),
        Op::Point(k, p) => {
            let kind = match k {
                Point::WindowOrg => meta::SETWINDOWORG,
                Point::WindowExt => meta::SETWINDOWEXT,
                Point::ViewportOrg => meta::SETVIEWPORTORG,
                Point::ViewportExt => meta::SETVIEWPORTEXT,
                Point::OffsetWindowOrg => meta::OFFSETWINDOWORG,
                Point::OffsetViewportOrg => meta::OFFSETVIEWPORTORG,
                Point::MoveTo => meta::MOVETO,
                Point::BrushOrg => return false,
            };
            words(w, kind, &[p.1, p.0]);
        }
        Op::Scale { window, num, den } => {
            let kind = if *window { meta::SCALEWINDOWEXT } else { meta::SCALEVIEWPORTEXT };
            words(w, kind, &[den.1, num.1, den.0, num.0]);
        }
        Op::ExcludeClip(r) => words(w, meta::EXCLUDECLIPRECT, &back(r)),
        Op::IntersectClip(r) => words(w, meta::INTERSECTCLIPRECT, &back(r)),
        Op::OffsetClip(p) => words(w, meta::OFFSETCLIPRGN, &[p.1, p.0]),
        Op::SelectClip(r, _) => {
            // No region is the index 0 with nothing there (inferred).
            let Some(i) = r.as_ref().map_or(Some(0), index) else { return false };
            words(w, meta::SELECTCLIPREGION, &[i]);
        }
        Op::LineTo(p) => words(w, meta::LINETO, &[p.1, p.0]),
        Op::Rectangle(r) => words(w, meta::RECTANGLE, &back(r)),
        Op::Ellipse(r) => words(w, meta::ELLIPSE, &back(r)),
        Op::RoundRect(r, c) => {
            w.wmf(meta::ROUNDRECT).words(&[c.1, c.0]).words(&back(r));
        }
        Op::Arc(a, r, from, to) => {
            let kind = match a {
                Arc::Arc => meta::ARC,
                Arc::Chord => meta::CHORD,
                Arc::Pie => meta::PIE,
                Arc::To => return false,
            };
            w.wmf(kind).words(&[to.1, to.0, from.1, from.0]).words(&back(r));
        }
        Op::Poly(kind @ (Poly::Polygon | Poly::Line), points) => {
            w.wmf(if *kind == Poly::Polygon { meta::POLYGON } else { meta::POLYLINE }).word(points.len() as i32);
            put_points(w, points, true);
        }
        Op::PolyPoly { closed: true, counts, points } => {
            w.wmf(meta::POLYPOLYGON).word(counts.len() as i32);
            counts.iter().for_each(|c| {
                w.word(c);
            });
            put_points(w, points, true);
        }
        Op::SetPixel(p, color) => {
            w.wmf(meta::SETPIXEL).u32(*color).words(&[p.1, p.0]);
        }
        Op::FloodFill { at, color, mode } => {
            w.wmf(meta::EXTFLOODFILL).word(*mode as i32).u32(*color).words(&[at.1, at.0]);
        }
        Op::FillRgn(r, brush) => {
            let Some(i) = index(r) else { return false };
            words(w, meta::FILLREGION, &[i, *brush as i32]);
        }
        Op::FrameRgn(r, brush, size) => {
            let Some(i) = index(r) else { return false };
            words(w, meta::FRAMEREGION, &[i, *brush as i32, size.1, size.0]);
        }
        Op::InvertRgn(r) | Op::PaintRgn(r) => {
            let Some(i) = index(r) else { return false };
            let kind = if matches!(op, Op::InvertRgn(_)) { meta::INVERTREGION } else { meta::PAINTREGION };
            words(w, kind, &[i]);
        }
        Op::Text(t) => {
            let Chars::Ansi(chars) = t.chars else { return false };
            w.wmf(meta::EXTTEXTOUT).words(&[t.at.1, t.at.0, chars.len() as i32, t.options as i32]);
            if t.options & (ETO_OPAQUE | ETO_CLIPPED) != 0 {
                w.words(&t.rect);
            }
            w.put(chars).put(&[0][..chars.len() % 2]);
            t.dx.iter().flat_map(|d| d.iter()).for_each(|v| {
                w.word(v);
            });
        }
        Op::Blt(b) => return wmf_blt(w, b),
        Op::SetDibits { at, from, size, start, lines, dib } => {
            w.wmf(meta::SETDIBTODEV).words(&[dib.usage as i32, *lines as i32, *start as i32]);
            w.words(&[from.1, from.0, size.1, size.0, at.1, at.0]).put(dib.info).put(dib.bits);
        }
        Op::StretchDib { at, size, from, from_size, rop, dib } => {
            w.wmf(meta::STRETCHDIB).u32(*rop).word(dib.usage as i32);
            w.words(&[from_size.1, from_size.0, from.1, from.0, size.1, size.0, at.1, at.0]);
            w.put(dib.info).put(dib.bits);
        }
        Op::Create(None, o) => match o {
            Object::Pen { style, width, color } => {
                w.wmf(meta::CREATEPENINDIRECT).words(&[*style as i32, *width, 0]).u32(*color);
            }
            Object::Brush { style, color, hatch } => {
                w.wmf(meta::CREATEBRUSHINDIRECT).word(*style as i32).u32(*color).word(*hatch as i32);
            }
            Object::Pattern { image: Image::Dib(d), mono } => {
                /// BS_PATTERN and BS_DIBPATTERN.
                const STYLES: [i32; 2] = [3, 5];
                let style = STYLES[usize::from(!*mono)];
                w.wmf(meta::DIBCREATEPATTERNBRUSH).words(&[style, d.usage as i32]).put(d.info).put(d.bits);
            }
            Object::FontA(b) => {
                w.wmf(meta::CREATEFONTINDIRECT).put(b);
            }
            Object::Palette(entries) => {
                w.wmf(meta::CREATEPALETTE).u16(0x300).u16((entries.len() / 4) as u16).put(entries);
            }
            _ => return false,
        },
        Op::Select(i) => words(w, meta::SELECTOBJECT, &[*i as i32]),
        Op::SelectPalette(i) => words(w, meta::SELECTPALETTE, &[*i as i32]),
        Op::Delete(i) => words(w, meta::DELETEOBJECT, &[*i as i32]),
        Op::RealizePalette => words(w, meta::REALIZEPALETTE, &[]),
        Op::PaletteEntries { index: None, start, entries, animate } => {
            let kind = if *animate { meta::ANIMATEPALETTE } else { meta::SETPALENTRIES };
            w.wmf(kind).words(&[*start as i32, (entries.len() / 4) as i32]).put(entries);
        }
        Op::ResizePalette(None, n) => words(w, meta::RESIZEPALETTE, &[*n as i32]),
        _ => return false,
    }
    true
}

/// Write META_CREATEREGION of a RGNDATA's bytes: its rectangles go from the
/// top down in bands of one top and bottom each, which are the scans. False
/// for bytes that are none, and for a region of more scans than the record's
/// words count.
pub fn wmf_region(w: &mut Writer<impl Allocator>, rgn: &[u8]) -> bool {
    /// RGNDATAHEADER's size.
    const HEADER: usize = 32;
    let f = Fields(rgn);
    let Some(rects) = f.u32(8).and_then(|n| f.items(HEADER, n, 16)) else { return false };
    let rects = || {
        rects.as_chunks::<16>().0.iter().map(|c| {
            let at = |i: usize| Fields(c).i32(4 * i).unwrap_or(0);
            [at(0), at(1), at(2), at(3)]
        })
    };
    let side = |i: usize| f.i32(16 + 4 * i).unwrap_or(0);
    let (mut scans, mut most, mut size, mut run) = (0usize, 0usize, 0usize, 0usize);
    let mut last = None;
    for r in rects() {
        if last != Some((r[1], r[3])) {
            scans += 1;
            size += 8;
            run = 0;
            last = Some((r[1], r[3]));
        }
        run += 2;
        size += 4;
        most = most.max(run);
    }
    if scans > i16::MAX as usize || size + 22 > i16::MAX as usize {
        return false;
    }
    // nextInChain, ObjectType 6, ObjectCount, RegionSize, ScanCount, maxScan
    // and the bounds.
    w.wmf(meta::CREATEREGION).words(&[0, 6]).u32(0).words(&[(size + 22) as i32, scans as i32, most as i32]);
    w.words(&[side(0), side(1), side(2), side(3)]);
    let mut all = rects().peekable();
    while let Some(first) = all.peek().copied() {
        let band = |r: &R| (r[1], r[3]) == (first[1], first[3]);
        let count = 2 * all.clone().take_while(band).count() as i32;
        w.words(&[count, first[1], first[3]]);
        while let Some(r) = all.next_if(band) {
            w.words(&[r[0], r[2]]);
        }
        w.word(count);
    }
    w.end_wmf();
    true
}
