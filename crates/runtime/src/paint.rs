//! Painting and GDI (M9 Task 24, D335 to D338): user32's paint functions
//! and gdi32's objects and blits behind the private window bridge.
//!
//! Window state (client size, update region) is nt-layer's; GDI objects
//! and pixels are the `gdi` crate's; each window's client pixels are a
//! frame the platform owner presents on the original main thread. A window
//! DC draws into its frame and asks for a present; nothing here waits for
//! the owner. Lock order: `windows`, then `gdi`, then `frames`, then a
//! frame; the owner takes only a frame.

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::blit::Surface;
use gdi::dib::{self, Info, Refused};
use gdi::format::{Fault, Layout, Pixel};
use gdi::objects::{Frames, err};
use gdi::rect::Rect;
use gdi::region::Region;
use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_layer::windows::{Clip, Desktop};
use nt_types::abi::{self, PaintStruct};
use nt_types::window::{self as op, DibPrepare, FreeBits, PaintRecord, StretchDibits};
use platform::video::{Frame, SharedFrame};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type R = std::result::Result<u64, u32>;

const INVALID_FLAGS: u32 = 1004;
const BAD_POINTER: u32 = 998;

pub(crate) const RDW_INVALIDATE: u32 = 0x1;
pub(crate) const RDW_INTERNALPAINT: u32 = 0x2;
pub(crate) const RDW_ERASE: u32 = 0x4;
pub(crate) const RDW_VALIDATE: u32 = 0x8;
pub(crate) const RDW_NOINTERNALPAINT: u32 = 0x10;
pub(crate) const RDW_NOERASE: u32 = 0x20;
pub(crate) const RDW_FRAME: u32 = 0x400;
pub(crate) const RDW_NOFRAME: u32 = 0x800;
pub(crate) const RDW_NOCHILDREN: u32 = 0x40;
pub(crate) const RDW_ALLCHILDREN: u32 = 0x80;

/// GetDCEx's flags (Learn, GetDCEx; DCX_EXCLUDEUPDATE, DCX_INTERSECTUPDATE
/// and DCX_VALIDATE from the SDK's winuser.h, documented as reserved).
const DCX_WINDOW: u32 = 0x1;
const DCX_CACHE: u32 = 0x2;
const DCX_NORESETATTRS: u32 = 0x4;
const DCX_CLIPCHILDREN: u32 = 0x8;
const DCX_CLIPSIBLINGS: u32 = 0x10;
const DCX_PARENTCLIP: u32 = 0x20;
const DCX_EXCLUDERGN: u32 = 0x40;
const DCX_INTERSECTRGN: u32 = 0x80;
const DCX_EXCLUDEUPDATE: u32 = 0x100;
const DCX_INTERSECTUPDATE: u32 = 0x200;
const DCX_LOCKWINDOWUPDATE: u32 = 0x400;
const DCX_VALIDATE: u32 = 0x20_0000;
/// The class styles a window's DCs follow.
const CS_OWNDC: u32 = 0x20;
const CS_CLASSDC: u32 = 0x40;
const CS_PARENTDC: u32 = 0x80;
const WS_CLIPCHILDREN: u32 = nt_layer::windows::WS_CLIPCHILDREN;

/// The window frames GDI draws into (see [`Frames`]).
pub(crate) struct RtFrames<'a> {
    pub frames: &'a Mutex<HashMap<u64, SharedFrame>>,
}

impl Frames for RtFrames<'_> {
    fn frame(&self, hwnd: u64, f: &mut dyn FnMut(&mut Surface) -> Result<Rect, Fault>) -> Option<Result<Rect, Fault>> {
        let frame = lock(self.frames).get(&hwnd).cloned()?;
        let mut g = lock(&frame);
        let layout = Layout { width: g.width, height: g.height, stride: g.width * 4, top_down: true };
        let r = {
            let mut s = Surface { layout, pixel: &Pixel::Rgb32, bits: &mut g.pixels };
            f(&mut s)
        };
        // Marked only: a finished redraw presents it (D426).
        if let Ok(c) = &r
            && !c.is_empty()
        {
            g.mark([c.left, c.top, c.right, c.bottom]);
        }
        Some(r)
    }
}

