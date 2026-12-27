//! What is drawn on a metafile's DC, as records (P11, D1312). Every call to
//! the host goes through [`call`]: on a metafile's DC the host keeps the state
//! and says what drawing covered, and the call becomes a record here. A bitmap
//! is recorded without the host, which has no surface to draw it on.

use crate::convert::Converted;
use crate::imports::ProcessHeap;
use crate::picture::{
    Bytes, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, List, Mask, Pattern, append, grab,
    list, push, round, transform, zeroed,
};
use crate::ptr::{self, GuestPtr};
use crate::{raw, s};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::sync::SpinLock;
use metafile::dib::Dib;
use metafile::emf::{ETO_CLIPPED, ETO_OPAQUE, ETO_PDY, STOCK};
use metafile::op::{
    Arc, Blt, BltKind, Chars, Image, Ints, Object, Op, P, PathOp, Point, Points, Poly, R, Rgn, State, Text, Xform,
};
use metafile::{Writer, emf, emf_record, wmf, wmf_record, wmf_region};
use nt_types::window::{self as op, StretchDibits, gdi_dc as d, gdi_ext as x, gdi_text as t};

const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_BUSY: u32 = 170;
/// The handle types of a DC that records an EMF and of one for a WMF.
const EMF_DC: u64 = 0x21;
const WMF_DC: u64 = 0x66;
/// GetObjectType's answers.
pub const OBJ_PEN: u64 = 1;
pub const OBJ_BRUSH: u64 = 2;
const OBJ_PAL: u64 = 5;
pub const OBJ_FONT: u64 = 6;
const OBJ_REGION: u64 = 8;
const OBJ_EXTPEN: u64 = 11;
const OBJ_COLORSPACE: u64 = 14;
const DC_BRUSH: usize = 18;
const DC_PEN: usize = 19;
/// An empty rectangle, both corners within.
pub const NOTHING: R = [0, 0, -1, -1];
pub const GM_ADVANCED: u32 = 2;
const IDENTITY: Xform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// AD_*.
pub const COUNTERCLOCKWISE: u32 = 1;
pub const CLOCKWISE: u32 = 2;
/// The size of the font in EMR_EXTCREATEFONTINDIRECTW: a LogFontPanose.
const FONT_SIZE: usize = 320;
/// The colours an EMR_EOF is given at most.
const MAX_COLORS: usize = 1 << 12;

/// The host's value and its Win32 error.
pub type R2 = (u64, u32);

/// What the header says of the device the metafile is recorded for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reference {
    pub device: P,
    pub millimeters: P,
}

/// A metafile being recorded.
#[derive(Debug)]
pub struct Recorder {
    pub hdc: u64,
    pub wmf: bool,
    pub w: Writer<ProcessHeap>,
    /// The file's handle, or 0 for a metafile in memory.
    pub file: u64,
    pub reference: Reference,
    /// CreateEnhMetaFile's rectangle in 0.01 mm.
    pub frame: Option<R>,
    /// The description's length in characters.
    pub description: u32,
    /// What all records cover, in device units, both corners within.
    pub bounds: Option<R>,
    /// The handle each index stands for, 0 for a free one. An EMF's index 0
    /// is the metafile itself.
    slots: List<u64>,
    pub largest_table: usize,
    /// The PALETTEENTRYs realized.
    pub palette: Bytes,
    stock: [u64; 21],
    /// How often SaveDC was called and not undone.
    depth: i32,
    /// The arc direction on the device the records are in; 0 for unknown.
    direction: u32,
    /// The index and the colour of the object made for the DC brush and for the
    /// DC pen.
    dc_objects: [Option<(u32, u32)>; 2],
    /// Set while an enhanced metafile is converted to a Windows metafile.
    pub converting: Option<Converted>,
}

struct Slot {
    hdc: u64,
    /// The TEB of the thread that has the recorder out, or 0.
    busy: u64,
    recorder: Option<Box<Recorder, ProcessHeap>>,
}

static RECORDERS: SpinLock<Option<List<Slot>>> = SpinLock::new(None);
static LIVE: AtomicU32 = AtomicU32::new(0);

fn slots<R>(f: impl FnOnce(&mut List<Slot>) -> R) -> R {
    RECORDERS.with(|r| f(r.get_or_insert_with(list)))
}

fn dc_type(h: u64) -> u64 {
    (h >> 16) & 0x7F
}

pub fn is_meta(h: u64) -> bool {
    matches!(dc_type(h), EMF_DC | WMF_DC)
}

/// A recorder out of the table, back in it when this goes.
struct Held(Option<Box<Recorder, ProcessHeap>>);

impl Drop for Held {
    fn drop(&mut self) {
        let Some(r) = self.0.take() else { return };
        slots(|v| {
            if let Some(slot) = v.iter_mut().find(|s| s.hdc == r.hdc) {
                slot.busy = 0;
                slot.recorder = Some(r);
            }
        });
    }
}

/// The recorder of `hdc`: `Ok(None)` without one, and for the recorder's own
/// calls; an error while another thread has it.
fn hold(hdc: u64) -> Result<Option<Held>, u32> {
    let me = ptr::teb();
    slots(|v| {
        let Some(slot) = v.iter_mut().find(|s| s.hdc == hdc) else { return Ok(None) };
        match slot.recorder.take() {
            Some(r) => {
                slot.busy = me;
                Ok(Some(Held(Some(r))))
            }
            None if slot.busy == me => Ok(None),
            None => Err(ERROR_BUSY),
        }
    })
}

/// Run `f` on `hdc`'s recorder.
pub fn with<R>(hdc: u64, f: impl FnOnce(&mut Recorder) -> R) -> Option<R> {
    let mut h = hold(hdc).ok()??;
    h.0.as_mut().map(|r| f(r))
}

/// Begin to record on `r.hdc`; the recorder comes back without memory.
pub fn begin(r: Box<Recorder, ProcessHeap>) -> Result<(), Box<Recorder, ProcessHeap>> {
    slots(|v| {
        if v.try_reserve(1).is_err() {
            return Err(r);
        }
        v.push(Slot { hdc: r.hdc, busy: 0, recorder: Some(r) });
        LIVE.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })
}

/// The recorder of `hdc`, which records no more.
pub fn end(hdc: u64) -> Option<Box<Recorder, ProcessHeap>> {
    slots(|v| {
        let i = v.iter().position(|s| s.hdc == hdc && s.recorder.is_some())?;
        LIVE.fetch_sub(1, Ordering::Relaxed);
        v.swap_remove(i).recorder
    })
}

