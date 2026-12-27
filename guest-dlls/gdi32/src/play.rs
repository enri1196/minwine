//! Metafiles played (P11, D1312): each record's operation through this DLL's
//! own functions, so that a metafile plays on a DC, and into another metafile,
//! as the calls that made it would.
//!
//! An EMF is placed by the world transform: from the recorded DC's logical
//! units to its device (kept by a DC of its own, which gets the records of the
//! mapping), from there to the caller's rectangle, and then as the DC was. The
//! DC's page mapping stays as it is.

use crate::picture::{Bytes, Canvas, List, append, list, mono_bitmap, push, round, transform, zeroed};
use crate::ptr;
use crate::record::{CLOCKWISE, COUNTERCLOCKWISE, GM_ADVANCED, host, host_ok, is_meta, object_type};
use crate::{dc, ext, ext_font, raw, s, text};
use metafile::dib::{DIB_PAL_COLORS, Dib};
use metafile::emf::{ETO_CLIPPED, ETO_OPAQUE, Header, STOCK};
use metafile::op::{
    Arc, Blt, BltKind, Chars, Image, Ints, Object, Op, P, PathOp, Point, Points, Poly, R, Rgn, State, Text, Xform,
};
use nt_types::abi::LogBrush;
use nt_types::window::{self as op, gdi_dc as d, gdi_ext as x};
use nt_types::{Ptr, narrow};

/// A transform in double precision: from one space to the next.
pub type M = [f64; 6];

const ONE: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// The size of an entry in a HANDLETABLE.
pub const HANDLE: u64 = size_of::<Ptr>() as u64;
const OBJ_REGION: u64 = 8;

