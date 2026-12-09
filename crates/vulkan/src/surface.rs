//! The surface contract's state (D754 §1).
//!
//! The window system's owner thread (D230) drives it: it acquires a window
//! for WSI when `vkCreateWin32SurfaceKHR` asks, releases it on
//! `vkDestroySurfaceKHR`, reports `DestroyWindow` and every size change.
//! Vulkan threads only [`Surfaces::check`] a token. The caller keeps the
//! state under one lock, never held across a driver call or a round trip
//! to the owner.

use std::collections::HashMap;

/// A window's slot in the window system's table.
pub type Slot = u16;

/// A surface token: a window's slot and a generation of its native window,
/// opaque to everything but this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Token(u64);

impl Token {
    const fn new(slot: Slot, generation: u32) -> Token {
        Token(((slot as u64) << 32) | generation as u64)
    }

    pub const fn slot(self) -> Slot {
        (self.0 >> 32) as Slot
    }

    pub const fn generation(self) -> u32 {
        self.0 as u32
    }

    /// The token as the host keeps it beside a surface handle.
    pub const fn to_raw(self) -> u64 {
        self.0
    }

    pub const fn from_raw(raw: u64) -> Token {
        Token(raw)
    }
}

/// What the owner thread knows about a window's drawable size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    /// The drawable size in pixels (`SDL_GetWindowSizeInPixels`).
    pub width: u32,
    pub height: u32,
    /// The window's display scale.
    pub scale: f32,
    pub minimized: bool,
    /// Moves whenever the size or the minimized state does.
    pub size_generation: u32,
}

/// What the owner thread reads from SDL for a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub minimized: bool,
}

/// Why a window cannot be acquired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireError {
    /// A child window: its pixels are in its top-level window's frame
    /// (D754 §1, inferred). `VK_ERROR_INITIALIZATION_FAILED`.
    Child,
}

/// What the owner thread does after an acquisition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acquired {
    /// The window's first surface: destroy SDL's framebuffer and stop
    /// presenting GDI's frame.
    First,
    /// The window already belongs to WSI.
    Again,
}

/// What the owner thread does after a release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Released {
    /// Other surfaces still hold the window.
    Held,
    /// The window's last surface: give it back to GDI and present its
    /// frame, as for an expose.
    ToGdi,
    /// The window was destroyed while held and this was its last surface:
    /// destroy the native window now.
    DestroyNative,
}

/// What the owner thread does on `DestroyWindow`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destroyed {
    /// No surface holds the window: destroy the native window now.
    Now,
    /// Surfaces hold it: hide it and wait for [`Released::DestroyNative`].
    Deferred,
}

/// An error a surface call returns before reaching the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceError {
    /// The token is stale (its window was destroyed), or unknown.
    /// `VK_ERROR_SURFACE_LOST_KHR`.
    Lost,
}

#[derive(Debug)]
struct Held {
    count: u32,
    snapshot: Snapshot,
}

/// The contract's state for every window.
#[derive(Debug, Default)]
pub struct Surfaces {
    /// Each slot's current generation. It moves when the slot's native
    /// window is destroyed, and never goes back.
    generations: HashMap<Slot, u32>,
    /// The windows WSI holds, by slot (current generation only).
    held: HashMap<Slot, Held>,
    /// Destroyed windows whose native destruction waits for surfaces:
    /// (slot, old generation) -> surfaces left.
    deferred: HashMap<(Slot, u32), u32>,
}

impl Surfaces {
    pub fn new() -> Surfaces {
        Surfaces::default()
    }

    fn generation(&self, slot: Slot) -> u32 {
        self.generations.get(&slot).copied().unwrap_or(0)
    }

    /// `vkCreateWin32SurfaceKHR` on the window in `slot`. `size` is what
    /// the owner read from SDL at the acquisition.
    pub fn acquire(&mut self, slot: Slot, top_level: bool, size: Size) -> Result<(Token, Acquired), AcquireError> {
        if !top_level {
            return Err(AcquireError::Child);
        }
        let token = Token::new(slot, self.generation(slot));
        if let Some(held) = self.held.get_mut(&slot) {
            held.count += 1;
            return Ok((token, Acquired::Again));
        }
        let snapshot = Snapshot {
            width: size.width,
            height: size.height,
            scale: size.scale,
            minimized: size.minimized,
            size_generation: 0,
        };
        self.held.insert(slot, Held { count: 1, snapshot });
        Ok((token, Acquired::First))
    }

    /// `vkDestroySurfaceKHR`. A stale token still releases: it is what
    /// keeps a destroyed window's native surface alive.
    pub fn release(&mut self, token: Token) -> Result<Released, SurfaceError> {
        let slot = token.slot();
        if token.generation() == self.generation(slot) {
            let held = self.held.get_mut(&slot).ok_or(SurfaceError::Lost)?;
            held.count -= 1;
            if held.count > 0 {
                return Ok(Released::Held);
            }
            self.held.remove(&slot);
            return Ok(Released::ToGdi);
        }
        let key = (slot, token.generation());
        let left = self.deferred.get_mut(&key).ok_or(SurfaceError::Lost)?;
        *left -= 1;
        if *left > 0 {
            return Ok(Released::Held);
        }
        self.deferred.remove(&key);
        Ok(Released::DestroyNative)
    }