/// The DC a call draws on or changes.
fn target(operation: u32, args: &[u64]) -> u64 {
    match operation {
        op::GDI_DC | op::GDI_TEXT => args.get(1).copied().unwrap_or(0),
        op::GDI_STRETCH_DIBITS => GuestPtr::<StretchDibits>::new(args[0]).read().hdc,
        op::GDI_SELECT | op::GDI_PATBLT | op::GDI_BLT | op::GDI_SET_DIBITS | op::GDI_DELETE_DC => args[0],
        _ => 0,
    }
}

/// A call to the host, recorded when it is on a metafile's DC.
#[inline]
pub fn call(operation: u32, args: &[u64]) -> R2 {
    if LIVE.load(Ordering::Relaxed) == 0 { raw(operation, args) } else { recorded(operation, args) }
}

#[inline(never)]
fn recorded(operation: u32, args: &[u64]) -> R2 {
    let hdc = target(operation, args);
    if is_meta(hdc) {
        return match hold(hdc) {
            Ok(Some(mut h)) => match h.0.as_mut() {
                Some(r) => r.call(operation, args),
                None => raw(operation, args),
            },
            Ok(None) => raw(operation, args),
            Err(e) => (0, e),
        };
    }
    let r = raw(operation, args);
    if r.0 != 0 {
        let object = |f: &dyn Fn(&mut Recorder)| everyone(f);
        match (operation, args) {
            (op::GDI_DELETE, [h, ..]) => object(&|r| r.deleted(*h, false)),
            (op::GDI_DC, [x::DELETE_COLOR_SPACE, h, ..]) => object(&|r| r.deleted(*h, true)),
            (op::GDI_DC, [x::SET_PALETTE, h, start, n, entries, animate, ..]) => {
                object(&|r| r.palette_changed(*h, *start as u32, r_len(*n), *entries, *animate != 0));
            }
            (op::GDI_DC, [x::RESIZE_PALETTE, h, n, ..]) => object(&|r| r.palette_resized(*h, *n as u32)),
            _ => {}
        }
    }
    r
}

/// A palette's entries in bytes; it has no more than 1024.
fn r_len(n: u64) -> usize {
    4 * n.min(1024) as usize
}

/// Run `f` on each recorder this thread can have.
fn everyone(f: &dyn Fn(&mut Recorder)) {
    let mut i = 0;
    while let Some(hdc) = slots(|v| v.get(i).map(|s| s.hdc)) {
        with(hdc, |r| f(r));
        i += 1;
    }
}

/// A GDI_DC call to the host alone.
pub fn host(args: &[u64]) -> u64 {
    raw(op::GDI_DC, args).0
}

/// As [`host`], for a selector whose value carries [`d::OK`].
pub fn host_ok(args: &[u64]) -> Option<u32> {
    let v = host(args);
    (v & d::OK != 0).then_some(v as u32)
}

pub fn i(v: u64) -> i32 {
    v as i32
}

pub fn pt(a: &[u64]) -> P {
    (i(a[0]), i(a[1]))
}

fn rect(a: &[u64]) -> R {
    [i(a[0]), i(a[1]), i(a[2]), i(a[3])]
}

fn read_xform(at: u64) -> Xform {
    GuestPtr::<Xform>::new(at).read()
}

/// The object's GetObjectType, 0 for none.
pub fn object_type(h: u64) -> u64 {
    host(&[d::OBJECT_TYPE, h])
}

/// GetObject's bytes.
pub fn object(h: u64) -> Option<Bytes> {
    let n = raw(op::GDI_OBJECT, &[h, 0, 0, 0]).0;
    let mut b = zeroed(n as usize).filter(|b| !b.is_empty())?;
    let at = b.as_mut_ptr() as u64;
    (raw(op::GDI_OBJECT, &[h, n, at, 0]).0 != 0).then_some(b)
}

pub fn dword(b: &[u8], at: usize) -> u32 {
    metafile::Fields(b).u32(at).unwrap_or(0)
}

/// The region's RGNDATA.
pub fn region_data(h: u64) -> Option<Bytes> {
    let n = host(&[x::RGN_DATA, h, 0, 0]);
    let mut b = zeroed(n as usize).filter(|b| !b.is_empty())?;
    let at = b.as_mut_ptr() as u64;
    (host(&[x::RGN_DATA, h, n, at]) != 0).then_some(b)
}

/// The palette's entries.
pub fn palette_entries(h: u64) -> Option<Bytes> {
    let n = host(&[d::PALETTE_ENTRIES, h, 0, 0, 0]);
    let mut b = zeroed(r_len(n))?;
    let at = b.as_mut_ptr() as u64;
    host(&[d::PALETTE_ENTRIES, h, 0, n.min(1024), at]);
    Some(b)
}

/// A call that is not among those Learn lists for a Windows metafile's DC (the
/// error is inferred).
fn beyond_wmf(operation: u32, a: &[u64]) -> bool {
    operation == op::GDI_DC
        && match a[0] {
            x::PATH | x::BEZIER | x::POLYLINE_TO | x::POLY_DRAW | x::ARC_TO | x::ANGLE_ARC => true,
            d::WORLD | x::MODIFY_WORLD | d::ALPHA | d::TRANSPARENT | d::GRADIENT => true,
            d::MASK_BLT | x::PLG_BLT | x::SET_META | x::SELECT_COLOR_SPACE => true,
            x::POLY_POLY => a[5] == 0,
            d::STATE => a[2] == 3 && a[3] != 0,
            x::COLOR_ADJUST => a[3] != 0,
            x::VALUE => a[3] != 0 && matches!(a[2], x::VALUE_ARC_DIRECTION | x::VALUE_MITER | x::VALUE_ICM_MODE),
            _ => false,
        }
}

/// Whether the raster operation looks at the source.
fn needs_source(rop: u32) -> bool {
    (rop >> 16) & 0x33 != (rop >> 18) & 0x33
}

