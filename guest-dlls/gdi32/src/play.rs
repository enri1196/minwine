//! Metafiles played (P11, D1312): each record's operation through this DLL's
//! own functions, so that a metafile plays on a DC, and into another metafile,
//! as the calls that made it would.
//!
//! An EMF is placed by the world transform: from the recorded DC's logical
//! units to its device (kept by a DC of its own, which gets the records of the
//! mapping), from there to the caller's rectangle, and then as the DC was. The
//! DC's page mapping stays as it is.

use alloc::boxed::Box;
use guest_common::sync::{NoStop, SpinLock, yield_now};
use metafile::dib::{DIB_PAL_COLORS, Dib};
use metafile::emf::{ETO_CLIPPED, ETO_OPAQUE, Header, STOCK};
use metafile::op::{
    Arc, Blt, BltKind, Chars, Image, Ints, Object, Op, P, PathOp, Point, Points, Poly, R, Rgn, State, Text, Xform,
};
use nt_types::Ptr;
use nt_types::abi::LogBrush;
use nt_types::window::{self as op, gdi_dc as d, gdi_ext as x};

use crate::bridge::{host, host_dc};
use crate::handle::*;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::picture::{Bytes, Canvas, List, append, list, mono_bitmap, push, round, transform, zeroed};
use crate::ptr::{self, GuestPtr, GuestSlice, give, start_of, start_of_mut};
use crate::record::{
    CLOCKWISE, COUNTERCLOCKWISE, GM_ADVANCED, OBJ_BRUSH, OBJ_FONT, OBJ_PAL, OBJ_PEN, OBJ_REGION, current, object_type,
    state,
};
use crate::types::XForm;
use crate::{dc, ext, ext_font, text};

/// A transform in double precision: from one space to the next.
pub type M = [f64; 6];

const ONE: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// A HANDLETABLE's entries.
pub type Handles = GuestSlice<HGdiObj>;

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

fn of(hdc: HDc, which: u64) -> M {
    transform(hdc, which).map_or(ONE, |m| m.map(f64::from))
}

/// Where an EMF's picture goes.
#[derive(Debug)]
struct Placed {
    /// The DC that has the recorded one's mapping.
    shadow: OwnDc,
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
        let shadow = self.shadow.get();
        let mode = state(shadow, 7).unwrap_or(1);
        if !(2..=6).contains(&mode) || self.finer == (1.0, 1.0) {
            return of(shadow, x::WORLD_TO_DEVICE);
        }
        let mut p = of(shadow, x::PAGE_TO_DEVICE);
        let mut org = [0i32; 2];
        let _ = host_dc(d::GET_POINT, (shadow, 0u32, GuestPtr::of(&mut org)));
        let org = org.map(f64::from);
        p[0] *= self.finer.0;
        p[3] *= self.finer.1;
        p[4] = org[0] + (p[4] - org[0]) * self.finer.0;
        p[5] = org[1] + (p[5] - org[1]) * self.finer.1;
        then(&of(shadow, x::WORLD_TO_PAGE), &p)
    }
}

/// A metafile being played on a DC, which is as it was when this goes.
#[derive(Debug)]
pub struct Player {
    hdc: HDc,
    /// The program sees it, and may have made it.
    table: Handles,
    wmf: bool,
    /// None for a WMF, and for a record played by itself: the mapping's
    /// records change the DC's.
    placed: Option<Placed>,
    /// The world transform is not the records' any more.
    stale: bool,
    /// How many of the metafile's own SaveDCs are not undone.
    depth: i32,
    /// One record of a caller's: the DC stays as it leaves it.
    alone: bool,
    /// The pen, the brush, the font and the palette the DC had.
    before: [HGdiObj; 4],
}

/// The size of `hdc`'s device in pixels and in millimetres.
pub fn device(hdc: HDc) -> (P, P) {
    let caps = |index: i32| host(op::GDI_CAPS, (hdc, index)).value();
    ((caps(8), caps(10)), (caps(4), caps(6)))
}

/// A DC for a metafile (`wmf`: a Windows one) to be recorded on.
pub fn meta_dc(wmf: bool) -> Result<OwnDc, crate::bridge::Win32> {
    let made = host_dc(x::META_DC, (wmf,));
    OwnDc::new(made.value()).ok_or(made.error)
}

