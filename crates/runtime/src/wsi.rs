//! The surface contract's window side (M10, D754 §1).
//!
//! `vkCreateWin32SurfaceKHR` acquires a window through the SDL owner thread
//! (D230): the owner destroys SDL's framebuffer, stops presenting GDI's
//! frame and answers the window's Wayland objects and size. The state of
//! every window a surface holds is `vulkan::surface::Surfaces`, kept here
//! with the window each token names and the window's last size:
//!
//! - a release gives the window back to GDI, whose frame is presented
//!   again, as for an expose;
//! - `DestroyWindow` on a held window hides the native window instead of
//!   destroying it; the last release destroys it ([`Wsi::destroyed`]);
//! - the owner's size, state and display events move the snapshot
//!   ([`Wsi::observe`]). They arrive on the owner thread, so nothing here
//!   waits for the owner while handling them.
//!
//! The lock is a leaf: it is never held across a round trip to the owner
//! or a driver call.
//!
//! A window's acquisition, its release and its destruction take turns
//! ([`Wsi::turn`], D761): each decides under the lock and then makes its
//! round trip to the owner, and another of them on the same window must
//! not slip in between. Otherwise `DestroyWindow` could free the
//! `wl_surface` the owner just handed to an acquisition, or a release
//! decided before a new acquisition could undo it at the owner. The turn
//! is held across the round trip; nothing the owner thread runs takes one.

use std::collections::{HashMap, HashSet};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use nt_types::vulkan::result;
use nt_types::window::swap;
use platform::service::Command;
use platform::video::{Command as Video, WindowEvent, WsiSize};
use vulkan::engine::{FifoFrame, WaylandWindow};
use vulkan::surface::{Acquired, Destroyed, Released, Size, Slot, Snapshot, Surfaces, Token};

use crate::dispatch::{Runtime, blocked, lock};
use crate::vm::Host;

/// The window system as the Vulkan host side sees it (D754 §1).
pub(crate) trait WindowSystem {
    fn acquire(&self, hwnd: u64) -> Result<WaylandWindow, i32>;
    fn release(&self, token: u64);
    fn snapshot(&self, token: u64) -> Option<Snapshot>;
    /// The window `token` names, one destroyed meanwhile too, until its last
    /// surface goes.
    fn window_of(&self, token: u64) -> Option<u64>;
    /// Before a FIFO present of the window: whether the driver may get it
    /// (D1090).
    fn fifo_frame(&self, token: u64, f: FifoFrame) -> bool;
    /// The window is not drawn; `look` looks at its last FIFO frame now.
    fn undrawn(&self, token: u64, look: bool) -> bool;
    fn wayland_display(&self) -> u64;
    /// The adapter LUID of the card with DRM minor `minor` (D825).
    fn adapter_luid(&self, minor: u32) -> Option<u64>;
}

/// The process's surface state.
#[derive(Debug, Default)]
pub(crate) struct Wsi {
    state: Mutex<State>,
    /// SDL's global `wl_display`, once the owner answered one.
    display: OnceLock<u64>,
    /// The windows (slots) whose acquisition, release or destruction is
    /// under way, one at a time per window ([`Wsi::turn`]).
    busy: Mutex<HashSet<Slot>>,
    turn_over: Condvar,
}

/// A window's turn ([`Wsi::turn`]); the next one may start when it drops.
pub(crate) struct Turn<'a> {
    wsi: &'a Wsi,
    slot: Slot,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        lock(&self.wsi.busy).remove(&self.slot);
        self.wsi.turn_over.notify_all();
    }
}

/// Size events seen while an acquisition waits for the owner's answer.
#[derive(Clone, Copy, Debug, Default)]
struct Pending {
    pixels: Option<(u32, u32)>,
    minimized: Option<bool>,
    scale: Option<f32>,
}