/// `a`, then `b`.
fn then(a: &M, b: &M) -> M {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn at(m: &M, p: P) -> P {
    let (px, py) = (f64::from(p.0), f64::from(p.1));
    (round(px * m[0] + py * m[2] + m[4]), round(px * m[1] + py * m[3] + m[5]))
}

fn of(hdc: u64, which: u64) -> M {
    transform(hdc, which).map_or(ONE, |m| m.map(f64::from))
}

/// Where an EMF's picture goes.
#[derive(Debug)]
struct Placed {
    /// The DC that has the recorded one's mapping.
    shadow: u64,
    /// How many of the recorded device's pixels go to one of this display's in
    /// the metric mapping modes.
    finer: (f64, f64),
    /// From the recorded device to the DC's page.
    page: M,
    /// From the recorded device to the DC's.
    device: M,
}

impl Placed {
    /// From the recorded logical units to the recorded device.
    fn recorded(&self) -> M {
        let mode = host_ok(&[d::STATE, self.shadow, 7, 0, 0]).unwrap_or(1);
        if !(2..=6).contains(&mode) || self.finer == (1.0, 1.0) {
            return of(self.shadow, x::WORLD_TO_DEVICE);
        }
        let mut p = of(self.shadow, x::PAGE_TO_DEVICE);
        let mut org = [0i32; 2];
        host(&[d::GET_POINT, self.shadow, 0, ptr::addr_of(&mut org)]);
        let org = org.map(f64::from);
        p[0] *= self.finer.0;
        p[3] *= self.finer.1;
        p[4] = org[0] + (p[4] - org[0]) * self.finer.0;
        p[5] = org[1] + (p[5] - org[1]) * self.finer.1;
        then(&of(self.shadow, x::WORLD_TO_PAGE), &p)
    }
}

impl Drop for Placed {
    fn drop(&mut self) {
        crate::DeleteDC(narrow(self.shadow));
    }
}

/// A metafile being played on a DC.
#[derive(Debug)]
pub struct Player {
    pub hdc: u64,
    /// The guest's HANDLETABLE and how many handles it has.
    pub table: u64,
    pub count: u32,
    wmf: bool,
    /// None for a WMF, and for a record played by itself: the mapping's
    /// records change the DC's.
    placed: Option<Placed>,
    /// The world transform is not the records' any more.
    stale: bool,
    /// How many of the metafile's own SaveDCs are not undone.
    depth: i32,
    alone: bool,
    /// The pen, the brush, the font and the palette the DC had.
    before: [u64; 4],
}

/// GetDeviceCaps.
pub fn caps(hdc: u64, index: i32) -> i32 {
    raw(op::GDI_CAPS, &[hdc, s(index)]).0 as i32
}

/// The size of `hdc`'s device in pixels and in millimetres.
pub fn device(hdc: u64) -> (P, P) {
    ((caps(hdc, 8), caps(hdc, 10)), (caps(hdc, 4), caps(hdc, 6)))
}

impl Player {
    /// For a record played by itself, or a WMF.
    pub fn new(hdc: u64, table: u64, count: u32, wmf: bool, alone: bool) -> Player {
        let before = if alone { [0; 4] } else { [1, 2, 6, 5].map(|kind| host(&[d::CURRENT_OBJECT, hdc, kind])) };
        Player { hdc, table, count, wmf, placed: None, stale: false, depth: 0, alone, before }
    }

    /// Begin the EMF whose header is `h`, its frame filling `rect` (logical
    /// units). The records find a new DC's state, on which they were recorded
    /// (inferred), and draw within the clip the DC has.
    pub fn enhanced(hdc: u64, table: u64, count: u32, h: &Header, rect: R) -> Option<Player> {
        let (wide, high) =
            (i64::from(h.frame[2]) - i64::from(h.frame[0]), i64::from(h.frame[3]) - i64::from(h.frame[1]));
        if wide < 0 || high < 0 || h.device.0 <= 0 || h.device.1 <= 0 {
            return None;
        }
        // A metafile nothing was drawn on has an empty frame, and records all
        // the same: PlayEnhMetaFile refuses it, the others do not (inferred).
        let (wide, high) = (wide.max(1), high.max(1));
        let shadow = raw(op::GDI_DC, &[x::META_DC, 0]).0;
        if shadow == 0 {
            return None;
        }
        host(&[d::STATE, shadow, 3, 1, GM_ADVANCED.into()]);
        // 0.01 mm to a pixel of the recorded device.
        let fine = h.micrometers.0 > 0 && h.micrometers.1 > 0;
        let size = if fine { h.micrometers } else { h.millimeters };
        let per = |size: i32, px: i32| f64::from(size) * if fine { 0.1 } else { 100.0 } / f64::from(px);
        let unit = (per(size.0, h.device.0), per(size.1, h.device.1));
        let (px, mm) = device(shadow);
        let here = (f64::from(mm.0) * 100.0 / f64::from(px.0), f64::from(mm.1) * 100.0 / f64::from(px.1));
        let finer = |here: f64, unit: f64| {
            let r = here / unit;
            // The header has whole millimetres or micrometres.
            if r.is_finite() && r > 0.0 && (r - 1.0).abs() > 1e-3 { r } else { 1.0 }
        };
        let (kx, ky) = (
            (f64::from(rect[2]) - f64::from(rect[0])) / wide as f64,
            (f64::from(rect[3]) - f64::from(rect[1])) / high as f64,
        );
        let base = [
            unit.0 * kx,
            0.0,
            0.0,
            unit.1 * ky,
            f64::from(rect[0]) - f64::from(h.frame[0]) * kx,
            f64::from(rect[1]) - f64::from(h.frame[1]) * ky,
        ];
        let placed = Placed {
            shadow,
            finer: (finer(here.0, unit.0), finer(here.1, unit.1)),
            page: then(&base, &of(hdc, x::WORLD_TO_PAGE)),
            device: then(&base, &of(hdc, x::WORLD_TO_DEVICE)),
        };
        let h = narrow(hdc);
        if dc::SaveDC(h) == 0 {
            return None;
        }
        // The clip becomes part of the metaregion, which no record undoes.
        let clip = Owned(crate::CreateRectRgn(0, 0, 0, 0));
        if host_ok(&[d::GET_CLIP, hdc, clip.0]) == Some(1) {
            ext::SetMetaRgn(h);
        }
        let mut p = Player::new(hdc, table, count, false, false);
        p.placed = Some(placed);
        p.stale = true;
        dc::SetGraphicsMode(h, GM_ADVANCED as i32);
        text::SetTextColor(h, 0);
        text::SetBkColor(h, 0xFF_FFFF);
        text::SetBkMode(h, 2);
        text::SetTextAlign(h, 0);
        ext_font::SetTextCharacterExtra(h, 0);
        ext_font::SetTextJustification(h, 0, 0);
        dc::SetROP2(h, 13);
        dc::SetPolyFillMode(h, 1);
        dc::SetStretchBltMode(h, 1);
        ext::SetMiterLimit(h, 10.0, narrow(0));
        // BLACK_PEN, WHITE_BRUSH and SYSTEM_FONT.
        for stock in [7, 0, 13] {
            crate::SelectObject(h, narrow(crate::GetStockObject(stock)));
        }
        p.go_round(COUNTERCLOCKWISE);
        p.turn();
        dc::MoveToEx(h, 0, 0, narrow(0));
        Some(p)
    }

    /// Give the DC back as it was; the table's objects go.
    pub fn finish(mut self) {
        let h = narrow(self.hdc);
        if self.placed.take().is_some() {
            dc::RestoreDC(h, -1 - self.depth);
        } else {
            // A WMF's other settings stay, as its calls would leave them
            // (inferred).
            for (i, o) in self.before.into_iter().enumerate() {
                if i == 3 {
                    dc::SelectPalette(h, narrow(o), 0);
                } else {
                    crate::SelectObject(h, narrow(o));
                }
            }
        }
        clear(self.table, self.count, self.wmf);
    }

    // ------------------------------------------------------------ the table

    fn handle(&self, i: u32) -> u64 {
        if i >= self.count { 0 } else { ptr::read_ptr(self.table + u64::from(i) * HANDLE) }
    }

    fn set_handle(&self, i: u32, h: u64) {
        if i < self.count {
            ptr::write_ptr(self.table + u64::from(i) * HANDLE, h);
        }
    }

    /// The object a record names: one of the table, and in an EMF a stock one.
    fn object(&self, i: u32) -> u64 {
        match i.checked_sub(STOCK) {
            Some(n) if !self.wmf => crate::GetStockObject(n.min(i32::MAX as u32) as i32),
            _ if i == 0 && !self.wmf => 0,
            _ => self.handle(i),
        }
    }

    fn create(&self, i: Option<u32>, o: &Object) -> bool {
        let i = match i {
            Some(i) if i > 0 && i < self.count => i,
            Some(_) => return false,
            None => match (0..self.count).find(|&i| self.handle(i) == 0) {
                Some(i) => i,
                None => return false,
            },
        };
        let was = self.handle(i);
        if was != 0 {
            crate::DeleteObject(narrow(was));
        }
        let h = make(o);
        self.set_handle(i, h);
        h != 0
    }

    // ------------------------------------------------------------ the mapping

    /// The DC the mapping's records change.
    fn mapping(&self) -> Ptr {
        narrow(self.placed.as_ref().map_or(self.hdc, |p| p.shadow))
    }

    fn set_world(&mut self, m: &M) -> bool {
        let mut x: Xform = m.map(|v| v as f32);
        self.stale = true;
        dc::SetWorldTransform(narrow(self.hdc), narrow(ptr::addr_of(&mut x))) != 0
    }

    /// Have the world transform the records draw in.
    fn turn(&mut self) -> bool {
        if !self.stale {
            return true;
        }
        let Some(m) = self.placed.as_ref().map(|p| then(&p.recorded(), &p.page)) else { return true };
        let ok = self.set_world(&m);
        self.stale = !ok;
        ok
    }

    /// Arcs go as `way` says on the recorded device: the other way round where
    /// that is mirrored.
    fn go_round(&self, way: u32) -> bool {
        let Some(p) = &self.placed else { return dc_direction(self.hdc, way) };
        if !(COUNTERCLOCKWISE..=CLOCKWISE).contains(&way) {
            return false;
        }
        let m = &p.device;
        let way = if m[0] * m[3] - m[1] * m[2] < 0.0 { COUNTERCLOCKWISE + CLOCKWISE - way } else { way };
        ext::value(narrow(self.hdc), x::VALUE_PLAYED_DIRECTION, Some(way)).is_some()
    }

    fn restore(&mut self, n: i32) -> bool {
        let h = narrow(self.hdc);
        if self.alone {
            return dc::RestoreDC(h, n) != 0;
        }
        // Only what the metafile itself saved.
        let back = if n > 0 { n - 1 - self.depth } else { n };
        if back >= 0 || back < -self.depth {
            return false;
        }
        self.depth += back;
        self.stale = true;
        if let Some(p) = &self.placed {
            dc::RestoreDC(narrow(p.shadow), back);
        }
        dc::RestoreDC(h, back) != 0
    }

    // ------------------------------------------------------------ records

    /// Do what `op` says; false when it cannot be done.
    pub fn play(&mut self, op: &Op) -> bool {
        let map = self.mapping();
        let none = narrow(0);
        // The mapping first: nothing is drawn by these.
        let mapped = match op {
            Op::State(State::MapMode, v) => dc::SetMapMode(map, *v as i32) != 0,
            Op::State(State::Layout, v) => dc::SetLayout(map, *v) != dc::GDI_ERROR,
            Op::Point(Point::WindowOrg, p) => dc::SetWindowOrgEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::WindowExt, p) => dc::SetWindowExtEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::ViewportOrg, p) => dc::SetViewportOrgEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::ViewportExt, p) => dc::SetViewportExtEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::OffsetWindowOrg, p) => dc::OffsetWindowOrgEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::OffsetViewportOrg, p) => dc::OffsetViewportOrgEx(map, p.0, p.1, none) != 0,
            Op::Scale { window: true, num, den } => dc::ScaleWindowExtEx(map, num.0, den.0, num.1, den.1, none) != 0,
            Op::Scale { window: false, num, den } => dc::ScaleViewportExtEx(map, num.0, den.0, num.1, den.1, none) != 0,
            Op::World(m) => {
                let mut m = *m;
                dc::SetWorldTransform(map, narrow(ptr::addr_of(&mut m))) != 0
            }
            Op::ModifyWorld(m, mode) => {
                let mut m = *m;
                ext::ModifyWorldTransform(map, narrow(ptr::addr_of(&mut m)), *mode) != 0
            }
            _ => {
                return match self.setting(op) {
                    Some(ok) => ok,
                    None => self.turn() && self.draw(op),
                };
            }
        };
        self.stale = true;
        mapped
    }

    /// The operations the world transform does not matter to; `None` for the
    /// others.
    fn setting(&mut self, op: &Op) -> Option<bool> {
        let h = narrow(self.hdc);
        Some(match op {
            Op::Nothing | Op::Unknown => true,
            Op::Comment(b) => {
                // A Windows metafile in one stands for the whole it came in.
                let own = metafile::embed::wmf_of(b).is_some();
                own || !is_meta(self.hdc) || crate::meta::GdiComment(h, b.len() as u32, address(b)) != 0
            }
            Op::Escape(function, b) => {
                // A printer's; a comment goes on into another metafile, but
                // not the EMF that stands for all of this one.
                let own = *function == metafile::embed::MFCOMMENT && metafile::embed::is_piece(b);
                if is_meta(self.hdc) && !own {
                    crate::print::Escape(h, *function as i32, b.len() as i32, address(b), narrow(0));
                }
                true
            }
            Op::Save => {
                if let Some(p) = &self.placed {
                    dc::SaveDC(narrow(p.shadow));
                }
                self.depth += 1;
                dc::SaveDC(h) != 0
            }
            Op::Restore(n) => self.restore(*n),
            Op::State(state, v) => {
                let n = *v as i32;
                match state {
                    State::BkColor => text::SetBkColor(h, *v) != dc::CLR_INVALID,
                    State::TextColor => text::SetTextColor(h, *v) != dc::CLR_INVALID,
                    State::BkMode => text::SetBkMode(h, n) != 0,
                    State::Rop2 => dc::SetROP2(h, n) != 0,
                    State::PolyFill => dc::SetPolyFillMode(h, n) != 0,
                    State::StretchMode => dc::SetStretchBltMode(h, n) != 0,
                    State::TextAlign => text::SetTextAlign(h, *v) != dc::GDI_ERROR,
                    State::MapperFlags => ext_font::SetMapperFlags(h, *v) != dc::GDI_ERROR,
                    State::MiterLimit => ext::SetMiterLimit(h, f32::from_bits(*v), narrow(0)) != 0,
                    State::ArcDirection => self.go_round(*v),
                    State::IcmMode => ext::value(h, x::VALUE_ICM_MODE, Some(*v)).is_some(),
                    State::CharExtra => ext_font::SetTextCharacterExtra(h, n) != i32::MIN,
                    State::RelAbs => true,
                    State::MapMode | State::Layout => return None,
                }
            }
            Op::Justify { extra, count } => ext_font::SetTextJustification(h, *extra, *count) != 0,
            Op::Point(Point::BrushOrg, p) => {
                let p = self.placed.as_ref().map_or(*p, |w| at(&w.device, *p));
                dc::SetBrushOrgEx(h, p.0, p.1, narrow(0)) != 0
            }
            Op::ColorAdjust(b) => ext::SetColorAdjustment(h, address(b)) != 0,
            Op::MetaRgn => ext::SetMetaRgn(h) != 0,
            Op::SelectClip(r, mode) => self.select_clip(r.as_ref(), *mode),
            Op::Path(p) if !matches!(p, PathOp::Fill | PathOp::Stroke | PathOp::StrokeAndFill | PathOp::Widen) => {
                (match p {
                    PathOp::Begin => ext::BeginPath(h),
                    PathOp::End => ext::EndPath(h),
                    PathOp::Close => ext::CloseFigure(h),
                    PathOp::Flatten => ext::FlattenPath(h),
                    _ => ext::AbortPath(h),
                }) != 0
            }
            Op::SelectClipPath(mode) => ext::SelectClipPath(h, *mode as i32) != 0,
            Op::Create(i, o) => self.create(*i, o),
            Op::Select(i) => {
                let o = self.object(*i);
                o != 0 && crate::SelectObject(h, narrow(o)) != 0
            }
            Op::SelectPalette(i) => {
                let o = self.object(*i);
                o != 0 && dc::SelectPalette(h, narrow(o), 1) != 0
            }
            Op::SelectColorSpace(i) => {
                let o = self.object(*i);
                o != 0 && crate::color::SetColorSpace(h, narrow(o)) != 0
            }
            Op::Delete(i) | Op::DeleteColorSpace(i) => {
                let o = if *i == 0 && !self.wmf { 0 } else { self.handle(*i) };
                self.set_handle(*i, if *i == 0 && !self.wmf { self.handle(0) } else { 0 });
                o != 0 && crate::DeleteObject(narrow(o)) != 0
            }
            Op::RealizePalette => dc::RealizePalette(h) != dc::GDI_ERROR,
            Op::PaletteEntries { index, start, entries, animate } => {
                let Some(pal) = self.palette(*index) else { return Some(false) };
                let n = (entries.len() / 4) as u32;
                let set = if *animate { ext::AnimatePalette } else { ext::SetPaletteEntries };
                set(pal, *start, n, address(entries)) != 0
            }
            Op::ResizePalette(index, n) => {
                let Some(pal) = self.palette(*index) else { return Some(false) };
                ext::ResizePalette(pal, *n) != 0
            }
            _ => return None,
        })
    }

    /// The palette a record changes: one of the metafile's own.
    fn palette(&self, index: Option<u32>) -> Option<Ptr> {
        let h = match index {
            Some(0) => 0,
            Some(i) => self.handle(i),
            None => {
                let h = host(&[d::CURRENT_OBJECT, self.hdc, 5]);
                if (0..self.count).any(|i| self.handle(i) == h) { h } else { 0 }
            }
        };
        (h != 0).then(|| narrow(h))
    }

    /// The region of a record, to `f`: a new one, or the table's.
    fn with_region(&self, r: &Rgn, m: Option<&M>, f: impl FnOnce(Ptr) -> bool) -> bool {
        match r {
            Rgn::Index(i) => {
                let h = self.handle(*i);
                h != 0 && f(narrow(h))
            }
            Rgn::Data(b) => {
                let mut x: Xform = m.unwrap_or(&ONE).map(|v| v as f32);
                let m = if m.is_some() { ptr::addr_of(&mut x) } else { 0 };
                let h = ext::ExtCreateRegion(narrow(m), b.len() as u32, address(b));
                let ok = h != 0 && f(narrow(h));
                if h != 0 {
                    crate::DeleteObject(narrow(h));
                }
                ok
            }
        }
    }

    fn select_clip(&self, r: Option<&Rgn>, mode: u32) -> bool {
        let h = narrow(self.hdc);
        let none = match r {
            None => true,
            // The first index is also a NULL region's.
            Some(Rgn::Index(0)) => object_type(self.handle(0)) != OBJ_REGION,
            Some(_) => false,
        };
        match r {
            Some(r) if !none => {
                let m = self.placed.as_ref().map(|p| p.device);
                self.with_region(r, m.as_ref(), |rgn| dc::ExtSelectClipRgn(h, rgn, mode as i32) != 0)
            }
            _ => dc::SelectClipRgn(h, narrow(0)) != 0,
        }
    }

    /// What draws, or changes the DC in logical units.
    fn draw(&mut self, op: &Op) -> bool {
        let h = narrow(self.hdc);
        let done = match op {
            Op::Point(Point::MoveTo, p) => dc::MoveToEx(h, p.0, p.1, narrow(0)),
            Op::ExcludeClip(r) => dc::ExcludeClipRect(h, r[0], r[1], r[2], r[3]) as u32,
            Op::IntersectClip(r) => dc::IntersectClipRect(h, r[0], r[1], r[2], r[3]) as u32,
            Op::OffsetClip(p) => ext::OffsetClipRgn(h, p.0, p.1) as u32,
            Op::Path(PathOp::Fill) => ext::FillPath(h),
            Op::Path(PathOp::Stroke) => ext::StrokePath(h),
            Op::Path(PathOp::Widen) => ext::WidenPath(h),
            Op::Path(_) => ext::StrokeAndFillPath(h),
            Op::LineTo(p) => dc::LineTo(h, p.0, p.1),
            Op::Rectangle(r) => dc::Rectangle(h, r[0], r[1], r[2], r[3]),
            Op::Ellipse(r) => dc::Ellipse(h, r[0], r[1], r[2], r[3]),
            Op::RoundRect(r, c) => dc::RoundRect(h, r[0], r[1], r[2], r[3], c.0, c.1),
            Op::Arc(kind, r, a, b) => {
                let f = match kind {
                    Arc::Arc => dc::Arc,
                    Arc::Chord => dc::Chord,
                    Arc::Pie => dc::Pie,
                    Arc::To => ext::ArcTo,
                };
                f(h, r[0], r[1], r[2], r[3], a.0, a.1, b.0, b.1)
            }
            Op::AngleArc { center, radius, start, sweep } => {
                ext::AngleArc(h, center.0, center.1, *radius, *start, *sweep)
            }
            Op::Poly(kind, points) => {
                let Some(mut p) = long_points(points) else { return false };
                let (n, p) = (p.len() as u32, narrow(p.as_mut_ptr() as u64));
                match kind {
                    Poly::Line => dc::Polyline(h, p, n as i32),
                    Poly::Polygon => dc::Polygon(h, p, n as i32),
                    Poly::LineTo => ext::PolylineTo(h, p, n),
                    Poly::Bezier => ext::PolyBezier(h, p, n),
                    Poly::BezierTo => ext::PolyBezierTo(h, p, n),
                }
            }
            Op::PolyPoly { closed, counts, points } => {
                let (Some(mut p), Some(mut c)) = (long_points(points), longs(counts)) else { return false };
                let (p, n, c) = (narrow(p.as_mut_ptr() as u64), c.len(), narrow(c.as_mut_ptr() as u64));
                if *closed { ext::PolyPolygon(h, p, c, n as i32) } else { ext::PolyPolyline(h, p, c, n as u32) }
            }
            Op::PolyDraw(points, types) => {
                let Some(mut p) = long_points(points) else { return false };
                ext::PolyDraw(h, narrow(p.as_mut_ptr() as u64), address(types), types.len() as i32)
            }
            // One outside the clip gives back no colour, and is no failure here.
            Op::SetPixel(p, color) => {
                dc::SetPixel(h, p.0, p.1, *color);
                1
            }
            Op::FloodFill { at, color, mode } => dc::ExtFloodFill(h, at.0, at.1, *color, *mode),
            Op::FillRgn(r, brush) => {
                let brush = narrow(self.object(*brush));
                return self.with_region(r, None, |r| dc::FillRgn(h, r, brush) != 0);
            }
            Op::FrameRgn(r, brush, size) => {
                let brush = narrow(self.object(*brush));
                return self.with_region(r, None, |r| dc::FrameRgn(h, r, brush, size.0, size.1) != 0);
            }
            Op::InvertRgn(r) => return self.with_region(r, None, |r| dc::InvertRgn(h, r) != 0),
            Op::PaintRgn(r) => return self.with_region(r, None, |r| dc::PaintRgn(h, r) != 0),
            Op::Gradient { vertices, mesh, count, mode } => {
                let n = (vertices.len() / 16) as u32;
                dc::GdiGradientFill(h, address(vertices), n, address(mesh), *count, *mode)
            }
            Op::Text(t) => return self.text(t),
            Op::PolyText(p) => {
                let mut ok = true;
                for i in 0..p.count {
                    ok &= p.get(i).is_some_and(|t| self.text(&t));
                }
                return ok;
            }
            Op::Blt(b) => return self.blt(b),
            Op::SetDibits { at, from, size, start, lines, dib } => {
                return self.set_dibits(*at, *from, *size, (*start, *lines), dib);
            }
            Op::StretchDib { at, size, from, from_size, rop, dib } => {
                return self.stretch(*at, *size, *from, *from_size, *rop, dib);
            }
            _ => return false,
        };
        done != 0
    }

    // ------------------------------------------------------------ text

    fn text(&mut self, t: &Text) -> bool {
        let h = narrow(self.hdc);
        let mut rect = t.rect;
        let mut from = t.at;
        // TA_UPDATECP: the text is at the current position.
        if text::GetTextAlign(h) & 1 != 0 {
            let mut p = [0i32; 2];
            dc::GetCurrentPositionEx(h, narrow(ptr::addr_of(&mut p)));
            from = (p[0], p[1]);
        }
        // Recorded in GM_COMPATIBLE, text stands upright however the axes go
        // (Learn, SetGraphicsMode): they are turned about its place.
        let mirrored = self.placed.as_ref().filter(|_| t.mode != GM_ADVANCED).and_then(|p| {
            let m = p.recorded();
            let (fx, fy) = (m[0] < 0.0, m[3] < 0.0);
            (m[1] == 0.0 && m[2] == 0.0 && (fx || fy)).then(|| {
                let turn = |f: bool, at: i32| if f { (-1.0, 2.0 * f64::from(at)) } else { (1.0, 0.0) };
                let ((a, dx), (b, dy)) = (turn(fx, from.0), turn(fy, from.1));
                (then(&[a, 0.0, 0.0, b, dx, dy], &then(&m, &p.page)), fx, fy)
            })
        });
        if let Some((m, fx, fy)) = mirrored {
            if !self.set_world(&m) {
                return false;
            }
            let about = |v: i32, at: i32| at.saturating_mul(2).saturating_sub(v);
            if fx {
                (rect[0], rect[2]) = (about(rect[2], from.0), about(rect[0], from.0));
            }
            if fy {
                (rect[1], rect[3]) = (about(rect[3], from.1), about(rect[1], from.1));
            }
        }
        let Some(mut dx) = t.dx.as_ref().map_or(Some(list()), longs) else { return false };
        let dx = if dx.is_empty() { 0 } else { dx.as_mut_ptr() as u64 };
        let boxed = t.options & (ETO_OPAQUE | ETO_CLIPPED) != 0;
        let r = narrow(if boxed { ptr::addr_of(&mut rect) } else { 0 });
        let mut low = list();
        let (chars, ansi) = match t.chars {
            Chars::Wide(b) => (b, false),
            Chars::Ansi(b) => (b, true),
            Chars::Low(b) => {
                if !b.iter().all(|&c| append(&mut low, &[c, 0])) {
                    return false;
                }
                (&low[..], false)
            }
        };
        let out = if ansi { text::ExtTextOutA } else { text::ExtTextOutW };
        let n = t.chars.len() as u32;
        out(h, t.at.0, t.at.1, t.options, r, address(chars), n, narrow(dx)) != 0
    }

    // ------------------------------------------------------------ bitmaps

    fn blt(&mut self, b: &Blt) -> bool {
        let h = narrow(self.hdc);
        let Some(image) = &b.image else {
            if b.kind == BltKind::Blt {
                return crate::PatBlt(h, b.at.0, b.at.1, b.size.0, b.size.1, b.rop) != 0;
            }
            return b.kind == BltKind::Mask && self.masked(b, 0, (0, 0));
        };
        // The source's place through its own transform, which has no rotation
        // that a copy could have been made with (Learn, StretchBlt).
        let m = b.xform.map(f64::from);
        if m[1] != 0.0 || m[2] != 0.0 {
            return false;
        }
        let from = at(&m, b.from);
        let far = at(&m, (b.from.0.saturating_add(b.from_size.0), b.from.1.saturating_add(b.from_size.1)));
        let size = (far.0.saturating_sub(from.0), far.1.saturating_sub(from.1));
        let Some(source) = Source::new(image, self.hdc) else { return false };
        let src = narrow(source.hdc());
        let ((x, y), (w, hh)) = (b.at, b.size);
        let ((sx, sy), (sw, sh)) = (from, size);
        match b.kind {
            BltKind::Blt => crate::StretchBlt(h, x, y, w, hh, src, sx, sy, sw, sh, b.rop) != 0,
            BltKind::Alpha => dc::GdiAlphaBlend(h, x, y, w, hh, src, sx, sy, sw, sh, b.rop) != 0,
            BltKind::Transparent => dc::GdiTransparentBlt(h, x, y, w, hh, src, sx, sy, sw, sh, b.rop) != 0,
            BltKind::Mask => self.masked(b, source.hdc(), from),
            BltKind::Plg(p) => {
                let mut p = p.map(|p| [p.0, p.1]);
                let Some(mask) = Owned::mask(b) else { return false };
                let (mx, my) = b.mask.as_ref().map_or((0, 0), |m| m.0);
                ext::PlgBlt(h, narrow(ptr::addr_of(&mut p)), src, sx, sy, sw, sh, narrow(mask.0), mx, my) != 0
            }
        }
    }

    fn masked(&self, b: &Blt, src: u64, from: P) -> bool {
        let Some(mask) = Owned::mask(b) else { return false };
        let (mx, my) = b.mask.as_ref().map_or((0, 0), |m| m.0);
        let (x, y, w, hh) = (b.at.0, b.at.1, b.size.0, b.size.1);
        let h = narrow(self.hdc);
        dc::MaskBlt(h, x, y, w, hh, narrow(src), from.0, from.1, narrow(mask.0), mx, my, b.rop) != 0
    }

    fn stretch(&self, to: P, size: P, from: P, from_size: P, rop: u32, d: &Dib) -> bool {
        let h = narrow(self.hdc);
        let (bits, info) = (address(d.bits), address(d.info));
        let (w, hh, sw, sh) = (size.0, size.1, from_size.0, from_size.1);
        let n = crate::StretchDIBits(h, to.0, to.1, w, hh, from.0, from.1, sw, sh, bits, info, d.usage, rop);
        n != 0 && n as u32 != dc::GDI_ERROR
    }

    /// SetDIBitsToDevice, whose size is in pixels: the recorded device's, so
    /// that the image keeps its share of the picture (inferred).
    fn set_dibits(&mut self, to: P, from: P, size: P, band: (u32, u32), d: &Dib) -> bool {
        let (start, lines) = band;
        let Some(p) = self.placed.as_ref().filter(|_| !d.top_down || start == 0) else {
            let (w, h) = (size.0 as u32, size.1 as u32);
            let (bits, info) = (address(d.bits), address(d.info));
            let hdc = narrow(self.hdc);
            return crate::SetDIBitsToDevice(hdc, to.0, to.1, w, h, from.0, from.1, start, lines, bits, info, d.usage)
                != 0;
        };
        let (to, page) = (at(&p.recorded(), to), p.page);
        // The rows there are of those asked for, counted from the bottom.
        let (first, last) = (i64::from(start), i64::from(start) + i64::from(lines.min(d.height)));
        let (low, high) = (i64::from(from.1), i64::from(from.1) + i64::from(size.1));
        let (a, b) = if d.top_down { (low, high) } else { (low.max(first), high.min(last)) };
        if a >= b || size.0 <= 0 {
            return true;
        }
        let rows = i32::try_from(b - a).unwrap_or(i32::MAX);
        let down = if d.top_down { 0 } else { i32::try_from(high - b).unwrap_or(i32::MAX) };
        // The bits hold the band alone.
        let Some(mut info) = crate::picture::owned(d.info) else { return false };
        if !d.top_down && lines < d.height {
            metafile::dib::set_height(&mut info, lines);
        }
        let Some(dib) = Dib::new(&info, d.bits, d.usage) else { return false };
        if !self.set_world(&page) {
            return false;
        }
        let y = i32::try_from(a - if d.top_down { 0 } else { first }).unwrap_or(i32::MAX);
        let to = (to.0, to.1.saturating_add(down));
        self.stretch(to, (size.0, rows), (from.0, y), (size.0, rows), metafile::emf::SRCCOPY, &dib)
    }
}

