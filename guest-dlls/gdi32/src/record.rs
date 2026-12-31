//! What is drawn on a metafile's DC, as records (P11, D1312). Every call to
//! the host goes through [`call`]: on a metafile's DC the host keeps the state
//! and says what drawing covered, and the call becomes a record here. A bitmap
//! is recorded without the host, which has no surface to draw it on.
//!
//! What a call points at is copied before its recorder is taken (`Copies`): the
//! host and the record see the same bytes, and a bad pointer faults in the
//! program with nothing held (run C50). A recorder that another thread has is
//! waited for, so that no line and no DeleteObject is lost (D1468); whoever has
//! one makes no call that could wait for another.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::field;
use guest_common::sync::{NoStop, SpinLock, yield_now};
use metafile::dib::Dib;
use metafile::emf::{ETO_CLIPPED, ETO_OPAQUE, ETO_PDY, STOCK};
use metafile::op::{
    Arc, Blt, BltKind, Chars, Image, Ints, Object, Op, P, PathOp, Point, Points, Poly, R, Rgn, State, Text, Xform,
};
use metafile::{Writer, emf, emf_record, wmf, wmf_record, wmf_region};
use nt_types::window::{self as op, StretchDibits, WindowCall, gdi_dc as d, gdi_ext as x, gdi_text as t};

use crate::bridge::{Reply, Win32, forward, host, host_dc, host_text, send};
use crate::convert::Converted;
use crate::font::File;
use crate::handle::*;
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::picture::{Bytes, List, Mask, Pattern, append, grab, list, push, round, transform, zeroed};
use crate::ptr::{self, Building, GuestPtr, GuestSlice, building};

/// GetObjectType's answers.
pub const OBJ_PEN: u32 = 1;
pub const OBJ_BRUSH: u32 = 2;
pub const OBJ_PAL: u32 = 5;
pub const OBJ_FONT: u32 = 6;
pub const OBJ_REGION: u32 = 8;
const OBJ_EXTPEN: u32 = 11;
const OBJ_COLORSPACE: u32 = 14;
const DC_BRUSH: usize = 18;
const DC_PEN: usize = 19;
const DEFAULT_PALETTE: usize = 15;
/// An empty rectangle, both corners within.
pub const NOTHING: R = [0, 0, -1, -1];
pub const GM_ADVANCED: u32 = 2;
const IDENTITY: Xform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// MWT_IDENTITY, which reads no XFORM.
const MWT_IDENTITY: u64 = 1;
/// AD_*.
pub const COUNTERCLOCKWISE: u32 = 1;
pub const CLOCKWISE: u32 = 2;
/// The size of the font in EMR_EXTCREATEFONTINDIRECTW: a LogFontPanose.
const FONT_SIZE: usize = 320;
/// The colours an EMR_EOF is given at most.
const MAX_COLORS: usize = 1 << 12;
/// The most entries a palette has.
const MAX_ENTRIES: u64 = 1024;
/// The most vertices, and bytes of a mesh, that a gradient is recorded with.
const MAX_GRADIENT: u64 = 1 << 24;

/// What the header says of the device the metafile is recorded for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reference {
    pub device: P,
    pub millimeters: P,
}

/// What an index of a metafile's object table stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Free,
    /// The metafile itself: an EMF's index 0.
    Metafile,
    Object(HGdiObj),
    /// An object that the records make for themselves, of which no program has a
    /// handle.
    Made,
}