#[derive(Debug, Default)]
struct State {
    surfaces: Surfaces,
    /// The window (its HWND, the native window's id) each held token names.
    windows: HashMap<u64, u64>,
    /// The last size of each held window.
    sizes: HashMap<u64, Size>,
    /// The windows fullscreen in a mode the program set, with that mode's
    /// size ([`Wsi::set_mode`]).
    modes: HashMap<u64, (u32, u32)>,
    /// The windows whose acquisition waits for the owner, with the size
    /// events seen meanwhile: they are newer than the answer's size or
    /// agree with it (D761).
    pending: HashMap<u64, Pending>,
}

/// A window's slot in the contract: its HWND's slot bits (D538).
fn slot(hwnd: u64) -> Slot {
    hwnd as Slot
}

fn to_size(s: WsiSize) -> Size {
    Size { width: s.width, height: s.height, scale: s.scale_milli as f32 / 1000.0, minimized: s.minimized }
}

impl State {
    /// The size window `hwnd`'s surface has when the native window is `size`:
    /// that one, or the mode's the window is fullscreen in.
    fn surface_size(&self, hwnd: u64, size: Size) -> Size {
        match self.modes.get(&hwnd) {
            Some(&(width, height)) => Size { width, height, ..size },
            None => size,
        }
    }
}

