//! GDI frames on Wayland in minwine's own `wl_shm` buffers on SDL's
//! `wl_surface` (D1031), instead of SDL's window surface and its GLES
//! renderer (D237). [`plan`] decides where a frame goes and which buffer is
//! written, [`copy`] writes it, [`Presenter`] keeps each window's buffers
//! and speaks to the compositor through a [`Wire`]: wayland-rs's in the
//! process ([`wayland`], D1032), a recording in the tests.
//!
//! Every present is `attach`, damage and `commit` in one call, with no SDL
//! call between them, so the presenter never leaves state pending on SDL's
//! surface (D1031). Commits follow the window's frame callbacks: at most one
//! per compositor frame, the frame drawn last winning, never waiting longer
//! than SDL's own GLES swap does ([`plan::Pace`], D1034). Everything runs on
//! the SDL owner thread.

pub(crate) mod copy;
pub(crate) mod pixels;
pub(crate) mod plan;
#[cfg(test)]
mod tests;
pub(crate) mod wayland;

use std::collections::HashMap;
use std::ffi::c_void;
use std::os::fd::{AsFd, BorrowedFd};
use std::ptr::NonNull;
use std::time::Instant;

use copy::{Source, Target};
use pixels::Pixels;
use plan::{Gate, Mapping, Pace, Pick, Rect};

use crate::window::Presented;

/// How a commit damages the surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Damage {
    /// `wl_surface.damage_buffer` (version 4 on), in buffer pixels.
    Buffer(Rect),
    /// `wl_surface.damage` of everything, on older surfaces (what SDL does).
    Everything,
}

/// The requests and events the presenter needs.
pub(crate) trait Wire {
    type Surface;
    type Pool;
    type Buffer;
    type Callback;

    /// A handle on SDL's `wl_surface` at `ptr`, which stays SDL's.
    ///
    /// # Safety
    ///
    /// `ptr` is a live `wl_surface` proxy on this wire's display and stays
    /// live while the handle exists.
    unsafe fn surface(&mut self, ptr: NonNull<c_void>) -> Result<Self::Surface, String>;
    fn version(&self, surface: &Self::Surface) -> u32;
    /// `wl_shm.create_pool` of `size` bytes of `fd`.
    fn pool(&mut self, fd: BorrowedFd<'_>, size: i32) -> Self::Pool;
    /// `wl_shm_pool.create_buffer` at offset 0, ARGB8888 with `alpha`,
    /// else XRGB8888; its release is reported under `key`.
    fn buffer(&mut self, pool: &Self::Pool, width: i32, height: i32, alpha: bool, key: u64) -> Self::Buffer;
    fn destroy_buffer(&mut self, buffer: Self::Buffer);
    fn destroy_pool(&mut self, pool: Self::Pool);
    /// `wl_surface.frame` on the presenter's queue; its `done` is reported
    /// under `key`. Asked right before the commit that carries it.
    fn frame(&mut self, surface: &Self::Surface, key: u64) -> Self::Callback;
    /// Let go of a callback whose `done` has not come: `wl_callback` has no
    /// request, so only our proxy goes, and a `done` that still comes is
    /// dropped by libwayland.
    fn drop_callback(&mut self, callback: Self::Callback);
    /// `attach(buffer, 0, 0)`, the damage, `commit`.
    fn commit(&mut self, surface: &Self::Surface, buffer: &Self::Buffer, damage: Damage);
    /// Send what is queued; a full socket is not an error.
    fn flush(&mut self) -> Result<(), String>;
    /// Run the events already read for the presenter's queue (never
    /// blocks); the keys of released buffers go to `released`, those of
    /// done frame callbacks to `done` (their proxies are gone then: `done`
    /// is `wl_callback`'s destructor).
    fn dispatch(&mut self, released: &mut Vec<u64>, done: &mut Vec<u64>) -> Result<(), String>;
    /// The compositor reads a buffer's memory once, however often it is
    /// committed (gamescope): each frame needs a new one.
    fn reads_once(&self) -> bool {
        false
    }
    /// Release `wl_shm` before the wire is dropped.
    fn close(&mut self);
}

/// A window's side of a present.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Surface {
    /// SDL's `wl_surface` of the window.
    pub ptr: NonNull<c_void>,
    /// `SDL_GetWindowSizeInPixels`: the buffer's size.
    pub width: i32,
    pub height: i32,
    /// `SDL_WINDOW_TRANSPARENT` (D443): ARGB8888 buffers, else XRGB8888.
    pub transparent: bool,
}