impl Player {
    /// For a record played by itself, or a WMF.
    pub fn new(hdc: HDc, table: Handles, wmf: bool, alone: bool) -> Player {
        const KINDS: [u32; 4] = [OBJ_PEN, OBJ_BRUSH, OBJ_FONT, OBJ_PAL];
        let before = if alone { [HGdiObj::NULL; 4] } else { KINDS.map(|kind| current(hdc, kind)) };
        Player { hdc, table, wmf, placed: None, stale: false, depth: 0, alone, before }
    }

    /// Begin the EMF whose header is `h`, its frame filling `rect` (logical
    /// units). The records find a new DC's state, on which they were recorded
    /// (inferred), and draw within the clip the DC has.
    pub fn enhanced(hdc: HDc, table: Handles, h: &Header, rect: R) -> Option<Player> {
        let (wide, high) =
            (i64::from(h.frame[2]) - i64::from(h.frame[0]), i64::from(h.frame[3]) - i64::from(h.frame[1]));
        if wide < 0 || high < 0 || h.device.0 <= 0 || h.device.1 <= 0 {
            return None;
        }
        // A metafile nothing was drawn on has an empty frame, and records all
        // the same: PlayEnhMetaFile refuses it, the others do not (inferred).
        let (wide, high) = (wide.max(1), high.max(1));
        let shadow = meta_dc(false).ok()?;
        shadow.set(3, GM_ADVANCED);
        // 0.01 mm to a pixel of the recorded device.
        let fine = h.micrometers.0 > 0 && h.micrometers.1 > 0;
        let size = if fine { h.micrometers } else { h.millimeters };
        let per = |size: i32, px: i32| f64::from(size) * if fine { 0.1 } else { 100.0 } / f64::from(px);
        let unit = (per(size.0, h.device.0), per(size.1, h.device.1));
        let (px, mm) = device(shadow.get());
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
        let h = hdc;
        let clip = region()?;
        if dc::SaveDC(h) == 0 {
            return None;
        }
        let mut p = Player::new(hdc, table, false, false);
        p.placed = Some(placed);
        p.stale = true;
        // The clip becomes part of the metaregion, which no record undoes.
        if host_dc(d::GET_CLIP, (hdc, clip.get())).marked() == Some(1) {
            ext::SetMetaRgn(h);
        }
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
        ext::SetMiterLimit(h, 10.0, GuestPtr::null());
        // BLACK_PEN, WHITE_BRUSH and SYSTEM_FONT.
        for stock in [7, 0, 13] {
            crate::SelectObject(h, crate::GetStockObject(stock));
        }
        p.go_round(COUNTERCLOCKWISE);
        p.turn();
        dc::MoveToEx(h, 0, 0, GuestPtr::null());
        Some(p)
    }

    // ------------------------------------------------------------ the table

    fn count(&self) -> u32 {
        self.table.len() as u32
    }

    fn handle(&self, i: u32) -> HGdiObj {
        if i >= self.count() { HGdiObj::NULL } else { self.table.get(i as usize) }
    }

    /// The object a record names: one of the table, and in an EMF a stock one.
    fn object(&self, i: u32) -> HGdiObj {
        match i.checked_sub(STOCK) {
            Some(n) if !self.wmf => crate::GetStockObject(n.min(i32::MAX as u32) as i32),
            _ if i == 0 && !self.wmf => HGdiObj::NULL,
            _ => self.handle(i),
        }
    }

    fn create(&self, i: Option<u32>, o: &Object) -> bool {
        let i = match i {
            Some(i) if i > 0 && i < self.count() => i,
            Some(_) => return false,
            None => match (0..self.count()).find(|&i| self.handle(i).is_null()) {
                Some(i) => i,
                None => return false,
            },
        };
        let was = self.handle(i);
        if !was.is_null() {
            crate::DeleteObject(was);
        }
        let h = make(o);
        // The table may be the program's, and bad.
        give(self.table.ptr().add(i as usize), h, || {
            if !h.is_null() {
                crate::DeleteObject(h);
            }
        });
        !h.is_null()
    }

    // ------------------------------------------------------------ the mapping