impl Wsi {
    /// Window `hwnd`'s turn to be acquired, released or destroyed: waits
    /// for the turn under way on it, if any.
    pub(crate) fn turn(&self, hwnd: u64) -> Turn<'_> {
        let slot = slot(hwnd);
        let mut busy = lock(&self.busy);
        if busy.contains(&slot) {
            busy = blocked(|| {
                let mut busy = busy;
                while busy.contains(&slot) {
                    busy = self.turn_over.wait(busy).unwrap_or_else(|p| p.into_inner());
                }
                busy
            });
        }
        busy.insert(slot);
        Turn { wsi: self, slot }
    }

    /// An acquisition of `hwnd` is about to ask the owner: size events
    /// from now on are kept for [`Wsi::acquired`].
    fn acquiring(&self, hwnd: u64) {
        lock(&self.state).pending.insert(hwnd, Pending::default());
    }

    /// The acquisition of `hwnd` failed.
    fn abandoned(&self, hwnd: u64) {
        lock(&self.state).pending.remove(&hwnd);
    }

    /// The owner acquired `hwnd` at `size`: its token. Size events seen
    /// since [`Wsi::acquiring`] apply on top of the answer's size.
    fn acquired(&self, hwnd: u64, size: WsiSize) -> Token {
        let mut s = lock(&self.state);
        let mut size = to_size(size);
        if let Some(p) = s.pending.remove(&hwnd) {
            if let Some((w, h)) = p.pixels {
                (size.width, size.height) = (w, h);
            }
            size.minimized = p.minimized.unwrap_or(size.minimized);
            size.scale = p.scale.unwrap_or(size.scale);
        }
        let shown = s.surface_size(hwnd, size);
        let (token, how) = s.surfaces.acquire(slot(hwnd), true, shown).expect("a top-level window");
        if how == Acquired::Again {
            s.surfaces.resize(slot(hwnd), shown);
        }
        s.windows.insert(token.to_raw(), hwnd);
        s.sizes.insert(hwnd, size);
        token
    }

    /// The window a held token names.
    fn window_of(&self, token: u64) -> Option<u64> {
        lock(&self.state).windows.get(&token).copied()
    }

    /// The token of window `hwnd` while a surface holds it.
    fn token_of(&self, hwnd: u64) -> Option<u64> {
        let s = lock(&self.state);
        let live = |t: u64| s.surfaces.check(Token::from_raw(t)).is_ok();
        s.windows.iter().find(|&(&t, &h)| h == hwnd && live(t)).map(|(&t, _)| t)
    }

    /// `vkDestroySurfaceKHR`: the window and what the owner does, or `None`
    /// for a token nobody holds.
    fn released(&self, token: u64) -> Option<(u64, Released)> {
        let mut s = lock(&self.state);
        let action = s.surfaces.release(Token::from_raw(token)).ok()?;
        let hwnd = *s.windows.get(&token)?;
        if action != Released::Held {
            s.windows.remove(&token);
            if action == Released::ToGdi {
                s.sizes.remove(&hwnd);
            }
        }
        Some((hwnd, action))
    }

    /// `DestroyWindow` on top-level window `hwnd`: true when a surface holds
    /// it, so that its native window is hidden and destroyed at the last
    /// release. Every token of it is stale from now on.
    pub(crate) fn destroyed(&self, hwnd: u64) -> bool {
        let mut s = lock(&self.state);
        s.sizes.remove(&hwnd);
        s.modes.remove(&hwnd);
        s.surfaces.destroy(slot(hwnd)) == Destroyed::Deferred
    }

    /// Window `hwnd` is fullscreen in a mode of size `mode` the program set
    /// (D1205), or no longer (`None`). A program draws the mode's size, as on
    /// Windows, so its surface has that size whatever the native window's is:
    /// SDL may have no mode of exactly that size, and reports the change
    /// later than the program asks.
    pub(crate) fn set_mode(&self, hwnd: u64, mode: Option<(i32, i32)>) {
        let mut guard = lock(&self.state);
        let s = &mut *guard;
        match mode {
            Some((w, h)) => s.modes.insert(hwnd, (w.max(0) as u32, h.max(0) as u32)),
            None => s.modes.remove(&hwnd),
        };
        if let Some(&size) = s.sizes.get(&hwnd) {
            let shown = s.surface_size(hwnd, size);
            s.surfaces.resize(slot(hwnd), shown);
        }
    }

    /// The owner's events: a held window's size, minimized state and scale
    /// move its snapshot (D754 "Size and scale").
    pub(crate) fn observe(&self, events: &[WindowEvent]) {
        let mut guard = lock(&self.state);
        let s = &mut *guard;
        if s.sizes.is_empty() && s.pending.is_empty() {
            return;
        }
        for e in events {
            let id = match e {
                WindowEvent::Size(id, ..) | WindowEvent::State(id, _) | WindowEvent::Display(id, ..) => *id,
                _ => continue,
            };
            if let Some(p) = s.pending.get_mut(&id) {
                match e {
                    WindowEvent::Size(_, _, _, pw, ph) => p.pixels = Some(((*pw).max(0) as u32, (*ph).max(0) as u32)),
                    WindowEvent::State(_, state) => p.minimized = Some(*state == 1),
                    WindowEvent::Display(_, _, milli) => p.scale = Some(*milli as f32 / 1000.0),
                    _ => {}
                }
            }
            let Some(size) = s.sizes.get_mut(&id) else { continue };
            match e {
                WindowEvent::Size(_, _, _, pw, ph) => {
                    size.width = (*pw).max(0) as u32;
                    size.height = (*ph).max(0) as u32;
                }
                WindowEvent::State(_, state) => size.minimized = *state == 1,
                WindowEvent::Display(_, _, milli) => size.scale = *milli as f32 / 1000.0,
                _ => {}
            }
            let size = *size;
            let shown = s.surface_size(id, size);
            s.surfaces.resize(slot(id), shown);
        }
    }

    fn snapshot(&self, token: u64) -> Option<Snapshot> {
        lock(&self.state).surfaces.check(Token::from_raw(token)).ok()
    }
}

/// How long a surface call waits for the owner thread.
const OWNER_WAIT: Duration = Duration::from_secs(10);