/// Delete the objects a handle table still has.
pub fn clear(table: u64, count: u32, wmf: bool) {
    for i in u32::from(!wmf)..count {
        let at = table + u64::from(i) * HANDLE;
        let o = ptr::read_ptr(at);
        if o != 0 {
            ptr::write_ptr(at, 0);
            crate::DeleteObject(narrow(o));
        }
    }
}

/// SetArcDirection.
fn dc_direction(hdc: u64, way: u32) -> bool {
    ext::SetArcDirection(narrow(hdc), way as i32) != 0
}

fn address(b: &[u8]) -> Ptr {
    narrow(b.as_ptr() as u64)
}

fn long_points(p: &Points) -> Option<List<[i32; 2]>> {
    let mut v = list();
    v.try_reserve_exact(p.len()).ok()?;
    v.extend(p.iter().map(|p| [p.0, p.1]));
    Some(v)
}

fn longs(i: &Ints) -> Option<List<i32>> {
    let mut v = list();
    v.try_reserve_exact(i.len()).ok()?;
    v.extend(i.iter());
    Some(v)
}

/// A GDI object that goes with this; 0 for none.
#[derive(Debug)]
struct Owned(u64);

impl Owned {
    /// The mask of a record: no bitmap when it has none, `None` when it cannot
    /// be made.
    fn mask(b: &Blt) -> Option<Owned> {
        let Some((_, d)) = &b.mask else { return Some(Owned(0)) };
        let h = mono_bitmap(d);
        (h != 0).then_some(Owned(h))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if self.0 != 0 {
            crate::DeleteObject(narrow(self.0));
        }
    }
}