/// Around both rectangles.
pub fn union(a: Option<R>, b: R) -> R {
    a.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// What GDI draws of an object that is one pen: its two kinds, and brushes
/// and fonts, as a record has them.
pub fn describe<R>(h: u64, wide: bool, f: impl FnOnce(&Object) -> R) -> Option<R> {
    /// The pattern styles of a LOGBRUSH.
    const PATTERNS: core::ops::RangeInclusive<u32> = 3..=6;
    let kind = object_type(h);
    if kind == OBJ_PAL {
        return Some(f(&Object::Palette(&palette_entries(h)?)));
    }
    if kind == OBJ_COLORSPACE {
        const SIZE: usize = 588;
        let mut b = zeroed(SIZE)?;
        let at = b.as_mut_ptr() as u64;
        return (host(&[x::COLOR_SPACE_DATA, h, at, SIZE as u64]) != 0)
            .then(|| f(&Object::ColorSpace { wide: true, data: &b }));
    }
    let b = object(h)?;
    Some(match kind {
        OBJ_PEN => f(&Object::Pen { style: dword(&b, 0), width: dword(&b, 4) as i32, color: dword(&b, 12) }),
        OBJ_EXTPEN => {
            // EXTLOGPEN: the hatch is as wide as a pointer.
            let (count, entries) = if cfg!(target_pointer_width = "64") { (24, 28) } else { (20, 24) };
            let n = dword(&b, count) as usize;
            let dashes = Ints::new(b.get(entries..entries + 4 * n)?, false);
            let brush = Some(dword(&b, 8)).filter(|b| !PATTERNS.contains(b)).unwrap_or(0);
            f(&Object::ExtPen {
                style: dword(&b, 0),
                width: dword(&b, 4),
                brush,
                color: dword(&b, 12),
                hatch: if brush == 2 { dword(&b, 16) } else { 0 },
                dib: None,
                dashes,
            })
        }
        OBJ_BRUSH if PATTERNS.contains(&dword(&b, 0)) => {
            let p = Pattern::of(h)?;
            f(&Object::Pattern { image: Image::Dib(p.dib()?), mono: p.mono })
        }
        OBJ_BRUSH => f(&Object::Brush { style: dword(&b, 0), color: dword(&b, 4), hatch: dword(&b, 8) }),
        OBJ_FONT if wide => {
            let mut font = [0u8; FONT_SIZE];
            font[..92].copy_from_slice(b.get(..92)?);
            f(&Object::FontW(&font))
        }
        OBJ_FONT => {
            let (font, n) = crate::convert::font_a(&b, 1.0, 1.0)?;
            f(&Object::FontA(&font[..n]))
        }
        _ => return None,
    })
}

impl Recorder {
    pub fn new(hdc: u64, wmf: bool) -> Recorder {
        let mut stock = [0; 21];
        for (n, h) in stock.iter_mut().enumerate() {
            *h = raw(op::GDI_STOCK, &[n as u64]).0;
        }
        let mut slots = list();
        // The metafile's own index.
        let own = !wmf && push(&mut slots, u64::MAX);
        Recorder {
            hdc,
            wmf,
            w: Writer::new(ProcessHeap::new()),
            file: 0,
            reference: Reference::default(),
            frame: None,
            description: 0,
            bounds: None,
            slots,
            largest_table: usize::from(own),
            palette: list(),
            stock,
            depth: 0,
            direction: COUNTERCLOCKWISE,
            dc_objects: [None; 2],
            converting: None,
        }
    }

    fn call(&mut self, operation: u32, a: &[u64]) -> R2 {
        if self.converting.is_some()
            && let Some(r) = self.convert(operation, a)
        {
            return r;
        }
        if self.wmf && self.converting.is_none() && beyond_wmf(operation, a) {
            return (0, ERROR_NOT_SUPPORTED);
        }
        match operation {
            op::GDI_DC => self.dc_call(a),
            op::GDI_TEXT => self.text_call(a),
            op::GDI_SELECT => {
                let r = raw(operation, a);
                if r.0 != 0 {
                    self.selected(a[1]);
                }
                r
            }
            op::GDI_PATBLT => {
                let r = raw(operation, a);
                if r.0 != 0 {
                    self.emit(&Op::Blt(pattern_blt(a)));
                }
                r
            }
            op::GDI_BLT => {
                let from_size = if a[11] != 0 { pt(&a[8..]) } else { pt(&a[3..]) };
                self.blt(BltKind::Blt, pt(&a[1..]), pt(&a[3..]), a[10] as u32, (a[5], pt(&a[6..]), from_size), None)
            }
            op::GDI_SET_DIBITS => self.set_dibits(a),
            op::GDI_STRETCH_DIBITS => self.stretch_dibits(a),
            _ => raw(operation, a),
        }
    }

    /// Write `op`, with what it covers when it draws.
    pub fn emit(&mut self, op: &Op) {
        if self.converting.is_some() {
            return self.emit_converted(op);
        }
        if self.wmf {
            wmf_record(&mut self.w, op);
            return;
        }
        let b = if draws(op) { self.covered() } else { NOTHING };
        emf_record(&mut self.w, op, b);
    }

    /// The device rectangle covered since this was asked last.
    pub fn area(&mut self) -> Option<R> {
        let mut r: R = [0; 4];
        (host(&[x::META_COVER, self.hdc, 0, 0, ptr::addr_of(&mut r)]) == 1).then_some(r)
    }

    /// The same for a record's bounds: both corners within.
    fn covered(&mut self) -> R {
        let Some(r) = self.area() else { return NOTHING };
        let r = [r[0], r[1], r[2] - 1, r[3] - 1];
        self.bounds = Some(union(self.bounds, r));
        r
    }

    /// `points` are covered (logical units).
    pub fn cover(&self, points: &mut [P]) {
        let (at, n) = (points.as_mut_ptr() as u64, points.len() as u64);
        host(&[x::META_COVER, self.hdc, at, n, 0]);
    }

    /// The rectangle from `at` on is covered, its far edges left out: a PatBlt
    /// covers that, and draws nothing on this DC.
    pub fn cover_area(&self, at: P, size: P) -> R2 {
        const BLACKNESS: u64 = 0x42;
        raw(op::GDI_PATBLT, &[self.hdc, s(at.0), s(at.1), s(size.0), s(size.1), BLACKNESS])
    }

    // ------------------------------------------------------------ objects

    /// The index of the object `h`, which gets a record when it has none.
    pub fn index(&mut self, h: u64) -> Option<u32> {
        match self.stock.iter().position(|&s| s == h && h != 0) {
            // These two have the DC's own colour, which no record sets.
            Some(n @ (DC_BRUSH | DC_PEN)) => return self.dc_object(n == DC_PEN),
            Some(n) if !self.wmf => return Some(STOCK | n as u32),
            _ => {}
        }
        if let Some(n) = self.slots.iter().position(|&s| s == h && h != 0) {
            return Some(n as u32);
        }
        let n = self.reserve(h)?;
        let (wmf, w) = (self.wmf, &mut self.w);
        let made = describe(h, !wmf, |o| {
            if wmf { wmf_record(w, &Op::Create(None, *o)) } else { emf_record(w, &Op::Create(Some(n), *o), NOTHING) }
        });
        if made != Some(true) {
            self.slots[n as usize] = 0;
            return None;
        }
        Some(n)
    }

    /// The lowest free index, for `h`.
    pub fn reserve(&mut self, h: u64) -> Option<u32> {
        let n = match self.slots.iter().position(|&s| s == 0) {
            Some(n) => n,
            // The header counts the handles in 16 bits.
            None if self.slots.len() < usize::from(u16::MAX) && push(&mut self.slots, 0) => self.slots.len() - 1,
            None => return None,
        };
        self.slots[n] = h;
        self.largest_table = self.largest_table.max(self.slots.len());
        Some(n as u32)
    }

    fn free(&mut self, n: u32) {
        self.emit(&Op::Delete(n));
        self.slots[n as usize] = 0;
    }

    /// The object of the DC brush's or the DC pen's colour now.
    fn dc_object(&mut self, pen: bool) -> Option<u32> {
        let color = host_ok(&[d::STATE, self.hdc, if pen { 6 } else { 5 }, 0, 0])?;
        let was = self.dc_objects[usize::from(pen)];
        if let Some((n, _)) = was.filter(|w| w.1 == color) {
            return Some(n);
        }
        // No handle has this value.
        let n = self.reserve(u64::MAX - 1 - u64::from(pen))?;
        let o =
            if pen { Object::Pen { style: 0, width: 0, color } } else { Object::Brush { style: 0, color, hatch: 0 } };
        self.emit(&Op::Create((!self.wmf).then_some(n), o));
        self.dc_objects[usize::from(pen)] = Some((n, color));
        if let Some((was, _)) = was {
            let (kind, stock) = if pen { (OBJ_PEN, DC_PEN) } else { (OBJ_BRUSH, DC_BRUSH) };
            if host(&[d::CURRENT_OBJECT, self.hdc, kind]) == self.stock[stock] {
                self.emit(&Op::Select(n));
            }
            self.free(was);
        }
        Some(n)
    }

    /// SelectObject put `h` into the DC.
    fn selected(&mut self, h: u64) {
        match object_type(h) {
            OBJ_REGION => self.select_clip(h, 5),
            _ => match self.index(h) {
                Some(n) => self.emit(&Op::Select(n)),
                None => self.w.fail(),
            },
        }
    }

    fn deleted(&mut self, h: u64, color_space: bool) {
        if self.converting.is_none()
            && let Some(n) = self.slots.iter().position(|&s| s == h && h != 0)
        {
            self.emit(&if color_space { Op::DeleteColorSpace(n as u32) } else { Op::Delete(n as u32) });
            self.slots[n] = 0;
        }
    }

    /// `h`'s index when its records are to follow a change of it: a WMF has
    /// them for the palette that is selected.
    fn palette_index(&self, h: u64) -> Option<Option<u32>> {
        let n = self.slots.iter().position(|&s| s == h && h != 0)?;
        if !self.wmf {
            return Some(Some(n as u32));
        }
        (host(&[d::CURRENT_OBJECT, self.hdc, OBJ_PAL]) == h).then_some(None)
    }

    fn palette_changed(&mut self, h: u64, start: u32, len: usize, entries: u64, animate: bool) {
        if let Some(index) = self.palette_index(h) {
            let entries = ptr::bytes(entries, len);
            self.emit(&Op::PaletteEntries { index, start, entries, animate: animate && self.wmf });
        }
    }

    fn palette_resized(&mut self, h: u64, n: u32) {
        if let Some(index) = self.palette_index(h) {
            self.emit(&Op::ResizePalette(index, n));
        }
    }

    /// The colours of the selected palette join the metafile's.
    fn realized(&mut self) {
        let h = host(&[d::CURRENT_OBJECT, self.hdc, OBJ_PAL]);
        let Some(entries) = palette_entries(h).filter(|_| h != self.stock[15] && !self.wmf) else { return };
        for e in entries.as_chunks::<4>().0 {
            let e = [e[0], e[1], e[2], 0];
            if self.palette.len() < 4 * MAX_COLORS && !self.palette.as_chunks::<4>().0.contains(&e) {
                append(&mut self.palette, &e);
            }
        }
    }

    // ------------------------------------------------------------ the DC's calls

    fn dc_call(&mut self, a: &[u64]) -> R2 {
        match a[0] {
            d::PIXEL if a[4] != 0 => {
                let (at, color) = (pt(&a[2..]), a[5] as u32);
                let r = host_ok(&[x::NEAREST_COLOR, self.hdc, u64::from(color)]).unwrap_or(color);
                self.cover(&mut [at]);
                self.emit(&Op::SetPixel(at, color));
                return (d::OK | u64::from(r), 0);
            }
            d::FLOOD => {
                let at = pt(&a[2..]);
                self.cover(&mut [at]);
                self.emit(&Op::FloodFill { at, color: a[4] as u32, mode: a[5] as u32 });
                return (1, 0);
            }
            d::ALPHA | d::TRANSPARENT => {
                let kind = if a[0] == d::ALPHA { BltKind::Alpha } else { BltKind::Transparent };
                let source = (a[6], pt(&a[7..]), pt(&a[9..]));
                return self.blt(kind, pt(&a[2..]), pt(&a[4..]), a[11] as u32, source, None);
            }
            d::GRADIENT => return self.gradient(a),
            d::MASK_BLT => {
                let size = (i(a[2]), (a[2] >> 32) as i32);
                let mask = (a[8] != 0).then(|| (a[8], pt(&a[9..])));
                return self.blt(BltKind::Mask, pt(&a[3..]), size, a[11] as u32, (a[5], pt(&a[6..]), size), mask);
            }
            x::PLG_BLT => {
                if a[2] == 0 {
                    return (0, ERROR_INVALID_PARAMETER);
                }
                let p = GuestPtr::<[i32; 6]>::new(a[2]).read();
                let p = [(p[0], p[1]), (p[2], p[3]), (p[4], p[5])];
                let mask = (a[8] != 0).then(|| (a[8], pt(&a[9..])));
                let source = (a[3], pt(&a[4..]), pt(&a[6..]));
                return self.blt(BltKind::Plg(p), (0, 0), (0, 0), metafile::emf::SRCCOPY, source, mask);
            }
            // Which way round goes before the shapes.
            d::SHAPE | d::ARC | x::ARC_TO => self.point_the_way(),
            d::RGN_PAINT if a[2] < 2 && self.index(a[4]).is_none() => return (0, ERROR_INVALID_HANDLE),
            d::SELECT_PALETTE | x::SELECT_COLOR_SPACE => {
                let r = raw(op::GDI_DC, a);
                if r.0 != 0 {
                    match self.index(a[2]) {
                        Some(n) if a[0] == d::SELECT_PALETTE => self.emit(&Op::SelectPalette(n)),
                        Some(n) => self.emit(&Op::SelectColorSpace(n)),
                        None => self.w.fail(),
                    }
                }
                return r;
            }
            _ => {}
        }
        let r = raw(op::GDI_DC, a);
        if r.0 != 0 {
            self.dc_done(a, r.0);
        }
        r
    }

    /// The record of a call that succeeded with `value`.
    fn dc_done(&mut self, a: &[u64], value: u64) {
        let hdc = self.hdc;
        let op = match a[0] {
            d::STATE if a[3] != 0 => {
                let state = match a[2] {
                    0 => State::Rop2,
                    1 => State::StretchMode,
                    2 => State::PolyFill,
                    4 => State::Layout,
                    7 => State::MapMode,
                    n @ (5 | 6) => {
                        if self.dc_objects[n as usize - 5].is_some() {
                            self.dc_object(n == 6);
                        }
                        return;
                    }
                    _ => return,
                };
                Op::State(state, a[4] as u32)
            }
            d::POINT => {
                let point = match a[2] {
                    0 => Point::ViewportOrg,
                    1 => Point::WindowOrg,
                    2 if self.wmf => Point::OffsetWindowOrg,
                    3 => Point::BrushOrg,
                    4 => Point::MoveTo,
                    5 if self.wmf => Point::OffsetViewportOrg,
                    // An EMF has records for the whole value only.
                    2 => return self.origin(Point::WindowOrg, 1),
                    _ => return self.origin(Point::ViewportOrg, 0),
                };
                Op::Point(point, pt(&a[3..]))
            }
            d::EXTENT => match (a[3], a[2] != 0) {
                (1, true) => Op::Point(Point::WindowExt, pt(&a[4..])),
                (1, false) => Op::Point(Point::ViewportExt, pt(&a[4..])),
                (2, window) => Op::Scale { window, num: pt(&a[4..]), den: pt(&a[6..]) },
                _ => return,
            },
            d::WORLD => Op::World(read_xform(a[2])),
            x::MODIFY_WORLD => {
                /// MWT_IDENTITY, which reads no XFORM.
                const MWT_IDENTITY: u64 = 1;
                let m = if a[2] == MWT_IDENTITY { IDENTITY } else { read_xform(a[3]) };
                Op::ModifyWorld(m, a[2] as u32)
            }
            d::SAVE => {
                self.depth = value as i32;
                Op::Save
            }
            d::RESTORE => {
                let to = if i(a[2]) > 0 { i(a[2]) - 1 } else { self.depth.saturating_add(i(a[2])) };
                let back = to - self.depth;
                self.depth = to;
                self.direction = 0;
                Op::Restore(back)
            }
            d::SELECT_CLIP => return self.select_clip(a[2], a[3] as u32),
            d::CLIP_RECT if a[6] != 0 => Op::ExcludeClip(rect(&a[2..])),
            d::CLIP_RECT => Op::IntersectClip(rect(&a[2..])),
            x::OFFSET_CLIP => Op::OffsetClip(pt(&a[2..])),
            x::SET_META => Op::MetaRgn,
            x::PATH => match path_op(a[2]) {
                Some(p) => Op::Path(p),
                None if a[2] == x::path::SELECT_CLIP => Op::SelectClipPath(a[3] as u32),
                None => return,
            },
            d::LINE_TO => Op::LineTo(pt(&a[2..])),
            d::POLY => Op::Poly(if a[4] != 0 { Poly::Polygon } else { Poly::Line }, points(a[2], a[3])),
            x::BEZIER => Op::Poly(if a[4] != 0 { Poly::BezierTo } else { Poly::Bezier }, points(a[2], a[3])),
            x::POLYLINE_TO => Op::Poly(Poly::LineTo, points(a[2], a[3])),
            x::POLY_DRAW => Op::PolyDraw(points(a[2], a[4]), ptr::bytes(a[3], a[4] as usize)),
            x::POLY_POLY => {
                let counts = Ints::new(ptr::bytes(a[3], 4 * a[4] as usize), false);
                let n = counts.iter().map(|c| u64::from(c.unsigned_abs())).sum();
                Op::PolyPoly { closed: a[5] != 0, counts, points: points(a[2], n) }
            }
            d::SHAPE => {
                let r = self.boxed(rect(&a[3..]));
                match a[2] {
                    0 => Op::Rectangle(r),
                    1 => Op::RoundRect(r, pt(&a[7..])),
                    _ => Op::Ellipse(r),
                }
            }
            d::ARC => {
                let kind = [Arc::Arc, Arc::Chord, Arc::Pie][a[2].min(2) as usize];
                Op::Arc(kind, self.boxed(rect(&a[3..])), pt(&a[7..]), pt(&a[9..]))
            }
            x::ARC_TO => Op::Arc(Arc::To, self.boxed(rect(&a[2..])), pt(&a[6..]), pt(&a[8..])),
            x::ANGLE_ARC => {
                let angle = |v: u64| f32::from_bits(v as u32);
                Op::AngleArc { center: pt(&a[2..]), radius: a[4] as u32, start: angle(a[5]), sweep: angle(a[6]) }
            }
            d::RGN_PAINT => return self.paint_region(a),
            d::REALIZE => {
                self.realized();
                Op::RealizePalette
            }
            x::VALUE if a[3] != 0 => match a[2] {
                x::VALUE_MITER => Op::State(State::MiterLimit, a[4] as u32),
                x::VALUE_CHAR_EXTRA => Op::State(State::CharExtra, a[4] as u32),
                x::VALUE_MAPPER => Op::State(State::MapperFlags, a[4] as u32),
                x::VALUE_ICM_MODE => Op::State(State::IcmMode, a[4] as u32),
                x::VALUE_JUSTIFY => Op::Justify { extra: i(a[4]), count: i(a[5]) },
                _ => return,
            },
            x::COLOR_ADJUST if a[3] != 0 => Op::ColorAdjust(ptr::bytes(a[2], 24)),
            _ => return,
        };
        debug_assert_eq!(self.hdc, hdc);
        self.emit(&op);
    }

    fn origin(&mut self, k: Point, which: u64) {
        let mut p = [0i32; 2];
        host(&[d::GET_POINT, self.hdc, which, ptr::addr_of(&mut p)]);
        self.emit(&Op::Point(k, (p[0], p[1])));
    }

    /// Which way round arcs go on the device now: AD_*.
    pub fn way(&self) -> u32 {
        let value = |which| host_ok(&[x::VALUE, self.hdc, which, 0, 0]).unwrap_or(0);
        match (value(x::VALUE_PLAYED_DIRECTION), self.mode()) {
            // In logical space (native run r1 of the base API packages,
            // 51923981536): a transform that mirrors turns it round.
            (0, GM_ADVANCED) => {
                let m = transform(self.hdc, x::WORLD_TO_DEVICE).unwrap_or(IDENTITY);
                let own = value(x::VALUE_ARC_DIRECTION);
                if m[0] * m[3] - m[1] * m[2] < 0.0 { COUNTERCLOCKWISE + CLOCKWISE - own } else { own }
            }
            (0, _) => value(x::VALUE_ARC_DIRECTION),
            (played, _) => played,
        }
    }

    /// A record of the arcs' direction, when the last one has another.
    fn point_the_way(&mut self) {
        let now = if self.wmf { self.direction } else { self.way() };
        if now != self.direction {
            self.direction = now;
            self.emit(&Op::State(State::ArcDirection, now));
        }
    }

    pub fn mode(&self) -> u32 {
        host_ok(&[d::STATE, self.hdc, 3, 0, 0]).unwrap_or(1)
    }

    /// A rectangle as an EMF has it: a record's box has its right and bottom
    /// edges within, which GM_COMPATIBLE leaves out (Learn, SetGraphicsMode).
    /// A device pixel is taken from the edge on the device's far side, so that
    /// playing the record in GM_ADVANCED draws the same pixels.
    fn boxed(&self, r: R) -> R {
        if self.wmf || self.mode() == GM_ADVANCED {
            return r;
        }
        let mut dev = [r[0], r[1], r[2], r[3]];
        let at = ptr::addr_of(&mut dev);
        host(&[x::LP_TO_DP, self.hdc, at, 2]);
        let (fx, fy) = (dev[0] <= dev[2], dev[1] <= dev[3]);
        for (far, a, b) in [(fx, 0, 2), (fy, 1, 3)] {
            if dev[a] != dev[b] {
                dev[if far { b } else { a }] -= 1;
            }
        }
        host(&[d::DP_TO_LP, self.hdc, at, 2]);
        let pick = |far: bool, a: usize, b: usize| if far { (r[a], dev[b]) } else { (dev[a], r[b]) };
        let ((l, right), (t, bottom)) = (pick(fx, 0, 2), pick(fy, 1, 3));
        [l, t, right, bottom]
    }

    /// The region `h`'s bytes to `f` as this format's records name a region: a
    /// WMF has an object for it, which goes afterwards.
    fn with_region(&mut self, h: u64, f: impl FnOnce(&mut Recorder, Rgn)) {
        let Some(b) = region_data(h) else { return self.w.fail() };
        if !self.wmf {
            return f(self, Rgn::Data(&b));
        }
        let Some(n) = self.reserve(u64::MAX) else { return self.w.fail() };
        if !wmf_region(&mut self.w, &b) {
            self.slots[n as usize] = 0;
            return self.w.fail();
        }
        f(self, Rgn::Index(n));
        self.free(n);
    }

    fn select_clip(&mut self, h: u64, mode: u32) {
        /// RGN_COPY.
        const COPY: u32 = 5;
        if h == 0 {
            return self.emit(&Op::SelectClip(None, COPY));
        }
        if !self.wmf || mode == COPY {
            return self.with_region(h, |r, rgn| r.emit(&Op::SelectClip(Some(rgn), mode)));
        }
        // A WMF knows no combination: the clip that came of it.
        let clip = raw(op::GDI_RECT_RGN, &[0, 0, 0, 0]).0;
        if host_ok(&[d::GET_CLIP, self.hdc, clip]) == Some(1) {
            self.with_region(clip, |r, rgn| r.emit(&Op::SelectClip(Some(rgn), COPY)));
        }
        crate::DeleteObject(nt_types::narrow(clip));
    }

    fn paint_region(&mut self, a: &[u64]) {
        let (how, size) = (a[2], pt(&a[5..]));
        let brush = if how < 2 { self.index(a[4]).unwrap_or(0) } else { 0 };
        self.with_region(a[3], |r, rgn| {
            r.emit(&match how {
                0 => Op::FillRgn(rgn, brush),
                1 => Op::FrameRgn(rgn, brush, size),
                2 => Op::PaintRgn(rgn),
                _ => Op::InvertRgn(rgn),
            });
        });
    }

    // ------------------------------------------------------------ bitmaps

    /// A copy from the DC, the place and the size `source` has. Only the
    /// target's rectangle goes to the host.
    fn blt(&mut self, kind: BltKind, at: P, size: P, rop: u32, source: (u64, P, P), mask: Option<(u64, P)>) -> R2 {
        let (src, from, from_size) = source;
        let sourced = match kind {
            BltKind::Blt => needs_source(rop),
            // ROP4: either half may ask for it.
            BltKind::Mask => needs_source(rop) || needs_source(rop >> 8),
            _ => true,
        };
        let r = match kind {
            BltKind::Plg(p) => {
                let far = |a: i32, b: i32, c: i32| b.saturating_add(c).saturating_sub(a);
                self.cover(&mut [p[0], p[1], p[2], (far(p[0].0, p[1].0, p[2].0), far(p[0].1, p[1].1, p[2].1))]);
                (1, 0)
            }
            _ => self.cover_area(at, size),
        };
        if r.0 == 0 {
            return r;
        }
        let colors = [0, 1].map(|n| raw(op::GDI_TEXT, &[t::STATE, self.hdc, n, 0, 0]).0 as u32);
        let picture = match sourced.then(|| grab(src, from, from_size, colors)).transpose() {
            Ok(p) => p,
            Err(e) => return self.refused(e),
        };
        let bits = match mask.map(|(h, _)| Mask::new(h)).transpose() {
            Ok(m) => m,
            Err(e) => return self.refused(e),
        };
        let bk = if sourced { raw(op::GDI_TEXT, &[t::STATE, src, 1, 0, 0]).0 as u32 } else { 0 };
        self.emit(&Op::Blt(Blt {
            kind,
            at,
            size,
            rop,
            from: (0, 0),
            from_size: picture.as_ref().map_or((0, 0), |p| (p.w, p.h)),
            xform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            bk,
            image: picture.as_ref().and_then(|p| p.dib()).map(Image::Dib),
            mask: bits.as_ref().and_then(|m| m.dib()).zip(mask).map(|(d, (_, at))| (at, d)),
        }));
        (1, 0)
    }

    /// Nothing is drawn: what was covered for it is forgotten.
    fn refused(&mut self, e: u32) -> R2 {
        self.area();
        (0, e)
    }

    fn gradient(&mut self, a: &[u64]) -> R2 {
        /// GRADIENT_FILL_TRIANGLE, the largest mode.
        const TRIANGLE: u64 = 2;
        let (nv, nm, mode) = (a[3], a[5], a[6]);
        let mesh_len = nm.saturating_mul(if mode == TRIANGLE { 12 } else { 8 });
        if a[2] == 0 || a[4] == 0 || mode > TRIANGLE || nv == 0 || nm == 0 || nv.max(mesh_len) > 1 << 24 {
            return (0, ERROR_INVALID_PARAMETER);
        }
        let (vertices, mesh) = (ptr::bytes(a[2], 16 * nv as usize), ptr::bytes(a[4], mesh_len as usize));
        if mesh.as_chunks::<4>().0.iter().any(|&i| u64::from(u32::from_le_bytes(i)) >= nv) {
            return (0, ERROR_INVALID_PARAMETER);
        }
        let around = vertices.as_chunks::<16>().0.iter().fold(None, |r, v| {
            let p = (dword(v, 0) as i32, dword(v, 4) as i32);
            Some(union(r, [p.0, p.1, p.0, p.1]))
        });
        let r = around.unwrap_or(NOTHING);
        self.cover_area((r[0], r[1]), (r[2].saturating_sub(r[0]), r[3].saturating_sub(r[1])));
        self.emit(&Op::Gradient { vertices, mesh, count: nm as u32, mode: mode as u32 });
        (1, 0)
    }

    fn set_dibits(&mut self, a: &[u64]) -> R2 {
        let (at, size, from) = (pt(&a[1..]), pt(&a[3..]), pt(&a[5..]));
        let (start, lines, usage) = (a[7] as u32, a[8] as u32, a[11] as u32);
        let Some(dib) = guest_dib(a[10], a[9], usage, lines) else { return (0, ERROR_INVALID_PARAMETER) };
        // The size is in pixels.
        let mut p = [at, (0, 0)];
        let points = ptr::addr_of(&mut p);
        host(&[x::LP_TO_DP, self.hdc, points, 1]);
        p[1] = (p[0].0.saturating_add(size.0 - 1), p[0].1.saturating_add(size.1 - 1));
        host(&[d::DP_TO_LP, self.hdc, points, 2]);
        self.cover(&mut p);
        self.emit(&Op::SetDibits { at, from, size, start, lines, dib });
        (u64::from(lines.min(dib.height)), 0)
    }

    fn stretch_dibits(&mut self, a: &[u64]) -> R2 {
        let v = GuestPtr::<StretchDibits>::new(a[0]).read();
        let (at, size) = ((i(v.x), i(v.y)), (i(v.width), i(v.height)));
        let (from, from_size) = ((i(v.src_x), i(v.src_y)), (i(v.src_width), i(v.src_height)));
        let rop = v.rop as u32;
        if !needs_source(rop) {
            let r = raw(op::GDI_PATBLT, &[self.hdc, v.x, v.y, v.width, v.height, v.rop]);
            if r.0 != 0 {
                self.emit(&Op::Blt(pattern_blt(&[self.hdc, v.x, v.y, v.width, v.height, v.rop])));
            }
            return r;
        }
        let Some(dib) = guest_dib(v.info, v.bits, v.usage as u32, u32::MAX) else {
            return (0, ERROR_INVALID_PARAMETER);
        };
        let r = self.cover_area(at, size);
        if r.0 == 0 {
            return r;
        }
        self.emit(&Op::StretchDib { at, size, from, from_size, rop, dib });
        (u64::from(dib.height), 0)
    }

    // ------------------------------------------------------------ text

    fn text_call(&mut self, a: &[u64]) -> R2 {
        let r = raw(op::GDI_TEXT, a);
        match a[0] {
            t::OUT if r.0 != 0 => self.text(a),
            t::STATE if a[3] != 0 && r.1 == 0 => {
                let state = match a[2] {
                    0 => State::TextColor,
                    1 => State::BkColor,
                    2 => State::BkMode,
                    _ => State::TextAlign,
                };
                self.emit(&Op::State(state, a[4] as u32));
            }
            _ => {}
        }
        r
    }

    /// `[OUT, hdc, x, y, options, rect*, text*, n, dx*]`.
    fn text(&mut self, a: &[u64]) {
        let options = a[4] as u32;
        let boxed = a[5] != 0 && options & (ETO_OPAQUE | ETO_CLIPPED) != 0;
        let n = a[7] as usize;
        let units = ptr::bytes(if n == 0 { ptr::addr_of(&mut 0u16) } else { a[6] }, 2 * n);
        let each = if options & ETO_PDY != 0 { 2 } else { 1 };
        let mut own = list();
        let extra = if self.wmf { 0 } else { host_ok(&[x::VALUE, self.hdc, x::VALUE_CHAR_EXTRA, 0, 0]).unwrap_or(0) };
        let dx = if a[8] != 0 && extra != 0 {
            // SetTextCharacterExtra adds to lpDx (D1404), and an EMF has no
            // record for it.
            for (j, d) in ptr::bytes(a[8], 4 * each * n).as_chunks::<4>().0.iter().enumerate() {
                let more = if j % each == 0 { extra as i32 } else { 0 };
                if !append(&mut own, &i32::from_le_bytes(*d).saturating_add(more).to_le_bytes()) {
                    return self.w.fail();
                }
            }
            &own[..]
        } else if a[8] != 0 {
            ptr::bytes(a[8], 4 * each * n)
        } else if self.wmf && self.converting.is_none() {
            // Without them the text is spaced again when it is played.
            &[]
        } else {
            if !advances(self.hdc, a[6], n, &mut own) {
                return self.w.fail();
            }
            &own[..]
        };
        let mut narrowed = list();
        let mut dx = (!dx.is_empty()).then(|| Ints::new(dx, false));
        let chars = if self.wmf {
            if !crate::convert::to_ansi(units, &mut narrowed) {
                return self.w.fail();
            }
            // Characters of two bytes have no advances of their own there.
            dx = dx.filter(|d| d.len() == each * narrowed.len());
            Chars::Ansi(&narrowed)
        } else {
            Chars::Wide(units)
        };
        self.emit(&Op::Text(Text {
            at: pt(&a[2..]),
            options: if boxed { options } else { options & !(ETO_OPAQUE | ETO_CLIPPED) },
            rect: if boxed { crate::dc::rect(a[5]) } else { [0; 4] },
            chars,
            dx,
            mode: self.mode(),
            scale: self.scale(),
        }));
    }

    /// EMREXTTEXTOUT's exScale and eyScale: from page units to 0.01 mm.
    fn scale(&self) -> (f32, f32) {
        let m = transform(self.hdc, x::PAGE_TO_DEVICE).unwrap_or([1.0; 6]);
        let Reference { device, millimeters } = self.reference;
        let of = |m: f32, mm: i32, px: i32| (m.abs() * 100.0 * mm as f32) / px.max(1) as f32;
        (of(m[0], millimeters.0, device.0), of(m[3], millimeters.1, device.1))
    }
}

/// Each character's advance, as four bytes each. Characters drawn as one
/// glyph share its advance: they are drawn one by one with advances.
pub fn advances(hdc: u64, text: u64, n: usize, out: &mut Bytes) -> bool {
    if n == 0 {
        return true;
    }
    let extent = |from: usize, n: usize, ends: u64| {
        let mut size = [0i32; 2];
        let at = text + 2 * from as u64;
        let args = [t::EXTENT, hdc, at, n as u64, s(-1), 0, ends, ptr::addr_of(&mut size)];
        (raw(op::GDI_TEXT, &args).0 != 0).then_some(size[0])
    };
    let Some(mut ends) = zeroed(4 * n) else { return false };
    if extent(0, n, ends.as_mut_ptr() as u64).is_none() || out.try_reserve(4 * n).is_err() {
        return false;
    }
    let ends = ends.as_chunks::<4>().0;
    let advance = |j: usize| {
        let end = |j: usize| i32::from_le_bytes(ends[j]);
        end(j).wrapping_sub(if j == 0 { 0 } else { end(j - 1) })
    };
    // The second half of a surrogate pair is no character.
    let half = |j: usize| (0xDC00..0xE000).contains(&GuestPtr::<u16>::new(text).add(j).read());
    let mut start = 0;
    while start < n {
        let end = (start + 1..n).find(|&j| advance(j) != 0).unwrap_or(n);
        let own = |j: usize| if half(j) { 0 } else { extent(j, 1, 0).unwrap_or(0).max(0) };
        let whole = advance(start);
        let mut widths = list();
        if end - start > 1 && !(start..end).all(|j| push(&mut widths, own(j))) {
            return false;
        }
        let sum: i64 = widths.iter().map(|&w| i64::from(w)).sum();
        let mut before = (0i64, 0i32);
        for j in start..end {
            let shared = match widths.get(j - start) {
                Some(&w) if sum > 0 => {
                    let to = before.0 + i64::from(w);
                    let at = round(f64::from(whole) * to as f64 / sum as f64);
                    let a = at - before.1;
                    before = (to, at);
                    a
                }
                _ if j == start => whole,
                _ => 0,
            };
            out.extend_from_slice(&shared.to_le_bytes());
        }
        start = end;
    }
    true
}

fn points<'a>(at: u64, n: u64) -> Points<'a> {
    Points::new(ptr::bytes(at, 8 * n as usize), false)
}

fn path_op(p: u64) -> Option<PathOp> {
    Some(match p {
        x::path::BEGIN => PathOp::Begin,
        x::path::END => PathOp::End,
        x::path::ABORT => PathOp::Abort,
        x::path::CLOSE_FIGURE => PathOp::Close,
        x::path::FLATTEN => PathOp::Flatten,
        x::path::WIDEN => PathOp::Widen,
        x::path::STROKE => PathOp::Stroke,
        x::path::FILL => PathOp::Fill,
        x::path::STROKE_AND_FILL => PathOp::StrokeAndFill,
        _ => return None,
    })
}

fn draws(op: &Op) -> bool {
    match op {
        Op::Path(p) => matches!(p, PathOp::Fill | PathOp::Stroke | PathOp::StrokeAndFill),
        Op::LineTo(_)
        | Op::Rectangle(_)
        | Op::Ellipse(_)
        | Op::RoundRect(..)
        | Op::Arc(..)
        | Op::AngleArc { .. }
        | Op::Poly(..)
        | Op::PolyPoly { .. }
        | Op::PolyDraw(..)
        | Op::SetPixel(..)
        | Op::FloodFill { .. }
        | Op::FillRgn(..)
        | Op::FrameRgn(..)
        | Op::InvertRgn(_)
        | Op::PaintRgn(_)
        | Op::Gradient { .. }
        | Op::Text(_)
        | Op::Blt(_)
        | Op::SetDibits { .. }
        | Op::StretchDib { .. } => true,
        _ => false,
    }
}

/// GDI_PATBLT's arguments as a record.
pub fn pattern_blt<'a>(a: &[u64]) -> Blt<'a> {
    Blt {
        kind: BltKind::Blt,
        at: pt(&a[1..]),
        size: pt(&a[3..]),
        rop: a[5] as u32,
        from: (0, 0),
        from_size: (0, 0),
        xform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        bk: 0,
        image: None,
        mask: None,
    }
}

/// The caller's BITMAPINFO at `info` and its bits, `lines` rows at most.
pub fn guest_dib<'a>(info: u64, bits: u64, usage: u32, lines: u32) -> Option<Dib<'a>> {
    if info == 0 || bits == 0 {
        return None;
    }
    let head = ptr::bytes(info, if ptr::read_u32(info) == 12 { 12 } else { 40 });
    let (len, size) = metafile::dib::sizes(head, usage, lines)?;
    Dib::scans(ptr::bytes(info, len), ptr::bytes(bits, size), usage, lines)
}

/// The header of a finished EMF.
pub fn header(r: &Recorder) -> emf::Header {
    let bounds = r.bounds.unwrap_or(NOTHING);
    let Reference { device, millimeters } = r.reference;
    // The smallest frame that has all of what was drawn (Learn), its far edges
    // those of the last pixels (inferred).
    let at = |v: i32, mm: i32, px: i32| round(f64::from(v) * 100.0 * f64::from(mm) / f64::from(px.max(1)));
    let frame = r.frame.unwrap_or_else(|| {
        let far = |v: i32| v.saturating_add(1);
        [
            at(bounds[0], millimeters.0, device.0),
            at(bounds[1], millimeters.1, device.1),
            at(far(bounds[2]), millimeters.0, device.0),
            at(far(bounds[3]), millimeters.1, device.1),
        ]
    });
    emf::Header {
        bounds,
        frame,
        bytes: r.w.bytes().len() as u32,
        records: r.w.records(),
        handles: r.largest_table as u16,
        palette: (r.palette.len() / 4) as u32,
        device,
        millimeters,
        micrometers: (millimeters.0.saturating_mul(1000), millimeters.1.saturating_mul(1000)),
        ..emf::Header::default()
    }
}

/// The header of a finished WMF.
pub fn wmf_header(r: &Recorder) -> wmf::Header {
    wmf::Header {
        version: 0x300,
        size: (r.w.bytes().len() / 2) as u32,
        objects: r.largest_table as u16,
        max_record: (r.w.largest() / 2) as u32,
    }
}

pub const NO_MEMORY: u32 = ERROR_NOT_ENOUGH_MEMORY;