impl<H: Host> Runtime<H> {
    /// [`PACE_SWAP`](nt_types::window::PACE_SWAP) (D1089). The wait is the
    /// calling thread's, with no lock held.
    pub(crate) fn pace_swap(&self, hdc: u64, what: u64) -> bool {
        if what == swap::OFF {
            crate::vulkan::unpace();
            return true;
        }
        let hwnd = match lock(&self.gdi).dc(hdc).map(|d| &d.kind) {
            Some(gdi::objects::DcKind::Window(w)) => w.hwnd,
            _ => return false,
        };
        let Some(token) = self.wsi.token_of(hwnd) else { return false };
        if what == swap::PRESENTED {
            return crate::vulkan::pace(token);
        }
        if what != swap::WAIT || !crate::vulkan::paced(token) {
            return false;
        }
        blocked(|| sys::sdl::next_frame(hwnd)).unwrap_or_else(|e| {
            self.log(&e);
            false
        })
    }

    /// [`KIND`](swap::KIND) (D1092).
    pub(crate) fn dc_kind(&self, hdc: u64) -> u64 {
        match lock(&self.gdi).live_dc(hdc).map(|d| &d.kind) {
            None => swap::NO_DC,
            Some(gdi::objects::DcKind::Memory) => swap::MEMORY_DC,
            Some(_) => swap::WINDOW_DC,
        }
    }

    /// Whether a Vulkan surface shows window `hwnd`: the pointer is mapped
    /// through its picture, not through GDI's fit (D1205).
    fn shows_surface(&self, hwnd: u64, on: bool) {
        if let Ok(w) = lock(&self.windows).windows.get_mut(hwnd) {
            w.geo.surface = on;
        }
    }

    /// One window command to the owner thread, waited for: its answer.
    fn wsi_command(&self, command: Video) -> Option<Vec<u8>> {
        let c = self.platform.get()?;
        let pending = c.submit(c.generation(), Command::Window(command)).ok()?;
        match blocked(|| pending.wait(OWNER_WAIT)) {
            Ok(done) => Some(done.payload),
            Err(e) => {
                self.log(&format!("vulkan surface: {e:?}"));
                None
            }
        }
    }
}

impl<H: Host> WindowSystem for Runtime<H> {
    /// D754 "Acquire": a live top-level window of this process, with a
    /// native window of its own (not message-only, not a popup); anything
    /// else is `VK_ERROR_INITIALIZATION_FAILED`.
    fn acquire(&self, hwnd: u64) -> Result<WaylandWindow, i32> {
        const FAILED: i32 = result::ERROR_INITIALIZATION_FAILED;
        let (i, generation) = nt_layer::windows::hwnd_parts(hwnd).ok_or(FAILED)?;
        let hwnd = nt_layer::windows::hwnd_of(i, generation);
        // Checked and acquired in one turn: DestroyWindow waits for it.
        let _turn = self.wsi.turn(hwnd);
        {
            let ui = lock(&self.windows);
            let w = ui.windows.get(hwnd).map_err(|_| FAILED)?;
            let own = w.owner.pid == self.ctx.pid && w.phase == nt_layer::windows::Phase::Live;
            if !own || w.parent != 0 || w.message_only || w.geo.popup_of != 0 {
                return Err(FAILED);
            }
        }
        self.wsi.acquiring(hwnd);
        let answer = self.wsi_command(Video::WsiAcquire { id: hwnd });
        let Some(w) = answer.as_deref().and_then(platform::video::decode_wsi) else {
            self.wsi.abandoned(hwnd);
            return Err(FAILED);
        };
        let token = self.wsi.acquired(hwnd, w.size);
        self.shows_surface(hwnd, true);
        Ok(WaylandWindow { token: token.to_raw(), display: w.display, surface: w.surface })
    }