/// A frame's side of a present.
#[derive(Clone, Copy)]
pub(crate) struct Frame<'a> {
    pub source: Source<'a>,
    /// The changed rectangle, in frame pixels (`[x0, y0, x1, y1]`).
    pub dirty: [i32; 4],
    /// Scale keeping the aspect ratio, on black (D342).
    pub fit: bool,
    /// The frame's alpha is meaningful (a layered window's, D443).
    pub alpha: bool,
}

struct Slot<W: Wire> {
    plan: plan::Slot,
    /// The key its current buffer's release comes under.
    key: u64,
    pixels: Pixels,
    pool: W::Pool,
    buffer: W::Buffer,
}

struct Window<W: Wire> {
    /// SDL's `wl_surface` the handle wraps.
    ptr: NonNull<c_void>,
    surface: W::Surface,
    alpha: bool,
    slots: Vec<Slot<W>>,
    /// Held by Vulkan (D754): no commit.
    suspended: bool,
    /// The next commit damages the whole buffer (shown, exposed, resized,
    /// back from Vulkan).
    reset: bool,
    /// The size of the last commit.
    size: (i32, i32),
    /// Whether the compositor drew the last commit (D1034).
    pace: Pace,
    /// The frame callback `pace` waits for.
    callback: Option<W::Callback>,
}

impl<W: Wire> Window<W> {
    /// Stop waiting for the pending frame callback, if any (D1034).
    fn cancel(&mut self, wire: &mut W) {
        self.pace.cancel();
        if let Some(c) = self.callback.take() {
            wire.drop_callback(c);
        }
    }
}

/// The presenter of one process's windows (D1031).
pub(crate) struct Presenter<W: Wire> {
    /// Opened at the first present, closed at `teardown`.
    wire: Option<W>,
    /// The wire could not be opened, or the connection failed.
    broken: Option<String>,
    windows: HashMap<u64, Window<W>>,
    /// Windows whose failure was reported: the failures since.
    failures: HashMap<u64, u32>,
    next_key: u64,
    released: Vec<u64>,
    done: Vec<u64>,
}

impl<W: Wire> std::fmt::Debug for Presenter<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Presenter")
            .field("open", &self.wire.is_some())
            .field("broken", &self.broken)
            .field("windows", &self.windows.len())
            .finish()
    }
}

impl<W: Wire> Default for Presenter<W> {
    fn default() -> Self {
        Presenter {
            wire: None,
            broken: None,
            windows: HashMap::new(),
            failures: HashMap::new(),
            next_key: 1,
            released: Vec::new(),
            done: Vec::new(),
        }
    }
}

fn destroy<W: Wire>(wire: &mut W, s: Slot<W>) {
    wire.destroy_buffer(s.buffer);
    wire.destroy_pool(s.pool);
}

/// Destroy the slots `which` picks that are free; mark the busy ones it
/// picks retired, to go at their release.
fn retire<W: Wire>(wire: &mut W, slots: &mut Vec<Slot<W>>, which: impl Fn(&plan::Slot) -> bool) {
    let mut i = 0;
    while i < slots.len() {
        if !which(&slots[i].plan) {
            i += 1;
        } else if slots[i].plan.busy {
            slots[i].plan.retired = true;
            i += 1;
        } else {
            destroy(wire, slots.remove(i));
        }
    }
}