    /// The DC the mapping's records change.
    fn mapping(&self) -> HDc {
        self.placed.as_ref().map_or(self.hdc, |p| p.shadow.get())
    }

    fn set_world(&mut self, m: &M) -> bool {
        let mut x: Xform = m.map(|v| v as f32);
        self.stale = true;
        dc::SetWorldTransform(self.hdc, GuestPtr::of(&mut x)) != 0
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
        let Some(p) = &self.placed else { return ext::SetArcDirection(self.hdc, way as i32) != 0 };
        if !(COUNTERCLOCKWISE..=CLOCKWISE).contains(&way) {
            return false;
        }
        let m = &p.device;
        let way = if m[0] * m[3] - m[1] * m[2] < 0.0 { COUNTERCLOCKWISE + CLOCKWISE - way } else { way };
        ext::value(self.hdc, x::VALUE_PLAYED_DIRECTION, Some(way)).told_marked().is_some()
    }

    fn restore(&mut self, n: i32) -> bool {
        let h = self.hdc;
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
            dc::RestoreDC(p.shadow.get(), back);
        }
        dc::RestoreDC(h, back) != 0
    }

    // ------------------------------------------------------------ records

    /// Do what `op` says; false when it cannot be done.
    pub fn play(&mut self, op: &Op) -> bool {
        let map = self.mapping();
        let none = GuestPtr::null();
        let no_size = GuestPtr::null();
        // The mapping first: nothing is drawn by these.
        let mapped = match op {
            Op::State(State::MapMode, v) => dc::SetMapMode(map, *v as i32) != 0,
            Op::State(State::Layout, v) => dc::SetLayout(map, *v) != dc::GDI_ERROR,
            Op::Point(Point::WindowOrg, p) => dc::SetWindowOrgEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::WindowExt, p) => dc::SetWindowExtEx(map, p.0, p.1, no_size) != 0,
            Op::Point(Point::ViewportOrg, p) => dc::SetViewportOrgEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::ViewportExt, p) => dc::SetViewportExtEx(map, p.0, p.1, no_size) != 0,
            Op::Point(Point::OffsetWindowOrg, p) => dc::OffsetWindowOrgEx(map, p.0, p.1, none) != 0,
            Op::Point(Point::OffsetViewportOrg, p) => dc::OffsetViewportOrgEx(map, p.0, p.1, none) != 0,
            Op::Scale { window: true, num, den } => dc::ScaleWindowExtEx(map, num.0, den.0, num.1, den.1, no_size) != 0,
            Op::Scale { window: false, num, den } => {
                dc::ScaleViewportExtEx(map, num.0, den.0, num.1, den.1, no_size) != 0
            }
            Op::World(m) => {
                let mut m: XForm = *m;
                dc::SetWorldTransform(map, GuestPtr::of(&mut m)) != 0
            }
            Op::ModifyWorld(m, mode) => {
                let mut m: XForm = *m;
                ext::ModifyWorldTransform(map, GuestPtr::of(&mut m), *mode) != 0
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
        let h = self.hdc;
        Some(match op {
            Op::Nothing | Op::Unknown => true,
            Op::Comment(b) => {
                // A Windows metafile in one stands for the whole it came in.
                let own = metafile::embed::wmf_of(b).is_some();
                own || !h.is_meta() || crate::meta::GdiComment(h, b.len() as u32, start_of(b)) != 0
            }
            Op::Escape(function, b) => {
                // A printer's; a comment goes on into another metafile, but
                // not the EMF that stands for all of this one.
                let own = *function == metafile::embed::MFCOMMENT && metafile::embed::is_piece(b);
                if h.is_meta() && !own {
                    crate::print::Escape(h, *function as i32, b.len() as i32, start_of(b), GuestPtr::null());
                }
                true
            }
            Op::Save => {
                if let Some(p) = &self.placed {
                    dc::SaveDC(p.shadow.get());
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
                    State::MiterLimit => ext::SetMiterLimit(h, f32::from_bits(*v), GuestPtr::null()) != 0,
                    State::ArcDirection => self.go_round(*v),
                    State::IcmMode => ext::value(h, x::VALUE_ICM_MODE, Some(*v)).told_marked().is_some(),
                    State::CharExtra => ext_font::SetTextCharacterExtra(h, n) != i32::MIN,
                    State::RelAbs => true,
                    State::MapMode | State::Layout => return None,
                }
            }
            Op::Justify { extra, count } => ext_font::SetTextJustification(h, *extra, *count) != 0,
            Op::Point(Point::BrushOrg, p) => {
                let p = self.placed.as_ref().map_or(*p, |w| at(&w.device, *p));
                dc::SetBrushOrgEx(h, p.0, p.1, GuestPtr::null()) != 0
            }
            Op::ColorAdjust(b) => ext::SetColorAdjustment(h, start_of(b).cast()) != 0,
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
                !o.is_null() && !crate::SelectObject(h, o).is_null()
            }
            Op::SelectPalette(i) => {
                let o = self.object(*i);
                !o.is_null() && !dc::SelectPalette(h, o.into(), 1).is_null()
            }
            Op::SelectColorSpace(i) => {
                let o = self.object(*i);
                !o.is_null() && !crate::color::SetColorSpace(h, o.into()).is_null()
            }
            Op::Delete(i) | Op::DeleteColorSpace(i) => {
                // An EMF's first handle is the metafile's.
                if *i >= self.count() || *i == 0 && !self.wmf {
                    return Some(false);
                }
                let o = self.handle(*i);
                self.table.set(*i as usize, HGdiObj::NULL);
                !o.is_null() && crate::DeleteObject(o) != 0
            }
            Op::RealizePalette => dc::RealizePalette(h) != dc::GDI_ERROR,
            Op::PaletteEntries { index, start, entries, animate } => {
                let Some(pal) = self.palette(*index) else { return Some(false) };
                let n = (entries.len() / 4) as u32;
                let set = if *animate { ext::AnimatePalette } else { ext::SetPaletteEntries };
                set(pal, *start, n, start_of(entries).cast()) != 0
            }
            Op::ResizePalette(index, n) => {
                let Some(pal) = self.palette(*index) else { return Some(false) };
                ext::ResizePalette(pal, *n) != 0
            }
            _ => return None,
        })
    }

    /// The palette a record changes: one of the metafile's own.
    fn palette(&self, index: Option<u32>) -> Option<HPalette> {
        let h = match index {
            Some(0) => HGdiObj::NULL,
            Some(i) => self.handle(i),
            None => Some(current(self.hdc, OBJ_PAL)).filter(|&h| self.table.iter().any(|o| o == h))?,
        };
        (!h.is_null()).then(|| h.into())
    }

    /// The region of a record, to `f`: a new one, or the table's.
    fn with_region(&self, r: &Rgn, m: Option<&M>, f: impl FnOnce(HRgn) -> bool) -> bool {
        match r {
            Rgn::Index(i) => {
                let h = self.handle(*i);
                !h.is_null() && f(h.into())
            }
            Rgn::Data(b) => {
                let mut x: XForm = m.unwrap_or(&ONE).map(|v| v as f32);
                let m = if m.is_some() { GuestPtr::of(&mut x) } else { GuestPtr::null() };
                let made = Owned::new(ext::ExtCreateRegion(m, b.len() as u32, start_of(b).cast()));
                made.is_some_and(|rgn| f(rgn.get()))
            }
        }
    }

    fn select_clip(&self, r: Option<&Rgn>, mode: u32) -> bool {
        let h = self.hdc;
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
            _ => dc::SelectClipRgn(h, HRgn::NULL) != 0,
        }
    }

    /// What draws, or changes the DC in logical units.
    fn draw(&mut self, op: &Op) -> bool {
        let h = self.hdc;
        let done = match op {
            Op::Point(Point::MoveTo, p) => dc::MoveToEx(h, p.0, p.1, GuestPtr::null()),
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
                let (n, p) = (p.len() as u32, start_of_mut(&mut p).cast());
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
                let (p, n, c) = (start_of_mut(&mut p).cast(), c.len(), start_of_mut(&mut c));
                if *closed { ext::PolyPolygon(h, p, c, n as i32) } else { ext::PolyPolyline(h, p, c.cast(), n as u32) }
            }
            Op::PolyDraw(points, types) => {
                let Some(mut p) = long_points(points) else { return false };
                ext::PolyDraw(h, start_of_mut(&mut p).cast(), start_of(types), types.len() as i32)
            }
            // One outside the clip gives back no colour, and is no failure here.
            Op::SetPixel(p, color) => {
                dc::SetPixel(h, p.0, p.1, *color);
                1
            }
            Op::FloodFill { at, color, mode } => dc::ExtFloodFill(h, at.0, at.1, *color, *mode),
            Op::FillRgn(r, brush) => {
                let brush = self.object(*brush).into();
                return self.with_region(r, None, |r| dc::FillRgn(h, r, brush) != 0);
            }
            Op::FrameRgn(r, brush, size) => {
                let brush = self.object(*brush).into();
                return self.with_region(r, None, |r| dc::FrameRgn(h, r, brush, size.0, size.1) != 0);
            }
            Op::InvertRgn(r) => return self.with_region(r, None, |r| dc::InvertRgn(h, r) != 0),
            Op::PaintRgn(r) => return self.with_region(r, None, |r| dc::PaintRgn(h, r) != 0),
            Op::Gradient { vertices, mesh, count, mode } => {
                let n = (vertices.len() / 16) as u32;
                dc::GdiGradientFill(h, start_of(vertices).cast(), n, start_of(mesh).cast(), *count, *mode)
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
        let h = self.hdc;
        let mut rect = t.rect;
        let mut from = t.at;
        // TA_UPDATECP: the text is at the current position.
        if text::GetTextAlign(h) & 1 != 0 {
            let mut p = Default::default();
            dc::GetCurrentPositionEx(h, GuestPtr::of(&mut p));
            from = (p.x, p.y);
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
        let dx = if dx.is_empty() { GuestPtr::null() } else { start_of_mut(&mut dx) };
        let boxed = t.options & (ETO_OPAQUE | ETO_CLIPPED) != 0;
        let r = if boxed { GuestPtr::of(&mut rect).cast() } else { GuestPtr::null() };
        let (n, (x, y)) = (t.chars.len() as u32, t.at);
        let mut low = list();
        let units = match t.chars {
            Chars::Ansi(b) => return text::ExtTextOutA(h, x, y, t.options, r, start_of(b), n, dx) != 0,
            Chars::Wide(b) => b,
            Chars::Low(b) => {
                if !b.iter().all(|&c| append(&mut low, &[c, 0])) {
                    return false;
                }
                &low[..]
            }
        };
        text::ExtTextOutW(h, x, y, t.options, r, start_of(units).cast(), n, dx) != 0
    }

    // ------------------------------------------------------------ bitmaps

    fn blt(&mut self, b: &Blt) -> bool {
        let h = self.hdc;
        let Some(image) = &b.image else {
            if b.kind == BltKind::Blt {
                return crate::PatBlt(h, b.at.0, b.at.1, b.size.0, b.size.1, b.rop) != 0;
            }
            return b.kind == BltKind::Mask && self.masked(b, HDc::NULL, (0, 0));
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
        let src = source.hdc();
        let ((x, y), (w, hh)) = (b.at, b.size);
        let ((sx, sy), (sw, sh)) = (from, size);
        match b.kind {
            BltKind::Blt => crate::StretchBlt(h, x, y, w, hh, src, sx, sy, sw, sh, b.rop) != 0,
            BltKind::Alpha => dc::GdiAlphaBlend(h, x, y, w, hh, src, sx, sy, sw, sh, b.rop) != 0,
            BltKind::Transparent => dc::GdiTransparentBlt(h, x, y, w, hh, src, sx, sy, sw, sh, b.rop) != 0,
            BltKind::Mask => self.masked(b, src, from),
            BltKind::Plg(p) => {
                let mut p = p.map(|p| [p.0, p.1]);
                let Some((mask, (mx, my))) = Mask::of(b) else { return false };
                ext::PlgBlt(h, GuestPtr::of(&mut p).cast(), src, sx, sy, sw, sh, mask.get(), mx, my) != 0
            }
        }
    }

    fn masked(&self, b: &Blt, src: HDc, from: P) -> bool {
        let Some((mask, (mx, my))) = Mask::of(b) else { return false };
        let (x, y, w, h) = (b.at.0, b.at.1, b.size.0, b.size.1);
        dc::MaskBlt(self.hdc, x, y, w, h, src, from.0, from.1, mask.get(), mx, my, b.rop) != 0
    }

    fn stretch(&self, to: P, size: P, from: P, from_size: P, rop: u32, d: &Dib) -> bool {
        let (bits, info) = (start_of(d.bits), start_of(d.info).cast());
        let (w, hh, sw, sh) = (size.0, size.1, from_size.0, from_size.1);
        let n = crate::StretchDIBits(self.hdc, to.0, to.1, w, hh, from.0, from.1, sw, sh, bits, info, d.usage, rop);
        n != 0 && n as u32 != dc::GDI_ERROR
    }

    /// SetDIBitsToDevice, whose size is in pixels: the recorded device's, so
    /// that the image keeps its share of the picture (inferred).
    fn set_dibits(&mut self, to: P, from: P, size: P, band: (u32, u32), d: &Dib) -> bool {
        let (start, lines) = band;
        let Some(p) = self.placed.as_ref().filter(|_| !d.top_down || start == 0) else {
            let (w, h) = (size.0 as u32, size.1 as u32);
            let (bits, info, hdc) = (start_of(d.bits), start_of(d.info).cast(), self.hdc);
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

impl Drop for Player {
    fn drop(&mut self) {
        let h = self.hdc;
        if self.alone {
            return;
        }
        if self.placed.take().is_some() {
            dc::RestoreDC(h, -1 - self.depth);
            return;
        }
        // A WMF's other settings stay, as its calls would leave them (inferred).
        let [pen, brush, font, palette] = self.before;
        for o in [pen, brush, font] {
            crate::SelectObject(h, o);
        }
        dc::SelectPalette(h, palette.into(), 0);
    }
}

/// The HANDLETABLE of a metafile that is played. The objects that it still has go
/// with it.
#[derive(Debug)]
pub struct Table {
    block: HeapBlock,
    count: usize,
    wmf: bool,
}

impl Table {
    /// One of an EMF's `count` handles, of which the first is the metafile's.
    pub fn enhanced(count: u16, own: HEnhMetafile) -> Option<Table> {
        let count = usize::from(count.max(1));
        let t = Table { block: HeapBlock::new_zeroed(Table::size(count))?, count, wmf: false };
        t.handles().set(0, own.into());
        Some(t)
    }

    pub fn windows(count: u16) -> Option<Table> {
        let count = usize::from(count);
        Some(Table { block: HeapBlock::new_zeroed(Table::size(count.max(1)))?, count, wmf: true })
    }

    fn size(count: usize) -> u64 {
        (count * size_of::<HGdiObj>()) as u64
    }

    pub fn handles(&self) -> Handles {
        GuestSlice::new(self.block.start(), self.count)
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        let all = self.handles();
        for i in usize::from(!self.wmf)..self.count {
            let o = all.get(i);
            if !o.is_null() {
                all.set(i, HGdiObj::NULL);
                crate::DeleteObject(o);
            }
        }
    }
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

/// The mask of a record, which may have none.
struct Mask(Option<Owned<HBitmap>>);

impl Mask {
    /// The mask and the place in it; `None` when it cannot be made.
    fn of(b: &Blt) -> Option<(Mask, P)> {
        match &b.mask {
            None => Some((Mask(None), (0, 0))),
            Some((at, d)) => Some((Mask(Some(mono_bitmap(d)?)), *at)),
        }
    }

    fn get(&self) -> HBitmap {
        self.0.as_ref().map_or(HBitmap::NULL, Owned::get)
    }
}

/// A record's image in a DC to copy from.
#[derive(Debug)]
enum Source {
    Canvas(Canvas),
    /// A device's bitmap, selected into the DC, and what was before. The DC goes
    /// before the bitmap does.
    Device {
        dc: OwnDc,
        before: HGdiObj,
        _bitmap: Owned<HBitmap>,
    },
}

/// The bitmap of a record that has it as a device's.
fn device_bitmap(width: u32, height: u32, planes: u32, bpp: u32, bits: &[u8]) -> Option<Owned<HBitmap>> {
    Owned::new(host(op::GDI_CREATE_BITMAP, (width as i32, height as i32, planes, bpp, start_of(bits))).value())
}

impl Source {
    fn new(i: &Image, target: HDc) -> Option<Source> {
        match i {
            Image::Dib(d) => canvas(d, target).map(Source::Canvas),
            Image::Ddb { width, height, planes, bpp, bits } => {
                let bitmap = device_bitmap(*width, *height, *planes, *bpp, bits)?;
                let dc = OwnDc::new(host(op::GDI_CREATE_DC, (target,)).value())?;
                let before = dc.select(bitmap.get().into());
                Some(Source::Device { dc, before, _bitmap: bitmap })
            }
        }
    }

    fn hdc(&self) -> HDc {
        match self {
            Source::Canvas(c) => c.hdc(),
            Source::Device { dc, .. } => dc.get(),
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Source::Device { dc, before, .. } = self {
            dc.select(*before);
        }
    }
}

/// `d`'s pixels in 32 bits, those of a palette through `target`'s.
fn canvas(d: &Dib, target: HDc) -> Option<Canvas> {
    let (w, h) = (i32::try_from(d.width).ok()?, i32::try_from(d.height).ok()?);
    let mut c = Canvas::new(w, h, false)?;
    if d.bpp == 32 && d.compression == 0 {
        // As they are, the alpha with them.
        c.set(d.bits, d.top_down);
        return Some(c);
    }
    let hdc = c.hdc();
    if d.usage == DIB_PAL_COLORS {
        dc::SelectPalette(hdc, current(target, OBJ_PAL).into(), 0);
    }
    let (bits, info) = (start_of(d.bits), start_of(d.info).cast());
    let n = crate::SetDIBitsToDevice(hdc, 0, 0, d.width, d.height, 0, 0, 0, d.height, bits, info, d.usage);
    (n != 0).then_some(c)
}

/// The object a record describes; NULL for one that cannot be made. A record's
/// numbers are never taken for a handle or an address.
fn make(o: &Object) -> HGdiObj {
    const BS_NULL: u32 = 1;
    const BS_HATCHED: u32 = 2;
    match o {
        Object::Pen { style, width, color } => dc::CreatePen(*style as i32, *width, *color).into(),
        Object::ExtPen { style, width, brush, color, hatch, dib: _, dashes } => {
            let Some(mut dashes) = longs(dashes) else { return HGdiObj::NULL };
            // A pattern draws as its colour does (`ExtCreatePen`).
            let (kind, hatch) = match *brush {
                BS_NULL => (BS_NULL, 0),
                BS_HATCHED => (BS_HATCHED, *hatch),
                _ => (0, 0),
            };
            let mut b = LogBrush { style: kind, color: *color, hatch: hatch as Ptr };
            let n = dashes.len() as u32;
            let at = if n == 0 { GuestPtr::null() } else { start_of_mut(&mut dashes).cast() };
            dc::ExtCreatePen(*style, *width, GuestPtr::of(&mut b), n, at).into()
        }
        Object::Brush { style: 0, color, .. } => crate::CreateSolidBrush(*color).into(),
        Object::Brush { style: BS_NULL, .. } => crate::GetStockObject(5),
        Object::Brush { style: BS_HATCHED, color, hatch } => dc::CreateHatchBrush(*hatch as i32, *color).into(),
        Object::Brush { .. } => HGdiObj::NULL,
        Object::Pattern { image, mono } => {
            let bitmap = match image {
                Image::Dib(d) if *mono && d.bpp == 1 => mono_bitmap(d),
                Image::Dib(d) => {
                    return host_dc(x::DIB_PATTERN, (start_of(d.info), start_of(d.bits), d.usage)).told();
                }
                Image::Ddb { width, height, planes, bpp, bits } => device_bitmap(*width, *height, *planes, *bpp, bits),
            };
            bitmap.map_or(HGdiObj::NULL, |b| dc::CreatePatternBrush(b.get()).into())
        }
        Object::FontW(b) => text::CreateFontIndirectW(start_of(b).cast()).into(),
        Object::FontA(b) => font(b),
        Object::Palette(entries) => {
            let n = entries.len() / 4;
            let mut b = list();
            let head = 0x300 | (n as u32) << 16;
            if n == 0 || !append(&mut b, &head.to_le_bytes()) || !append(&mut b, entries) {
                return HGdiObj::NULL;
            }
            dc::CreatePalette(start_of(&b).cast()).into()
        }
        Object::Region(scans) => {
            let (mut rects, mut n) = (list(), 0u32);
            if zeroed(32).is_none_or(|b| !append(&mut rects, &b)) {
                return HGdiObj::NULL;
            }
            let mut around: Option<R> = None;
            for r in scans.rects() {
                around = Some(crate::record::union(around, r));
                n += 1;
                if !append(&mut rects, r.map(i32::to_le_bytes).as_flattened()) {
                    return HGdiObj::NULL;
                }
            }
            let mut put = |at: usize, v: u32| rects[at..at + 4].copy_from_slice(&v.to_le_bytes());
            for (i, v) in [32, 1, n, 16 * n].into_iter().enumerate() {
                put(4 * i, v);
            }
            for (i, v) in around.unwrap_or([0; 4]).into_iter().enumerate() {
                put(16 + 4 * i, v as u32);
            }
            ext::ExtCreateRegion(GuestPtr::null(), rects.len() as u32, start_of(&rects).cast()).into()
        }
        Object::ColorSpace { wide, data } => crate::color::create(data, *wide).into(),
    }
}

/// A WMF's Font object: five words, eight bytes and the face's name.
fn font(b: &[u8]) -> HGdiObj {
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
        return HGdiObj::NULL;
    }
    lf.resize(60, 0);
    text::CreateFontIndirectA(start_of(&lf).cast()).into()
}

// ------------------------------------------------------------ players in use

/// A player whose records a program's procedure gets, found by the handle table
/// that the procedure is given.
struct Seat {
    table: Handles,
    hdc: HDc,
    /// The TEB of the thread that plays a record with it, or 0.
    busy: u64,
    player: Option<Box<Player, ProcessHeap>>,
}

static SEATS: SpinLock<Option<List<Seat>>> = SpinLock::new(None);

fn seats<T>(f: impl FnOnce(&mut List<Seat>) -> T) -> T {
    SEATS.with(|s| f(s.get_or_insert_with(list)))
}

/// The player of the seat that `which` is, out of it, once no other thread plays
/// with it; `end`: and the seat gone.
fn leave(which: impl Fn(&Seat) -> bool, end: bool) -> Option<Box<Player, ProcessHeap>> {
    let me = ptr::teb();
    loop {
        let found = seats(|v| {
            let i = v.iter().position(&which)?;
            let seat = &mut v[i];
            let player = seat.player.take();
            if player.is_none() && seat.busy != me {
                return Some(Err(()));
            }
            seat.busy = me;
            if end {
                v.swap_remove(i);
            }
            Some(Ok(player))
        })?;
        match found {
            Ok(player) => return player,
            Err(()) => yield_now(),
        }
    }
}

/// A player that PlayEnhMetaFileRecord and PlayMetaFileRecord find while there is
/// this.
#[derive(Debug)]
pub struct Seated(Handles);

impl Seated {
    /// `None` without memory.
    pub fn new(p: Player) -> Option<Seated> {
        let (table, hdc) = (p.table, p.hdc);
        let p = guest_common::try_box!(p, ProcessHeap::new()).ok()?;
        let seat = Seat { table, hdc, busy: 0, player: Some(p) };
        seats(|s| push(s, seat)).then_some(Seated(table))
    }
}

impl Drop for Seated {
    fn drop(&mut self) {
        drop(leave(|s| s.table == self.0, true));
    }
}

/// Play `op`, of this DLL's own bytes, for a caller that has the handle table:
/// with the player it belongs to, or by itself.
pub fn play_record(hdc: HDc, table: Handles, wmf: bool, op: &Op) -> bool {
    let known = |s: &Seat| s.table.ptr() == table.ptr() && s.hdc == hdc;
    let held = NoStop::new();
    let Some(mut p) = leave(known, false) else {
        // The program's own table, which may be bad: nothing is held.
        drop(held);
        return Player::new(hdc, table, wmf, true).play(op);
    };
    let ok = p.play(op);
    let left = seats(|s| match s.iter_mut().find(|s| known(s)) {
        Some(seat) => {
            seat.busy = 0;
            seat.player = Some(p);
            None
        }
        None => Some(p),
    });
    drop(left);
    ok
}