    /// D754 "Release": the last surface gives the window back to GDI (its
    /// whole frame presented again) or, for a window destroyed meanwhile,
    /// destroys its native window.
    fn release(&self, token: u64) {
        // Decided and done in the window's turn: an acquisition waits.
        let Some(hwnd) = self.wsi.window_of(token) else { return };
        let _turn = self.wsi.turn(hwnd);
        let Some((hwnd, action)) = self.wsi.released(token) else { return };
        match action {
            Released::Held => {}
            Released::ToGdi => {
                self.wsi_command(Video::WsiRelease { id: hwnd, destroy: false });
                self.shows_surface(hwnd, false);
                if let Some(frame) = lock(&self.frames).get(&hwnd).cloned() {
                    lock(&frame).mark_all();
                }
                if let Some(c) = self.platform.get() {
                    c.present(hwnd);
                }
            }
            Released::DestroyNative => {
                self.wsi_command(Video::WsiRelease { id: hwnd, destroy: true });
            }
        }
    }

    fn snapshot(&self, token: u64) -> Option<Snapshot> {
        self.wsi.snapshot(token)
    }

    fn window_of(&self, token: u64) -> Option<u64> {
        self.wsi.window_of(token)
    }

    fn fifo_frame(&self, token: u64, f: FifoFrame) -> bool {
        let Some(hwnd) = self.wsi.window_of(token) else { return true };
        let f = sys::sdl::FifoFrame { swapchain: f.swapchain, fifo: f.fifo, stand_in: f.stand_in };
        blocked(|| sys::sdl::fifo_frame(hwnd, f)).unwrap_or_else(|e| {
            self.log(&e);
            true
        })
    }

    fn undrawn(&self, token: u64, look: bool) -> bool {
        let undrawn = if look { sys::sdl::look } else { sys::sdl::undrawn };
        self.wsi.window_of(token).is_some_and(undrawn)
    }

    fn wayland_display(&self) -> u64 {
        if let Some(&d) = self.wsi.display.get() {
            return d;
        }
        let d = self
            .wsi_command(Video::WaylandDisplay)
            .and_then(|b| b.as_chunks::<{ size_of::<u64>() }>().0.first().map(|c| u64::from_le_bytes(*c)))
            .unwrap_or(0);
        // No display yet (the owner thread not started, or no Wayland):
        // asked again next time.
        if d == 0 {
            return 0;
        }
        *self.wsi.display.get_or_init(|| d)
    }