impl<W: Wire> Presenter<W> {
    /// Present `frame` on window `id` at `now`, opening the wire with `open`
    /// at the first present. The first failure of a window is returned;
    /// later ones are counted and reported by [`Presenter::forget`].
    ///
    /// # Safety
    ///
    /// `surface.ptr` is window `id`'s live `wl_surface` proxy on the
    /// display `open` connects to, and stays live until the caller's
    /// [`Presenter::forget`] of `id` or [`Presenter::teardown`].
    pub(crate) unsafe fn present(
        &mut self,
        id: u64,
        open: impl FnOnce() -> Result<W, String>,
        surface: Surface,
        frame: Frame<'_>,
        now: Instant,
    ) -> Result<Presented, String> {
        // SAFETY: the caller's contract, passed on.
        match unsafe { self.present_once(id, open, surface, frame, now) } {
            Ok(p) => Ok(p),
            Err(e) => match self.failures.get_mut(&id) {
                Some(n) => {
                    *n += 1;
                    Ok(Presented::Skipped)
                }
                None => {
                    self.failures.insert(id, 0);
                    Err(e)
                }
            },
        }
    }

    /// # Safety
    ///
    /// As for [`Presenter::present`].
    unsafe fn present_once(
        &mut self,
        id: u64,
        open: impl FnOnce() -> Result<W, String>,
        surface: Surface,
        frame: Frame<'_>,
        now: Instant,
    ) -> Result<Presented, String> {
        let (dw, dh) = (surface.width, surface.height);
        let (fw, fh) = (frame.source.width, frame.source.height);
        let frame_bytes = (fw as usize).saturating_mul(fh as usize).saturating_mul(4);
        if dw <= 0 || dh <= 0 || fw == 0 || fh == 0 || frame.source.pixels.len() < frame_bytes {
            return Ok(Presented::Skipped);
        }
        if self.wire.is_none() && self.broken.is_none() {
            match open() {
                Ok(w) => self.wire = Some(w),
                Err(e) => self.broken = Some(e),
            }
        }
        self.dispatch()?;
        if let Some(e) = &self.broken {
            return Err(e.clone());
        }
        let Some(wire) = self.wire.as_mut() else { return Err("wl_shm presenter: not open".into()) };

        let stale = self.windows.get(&id).is_some_and(|w| w.ptr != surface.ptr || w.alpha != surface.transparent);
        if stale && let Some(mut w) = self.windows.remove(&id) {
            w.cancel(wire);
            for s in w.slots {
                destroy(wire, s);
            }
        }
        let w = match self.windows.entry(id) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                // SAFETY: the caller's contract: SDL's live surface of `id`,
                // live until `forget(id)` or `teardown`, which drop the
                // handle.
                let handle = unsafe { wire.surface(surface.ptr) }?;
                v.insert(Window {
                    ptr: surface.ptr,
                    surface: handle,
                    alpha: surface.transparent,
                    slots: Vec::new(),
                    suspended: false,
                    reset: true,
                    size: (0, 0),
                    pace: Pace::default(),
                    callback: None,
                })
            }
        };
        if w.suspended {
            return Ok(Presented::Skipped);
        }
        let Some(bytes) = plan::buffer_bytes(dw, dh) else {
            return Err(format!("wl_shm presenter: a {dw}x{dh} buffer is larger than wl_shm's sizes allow"));
        };
        let m = Mapping::new(fw, fh, dw, dh, frame.fit);
        let whole = w.reset || w.size != (dw, dh);
        let damage = if whole { Rect::full(dw, dh) } else { m.destination(frame.dirty) };
        if damage.is_empty() {
            return Ok(Presented::Skipped);
        }
        // One commit per compositor frame (D1034): until the last one is
        // drawn, or SDL's timeout passed, the present waits.
        match w.pace.gate(now) {
            Gate::Wait => return Ok(Presented::Deferred),
            Gate::Go { dropped: Some(_) } => w.cancel(wire),
            Gate::Go { dropped: None } => {}
        }

        let plans: Vec<plan::Slot> = w.slots.iter().map(|s| s.plan).collect();
        let i = match plan::pick(&plans, dw, dh) {
            Pick::Defer => return Ok(Presented::Deferred),
            Pick::Reuse(i) if !wire.reads_once() => i,
            pick @ (Pick::Reuse(i) | Pick::Rebuffer(i)) => {
                let key = self.next_key;
                self.next_key += 1;
                let s = &mut w.slots[i];
                let b = wire.buffer(&s.pool, dw, dh, w.alpha, key);
                wire.destroy_buffer(std::mem::replace(&mut s.buffer, b));
                s.key = key;
                if pick == Pick::Rebuffer(i) {
                    s.plan.width = dw;
                    s.plan.height = dh;
                    s.plan.stale = Rect::full(dw, dh);
                }
                i
            }
            Pick::Make => {
                // The free slots left are too small for the size.
                retire(wire, &mut w.slots, |s| !s.busy);
                let capacity = plan::capacity_for(bytes);
                let (fd, pixels) =
                    Pixels::create(capacity).map_err(|e| format!("wl_shm presenter: a {capacity}-byte buffer: {e}"))?;
                // `capacity_for` keeps to wl_shm's 32-bit sizes.
                let pool = wire.pool(fd.as_fd(), capacity as i32);
                drop(fd);
                let key = self.next_key;
                self.next_key += 1;
                let buffer = wire.buffer(&pool, dw, dh, w.alpha, key);
                let stale = Rect::full(dw, dh);
                let plan = plan::Slot { busy: false, retired: false, width: dw, height: dh, capacity, stale };
                w.slots.push(Slot { plan, key, pixels, pool, buffer });
                w.slots.len() - 1
            }
        };

        let s = &mut w.slots[i];
        let region = plan::region(&s.plan, damage, dw, dh);
        let mut target = Target { bytes: &mut s.pixels.bytes()[..bytes], width: dw, height: dh };
        copy::render(&mut target, frame.source, &m, region, w.alpha && !frame.alpha);
        let mut plans: Vec<plan::Slot> = w.slots.iter().map(|s| s.plan).collect();
        plan::written(&mut plans, i, damage);
        for (s, p) in w.slots.iter_mut().zip(plans) {
            s.plan = p;
        }
        w.slots[i].plan.busy = true;
        let d = if wire.version(&w.surface) < 4 { Damage::Everything } else { Damage::Buffer(damage) };
        let key = self.next_key;
        self.next_key += 1;
        w.callback = Some(wire.frame(&w.surface, key));
        w.pace.requested(key, now);
        wire.commit(&w.surface, &w.slots[i].buffer, d);
        w.reset = false;
        w.size = (dw, dh);
        if let Err(e) = wire.flush() {
            self.broken = Some(e.clone());
            return Err(e);
        }
        Ok(Presented::Shown)
    }

    /// Window `id` waits for its last commit's frame callback (D1034): a
    /// present at `now` would be deferred. The callbacks already read are
    /// dispatched first; never blocks.
    pub(crate) fn waiting(&mut self, id: u64, now: Instant) -> bool {
        // A broken connection is reported by the window's next present.
        let _ = self.dispatch();
        self.broken.is_none() && self.windows.get(&id).is_some_and(|w| !w.suspended && w.pace.gate(now) == Gate::Wait)
    }

    /// When a present of window `id` waits no longer for the frame callback
    /// (D1034).
    pub(crate) fn wait_ends(&self, id: u64) -> Option<Instant> {
        self.windows.get(&id)?.pace.end()
    }

    /// The wire, once a present has opened it.
    pub(crate) fn wire(&self) -> Option<&W> {
        self.wire.as_ref()
    }

    /// Collect the compositor's releases and frame callbacks (never blocks):
    /// released slots are free again, released retired ones destroyed, a
    /// window whose callback is done may commit. A connection failure is
    /// returned once, then reported by each window's next present.
    pub(crate) fn dispatch(&mut self) -> Result<(), String> {
        if self.broken.is_some() {
            return Ok(());
        }
        let Some(wire) = self.wire.as_mut() else { return Ok(()) };
        if let Err(e) = wire.dispatch(&mut self.released, &mut self.done) {
            self.broken = Some(e.clone());
            return Err(e);
        }
        for key in self.done.drain(..) {
            // The proxy is gone with its `done`: only the handle is dropped.
            for w in self.windows.values_mut() {
                if w.pace.done(key) {
                    w.callback = None;
                    break;
                }
            }
        }
        for key in self.released.drain(..) {
            for w in self.windows.values_mut() {
                if let Some(j) = w.slots.iter().position(|s| s.key == key) {
                    w.slots[j].plan.busy = false;
                    if w.slots[j].plan.retired {
                        destroy(wire, w.slots.remove(j));
                    }
                    break;
                }
            }
        }
        Ok(())
    }

    /// The next commit of `id` damages the whole buffer, and goes without
    /// waiting for a frame callback that may never come (D1034): the window
    /// was shown or exposed, or its pixel size changed.
    pub(crate) fn reset(&mut self, id: u64) {
        if let Some(w) = self.windows.get_mut(&id) {
            w.reset = true;
            if let Some(wire) = self.wire.as_mut() {
                w.cancel(wire);
            }
        }
    }

    /// Window `id` was hidden: of its free slots only the one lacking the
    /// least stays, and its pending frame callback is dropped (an unmapped
    /// surface is not drawn, D1034).
    pub(crate) fn hide(&mut self, id: u64) {
        let (Some(wire), Some(w)) = (self.wire.as_mut(), self.windows.get_mut(&id)) else { return };
        w.cancel(wire);
        let keep = w
            .slots
            .iter()
            .filter(|s| !s.plan.busy && !s.plan.retired)
            .min_by_key(|s| s.plan.stale.area())
            .map(|s| s.key);
        let mut i = 0;
        while i < w.slots.len() {
            let s = &w.slots[i].plan;
            if !s.busy && !s.retired && Some(w.slots[i].key) != keep {
                destroy(wire, w.slots.remove(i));
            } else {
                i += 1;
            }
        }
        w.reset = true;
    }

    /// Vulkan takes window `id` (D754): no commit until [`Presenter::resume`];
    /// free slots go now, the one on screen at its release or at the resume.
    pub(crate) fn suspend(&mut self, id: u64) {
        let (Some(wire), Some(w)) = (self.wire.as_mut(), self.windows.get_mut(&id)) else { return };
        w.suspended = true;
        // The driver's commits may draw it, or not: the first GDI commit
        // after the release does not wait for it (D1034).
        w.cancel(wire);
        retire(wire, &mut w.slots, |_| true);
    }

    /// Window `id` is GDI's again: every slot left goes, released or not
    /// (with explicit sync a release never comes, D949), and the next
    /// commit is whole.
    pub(crate) fn resume(&mut self, id: u64) {
        let Some(w) = self.windows.get_mut(&id) else { return };
        w.suspended = false;
        w.reset = true;
        if let Some(wire) = self.wire.as_mut() {
            w.cancel(wire);
            for s in w.slots.drain(..) {
                destroy(wire, s);
            }
        }
    }

    /// Window `id` is being destroyed: its frame callback and buffers go,
    /// and the handle on its surface, before SDL destroys the surface. The
    /// count of failures after the reported one, if any.
    pub(crate) fn forget(&mut self, id: u64) -> Option<String> {
        if let Some(mut w) = self.windows.remove(&id)
            && let Some(wire) = self.wire.as_mut()
        {
            w.cancel(wire);
            for s in w.slots {
                destroy(wire, s);
            }
        }
        match self.failures.remove(&id) {
            Some(n) if n > 0 => Some(format!("wl_shm presenter: {n} later presents failed too")),
            _ => None,
        }
    }

    /// SDL's video is closing: every window is forgotten, `wl_shm` released
    /// and the wire dropped, before SDL disconnects the display. The
    /// failure counts [`Presenter::forget`] reports, by window.
    pub(crate) fn teardown(&mut self) -> Vec<(u64, String)> {
        let ids: Vec<u64> = self.windows.keys().chain(self.failures.keys()).copied().collect();
        let mut counts = Vec::new();
        for id in ids {
            if let Some(m) = self.forget(id) {
                counts.push((id, m));
            }
        }
        if let Some(mut wire) = self.wire.take() {
            wire.close();
        }
        self.broken = None;
        counts.sort();
        counts.dedup();
        counts
    }
}