/// Where a window's DC draws: its top-level frame, its origin there and its
/// visible region (`None`: all of it).
type Placed = (u64, (i32, i32), Option<Region>);

fn i(v: u64) -> i32 {
    v as i32
}

/// Where window `hwnd`'s DCs draw (M9 Task 26, D366): its top-level
/// frame, its origin there and its visible region; a window DC
/// (`whole`) starts at its window rectangle: a top-level window's
/// sees its native rectangle (the menu bar and the client), the rest
/// of its frame being the compositor's.
///
/// `ui` is the caller's lock: what else it takes from the window (an update
/// region, a rectangle) belongs to the same moment as the place, whatever
/// another thread does to the window (D1310).
fn dc_place(ui: &mut Desktop, hwnd: u64, whole: bool) -> std::result::Result<Option<Placed>, u32> {
    let Ok(w) = ui.windows.get(hwnd) else { return Ok(None) };
    let mut clip = Clip::of_style(w.style, whole);
    // A top-level window's window DC draws over its children (D366).
    clip.children &= !(whole && w.parent == 0);
    dc_place_ex(ui, hwnd, clip, false)
}

/// [`dc_place`] under GetDCEx's clipping choices (M9 Task 46, D443);
/// `unlocked` is DCX_LOCKWINDOWUPDATE, which draws although
/// LockWindowUpdate holds the window. `None` for a window that is gone.
/// A visible region past the limit is ERROR_NOT_ENOUGH_MEMORY (D1310):
/// without it the DC would draw over other windows.
fn dc_place_ex(ui: &mut Desktop, hwnd: u64, clip: Clip, unlocked: bool) -> std::result::Result<Option<Placed>, u32> {
    match place_of(ui, hwnd, clip, unlocked) {
        Ok(p) => Ok(Some(p)),
        Err(err::NOT_ENOUGH_MEMORY) => Err(err::NOT_ENOUGH_MEMORY),
        Err(_) => Ok(None),
    }
}

fn place_of(ui: &mut Desktop, hwnd: u64, clip: Clip, unlocked: bool) -> std::result::Result<Placed, u32> {
    // LockWindowUpdate (D401): the locked window's DCs and its
    // descendants' draw nothing, and the unlock repaints it.
    let locked = ui.windows.locked;
    if !unlocked
        && locked != 0
        && (locked == hwnd || ui.windows.is_child(locked, hwnd))
        && ui.windows.get(locked).is_ok()
    {
        ui.windows.lock_drawn = true;
        let p = ui.windows.place_ex(hwnd, clip)?;
        return Ok((p.root, p.origin, Some(Region::default())));
    }
    let w = ui.windows.get(hwnd)?;
    if w.parent != 0 && !ui.windows.visible_tree(hwnd)? {
        // Nothing of a child shows while it or a window above it is
        // hidden, so its DCs draw nothing (D1142): without this they
        // would draw in the top-level frame.
        let p = ui.windows.place_ex(hwnd, clip)?;
        return Ok((p.root, p.origin, Some(Region::default())));
    }
    if clip.window && w.parent == 0 {
        // A top-level window's window DC sees its native rectangle.
        let p = ui.windows.place_ex(hwnd, clip)?;
        let n = w.geo.native_rect();
        let native = Rect::new(n.left, n.top, n.right, n.bottom);
        let vis = p.vis.map_or_else(|| Region::from_rect(native), |v| v.intersect_rect(native));
        return Ok((p.root, p.origin, Some(vis)));
    }
    if clip == Clip::of_style(w.style, false) {
        let p = ui.windows.dc_place(hwnd)?;
        return Ok((p.root, p.origin, p.vis));
    }
    let p = ui.windows.place_ex(hwnd, clip)?;
    Ok((p.root, p.origin, p.vis))
}

impl<H: Host> Runtime<H> {
    fn paint_tid(&self) -> u32 {
        self.tid()
    }