    fn adapter_luid(&self, minor: u32) -> Option<u64> {
        use crate::display_devices as dd;
        self.display_ready();
        let connector = {
            let ui = lock(&self.windows);
            ui.display.topology.primary().and_then(|m| m.output.connector.clone())
        };
        let display = connector.as_deref().and_then(dd::card_of);
        dd::luid_of(&dd::cards(), display, minor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: WsiSize = WsiSize { width: 800, height: 600, scale_milli: 1000, minimized: false };
    const HWND: u64 = 0x0003_0005;

    #[test]
    fn acquire_resize_and_release() {
        let w = Wsi::default();
        let t = w.acquired(HWND, SIZE).to_raw();
        assert_eq!(w.acquired(HWND, SIZE).to_raw(), t, "a second surface shares the token");
        assert_eq!(w.token_of(HWND), Some(t));
        assert_eq!(w.token_of(HWND + 0x1_0000), None, "the slot's next window");
        let snap = w.snapshot(t).unwrap();
        assert_eq!((snap.width, snap.height, snap.size_generation), (800, 600, 0));
        w.observe(&[WindowEvent::Size(HWND, 400, 300, 1000, 750), WindowEvent::Size(0x9999, 1, 1, 1, 1)]);
        let snap = w.snapshot(t).unwrap();
        assert_eq!((snap.width, snap.height, snap.size_generation), (1000, 750, 1));
        w.observe(&[WindowEvent::State(HWND, 1), WindowEvent::Display(HWND, 2, 1250)]);
        let snap = w.snapshot(t).unwrap();
        assert!(snap.minimized);
        assert_eq!(snap.scale, 1.25);
        assert_eq!(w.released(t), Some((HWND, Released::Held)));
        assert_eq!(w.released(t), Some((HWND, Released::ToGdi)));
        assert_eq!(w.released(t), None, "nobody holds it now");
        assert_eq!(w.snapshot(t), None);
        assert_eq!(w.token_of(HWND), None);
    }

    #[test]
    fn size_events_during_an_acquisition_are_kept() {
        let w = Wsi::default();
        w.acquiring(HWND);
        // Seen after the owner answered 800x600, before the answer is
        // recorded.
        w.observe(&[WindowEvent::Size(HWND, 512, 384, 1024, 768), WindowEvent::State(HWND, 1)]);
        let t = w.acquired(HWND, SIZE).to_raw();
        let snap = w.snapshot(t).unwrap();
        assert_eq!((snap.width, snap.height, snap.minimized), (1024, 768, true));
        assert!(lock(&w.state).pending.is_empty());
        w.acquiring(0x0004_0006);
        w.abandoned(0x0004_0006);
        assert!(lock(&w.state).pending.is_empty());
    }

    /// A window fullscreen in a mode the program set has a surface of that
    /// size (D1205), whatever the native window's; the native size counts
    /// again when the mode goes.
    #[test]
    fn a_surface_has_the_size_of_the_mode_its_window_is_fullscreen_in() {
        let w = Wsi::default();
        let size = |t: u64| w.snapshot(t).map(|s| (s.width, s.height, s.size_generation)).unwrap();
        // Before the surface and while it is made.
        w.set_mode(HWND, Some((1366, 768)));
        w.acquiring(HWND);
        w.observe(&[WindowEvent::Size(HWND, 1920, 1080, 1920, 1080)]);
        let t = w.acquired(HWND, SIZE).to_raw();
        assert_eq!(size(t), (1366, 768, 0));
        // The compositor's own sizes do not move it, another mode does.
        w.observe(&[WindowEvent::Size(HWND, 1600, 900, 1600, 900)]);
        assert_eq!(size(t), (1366, 768, 0));
        w.set_mode(HWND, Some((1280, 720)));
        assert_eq!(size(t), (1280, 720, 1));
        // It can still be minimized.
        w.observe(&[WindowEvent::State(HWND, 1)]);
        assert!(w.snapshot(t).unwrap().minimized);
        w.observe(&[WindowEvent::State(HWND, 0)]);
        w.set_mode(HWND, None);
        assert_eq!(size(t), (1600, 900, 4));
        // Another window's mode is its own.
        w.set_mode(0x0004_0006, Some((640, 480)));
        assert_eq!(size(t), (1600, 900, 4));
        w.set_mode(HWND, Some((640, 480)));
        assert!(w.destroyed(HWND));
        assert!(!lock(&w.state).modes.contains_key(&HWND));
    }

    #[test]
    fn turns_are_one_at_a_time_per_window() {
        let w = Wsi::default();
        let first = w.turn(HWND);
        let other = w.turn(0x0004_0006);
        drop(other);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _second = w.turn(HWND);
                tx.send(()).unwrap();
            });
            assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "the second turn waits");
            drop(first);
            rx.recv_timeout(Duration::from_secs(10)).expect("the second turn starts once the first is over");
        });
    }

    #[test]
    fn destroyed_while_held() {
        let w = Wsi::default();
        assert!(!w.destroyed(HWND), "no surface: destroyed at once");
        let t = w.acquired(HWND, SIZE).to_raw();
        assert!(w.destroyed(HWND), "held: deferred");
        assert_eq!(w.snapshot(t), None, "stale");
        assert_eq!(w.window_of(t), Some(HWND), "a present under way still names it");
        assert_eq!(w.token_of(HWND), None);
        w.observe(&[WindowEvent::Size(HWND, 1, 1, 1, 1)]);
        assert_eq!(w.released(t), Some((HWND, Released::DestroyNative)));
        assert_eq!(w.window_of(t), None);
        assert_eq!(w.released(t), None);
    }
}