/// A record's image in a DC to copy from.
#[derive(Debug)]
enum Source {
    Canvas(Canvas),
    /// A device's bitmap, selected into the DC, and what was before.
    Device {
        hdc: u64,
        before: u64,
        bitmap: Owned,
    },
}

impl Source {
    fn new(i: &Image, target: u64) -> Option<Source> {
        match i {
            Image::Dib(d) => canvas(d, target).map(Source::Canvas),
            Image::Ddb { width, height, planes, bpp, bits } => {
                let h = crate::CreateBitmap(*width as i32, *height as i32, *planes, *bpp, address(bits));
                let bitmap = Owned(h);
                let hdc = crate::CreateCompatibleDC(narrow(target));
                if h == 0 || hdc == 0 {
                    crate::DeleteDC(narrow(hdc));
                    return None;
                }
                Some(Source::Device { hdc, before: crate::SelectObject(narrow(hdc), narrow(h)), bitmap })
            }
        }
    }

    fn hdc(&self) -> u64 {
        match self {
            Source::Canvas(c) => c.hdc,
            Source::Device { hdc, .. } => *hdc,
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Source::Device { hdc, before, bitmap } = self {
            crate::SelectObject(narrow(*hdc), narrow(*before));
            crate::DeleteDC(narrow(*hdc));
            let _ = bitmap;
        }
    }
}

/// `d`'s pixels in 32 bits, those of a palette through `target`'s.
fn canvas(d: &Dib, target: u64) -> Option<Canvas> {
    let (w, h) = (i32::try_from(d.width).ok()?, i32::try_from(d.height).ok()?);
    let mut c = Canvas::new(w, h, false)?;
    if d.bpp == 32 && d.compression == 0 {
        // As they are, the alpha with them.
        c.set(d.bits, d.top_down);
        return Some(c);
    }
    let hdc = narrow(c.hdc);
    if d.usage == DIB_PAL_COLORS {
        dc::SelectPalette(hdc, narrow(host(&[d::CURRENT_OBJECT, target, 5])), 0);
    }
    let (bits, info) = (address(d.bits), address(d.info));
    let n = crate::SetDIBitsToDevice(hdc, 0, 0, d.width, d.height, 0, 0, 0, d.height, bits, info, d.usage);
    (n != 0).then_some(c)
}

/// The object a record describes; 0 for one that cannot be made. A record's
/// numbers are never taken for a handle or an address.
fn make(o: &Object) -> u64 {
    const BS_NULL: u32 = 1;
    const BS_HATCHED: u32 = 2;
    match o {
        Object::Pen { style, width, color } => dc::CreatePen(*style as i32, *width, *color),
        Object::ExtPen { style, width, brush, color, hatch, dib: _, dashes } => {
            let Some(mut dashes) = longs(dashes) else { return 0 };
            // A pattern draws as its colour does (`ExtCreatePen`).
            let (kind, hatch) = match *brush {
                BS_NULL => (BS_NULL, 0),
                BS_HATCHED => (BS_HATCHED, *hatch),
                _ => (0, 0),
            };
            let mut b = LogBrush { style: kind, color: *color, hatch: narrow(hatch.into()) };
            let (n, at) = (dashes.len() as u32, dashes.as_mut_ptr() as u64);
            let at = if n == 0 { 0 } else { at };
            dc::ExtCreatePen(*style, *width, narrow(ptr::addr_of(&mut b)), n, narrow(at))
        }
        Object::Brush { style: 0, color, .. } => crate::CreateSolidBrush(*color),
        Object::Brush { style: BS_NULL, .. } => crate::GetStockObject(5),
        Object::Brush { style: BS_HATCHED, color, hatch } => dc::CreateHatchBrush(*hatch as i32, *color),
        Object::Brush { .. } => 0,
        Object::Pattern { image, mono } => {
            let bitmap = match image {
                Image::Dib(d) if *mono && d.bpp == 1 => mono_bitmap(d),
                Image::Dib(d) => {
                    let (info, bits) = (d.info.as_ptr() as u64, d.bits.as_ptr() as u64);
                    return dc::dc(x::DIB_PATTERN, &[info, bits, d.usage.into()]);
                }
                Image::Ddb { width, height, planes, bpp, bits } => {
                    crate::CreateBitmap(*width as i32, *height as i32, *planes, *bpp, address(bits))
                }
            };
            let bitmap = Owned(bitmap);
            if bitmap.0 == 0 { 0 } else { dc::CreatePatternBrush(narrow(bitmap.0)) }
        }
        Object::FontW(b) => text::CreateFontIndirectW(address(b)),
        Object::FontA(b) => font(b),
        Object::Palette(entries) => {
            let n = entries.len() / 4;
            let mut b = list();
            let head = 0x300 | (n as u32) << 16;
            if n == 0 || !append(&mut b, &head.to_le_bytes()) || !append(&mut b, entries) {
                return 0;
            }
            dc::CreatePalette(address(&b))
        }
        Object::Region(scans) => {
            let (mut rects, mut n) = (list(), 0u32);
            if zeroed(32).is_none_or(|b| !append(&mut rects, &b)) {
                return 0;
            }
            let mut around: Option<R> = None;
            for r in scans.rects() {
                around = Some(crate::record::union(around, r));
                n += 1;
                if !append(&mut rects, r.map(i32::to_le_bytes).as_flattened()) {
                    return 0;
                }
            }
            let mut put = |at: usize, v: u32| rects[at..at + 4].copy_from_slice(&v.to_le_bytes());
            for (i, v) in [32, 1, n, 16 * n].into_iter().enumerate() {
                put(4 * i, v);
            }
            for (i, v) in around.unwrap_or([0; 4]).into_iter().enumerate() {
                put(16 + 4 * i, v as u32);
            }
            ext::ExtCreateRegion(narrow(0), rects.len() as u32, address(&rects))
        }
        Object::ColorSpace { wide, data } => crate::color::create(data, *wide),
    }
}

/// A WMF's Font object: five words, eight bytes and the face's name.
fn font(b: &[u8]) -> u64 {
    let f = metafile::Fields(b);
    let mut lf: Bytes = list();
    for i in 0..5 {
        let v = f.i16(2 * i).unwrap_or(0);
        append(&mut lf, &v.to_le_bytes());
    }
    let rest = b.get(10..).unwrap_or(&[]);
    append(&mut lf, &rest[..rest.len().min(8 + 31)]);
    let fits = lf.try_reserve(60).is_ok();
    if !fits {
        return 0;
    }
    lf.resize(60, 0);
    text::CreateFontIndirectA(address(&lf))
}

// ------------------------------------------------------------ players in use

/// The players whose records a program's procedure gets, by the handle table
/// it is given.
struct Seat {
    table: u64,
    hdc: u64,
    player: Option<alloc::boxed::Box<Player, crate::imports::ProcessHeap>>,
}

static SEATS: guest_common::sync::SpinLock<Option<List<Seat>>> = guest_common::sync::SpinLock::new(None);

fn seats<T>(f: impl FnOnce(&mut List<Seat>) -> T) -> T {
    SEATS.with(|s| f(s.get_or_insert_with(list)))
}

/// Let PlayEnhMetaFileRecord and PlayMetaFileRecord find `p`.
pub fn seat(p: Player) -> bool {
    let (table, hdc) = (p.table, p.hdc);
    let Ok(p) = guest_common::try_box!(p, crate::imports::ProcessHeap::new()) else { return false };
    seats(|s| push(s, Seat { table, hdc, player: Some(p) }))
}

/// The end of the enumeration with `table`.
pub fn unseat(table: u64) -> Option<Player> {
    let p = seats(|s| {
        let i = s.iter().position(|s| s.table == table)?;
        s.swap_remove(i).player
    })?;
    Some(*p)
}

/// Play `op` for a caller that has the handle table: with the player it
/// belongs to, or by itself.
pub fn play_record(hdc: u64, table: u64, count: u32, wmf: bool, op: &Op) -> bool {
    let known = seats(|s| {
        let s = s.iter_mut().find(|s| s.table == table && s.hdc == hdc && table != 0)?;
        s.player.take()
    });
    let Some(mut p) = known else {
        return Player::new(hdc, table, if table == 0 { 0 } else { count }, wmf, true).play(op);
    };
    let ok = p.play(op);
    seats(|s| {
        if let Some(seat) = s.iter_mut().find(|s| s.table == table) {
            seat.player = Some(p);
        }
    });
    ok
}