    pub(crate) fn rt_frames(&self) -> RtFrames<'_> {
        RtFrames { frames: &self.frames }
    }

    /// A thread finished a redraw (it retrieves messages, or ends a paint):
    /// every dirty frame of the process is presented (D426).
    pub(crate) fn present_dirty(&self) {
        let Some(c) = self.platform.get() else { return };
        // No frame marked since the last look, which asked for every frame
        // dirty then (requests coalesce until the owner presents): nothing
        // to ask for, and no lock to take on a message loop's every peek.
        // A load, not a swap: no locked instruction on that path. Racing
        // threads may store an older count, which costs one more look,
        // never a missed one: each looks after reading its count.
        let marks = ::platform::video::marks();
        if self.frames_seen.load(std::sync::atomic::Ordering::Acquire) == marks {
            return;
        }
        self.frames_seen.store(marks, std::sync::atomic::Ordering::Release);
        let dirty: Vec<u64> =
            lock(&self.frames).iter().filter(|(_, f)| lock(f).dirty.is_some()).map(|(h, _)| *h).collect();
        for h in dirty {
            c.present(h);
        }
    }

    fn read_rect(&self, at: u64) -> std::result::Result<Rect, u32> {
        let b = self.mem.read_vec(at, 16).map_err(|_| BAD_POINTER)?;
        Ok(Rect::from_bytes(b.as_slice().try_into().expect("16 bytes")))
    }

    fn write_free(&self, at: u64, free: gdi::objects::Free) -> std::result::Result<(), u32> {
        if at == 0 {
            return Ok(());
        }
        let (base, len) = free.unwrap_or((0, 0));
        self.mem.write_pod(GuestPtr::new(at), &FreeBits { base, len }).map_err(|_| BAD_POINTER)
    }

    /// GetDCEx (M9 Task 46, D443), and GetDC and GetWindowDC through it
    /// (`use_style`: the clipping comes from the window's styles and its
    /// class's CS_PARENTDC, Learn's "Window Classes" and GetDC).
    fn get_dc_ex(&self, hwnd: u64, flags: u32, hrgn: u64, use_style: bool, tid: u32) -> R {
        let window = flags & DCX_WINDOW != 0;
        // The region is the system's once GetDCEx succeeds (Learn: "will
        // automatically delete it when it is no longer needed").
        let owned = if flags & (DCX_INTERSECTRGN | DCX_EXCLUDERGN) != 0 { hrgn } else { 0 };
        if hwnd == 0 {
            let h = lock(&self.gdi).window_dc(0, None, false, tid)?;
            if owned != 0 && lock(&self.gdi).region(owned).is_some() {
                let _ = lock(&self.gdi).delete_object(owned);
            }
            return Ok(h);
        }
        let (own, client_off, origin_screen, update, place) = {
            let mut ui = lock(&self.windows);
            let w = ui.windows.get(hwnd)?;
            let class_style = ui.windows.class(w.class)?.style;
            let parent_clips = w.parent != 0 && ui.windows.get(w.parent).is_ok_and(|p| p.style & WS_CLIPCHILDREN != 0);
            let clip = if use_style {
                let mut c = Clip::of_style(w.style, window);
                // A top-level window's window DC draws over its children (D366).
                c.children &= !(window && w.parent == 0);
                // CS_PARENTDC: a child's client DC is the parent's area,
                // unless the parent clips its children (Learn, "Window
                // Classes"; the WS_CLIPCHILDREN exception is memory).
                c.parent = !window && class_style & CS_PARENTDC != 0 && w.parent != 0 && !parent_clips;
                c
            } else {
                Clip {
                    window,
                    children: flags & DCX_CLIPCHILDREN != 0,
                    siblings: flags & DCX_CLIPSIBLINGS != 0,
                    parent: flags & DCX_PARENTCLIP != 0,
                }
            };
            let own = class_style & (CS_OWNDC | CS_CLASSDC) != 0 && flags & DCX_CACHE == 0;
            let sr = ui.windows.screen_rect(hwnd)?;
            let c = w.geo.client;
            let origin_screen = if window { (sr.left, sr.top) } else { (sr.left + c.left, sr.top + c.top) };
            let client_off = if window { (c.left, c.top) } else { (0, 0) };
            let update = w.update.clone();
            let place = dc_place_ex(&mut ui, hwnd, clip, flags & DCX_LOCKWINDOWUPDATE != 0)?;
            (own, client_off, origin_screen, update, place)
        };
        let mut g = lock(&self.gdi);
        // What the flags take from the visible region, in DC coordinates.
        let all =
            Rect::new(gdi::region::MIN_COORD, gdi::region::MIN_COORD, gdi::region::MAX_COORD, gdi::region::MAX_COORD);
        let mut extra: Option<Region> = None;
        let mut narrow = |r: Region, exclude: bool| {
            let base = extra.take().unwrap_or_else(|| Region::from_rect(all));
            extra = Some(if exclude { base.subtract(&r)? } else { base.intersect(&r)? });
            Ok::<(), u32>(())
        };
        if flags & (DCX_INTERSECTUPDATE | DCX_EXCLUDEUPDATE) != 0 {
            // The update region is in client coordinates.
            let u = update.offset(client_off.0, client_off.1);
            narrow(u, flags & DCX_INTERSECTUPDATE == 0)?;
        }
        if flags & (DCX_INTERSECTRGN | DCX_EXCLUDERGN) != 0 {
            // hrgnClip is in screen coordinates (Learn, WM_NCPAINT's
            // example passes its screen region). A NULL or non-region
            // handle intersects to nothing and excludes nothing (memory).
            let r = g.region(hrgn).cloned().unwrap_or_default().offset(-origin_screen.0, -origin_screen.1);
            narrow(r, flags & DCX_INTERSECTRGN == 0)?;
        }
        let place = match place {
            Some((root, o, Some(v))) if extra.is_some() => {
                Some((root, o, Some(v.intersect_on(&extra.unwrap_or_default(), &v.bounds())?)))
            }
            Some((root, o, v)) => Some((root, o, v.or(extra))),
            None => None,
        };
        let h = match g.own_dc(hwnd).filter(|_| own) {
            Some(h) => h,
            None => g.window_dc(hwnd, None, own, tid)?,
        };
        if let Some((root, o, v)) = place {
            g.set_place(h, root, o, v);
        }
        let owned = if g.region(owned).is_some() { owned } else { 0 };
        g.set_dc_extras(h, flags & DCX_NORESETATTRS != 0, owned);
        drop(g);
        // DCX_VALIDATE with DCX_INTERSECTUPDATE validates the update region
        // (memory: BeginPaint's own use).
        if flags & DCX_VALIDATE != 0 && flags & DCX_INTERSECTUPDATE != 0 {
            let _ = self.redraw_one(hwnd, None, RDW_VALIDATE | RDW_NOCHILDREN);
        }
        Ok(h)
    }

    pub(crate) fn attach_frame(&self, hwnd: u64, width: i32, height: i32) {
        let f: SharedFrame = Arc::new(Mutex::new(Frame::new(width.max(0) as u32, height.max(0) as u32)));
        lock(&self.frames).insert(hwnd, f.clone());
        if let Some(c) = self.platform.get() {
            c.attach_frame(hwnd, f);
        }
    }

    /// A window went: its frame and DCs with it.
    pub(crate) fn detach_frame(&self, hwnd: u64) {
        lock(&self.frames).remove(&hwnd);
        if let Some(c) = self.platform.get() {
            c.detach_frame(hwnd);
        }
        lock(&self.gdi).window_destroyed(hwnd);
    }

    /// Apply RDW_* `flags` to one window, `area` in client coordinates.
    pub(crate) fn redraw_one(&self, hwnd: u64, area: Option<&Region>, flags: u32) -> std::result::Result<(), u32> {
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        let w = ui.windows.get_mut(hwnd)?;
        let tid = w.owner.tid;
        let mut kick = false;
        if flags & RDW_INVALIDATE != 0 {
            kick |= w.invalidate(area, flags & RDW_ERASE != 0);
            if w.visible {
                w.frame |= flags & RDW_FRAME != 0;
                if flags & RDW_INTERNALPAINT != 0 && !w.internal {
                    w.internal = true;
                    kick = true;
                }
            }
        } else if flags & RDW_VALIDATE != 0 {
            match area {
                Some(r) => w.validate(r)?,
                None => w.validate_all(),
            }
        } else if flags & RDW_INTERNALPAINT != 0 && w.visible && !w.internal {
            w.internal = true;
            kick = true;
        }
        if flags & RDW_NOERASE != 0 {
            w.erase = false;
        }
        if flags & RDW_NOFRAME != 0 {
            w.frame = false;
        }
        if flags & RDW_NOINTERNALPAINT != 0 {
            w.internal = false;
        }
        if kick {
            ui.queues.invalidated(tid, now);
        }
        // The children (M9 Task 26, D366): RDW_ALLCHILDREN includes them,
        // RDW_NOCHILDREN leaves them, neither includes them unless the
        // window has WS_CLIPCHILDREN (Windows' documentation).
        let clip = ui.windows.get(hwnd).is_ok_and(|w| w.style & nt_layer::windows::WS_CLIPCHILDREN != 0);
        let children = flags & RDW_ALLCHILDREN != 0 || (flags & RDW_NOCHILDREN == 0 && !clip);
        if children && flags & (RDW_INVALIDATE | RDW_VALIDATE) != 0 {
            let kids = ui.windows.children_areas(hwnd, area);
            drop(ui);
            for (k, a) in kids {
                self.redraw_one(k, Some(&a), flags)?;
            }
        }
        Ok(())
    }

    /// The paint and GDI operations; `None` for another operation.
    pub(crate) fn paint_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        let tid = self.paint_tid();
        let mem = &*self.mem;
        Some(match operation {
            op::CLIENT_RECT => (|| {
                // In the calling thread's view (M9 Task 25, D340).
                let (w, h) = self.client_size_for_caller(a[0])?;
                self.mem.write(a[1], &Rect::sized(w, h).to_bytes()).map_err(|_| BAD_POINTER)?;
                Ok(1)
            })(),
            op::GET_DC => self.get_dc_ex(a[0], a[1] as u32, a[2], a[3] != 0, tid),
            op::RELEASE_DC => lock(&self.gdi).release_dc(a[1], tid).map(|()| 1),
            op::BEGIN_PAINT => (|| {
                let (place, update, erase, frame, unerased, own) = {
                    // The DC's clip and the update region are of one moment:
                    // a window that grew between them would lose what it
                    // gained, validated here and outside the DC. The place
                    // first: a paint that fails there leaves the region.
                    let mut ui = lock(&self.windows);
                    let place = dc_place(&mut ui, a[0], false)?;
                    let w = ui.windows.get_mut(a[0])?;
                    let class = w.class;
                    let (u, e, f, n) = w.begin_paint();
                    let own = ui.windows.class(class)?.style & 0x60 != 0;
                    (place, u, e, f, n, own)
                };
                let hdc = {
                    let mut g = lock(&self.gdi);
                    let h = match g.own_dc(a[0]).filter(|_| own) {
                        Some(h) => {
                            g.set_vis(h, Some(update.clone()));
                            h
                        }
                        None => g.window_dc(a[0], Some(update.clone()), own, tid)?,
                    };
                    if let Some((root, o, v)) = place {
                        g.set_place(h, root, o, v);
                    }
                    h
                };
                let b = update.bounds();
                let rc_paint = abi::Rect { left: b.left, top: b.top, right: b.right, bottom: b.bottom };
                let ps = PaintStruct { hdc, rc_paint, ..PaintStruct::default() };
                self.mem.write_pod(GuestPtr::new(a[1]), &ps).map_err(|_| BAD_POINTER)?;
                let r = PaintRecord {
                    ncpaint: u64::from(frame),
                    erase: u64::from(erase),
                    unerased: u64::from(unerased),
                    ..PaintRecord::default()
                };
                self.mem.write_pod(GuestPtr::new(a[2]), &r).map_err(|_| BAD_POINTER)?;
                Ok(hdc)
            })(),
            op::END_PAINT => (|| {
                self.present_dirty();
                let hdc = self.mem.read_u64(a[1]).map_err(|_| BAD_POINTER)?;
                let mut g = lock(&self.gdi);
                if let Some(d) = g.dc(hdc)
                    && matches!(&d.kind, gdi::objects::DcKind::Window(w) if w.own)
                {
                    g.set_vis(hdc, None);
                    return Ok(1);
                }
                g.release_dc(hdc, tid).map(|()| 1)
            })(),
            op::INVALIDATE => (|| {
                let (hwnd, rect, hrgn, flags) = (a[0], a[1], a[2], a[3] as u32);
                if flags & !0xFFF != 0 {
                    return Err(INVALID_FLAGS);
                }
                let area = if hrgn != 0 {
                    // A handle that is no region (M9 Task 46, D443; memory).
                    Some(lock(&self.gdi).region(hrgn).cloned().ok_or(err::INVALID_HANDLE)?)
                } else if rect != 0 {
                    Some(Region::from_rect(self.read_rect(rect)?.normalized()))
                } else {
                    None
                };
                if hwnd == 0 {
                    // The desktop: every window of this process.
                    let all: Vec<u64> = lock(&self.windows).windows.all_windows().into_iter().map(|(h, _)| h).collect();
                    for h in all {
                        let _ = self.redraw_one(h, None, flags);
                    }
                    return Ok(1);
                }
                self.redraw_one(hwnd, area.as_ref(), flags)?;
                Ok(1)
            })(),
            op::UPDATE_RECT => (|| {
                let r = lock(&self.windows).windows.get(a[0])?.update.bounds();
                if a[1] != 0 {
                    self.mem.write(a[1], &r.to_bytes()).map_err(|_| BAD_POINTER)?;
                }
                Ok(u64::from(!r.is_empty()))
            })(),
            op::UPDATE_RGN => (|| {
                let u = lock(&self.windows).windows.get(a[0])?.update.clone();
                let kind = u.kind();
                lock(&self.gdi).set_region(a[1], u);
                Ok(kind as u64)
            })(),
            op::ERASE_NOW => (|| {
                let ctx = nt_layer::CallCtx { pid: self.ctx.pid, tid };
                let (update, frame) = {
                    let mut ui = lock(&self.windows);
                    let w = ui.windows.owned(a[0], ctx)?;
                    let frame = std::mem::take(&mut w.frame);
                    // SWP_FRAMECHANGED erases the whole client once (M9 Task 25).
                    let once = w.geo.erase_once;
                    let update = if once { Region::from_rect(w.client()) } else { w.update.clone() };
                    let erase = once || (w.erase && !update.is_empty());
                    // Placed with the update region, as BeginPaint's DC. When
                    // no DC can be placed (D1310) the erase stays due, and
                    // BeginPaint reports the failure.
                    let place = if erase { dc_place(&mut ui, a[0], false).ok() } else { None };
                    if place.is_some() || !erase {
                        // The background is erased now; BeginPaint does not again.
                        let w = ui.windows.owned(a[0], ctx)?;
                        (w.geo.erase_once, w.erase) = (false, false);
                    }
                    (place.map(|p| (update, p)), frame)
                };
                let hdc = match update {
                    Some((update, place)) => {
                        let mut g = lock(&self.gdi);
                        let h = g.window_dc(a[0], Some(update), false, tid)?;
                        if let Some((root, o, v)) = place {
                            g.set_place(h, root, o, v);
                        }
                        h
                    }
                    None => 0,
                };
                let r = PaintRecord { ncpaint: u64::from(frame), hdc, ..PaintRecord::default() };
                self.mem.write_pod(GuestPtr::new(a[1]), &r).map_err(|_| BAD_POINTER)?;
                Ok(1)
            })(),
            op::ERASE_DONE => {
                if a[2] == 0 {
                    let ctx = nt_layer::CallCtx { pid: self.ctx.pid, tid };
                    if let Ok(w) = lock(&self.windows).windows.owned(a[0], ctx) {
                        w.unerased = true;
                    }
                }
                lock(&self.gdi).release_dc(a[1], tid).map(|()| 1)
            }
            op::PAINT_PENDING => (|| {
                let ui = lock(&self.windows);
                let w = ui.windows.get(a[0])?;
                Ok(u64::from(w.visible && !w.update.is_empty()))
            })(),
            // `[index, kind]`: GetStockObject, or GetSysColorBrush (kind 1).
            op::GDI_STOCK if a[1] == 1 => Ok(lock(&self.gdi).sys_color_brush(a[0] as i32)),
            op::GDI_STOCK if a[1] == 2 => Ok(u64::from(lock(&self.gdi).set_sys_color(a[0] as usize, a[2] as u32))),
            op::GDI_STOCK if a[1] == 3 => {
                let (now, most) =
                    if a[0] & 1 == 0 && a[0] != 4 { lock(&self.gdi).tally() } else { lock(&self.windows).tally() };
                Ok(if a[0] >= 2 { most } else { now } as u64)
            }
            op::GDI_STOCK => Ok(lock(&self.gdi).stock(a[0] as i32)),
            op::GDI_CREATE_DC => lock(&self.gdi).create_compatible_dc(a[0], tid),
            op::GDI_DELETE_DC => (|| {
                let free = lock(&self.gdi).delete_dc(a[0])?;
                self.write_free(a[1], free)?;
                Ok(1)
            })(),
            op::GDI_CREATE_BITMAP => (|| {
                let mut g = lock(&self.gdi);
                let h = g.create_bitmap(i(a[0]), i(a[1]), a[2] as u32, a[3] as u32, None)?;
                if a[4] != 0
                    && g.bitmap(h).is_some_and(|b| b.layout.size() > 0)
                    && h != g.stock(gdi::objects::STOCK_BITMAP)
                {
                    let n = g.bitmap(h).expect("made").layout.size() as usize;
                    match self.mem.read_vec(a[4], n) {
                        Ok(bits) => g.set_bitmap_bits(h, &bits),
                        Err(_) => {
                            let _ = g.delete_object(h);
                            return Err(BAD_POINTER);
                        }
                    }
                }
                Ok(h)
            })(),
            op::GDI_COMPAT_BITMAP => lock(&self.gdi).create_compatible_bitmap(a[0], i(a[1]), i(a[2])),
            op::GDI_DIB_PREPARE | op::GDI_DIB_CREATE => (|| {
                let mut g = lock(&self.gdi);
                let refused = |r: Refused| match r {
                    Refused::Silent => (0, 0u64),
                    Refused::Param | Refused::Fault => (err::INVALID_PARAMETER, 0),
                    Refused::ParamUntouched => (err::INVALID_PARAMETER, 1),
                };
                let parsed = Info::read(mem, a[1]).and_then(|info| {
                    let pal = if a[0] != 0 { g.dc_palette(a[0]) } else { None };
                    dib::section(&info, a[2] as u32, pal.as_deref())
                });
                let mut section = match parsed {
                    Ok(s) => s,
                    Err(r) => {
                        let (e, flags) = refused(r);
                        if operation == op::GDI_DIB_PREPARE {
                            // `flags` alone (D706).
                            let _ =
                                self.mem.write_pod(field!(GuestPtr::<DibPrepare>::new(a[3]), DibPrepare.flags), &flags);
                        }
                        return Err(e);
                    }
                };
                if operation == op::GDI_DIB_PREPARE {
                    let flags = if section.sets_param_error { 2u64 } else { 0 };
                    let answer = DibPrepare { size: section.layout.size(), flags };
                    self.mem.write_pod(GuestPtr::new(a[3]), &answer).map_err(|_| BAD_POINTER)?;
                    return Ok(1);
                }
                // A file mapping's view: its handle and offset (D744 §9).
                section.file = (a[4], a[5] as u32);
                g.add_section(section, a[3])
            })(),
            op::GDI_SELECT => (|| {
                let (v, free) = lock(&self.gdi).select(a[0], a[1])?;
                self.write_free(a[2], free)?;
                Ok(v)
            })(),
            op::GDI_DELETE => (|| {
                let free = lock(&self.gdi).delete_object(a[0])?;
                self.write_free(a[1], free)?;
                Ok(1)
            })(),
            op::GDI_OBJECT => (|| {
                let (n, bytes) = lock(&self.gdi).object_bytes(a[0], a[1] as u32, a[2] != 0, a[3] != 0)?;
                if a[2] != 0 && !bytes.is_empty() {
                    self.mem.write(a[2], &bytes).map_err(|_| BAD_POINTER)?;
                }
                Ok(u64::from(n))
            })(),
            op::GDI_CAPS => {
                let d = self.caps_display();
                lock(&self.gdi).caps(a[0], i(a[1]), d).map(|v| v as i64 as u64)
            }
            op::GDI_BRUSH => lock(&self.gdi).create_brush(a[0] as u32),
            op::GDI_RECT_RGN => lock(&self.gdi).create_rect_rgn(i(a[0]), i(a[1]), i(a[2]), i(a[3])),
            op::GDI_PATBLT => {
                let f = self.rt_frames();
                lock(&self.gdi).pat_blt(a[0], mem, &f, i(a[1]), i(a[2]), i(a[3]), i(a[4]), a[5] as u32).map(|()| 1)
            }
            op::GDI_FILL_RECT => (|| {
                if !lock(&self.gdi).is_dc(a[0]) {
                    return Err(err::INVALID_HANDLE);
                }
                let r = self.read_rect(a[1])?;
                let f = self.rt_frames();
                lock(&self.gdi).fill_rect(a[0], mem, &f, r, a[2]).map(|()| 1)
            })(),
            op::GDI_BLT => {
                let f = self.rt_frames();
                let (d, s) = ((i(a[1]), i(a[2]), i(a[3]), i(a[4])), (i(a[6]), i(a[7]), i(a[8]), i(a[9])));
                lock(&self.gdi).stretch_blt(mem, &f, a[0], d, a[5], s, a[10] as u32, a[11] != 0).map(|()| 1)
            }
            op::GDI_SET_DIBITS => {
                let f = self.rt_frames();
                let (d, src) = ((i(a[1]), i(a[2]), i(a[3]), i(a[4])), (i(a[5]), i(a[6])));
                lock(&self.gdi)
                    .set_dibits(mem, &f, a[0], d, src, a[7] as u32, a[8] as u32, a[9], a[10], a[11] as u32)
                    .map(u64::from)
            }
            op::GDI_STRETCH_DIBITS => (|| {
                let v = self.mem.read_pod(GuestPtr::<StretchDibits>::new(a[0])).map_err(|_| BAD_POINTER)?;
                let f = self.rt_frames();
                let d = (i(v.x), i(v.y), i(v.width), i(v.height));
                let s = (i(v.src_x), i(v.src_y), i(v.src_width), i(v.src_height));
                lock(&self.gdi)
                    .stretch_dibits(mem, &f, v.hdc, d, s, v.bits, v.info, v.usage as u32, v.rop as u32)
                    .map(u64::from)
            })(),
            op::GDI_TEXT => self.text_op(a),
            op::GDI_DC => self.gdi_dc_op(a),
            op::GDI_GET_DIBITS => {
                lock(&self.gdi).get_dibits(mem, a[0], a[1], a[2] as u32, a[3] as u32, a[4], a[5]).map(u64::from)
            }
            _ => return None,
        })
    }

    /// DefWindowProc's WM_ERASEBKGND: the class background brush over the
    /// DC's area; 1 if there is one (run r1, nobrush-ps: fErase stays set
    /// without one).
    pub(crate) fn default_erase(&self, hwnd: u64, hdc: u64) -> u64 {
        let brush = {
            let ui = lock(&self.windows);
            match ui.windows.get(hwnd).and_then(|w| ui.windows.class(w.class)) {
                Ok(c) => c.brush,
                Err(_) => return 0,
            }
        };
        if brush == 0 {
            return 0;
        }
        let f = self.rt_frames();
        let all =
            Rect::new(gdi::region::MIN_COORD, gdi::region::MIN_COORD, gdi::region::MAX_COORD, gdi::region::MAX_COORD);
        u64::from(lock(&self.gdi).fill_rect(hdc, &*self.mem, &f, all, brush).is_ok())
    }
}

/// Whether window `hwnd`'s frame keeps its aspect on a surface of another
/// size (a fullscreen window of an emulated mode, M9 Task 25, D342).
pub(crate) fn set_fit(frames: &Mutex<HashMap<u64, SharedFrame>>, hwnd: u64, fit: bool) {
    if let Some(f) = lock(frames).get(&hwnd) {
        let mut f = lock(f);
        if f.fit != fit {
            f.fit = fit;
            f.mark_all();
        }
    }
}

/// A new client size: the frame follows, keeping its top-left pixels
/// (D336, D341).
pub(crate) fn resize_frame(frames: &Mutex<HashMap<u64, SharedFrame>>, hwnd: u64, width: i32, height: i32) {
    if let Some(f) = lock(frames).get(&hwnd) {
        lock(f).resize(width.max(0) as u32, height.max(0) as u32);
    }
}
