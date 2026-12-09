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

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use nt_types::vulkan::result;
use platform::service::Command;
use platform::video::{Command as Video, WindowEvent, WsiSize};
use vulkan::engine::WaylandWindow;
use vulkan::surface::{Acquired, Destroyed, Released, Size, Slot, Snapshot, Surfaces, Token};

use crate::dispatch::{Runtime, blocked, lock};
use crate::vm::Host;

/// The window system as the Vulkan host side sees it (D754 §1).
pub(crate) trait WindowSystem {
    fn acquire(&self, hwnd: u64) -> Result<WaylandWindow, i32>;
    fn release(&self, token: u64);
    fn snapshot(&self, token: u64) -> Option<Snapshot>;
    fn wayland_display(&self) -> u64;
}

/// The process's surface state.
#[derive(Debug, Default)]
pub(crate) struct Wsi {
    state: Mutex<State>,
    /// SDL's global `wl_display`, once the owner answered one.
    display: OnceLock<u64>,
}

#[derive(Debug, Default)]
struct State {
    surfaces: Surfaces,
    /// The window (its HWND, the native window's id) each held token names.
    windows: HashMap<u64, u64>,
    /// The last size of each held window.
    sizes: HashMap<u64, Size>,
}

/// A window's slot in the contract: its HWND's slot bits (D538).
fn slot(hwnd: u64) -> Slot {
    hwnd as Slot
}

fn to_size(s: WsiSize) -> Size {
    Size { width: s.width, height: s.height, scale: s.scale_milli as f32 / 1000.0, minimized: s.minimized }
}

impl Wsi {
    /// The owner acquired `hwnd` at `size`: its token.
    fn acquired(&self, hwnd: u64, size: WsiSize) -> Token {
        let mut s = lock(&self.state);
        let size = to_size(size);
        let (token, how) = s.surfaces.acquire(slot(hwnd), true, size).expect("a top-level window");
        if how == Acquired::Again {
            s.surfaces.resize(slot(hwnd), size);
        }
        s.windows.insert(token.to_raw(), hwnd);
        s.sizes.insert(hwnd, size);
        token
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
        s.surfaces.destroy(slot(hwnd)) == Destroyed::Deferred
    }

    /// The owner's events: a held window's size, minimized state and scale
    /// move its snapshot (D754 "Size and scale").
    pub(crate) fn observe(&self, events: &[WindowEvent]) {
        let mut guard = lock(&self.state);
        let s = &mut *guard;
        if s.sizes.is_empty() {
            return;
        }
        for e in events {
            let id = match e {
                WindowEvent::Size(id, ..) | WindowEvent::State(id, _) | WindowEvent::Display(id, ..) => *id,
                _ => continue,
            };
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
            s.surfaces.resize(slot(id), size);
        }
    }

    fn snapshot(&self, token: u64) -> Option<Snapshot> {
        lock(&self.state).surfaces.check(Token::from_raw(token)).ok()
    }
}

/// How long a surface call waits for the owner thread.
const OWNER_WAIT: Duration = Duration::from_secs(10);

impl<H: Host> Runtime<H> {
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
        {
            let ui = lock(&self.windows);
            let w = ui.windows.get(hwnd).map_err(|_| FAILED)?;
            let own = w.owner.pid == self.ctx.pid && w.phase == nt_layer::windows::Phase::Live;
            if !own || w.parent != 0 || w.message_only || w.geo.popup_of != 0 {
                return Err(FAILED);
            }
        }
        let answer = self.wsi_command(Video::WsiAcquire { id: hwnd }).ok_or(FAILED)?;
        let w = platform::video::decode_wsi(&answer).ok_or(FAILED)?;
        let token = self.wsi.acquired(hwnd, w.size);
        Ok(WaylandWindow { token: token.to_raw(), display: w.display, surface: w.surface })
    }

    /// D754 "Release": the last surface gives the window back to GDI (its
    /// whole frame presented again) or, for a window destroyed meanwhile,
    /// destroys its native window.
    fn release(&self, token: u64) {
        let Some((hwnd, action)) = self.wsi.released(token) else { return };
        match action {
            Released::Held => {}
            Released::ToGdi => {
                self.wsi_command(Video::WsiRelease { id: hwnd, destroy: false });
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
    }

    #[test]
    fn destroyed_while_held() {
        let w = Wsi::default();
        assert!(!w.destroyed(HWND), "no surface: destroyed at once");
        let t = w.acquired(HWND, SIZE).to_raw();
        assert!(w.destroyed(HWND), "held: deferred");
        assert_eq!(w.snapshot(t), None, "stale");
        w.observe(&[WindowEvent::Size(HWND, 1, 1, 1, 1)]);
        assert_eq!(w.released(t), Some((HWND, Released::DestroyNative)));
        assert_eq!(w.released(t), None);
    }
}