    /// `DestroyWindow` on the window in `slot`. Every token of it is stale
    /// from now on.
    pub fn destroy(&mut self, slot: Slot) -> Destroyed {
        let generation = self.generation(slot);
        self.generations.insert(slot, generation.wrapping_add(1));
        match self.held.remove(&slot) {
            Some(held) => {
                self.deferred.insert((slot, generation), held.count);
                Destroyed::Deferred
            }
            None => Destroyed::Now,
        }
    }

    /// True while WSI holds the window: the owner must not present GDI's
    /// frame (D754 "Exclusive presentation").
    pub fn held_by_wsi(&self, slot: Slot) -> bool {
        self.held.contains_key(&slot)
    }

    /// An SDL size, pixel-size, display-scale or minimize event on the
    /// window in `slot`. Windows WSI does not hold are ignored.
    pub fn resize(&mut self, slot: Slot, size: Size) {
        let Some(held) = self.held.get_mut(&slot) else { return };
        let s = &mut held.snapshot;
        let moved = (s.width, s.height, s.minimized) != (size.width, size.height, size.minimized);
        s.width = size.width;
        s.height = size.height;
        s.scale = size.scale;
        s.minimized = size.minimized;
        if moved {
            s.size_generation = s.size_generation.wrapping_add(1);
        }
    }

    /// The snapshot behind a token, or [`SurfaceError::Lost`] when the
    /// token is stale.
    pub fn check(&self, token: Token) -> Result<Snapshot, SurfaceError> {
        let slot = token.slot();
        if token.generation() != self.generation(slot) {
            return Err(SurfaceError::Lost);
        }
        self.held.get(&slot).map(|h| h.snapshot).ok_or(SurfaceError::Lost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { width: 800, height: 600, scale: 1.0, minimized: false };

    #[test]
    fn token_round_trip() {
        let t = Token::new(0xBEEF, 0x1234_5678);
        assert_eq!((t.slot(), t.generation()), (0xBEEF, 0x1234_5678));
        assert_eq!(Token::from_raw(t.to_raw()), t);
    }

    #[test]
    fn acquire_release_gives_the_window_back() {
        let mut s = Surfaces::new();
        assert!(!s.held_by_wsi(3));
        let (a, first) = s.acquire(3, true, SIZE).unwrap();
        assert_eq!(first, Acquired::First);
        assert!(s.held_by_wsi(3));
        let (b, again) = s.acquire(3, true, SIZE).unwrap();
        assert_eq!((again, a), (Acquired::Again, b));
        assert_eq!(s.release(a), Ok(Released::Held));
        assert!(s.held_by_wsi(3));
        assert_eq!(s.release(b), Ok(Released::ToGdi));
        assert!(!s.held_by_wsi(3));
        assert_eq!(s.release(b), Err(SurfaceError::Lost), "released twice");
        assert_eq!(s.check(a), Err(SurfaceError::Lost));
    }

    #[test]
    fn child_windows_are_refused() {
        let mut s = Surfaces::new();
        assert_eq!(s.acquire(4, false, SIZE), Err(AcquireError::Child));
        assert!(!s.held_by_wsi(4));
    }

    #[test]
    fn destroy_while_held_defers_and_makes_tokens_stale() {
        let mut s = Surfaces::new();
        let (a, _) = s.acquire(7, true, SIZE).unwrap();
        let (b, _) = s.acquire(7, true, SIZE).unwrap();
        assert_eq!(s.destroy(7), Destroyed::Deferred);
        assert!(!s.held_by_wsi(7));
        assert_eq!(s.check(a), Err(SurfaceError::Lost));
        // The slot is reused by a new window while the old one waits.
        let (c, first) = s.acquire(7, true, SIZE).unwrap();
        assert_eq!(first, Acquired::First);
        assert_ne!(c, a);
        assert!(s.check(c).is_ok());
        assert_eq!(s.release(a), Ok(Released::Held));
        assert_eq!(s.release(b), Ok(Released::DestroyNative));
        assert_eq!(s.release(b), Err(SurfaceError::Lost));
        assert_eq!(s.release(c), Ok(Released::ToGdi));
    }

    #[test]
    fn destroy_unheld_is_immediate() {
        let mut s = Surfaces::new();
        let (a, _) = s.acquire(1, true, SIZE).unwrap();
        assert_eq!(s.release(a), Ok(Released::ToGdi));
        assert_eq!(s.destroy(1), Destroyed::Now);
        assert_eq!(s.destroy(2), Destroyed::Now);
    }

    #[test]
    fn size_generation_moves_with_size_and_minimize_only() {
        let mut s = Surfaces::new();
        let (t, _) = s.acquire(2, true, SIZE).unwrap();
        let g0 = s.check(t).unwrap().size_generation;
        s.resize(2, Size { scale: 2.0, ..SIZE });
        let snap = s.check(t).unwrap();
        assert_eq!((snap.size_generation, snap.scale), (g0, 2.0));
        s.resize(2, Size { width: 1024, ..SIZE });
        let snap = s.check(t).unwrap();
        assert_eq!((snap.width, snap.size_generation), (1024, g0 + 1));
        s.resize(2, Size { width: 1024, minimized: true, ..SIZE });
        assert_eq!(s.check(t).unwrap().size_generation, g0 + 2);
        // Windows WSI does not hold are not tracked.
        s.resize(9, SIZE);
        assert!(!s.held_by_wsi(9));
    }
}