/// A metafile being recorded. Its DC and its file go with it.
#[derive(Debug)]
pub struct Recorder {
    dc: OwnDc,
    pub wmf: bool,
    pub w: Writer<ProcessHeap>,
    /// None for a metafile in memory.
    pub file: Option<File>,
    pub reference: Reference,
    /// CreateEnhMetaFile's rectangle in 0.01 mm.
    pub frame: Option<R>,
    /// The description's length in characters.
    pub description: u32,
    /// What all records cover, in device units, both corners within.
    pub bounds: Option<R>,
    objects: List<Entry>,
    pub largest_table: usize,
    /// The PALETTEENTRYs realized.
    pub palette: Bytes,
    stock: [HGdiObj; 21],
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

type Boxed = Box<Recorder, ProcessHeap>;

/// A DC that is recorded.
struct Slot {
    /// Larger than those of the DCs before.
    serial: u64,
    hdc: HDc,
    wmf: bool,
    /// The TEB of the thread that has the recorder out, or 0.
    busy: u64,
    recorder: Option<Boxed>,
}

/// In the order of their serial numbers.
static RECORDERS: SpinLock<(u64, Option<List<Slot>>)> = SpinLock::new((0, None));
static LIVE: AtomicU32 = AtomicU32::new(0);

fn slots<R>(f: impl FnOnce(&mut List<Slot>) -> R) -> R {
    RECORDERS.with(|r| f(r.1.get_or_insert_with(list)))
}

/// Whether what is drawn on `hdc` is being recorded: as a WMF, or an EMF.
fn kind(hdc: HDc) -> Option<bool> {
    slots(|v| v.iter().find(|s| s.hdc == hdc).map(|s| s.wmf))
}

/// A recorder out of the table, back in it when this goes.
struct Held {
    recorder: Option<Boxed>,
    // Others wait for the recorder.
    _held: NoStop,
}

impl Drop for Held {
    fn drop(&mut self) {
        let Some(r) = self.recorder.take() else { return };
        slots(|v| {
            if let Some(slot) = v.iter_mut().find(|s| s.hdc == r.hdc()) {
                slot.busy = 0;
                slot.recorder = Some(r);
            }
        });
    }
}

/// `take` the slot that `which` is, when no other thread has its recorder; `None`
/// without one, and for this thread's own.
fn wait<T>(which: impl Fn(&Slot) -> bool, mut take: impl FnMut(&mut List<Slot>, usize) -> T) -> Option<T> {
    let me = ptr::teb();
    loop {
        let taken = slots(|v| {
            let i = v.iter().position(&which)?;
            match &v[i] {
                Slot { recorder: Some(_), .. } => Some(Some(take(v, i))),
                Slot { busy, .. } if *busy == me => None,
                _ => Some(None),
            }
        });
        match taken? {
            Some(taken) => return Some(taken),
            None => yield_now(),
        }
    }
}

/// The recorder of `hdc`, once no other thread has it.
fn hold(hdc: HDc) -> Option<Held> {
    let held = NoStop::new();
    let me = ptr::teb();
    let recorder = wait(
        |s| s.hdc == hdc,
        |v, i| {
            v[i].busy = me;
            v[i].recorder.take()
        },
    )?;
    Some(Held { recorder, _held: held })
}

/// Run `f` on `hdc`'s recorder. It reads no memory of the program's and makes no
/// call but to the host.
pub fn with<R>(hdc: HDc, f: impl FnOnce(&mut Recorder) -> R) -> Option<R> {
    hold(hdc)?.recorder.as_deref_mut().map(f)
}

/// Record what is drawn on `r`'s DC from now on; the recorder is gone without
/// memory.
pub fn begin(r: Recorder) -> Result<HDc, Win32> {
    let (hdc, wmf) = (r.hdc(), r.wmf);
    let r = guest_common::try_box!(r, ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    let left = RECORDERS.with(|(last, v)| {
        let v = v.get_or_insert_with(list);
        if v.try_reserve(1).is_err() {
            return Some(r);
        }
        *last += 1;
        v.push(Slot { serial: *last, hdc, wmf, busy: 0, recorder: Some(r) });
        LIVE.fetch_add(1, Ordering::Relaxed);
        None
    });
    // It goes outside the lock.
    if left.is_some() { Err(Win32::NOT_ENOUGH_MEMORY) } else { Ok(hdc) }
}

/// The recorder of `hdc`, which records no more; `None` when that is none of a
/// WMF's (`wmf`) or an EMF's.
pub fn end(hdc: HDc, wmf: bool) -> Option<Boxed> {
    wait(
        |s| s.hdc == hdc && s.wmf == wmf,
        |v, i| {
            LIVE.fetch_sub(1, Ordering::Relaxed);
            v.remove(i).recorder
        },
    )?
}

/// DeleteDC of a metafile's DC: what an enhanced one has recorded goes with it, a
/// Windows one is an error and records on (run C50).
pub fn delete_dc(hdc: HDc) -> Result<(), Win32> {
    if let Some(r) = end(hdc, false) {
        drop(r);
        return Ok(());
    }
    if kind(hdc).is_some() {
        return Err(Win32::INVALID_HANDLE);
    }
    let reply = crate::handle::delete_dc(hdc);
    if reply.failed() { Err(reply.error) } else { Ok(()) }
}

/// The DC a call draws on or changes.
fn target(operation: u32, args: &[u64; 12]) -> HDc {
    HDc::from_wide(match operation {
        op::GDI_DC | op::GDI_TEXT => args[1],
        op::GDI_STRETCH_DIBITS => GuestPtr::<StretchDibits>::new(args[0]).read().hdc,
        op::GDI_SELECT | op::GDI_PATBLT | op::GDI_BLT | op::GDI_SET_DIBITS => args[0],
        _ => 0,
    })
}

/// A call to the host, recorded when it is on a metafile's DC.
#[inline]
pub fn call(operation: u32, request: &mut WindowCall) -> Reply {
    if LIVE.load(Ordering::Relaxed) == 0 { send(operation, request) } else { recorded(operation, &request.args) }
}

#[inline(never)]
fn recorded(operation: u32, args: &[u64; 12]) -> Reply {
    let hdc = target(operation, args);
    if hdc.is_meta() && kind(hdc).is_some() {
        let copies = Copies { args: *args, blocks: list() };
        let (copies, done) = building(copies, |c| copy_in(operation, c));
        if let Err(e) = done {
            return Reply::refused(e);
        }
        let mut held = hold(hdc);
        return match held.as_mut().and_then(|h| h.recorder.as_mut()) {
            Some(r) => r.call(operation, &copies.args),
            None => forward(operation, &copies.args),
        };
    }
    match (operation, args) {
        (op::GDI_DC, [x::SET_PALETTE, h, start, n, entries, animate, ..]) => {
            let mut request = *args;
            // A palette has no more; what cannot be read is the host's to refuse.
            let own = own_entries(GuestPtr::new(*entries), (*n).min(MAX_ENTRIES));
            if let Some(own) = &own {
                (request[3], request[4]) = ((*n).min(MAX_ENTRIES), ptr::start_of(own).addr());
            }
            let r = forward(operation, &request);
            if let Some(own) = own.filter(|_| !r.failed()) {
                let h = HGdiObj::from_wide(*h);
                everyone(|r| r.palette_changed(h, *start as u32, &own, *animate != 0));
            }
            r
        }
        _ => {
            let r = forward(operation, args);
            if r.failed() {
                return r;
            }
            match (operation, args) {
                (op::GDI_DELETE, [h, ..]) => everyone(|r| r.deleted(HGdiObj::from_wide(*h), false)),
                (op::GDI_DC, [x::DELETE_COLOR_SPACE, h, ..]) => everyone(|r| r.deleted(HGdiObj::from_wide(*h), true)),
                (op::GDI_DC, [x::RESIZE_PALETTE, h, n, ..]) => {
                    everyone(|r| r.palette_resized(HGdiObj::from_wide(*h), *n as u32));
                }
                _ => {}
            }
            r
        }
    }
}

/// The program's PALETTEENTRYs, copied without a fault.
fn own_entries(from: GuestPtr<u8>, n: u64) -> Option<Bytes> {
    let mut b = zeroed(4 * n as usize)?;
    let (to, len, none) = (ptr::start_of_mut(&mut b), 4 * n, GuestPtr::null());
    (k::NtReadVirtualMemory(Handle::CURRENT_PROCESS, from, to, len, none) == 0).then_some(b)
}

/// Run `f` on each recorder there is, one after another.
fn everyone(f: impl Fn(&mut Recorder)) {
    let mut last = 0;
    while let Some((serial, hdc)) = slots(|v| v.iter().find(|s| s.serial > last).map(|s| (s.serial, s.hdc))) {
        with(hdc, &f);
        last = serial;
    }
}

// ------------------------------------------------------------ what a call points at

/// A call's arguments, its pointers to copies of what the program gave. A pointer
/// that is not looked at, and one to nothing usable, becomes NULL.
struct Copies {
    args: [u64; 12],
    blocks: List<HeapBlock>,
}

type Copying<'a> = Building<'a, Copies>;

impl Copies {
    fn room(&mut self, len: u64) -> Result<GuestPtr<u8>, Win32> {
        let block = HeapBlock::new(len).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let at = block.start();
        if push(&mut self.blocks, block) { Ok(at) } else { Err(Win32::NOT_ENOUGH_MEMORY) }
    }
}

/// The `len` bytes at `from`, copied.
fn copied(c: &mut Copying, from: GuestPtr<u8>, len: u64) -> Result<GuestPtr<u8>, Win32> {
    let to = c.change(|c| c.room(len))?;
    ptr::copy(to.addr(), from.addr(), len);
    Ok(to)
}

/// Have the `len` bytes copied that argument `i` points at; NULL stays NULL.
fn take(c: &mut Copying, i: usize, len: u64) -> Result<(), Win32> {
    let from = GuestPtr::<u8>::new(c.args[i]);
    if from.is_null() || len == 0 {
        return Ok(());
    }
    let to = copied(c, from, len)?;
    c.change(|c| c.args[i] = to.addr());
    Ok(())
}

/// The program's BITMAPINFO at `info` and `lines` rows of `bits` at most, copied;
/// NULL for both when that is no DIB.
fn dib(
    c: &mut Copying,
    info: GuestPtr<u8>,
    bits: GuestPtr<u8>,
    usage: u32,
    lines: u32,
) -> Result<(GuestPtr<u8>, GuestPtr<u8>), Win32> {
    let none = (GuestPtr::null(), GuestPtr::null());
    if info.is_null() || bits.is_null() {
        return Ok(none);
    }
    // A BITMAPCOREHEADER or a BITMAPINFOHEADER, whose first word says which.
    let words = info.cast::<u32>();
    let mut head = [words.read_once(), 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let n = if head[0] == 12 { 3 } else { 10 };
    let head = &mut head[..n];
    GuestSlice::new(words.add(1), head.len() - 1).read_into(&mut head[1..]);
    let head = ptr::bytes(ptr::start_of_mut(head).addr(), 4 * head.len());
    let Some((len, size)) = metafile::dib::sizes(head, usage, lines) else { return Ok(none) };
    let own = copied(c, info, len as u64)?;
    // The sizes are of this header, whatever is there now.
    ptr::write_bytes(own, head);
    Ok((own, if size == 0 { bits } else { copied(c, bits, size as u64)? }))
}

/// Copy what the call of `operation` on a metafile's DC points at.
fn copy_in(operation: u32, c: &mut Copying) -> Result<(), Win32> {
    const POINT: u64 = 8;
    const XFORM: u64 = 24;
    let a = c.args;
    match (operation, a[0]) {
        (op::GDI_DC, d::WORLD) => take(c, 2, XFORM),
        (op::GDI_DC, x::MODIFY_WORLD) if a[2] != MWT_IDENTITY => take(c, 3, XFORM),
        (op::GDI_DC, d::POLY | x::BEZIER | x::POLYLINE_TO) => take(c, 2, POINT * a[3]),
        (op::GDI_DC, x::POLY_DRAW) => {
            take(c, 2, POINT * a[4])?;
            take(c, 3, a[4])
        }
        (op::GDI_DC, x::POLY_POLY) => {
            take(c, 3, 4 * a[4])?;
            take(c, 2, POINT * u64::from(sum(&counts(&c.args))))
        }
        (op::GDI_DC, x::PLG_BLT) => take(c, 2, 3 * POINT),
        (op::GDI_DC, d::GRADIENT) => {
            let Some((vertices, mesh)) = gradient(&a) else { return Ok(()) };
            take(c, 2, vertices)?;
            take(c, 4, mesh)
        }
        (op::GDI_DC, x::COLOR_ADJUST) if a[3] != 0 => take(c, 2, 24),
        (op::GDI_TEXT, t::OUT) => {
            let (options, n) = (a[4] as u32, a[7]);
            if options & (ETO_OPAQUE | ETO_CLIPPED) != 0 {
                take(c, 5, 16)?;
            } else {
                c.change(|c| c.args[5] = 0);
            }
            take(c, 6, 2 * n)?;
            take(c, 8, 4 * each(options) as u64 * n)
        }
        (op::GDI_SET_DIBITS, _) => {
            let (info, bits) = dib(c, GuestPtr::new(a[10]), GuestPtr::new(a[9]), a[11] as u32, a[8] as u32)?;
            c.change(|c| (c.args[9], c.args[10]) = (bits.addr(), info.addr()));
            Ok(())
        }
        (op::GDI_STRETCH_DIBITS, _) => {
            // The structure is `StretchDIBits`'s own.
            let v = GuestPtr::<StretchDibits>::new(a[0]).read();
            let (info, bits) = if needs_source(v.rop as u32) {
                dib(c, GuestPtr::new(v.info), GuestPtr::new(v.bits), v.usage as u32, u32::MAX)?
            } else {
                (GuestPtr::null(), GuestPtr::null())
            };
            take(c, 0, size_of::<StretchDibits>() as u64)?;
            let own = GuestPtr::<StretchDibits>::new(c.args[0]);
            field!(own, StretchDibits.info).write(info.addr());
            field!(own, StretchDibits.bits).write(bits.addr());
            Ok(())
        }
        _ => Ok(()),
    }
}

/// How many polygons' points POLY_POLY's arguments have, each count of the call's
/// own copy.
fn counts<'a>(a: &[u64; 12]) -> Ints<'a> {
    Ints::new(if a[3] == 0 { &[] } else { ptr::bytes(a[3], 4 * a[4] as usize) }, false)
}

fn sum(counts: &Ints) -> u32 {
    counts.iter().fold(0, |n: u32, c| n.saturating_add(c.unsigned_abs()))
}

/// The bytes of GRADIENT's vertices and of its mesh; `None` for a bad argument.
pub fn gradient(a: &[u64; 12]) -> Option<(u64, u64)> {
    /// GRADIENT_FILL_TRIANGLE, the largest mode.
    const TRIANGLE: u64 = 2;
    let (nv, nm, mode) = (a[3], a[5], a[6]);
    let mesh = nm.saturating_mul(if mode == TRIANGLE { 12 } else { 8 });
    let good = a[2] != 0 && a[4] != 0 && mode <= TRIANGLE && nv != 0 && nm != 0 && nv.max(mesh) <= MAX_GRADIENT;
    good.then_some((16 * nv, mesh))
}

/// How many INTs of `lpDx` each character has.
fn each(options: u32) -> usize {
    if options & ETO_PDY != 0 { 2 } else { 1 }
}

// ------------------------------------------------------------ what the host knows

pub fn i(v: u64) -> i32 {
    v as i32
}

pub fn pt(a: &[u64]) -> P {
    (i(a[0]), i(a[1]))
}

fn rect(a: &[u64]) -> R {
    [i(a[0]), i(a[1]), i(a[2]), i(a[3])]
}

/// The DC's value `which` of [`d::STATE`].
pub fn state(hdc: HDc, which: u64) -> Option<u32> {
    host_dc(d::STATE, (hdc, which, false, 0u32)).marked()
}

/// The DC's value `which` of [`t::STATE`].
pub fn text_state(hdc: HDc, which: u32) -> u32 {
    host_text(t::STATE, (hdc, which, false, 0u32)).value()
}

/// The object of GetObjectType's `kind` that the DC has.
pub fn current(hdc: HDc, kind: u32) -> HGdiObj {
    host_dc(d::CURRENT_OBJECT, (hdc, kind)).value()
}

pub fn stock(n: u32) -> HGdiObj {
    host(op::GDI_STOCK, (n,)).value()
}

/// The object's GetObjectType, 0 for none.
pub fn object_type(h: HGdiObj) -> u32 {
    host_dc(d::OBJECT_TYPE, (h,)).value()
}

/// Whether there is a DC of this handle.
pub fn is_dc(hdc: HDc) -> bool {
    object_type(hdc.into()) != 0
}

/// GetObject's bytes.
pub fn object(h: HGdiObj) -> Option<Bytes> {
    let ask = |n: u32, to: GuestPtr<u8>| host(op::GDI_OBJECT, (h, n, to, false)).value::<u32>();
    let n = ask(0, GuestPtr::null());
    let mut b = zeroed(n as usize).filter(|b| !b.is_empty())?;
    (ask(n, ptr::start_of_mut(&mut b)) != 0).then_some(b)
}

pub fn dword(b: &[u8], at: usize) -> u32 {
    metafile::Fields(b).u32(at).unwrap_or(0)
}

/// The region's RGNDATA.
pub fn region_data(h: HRgn) -> Option<Bytes> {
    let ask = |n: u32, to: GuestPtr<u8>| host_dc(x::RGN_DATA, (h, n, to)).value::<u32>();
    let n = ask(0, GuestPtr::null());
    let mut b = zeroed(n as usize).filter(|b| !b.is_empty())?;
    (ask(n, ptr::start_of_mut(&mut b)) != 0).then_some(b)
}

/// The palette's entries.
pub fn palette_entries(h: HPalette) -> Option<Bytes> {
    let ask = |n: u32, to: GuestPtr<u8>| host_dc(d::PALETTE_ENTRIES, (h, 0u32, n, to)).value::<u32>();
    let n = ask(0, GuestPtr::null()).min(MAX_ENTRIES as u32);
    let mut b = zeroed(4 * n as usize)?;
    ask(n, ptr::start_of_mut(&mut b));
    Some(b)
}

/// A call that is not among those Learn lists for a Windows metafile's DC (the
/// error is inferred).
fn beyond_wmf(operation: u32, a: &[u64; 12]) -> bool {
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

/// RGN_COPY.
const RGN_COPY: u32 = 5;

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
pub fn describe<R>(h: HGdiObj, wide: bool, f: impl FnOnce(&Object) -> R) -> Option<R> {
    /// The pattern styles of a LOGBRUSH.
    const PATTERNS: core::ops::RangeInclusive<u32> = 3..=6;
    let kind = object_type(h);
    if kind == OBJ_PAL {
        return Some(f(&Object::Palette(&palette_entries(h.into())?)));
    }
    if kind == OBJ_COLORSPACE {
        const SIZE: usize = 588;
        let mut b = zeroed(SIZE)?;
        let done = host_dc(x::COLOR_SPACE_DATA, (h, ptr::start_of_mut(&mut b), SIZE as u32));
        return (!done.failed()).then(|| f(&Object::ColorSpace { wide: true, data: &b }));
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
            let p = Pattern::of(h.into())?;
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
    pub fn new(dc: OwnDc, wmf: bool, file: Option<File>) -> Recorder {
        let mut objects = list();
        let own = !wmf && push(&mut objects, Entry::Metafile);
        Recorder {
            dc,
            wmf,
            w: Writer::new(ProcessHeap::new()),
            file,
            reference: Reference::default(),
            frame: None,
            description: 0,
            bounds: None,
            objects,
            largest_table: usize::from(own),
            palette: list(),
            stock: core::array::from_fn(|n| stock(n as u32)),
            depth: 0,
            direction: COUNTERCLOCKWISE,
            dc_objects: [None; 2],
            converting: None,
        }
    }

    pub fn hdc(&self) -> HDc {
        self.dc.get()
    }

    /// The call of `operation`, whose pointers are to this DLL's own copies.
    fn call(&mut self, operation: u32, a: &[u64; 12]) -> Reply {
        if self.converting.is_some()
            && let Some(r) = self.convert(operation, a)
        {
            return r;
        }
        if self.wmf && self.converting.is_none() && beyond_wmf(operation, a) {
            return Reply::refused(Win32::NOT_SUPPORTED);
        }
        match operation {
            op::GDI_DC => self.dc_call(a),
            op::GDI_TEXT => self.text_call(a),
            op::GDI_SELECT => {
                let r = forward(operation, a);
                if !r.failed() {
                    self.selected(HGdiObj::from_wide(a[1]));
                }
                r
            }
            op::GDI_PATBLT => {
                let r = forward(operation, a);
                if !r.failed() {
                    self.emit(&Op::Blt(pattern_blt(a)));
                }
                r
            }
            op::GDI_BLT => {
                let from_size = if a[11] != 0 { pt(&a[8..]) } else { pt(&a[3..]) };
                let source = (HDc::from_wide(a[5]), pt(&a[6..]), from_size);
                self.blt(BltKind::Blt, pt(&a[1..]), pt(&a[3..]), a[10] as u32, source, None)
            }
            op::GDI_SET_DIBITS => self.set_dibits(a),
            op::GDI_STRETCH_DIBITS => self.stretch_dibits(a),
            _ => forward(operation, a),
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
        let args = (self.hdc(), GuestPtr::<P>::null(), 0u32, GuestPtr::of(&mut r));
        (host_dc(x::META_COVER, args).value::<u64>() == 1).then_some(r)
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
        let args = (self.hdc(), ptr::start_of_mut(points), points.len() as u32, GuestPtr::<R>::null());
        let _ = host_dc(x::META_COVER, args);
    }

    /// The rectangle from `at` on is covered, its far edges left out: a PatBlt
    /// covers that, and draws nothing on this DC.
    pub fn cover_area(&self, at: P, size: P) -> Reply {
        const BLACKNESS: u32 = 0x42;
        host(op::GDI_PATBLT, (self.hdc(), at.0, at.1, size.0, size.1, BLACKNESS))
    }

    // ------------------------------------------------------------ objects

    /// The index of the object `h`, which gets a record when it has none.
    pub fn index(&mut self, h: HGdiObj) -> Option<u32> {
        if h.is_null() {
            return None;
        }
        match self.stock.iter().position(|&s| s == h) {
            // These two have the DC's own colour, which no record sets.
            Some(n @ (DC_BRUSH | DC_PEN)) => return self.dc_object(n == DC_PEN),
            Some(n) if !self.wmf => return Some(STOCK | n as u32),
            _ => {}
        }
        if let Some(n) = self.known(h) {
            return Some(n as u32);
        }
        let n = self.reserve(Entry::Object(h))?;
        let (wmf, w) = (self.wmf, &mut self.w);
        let made = describe(h, !wmf, |o| {
            if wmf { wmf_record(w, &Op::Create(None, *o)) } else { emf_record(w, &Op::Create(Some(n), *o), NOTHING) }
        });
        if made != Some(true) {
            self.objects[n as usize] = Entry::Free;
            return None;
        }
        Some(n)
    }

    /// The index that the program's object `h` has.
    fn known(&self, h: HGdiObj) -> Option<usize> {
        self.objects.iter().position(|&e| e == Entry::Object(h) && !h.is_null())
    }

    /// The lowest free index, for `entry`.
    pub fn reserve(&mut self, entry: Entry) -> Option<u32> {
        let n = match self.objects.iter().position(|&e| e == Entry::Free) {
            Some(n) => n,
            // The header counts the handles in 16 bits.
            None if self.objects.len() < usize::from(u16::MAX) && push(&mut self.objects, Entry::Free) => {
                self.objects.len() - 1
            }
            None => return None,
        };
        self.objects[n] = entry;
        self.largest_table = self.largest_table.max(self.objects.len());
        Some(n as u32)
    }

    fn free(&mut self, n: u32) {
        self.emit(&Op::Delete(n));
        self.objects[n as usize] = Entry::Free;
    }

    /// The object of the DC brush's or the DC pen's colour now.
    fn dc_object(&mut self, pen: bool) -> Option<u32> {
        let color = state(self.hdc(), if pen { 6 } else { 5 })?;
        let was = self.dc_objects[usize::from(pen)];
        if let Some((n, _)) = was.filter(|w| w.1 == color) {
            return Some(n);
        }
        let n = self.reserve(Entry::Made)?;
        let o =
            if pen { Object::Pen { style: 0, width: 0, color } } else { Object::Brush { style: 0, color, hatch: 0 } };
        self.emit(&Op::Create((!self.wmf).then_some(n), o));
        self.dc_objects[usize::from(pen)] = Some((n, color));
        if let Some((was, _)) = was {
            let (kind, stock) = if pen { (OBJ_PEN, DC_PEN) } else { (OBJ_BRUSH, DC_BRUSH) };
            if current(self.hdc(), kind) == self.stock[stock] {
                self.emit(&Op::Select(n));
            }
            self.free(was);
        }
        Some(n)
    }

    /// SelectObject put `h` into the DC.
    fn selected(&mut self, h: HGdiObj) {
        match object_type(h) {
            OBJ_REGION => self.select_clip(h.into(), RGN_COPY),
            _ => match self.index(h) {
                Some(n) => self.emit(&Op::Select(n)),
                None => self.w.fail(),
            },
        }
    }

    fn deleted(&mut self, h: HGdiObj, color_space: bool) {
        if self.converting.is_none()
            && let Some(n) = self.known(h)
        {
            self.emit(&if color_space { Op::DeleteColorSpace(n as u32) } else { Op::Delete(n as u32) });
            self.objects[n] = Entry::Free;
        }
    }

    /// `h`'s index when its records are to follow a change of it: a WMF has
    /// them for the palette that is selected.
    fn palette_index(&self, h: HGdiObj) -> Option<Option<u32>> {
        let n = self.known(h)?;
        if !self.wmf {
            return Some(Some(n as u32));
        }
        (current(self.hdc(), OBJ_PAL) == h).then_some(None)
    }

    fn palette_changed(&mut self, h: HGdiObj, start: u32, entries: &[u8], animate: bool) {
        if let Some(index) = self.palette_index(h) {
            self.emit(&Op::PaletteEntries { index, start, entries, animate: animate && self.wmf });
        }
    }

    fn palette_resized(&mut self, h: HGdiObj, n: u32) {
        if let Some(index) = self.palette_index(h) {
            self.emit(&Op::ResizePalette(index, n));
        }
    }

    /// The colours of the selected palette join the metafile's.
    fn realized(&mut self) {
        let h = current(self.hdc(), OBJ_PAL);
        if h == self.stock[DEFAULT_PALETTE] || self.wmf {
            return;
        }
        let Some(entries) = palette_entries(h.into()) else { return };
        for e in entries.as_chunks::<4>().0 {
            let e = [e[0], e[1], e[2], 0];
            if self.palette.len() < 4 * MAX_COLORS && !self.palette.as_chunks::<4>().0.contains(&e) {
                append(&mut self.palette, &e);
            }
        }
    }

    // ------------------------------------------------------------ the DC's calls

    fn dc_call(&mut self, a: &[u64; 12]) -> Reply {
        match a[0] {
            d::PIXEL if a[4] != 0 => {
                let (at, color) = (pt(&a[2..]), a[5] as u32);
                let r = host_dc(x::NEAREST_COLOR, (self.hdc(), color)).marked().unwrap_or(color);
                self.cover(&mut [at]);
                self.emit(&Op::SetPixel(at, color));
                return Reply::done(d::OK | u64::from(r));
            }
            d::FLOOD => {
                let at = pt(&a[2..]);
                self.cover(&mut [at]);
                self.emit(&Op::FloodFill { at, color: a[4] as u32, mode: a[5] as u32 });
                return Reply::done(1);
            }
            d::ALPHA | d::TRANSPARENT => {
                let kind = if a[0] == d::ALPHA { BltKind::Alpha } else { BltKind::Transparent };
                let source = (HDc::from_wide(a[6]), pt(&a[7..]), pt(&a[9..]));
                return self.blt(kind, pt(&a[2..]), pt(&a[4..]), a[11] as u32, source, None);
            }
            d::GRADIENT => return self.gradient(a),
            d::MASK_BLT => {
                let size = (i(a[2]), (a[2] >> 32) as i32);
                let source = (HDc::from_wide(a[5]), pt(&a[6..]), size);
                return self.blt(BltKind::Mask, pt(&a[3..]), size, a[11] as u32, source, mask(a));
            }
            x::PLG_BLT => {
                if a[2] == 0 {
                    return Reply::refused(Win32::INVALID_PARAMETER);
                }
                let p = GuestPtr::<[i32; 6]>::new(a[2]).read();
                let p = [(p[0], p[1]), (p[2], p[3]), (p[4], p[5])];
                let (source, mask) = ((HDc::from_wide(a[3]), pt(&a[4..]), pt(&a[6..])), mask(a));
                return self.blt(BltKind::Plg(p), (0, 0), (0, 0), metafile::emf::SRCCOPY, source, mask);
            }
            // Which way round goes before the shapes.
            d::SHAPE | d::ARC | x::ARC_TO => self.point_the_way(),
            d::RGN_PAINT if a[2] < 2 && self.index(HGdiObj::from_wide(a[4])).is_none() => {
                return Reply::refused(Win32::INVALID_HANDLE);
            }
            d::SELECT_PALETTE | x::SELECT_COLOR_SPACE => {
                let r = forward(op::GDI_DC, a);
                if !r.failed() {
                    match self.index(HGdiObj::from_wide(a[2])) {
                        Some(n) if a[0] == d::SELECT_PALETTE => self.emit(&Op::SelectPalette(n)),
                        Some(n) => self.emit(&Op::SelectColorSpace(n)),
                        None => self.w.fail(),
                    }
                }
                return r;
            }
            _ => {}
        }
        let r = forward(op::GDI_DC, a);
        if !r.failed() {
            self.dc_done(a, r.value);
        }
        r
    }

    /// The record of a call that succeeded with `value`.
    fn dc_done(&mut self, a: &[u64; 12], value: u64) {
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
            d::WORLD => Op::World(GuestPtr::<Xform>::new(a[2]).read()),
            x::MODIFY_WORLD => {
                let m = if a[2] == MWT_IDENTITY { IDENTITY } else { GuestPtr::<Xform>::new(a[3]).read() };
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
            d::SELECT_CLIP => return self.select_clip(HRgn::from_wide(a[2]), a[3] as u32),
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
                let counts = counts(a);
                Op::PolyPoly { closed: a[5] != 0, counts, points: points(a[2], sum(&counts).into()) }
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
        self.emit(&op);
    }

    fn origin(&mut self, k: Point, which: u64) {
        let p = self.point(which);
        self.emit(&Op::Point(k, p));
    }

    /// The DC's point `which` of [`d::GET_POINT`].
    pub fn point(&self, which: u64) -> P {
        let mut p = [0i32; 2];
        let _ = host_dc(d::GET_POINT, (self.hdc(), which, GuestPtr::of(&mut p)));
        (p[0], p[1])
    }

    /// Two points between the DC's logical and its device units, as `selector` has
    /// it.
    pub fn convert_points(&self, selector: u64, points: &mut R) {
        let _ = host_dc(selector, (self.hdc(), GuestPtr::of(points), 2u32));
    }

    /// Which way round arcs go on the device now: AD_*.
    pub fn way(&self) -> u32 {
        let value = |which: u64| self.value(which).unwrap_or(0);
        match (value(x::VALUE_PLAYED_DIRECTION), self.mode()) {
            // In logical space (native run r1 of the base API packages,
            // 51923981536): a transform that mirrors turns it round.
            (0, GM_ADVANCED) => {
                let m = transform(self.hdc(), x::WORLD_TO_DEVICE).unwrap_or(IDENTITY);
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
        state(self.hdc(), 3).unwrap_or(1)
    }

    /// The DC's value `which` of [`x::VALUE`].
    fn value(&self, which: u64) -> Option<u32> {
        host_dc(x::VALUE, (self.hdc(), which, false, 0u32)).marked()
    }

    /// A rectangle as an EMF has it: a record's box has its right and bottom
    /// edges within, which GM_COMPATIBLE leaves out (Learn, SetGraphicsMode).
    /// A device pixel is taken from the edge on the device's far side, so that
    /// playing the record in GM_ADVANCED draws the same pixels.
    fn boxed(&self, r: R) -> R {
        if self.wmf || self.mode() == GM_ADVANCED {
            return r;
        }
        let mut dev = r;
        self.convert_points(x::LP_TO_DP, &mut dev);
        let (fx, fy) = (dev[0] <= dev[2], dev[1] <= dev[3]);
        for (far, a, b) in [(fx, 0, 2), (fy, 1, 3)] {
            if dev[a] != dev[b] {
                dev[if far { b } else { a }] -= 1;
            }
        }
        self.convert_points(d::DP_TO_LP, &mut dev);
        let pick = |far: bool, a: usize, b: usize| if far { (r[a], dev[b]) } else { (dev[a], r[b]) };
        let ((l, right), (t, bottom)) = (pick(fx, 0, 2), pick(fy, 1, 3));
        [l, t, right, bottom]
    }

    /// The region `h`'s bytes to `f` as this format's records name a region: a
    /// WMF has an object for it, which goes afterwards.
    fn with_region(&mut self, h: HRgn, f: impl FnOnce(&mut Recorder, Rgn)) {
        let Some(b) = region_data(h) else { return self.w.fail() };
        if !self.wmf {
            return f(self, Rgn::Data(&b));
        }
        let Some(n) = self.reserve(Entry::Made) else { return self.w.fail() };
        if !wmf_region(&mut self.w, &b) {
            self.objects[n as usize] = Entry::Free;
            return self.w.fail();
        }
        f(self, Rgn::Index(n));
        self.free(n);
    }

    fn select_clip(&mut self, h: HRgn, mode: u32) {
        if h.is_null() {
            return self.emit(&Op::SelectClip(None, RGN_COPY));
        }
        if !self.wmf || mode == RGN_COPY {
            return self.with_region(h, |r, rgn| r.emit(&Op::SelectClip(Some(rgn), mode)));
        }
        // A WMF knows no combination: the clip that came of it.
        let Some(clip) = region() else { return self.w.fail() };
        if host_dc(d::GET_CLIP, (self.hdc(), clip.get())).marked() == Some(1) {
            self.with_region(clip.get(), |r, rgn| r.emit(&Op::SelectClip(Some(rgn), RGN_COPY)));
        }
    }

    fn paint_region(&mut self, a: &[u64; 12]) {
        let (how, size) = (a[2], pt(&a[5..]));
        let brush = if how < 2 { self.index(HGdiObj::from_wide(a[4])).unwrap_or(0) } else { 0 };
        self.with_region(HRgn::from_wide(a[3]), |r, rgn| {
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
    fn blt(
        &mut self,
        kind: BltKind,
        at: P,
        size: P,
        rop: u32,
        source: (HDc, P, P),
        mask: Option<(HBitmap, P)>,
    ) -> Reply {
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
                Reply::done(1)
            }
            _ => self.cover_area(at, size),
        };
        if r.failed() {
            return r;
        }
        let colors = [0, 1].map(|n| text_state(self.hdc(), n));
        let picture = match sourced.then(|| grab(src, from, from_size, colors)).transpose() {
            Ok(p) => p,
            Err(e) => return self.refused(e),
        };
        let bits = match mask.map(|(h, _)| Mask::new(h)).transpose() {
            Ok(m) => m,
            Err(e) => return self.refused(e),
        };
        let bk = if sourced { text_state(src, 1) } else { 0 };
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
        Reply::done(1)
    }

    /// Nothing is drawn: what was covered for it is forgotten.
    fn refused(&mut self, e: Win32) -> Reply {
        self.area();
        Reply::refused(e)
    }

    fn gradient(&mut self, a: &[u64; 12]) -> Reply {
        let Some((vertices, mesh)) = gradient(a) else { return Reply::refused(Win32::INVALID_PARAMETER) };
        let (nv, nm, mode) = (a[3], a[5], a[6]);
        let (vertices, mesh) = (ptr::bytes(a[2], vertices as usize), ptr::bytes(a[4], mesh as usize));
        if mesh.as_chunks::<4>().0.iter().any(|&i| u64::from(u32::from_le_bytes(i)) >= nv) {
            return Reply::refused(Win32::INVALID_PARAMETER);
        }
        let around = vertices.as_chunks::<16>().0.iter().fold(None, |r, v| {
            let p = (dword(v, 0) as i32, dword(v, 4) as i32);
            Some(union(r, [p.0, p.1, p.0, p.1]))
        });
        let r = around.unwrap_or(NOTHING);
        let _ = self.cover_area((r[0], r[1]), (r[2].saturating_sub(r[0]), r[3].saturating_sub(r[1])));
        self.emit(&Op::Gradient { vertices, mesh, count: nm as u32, mode: mode as u32 });
        Reply::done(1)
    }

    fn set_dibits(&mut self, a: &[u64; 12]) -> Reply {
        let (at, size, from) = (pt(&a[1..]), pt(&a[3..]), pt(&a[5..]));
        let (start, lines, usage) = (a[7] as u32, a[8] as u32, a[11] as u32);
        let Some(dib) = own_dib(a[10], a[9], usage, lines) else { return Reply::refused(Win32::INVALID_PARAMETER) };
        // The size is in pixels.
        let mut p = [at.0, at.1, at.0, at.1];
        self.convert_points(x::LP_TO_DP, &mut p);
        p[2] = p[0].saturating_add(size.0.saturating_sub(1));
        p[3] = p[1].saturating_add(size.1.saturating_sub(1));
        self.convert_points(d::DP_TO_LP, &mut p);
        self.cover(&mut [(p[0], p[1]), (p[2], p[3])]);
        self.emit(&Op::SetDibits { at, from, size, start, lines, dib });
        Reply::done(lines.min(dib.height).into())
    }

    fn stretch_dibits(&mut self, a: &[u64; 12]) -> Reply {
        let v = GuestPtr::<StretchDibits>::new(a[0]).read();
        let (at, size) = ((i(v.x), i(v.y)), (i(v.width), i(v.height)));
        let (from, from_size) = ((i(v.src_x), i(v.src_y)), (i(v.src_width), i(v.src_height)));
        let rop = v.rop as u32;
        if !needs_source(rop) {
            let args = [v.hdc, v.x, v.y, v.width, v.height, v.rop];
            let r = forward(op::GDI_PATBLT, &args);
            if !r.failed() {
                self.emit(&Op::Blt(pattern_blt(&args)));
            }
            return r;
        }
        let Some(dib) = own_dib(v.info, v.bits, v.usage as u32, u32::MAX) else {
            return Reply::refused(Win32::INVALID_PARAMETER);
        };
        let r = self.cover_area(at, size);
        if r.failed() {
            return r;
        }
        self.emit(&Op::StretchDib { at, size, from, from_size, rop, dib });
        Reply::done(dib.height.into())
    }

    // ------------------------------------------------------------ text

    fn text_call(&mut self, a: &[u64; 12]) -> Reply {
        let r = forward(op::GDI_TEXT, a);
        match a[0] {
            t::OUT if !r.failed() => self.text(a),
            t::STATE if a[3] != 0 && r.error.is_success() => {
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
    fn text(&mut self, a: &[u64; 12]) {
        let options = a[4] as u32;
        let boxed = a[5] != 0;
        let n = a[7] as usize;
        let units = if n == 0 { &[] } else { ptr::bytes(a[6], 2 * n) };
        let each = each(options);
        let mut own = list();
        let extra = if self.wmf { 0 } else { self.value(x::VALUE_CHAR_EXTRA).unwrap_or(0) };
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
            if !advances(self.hdc(), GuestPtr::new(a[6]), n, &mut own) {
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
            rect: if boxed { crate::dc::rect(GuestPtr::new(a[5])) } else { [0; 4] },
            chars,
            dx,
            mode: self.mode(),
            scale: self.scale(),
        }));
    }

    /// EMREXTTEXTOUT's exScale and eyScale: from page units to 0.01 mm.
    fn scale(&self) -> (f32, f32) {
        let m = transform(self.hdc(), x::PAGE_TO_DEVICE).unwrap_or([1.0; 6]);
        let Reference { device, millimeters } = self.reference;
        let of = |m: f32, mm: i32, px: i32| (m.abs() * 100.0 * mm as f32) / px.max(1) as f32;
        (of(m[0], millimeters.0, device.0), of(m[3], millimeters.1, device.1))
    }
}

/// Each character's advance, as four bytes each. Characters drawn as one
/// glyph share its advance: they are drawn one by one with advances. `text` is
/// this DLL's own.
fn advances(hdc: HDc, text: GuestPtr<u16>, n: usize, out: &mut Bytes) -> bool {
    if n == 0 {
        return true;
    }
    let extent = |from: usize, n: usize, ends: GuestPtr<u8>| {
        let mut size = [0i32; 2];
        let args = (hdc, text.add(from), n as u32, -1i32, GuestPtr::<i32>::null(), ends, GuestPtr::of(&mut size));
        (!host_text(t::EXTENT, args).failed()).then_some(size[0])
    };
    let Some(mut ends) = zeroed(4 * n) else { return false };
    if extent(0, n, ptr::start_of_mut(&mut ends)).is_none() || out.try_reserve(4 * n).is_err() {
        return false;
    }
    let ends = ends.as_chunks::<4>().0;
    let advance = |j: usize| {
        let end = |j: usize| i32::from_le_bytes(ends[j]);
        end(j).wrapping_sub(if j == 0 { 0 } else { end(j - 1) })
    };
    // The second half of a surrogate pair is no character.
    let half = |j: usize| (0xDC00..0xE000).contains(&text.add(j).read());
    let mut start = 0;
    while start < n {
        let end = (start + 1..n).find(|&j| advance(j) != 0).unwrap_or(n);
        let own = |j: usize| if half(j) { 0 } else { extent(j, 1, GuestPtr::null()).unwrap_or(0).max(0) };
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

/// `n` POINTs of the call's own copy.
fn points<'a>(at: u64, n: u64) -> Points<'a> {
    Points::new(if at == 0 { &[] } else { ptr::bytes(at, 8 * n as usize) }, false)
}

/// The mask of MASK_BLT's and PLG_BLT's arguments, and the place in it.
fn mask(a: &[u64; 12]) -> Option<(HBitmap, P)> {
    (a[8] != 0).then(|| (HBitmap::from_wide(a[8]), pt(&a[9..])))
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

/// The call's own copies of a BITMAPINFO and its bits, `lines` rows at most.
fn own_dib<'a>(info: u64, bits: u64, usage: u32, lines: u32) -> Option<Dib<'a>> {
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
    // The smallest frame that has all of what was drawn (Learn); it ends where the
    // last pixels begin (run C50).
    let at = |v: i32, mm: i32, px: i32| round(f64::from(v) * 100.0 * f64::from(mm) / f64::from(px.max(1)));
    let around = |b: R| {
        let (x, y) = (|v| at(v, millimeters.0, device.0), |v| at(v, millimeters.1, device.1));
        [x(b[0]), y(b[1]), x(b[2]), y(b[3])]
    };
    // Without anything drawn it ends before it begins (run C51).
    let frame = r.frame.unwrap_or_else(|| around(bounds));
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
