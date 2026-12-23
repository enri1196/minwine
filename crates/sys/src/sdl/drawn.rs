//! Whether the compositor draws a window that is presented in FIFO order
//! (D1090): the pure decisions of [`super::frame_pace`]'s `fifo_frame`.
//!
//! Without `wp_fifo_v1` a driver's FIFO present asks for a frame callback,
//! and its next present of the swapchain waits for it, for good when the
//! compositor does not draw the window. So minwine asks for a callback of
//! its own with each such present and waits for that one first:
//!
//! - once it came, the driver's came too, and the driver does not wait;
//! - when it does not come for [`UNDRAWN_AFTER`], the window is not drawn: the
//!   driver gets no further FIFO present, and the program a swapchain that
//!   does not wait, whose frames go [`FRAME_TIMEOUT`] apart at least;
//! - the window is drawn again once [`PROMPT`] callbacks in a row came in
//!   less than that time.

use std::time::{Duration, Instant};

use super::shm_present::plan::FRAME_TIMEOUT;

/// How long a shown window's callback may take. A visible window's comes when
/// the compositor has drawn the frame, which waits for the GPU: a slow frame
/// is no hidden window. A compositor that sends hidden windows a callback now
/// and then (about one a second) is slower than this.
pub(super) const UNDRAWN_AFTER: Duration = Duration::from_millis(500);

/// The callbacks in a row that make a window drawn again.
const PROMPT: u8 = 2;

/// A present of a swapchain whose program named a FIFO mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FifoFrame {
    pub swapchain: u64,
    /// The present's mode is FIFO to the program.
    pub fifo: bool,
    /// The swapchain was made while the window was not drawn: to the driver
    /// it is not FIFO.
    pub stand_in: bool,
}

/// What a present does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// It goes, with a new frame callback when `ask`.
    Go { ask: bool },
    /// It waits for the callback, this long at most.
    Wait(Duration),
    /// The window is not drawn, and the driver may wait for good.
    Undrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pending {
    key: u64,
    swapchain: u64,
    at: Instant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Drawn {
    /// The callback asked for, not yet done.
    pending: Option<Pending>,
    /// SDL has the window hidden.
    hidden: bool,
    undrawn: bool,
    /// The callbacks in a row that came in time while undrawn.
    prompt: u8,
    /// When the last present of an undrawn window was let go.
    last: Option<Instant>,
}

impl Drawn {
    pub(super) fn new(hidden: bool) -> Drawn {
        Drawn { hidden, ..Drawn::default() }
    }

    /// SDL is about to hide the window.
    pub(super) fn hide(&mut self) {
        self.hidden = true;
    }

    pub(super) fn undrawn(&self) -> bool {
        self.undrawn
    }

    /// How long the callback asked for may still take; `None` when it was not
    /// asked for or is overdue.
    fn left(&self, now: Instant) -> Option<Duration> {
        let limit = if self.hidden { FRAME_TIMEOUT } else { UNDRAWN_AFTER };
        remaining(self.pending?.at, limit, now)
    }

    /// The callback should have come by now.
    pub(super) fn overdue(&self, now: Instant) -> bool {
        !self.undrawn && self.pending.is_some() && self.left(now).is_none()
    }

    /// A window with an overdue callback is not drawn. Whether it is not.
    pub(super) fn settle(&mut self, now: Instant) -> bool {
        if self.overdue(now) {
            (self.undrawn, self.prompt, self.last) = (true, 0, Some(now));
        }
        self.undrawn
    }

    pub(super) fn look(&mut self, f: FifoFrame, now: Instant) -> Look {
        if !self.undrawn {
            // A new swapchain of the driver waits for no callback.
            if self.pending.is_none_or(|p| p.swapchain != f.swapchain) {
                return Look::Go { ask: f.fifo && !f.stand_in };
            }
            if let Some(left) = self.left(now) {
                return Look::Wait(left);
            }
            self.settle(now);
            return Look::Undrawn;
        }
        if self.pending.is_some()
            && let Some(left) = self.last.and_then(|at| remaining(at, FRAME_TIMEOUT, now))
        {
            return Look::Wait(left);
        }
        self.last = Some(now);
        if f.stand_in { Look::Go { ask: self.pending.is_none() } } else { Look::Undrawn }
    }

    /// A present of `swapchain` at `now` asks for callback `key`.
    pub(super) fn asked(&mut self, key: u64, swapchain: u64, now: Instant) {
        self.pending = Some(Pending { key, swapchain, at: now });
    }

    /// Callback `key` is done; whether it was this window's.
    pub(super) fn done(&mut self, key: u64, now: Instant) -> bool {
        let Some(p) = self.pending.filter(|p| p.key == key) else { return false };
        self.pending = None;
        if self.undrawn && !self.hidden {
            let prompt = now.saturating_duration_since(p.at) < UNDRAWN_AFTER;
            self.prompt = if prompt { self.prompt + 1 } else { 0 };
            self.undrawn = self.prompt < PROMPT;
        }
        true
    }

    /// SDL is about to show the window. The callback of an undrawn window
    /// may be lost: true when the caller drops it. A drawn window's was
    /// asked for with the driver's own: it gets its time again.
    pub(super) fn shown(&mut self, now: Instant) -> bool {
        self.hidden = false;
        self.last = None;
        if self.undrawn {
            return self.pending.take().is_some();
        }
        if let Some(p) = &mut self.pending {
            p.at = now;
        }
        false
    }
}

/// What is left at `now` of `limit` from `at`; `None` when it is over.
fn remaining(at: Instant, limit: Duration, now: Instant) -> Option<Duration> {
    limit.checked_sub(now.saturating_duration_since(at)).filter(|d| !d.is_zero())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);
    /// The first swapchain, and the one made while the window is not drawn.
    const FIFO: FifoFrame = FifoFrame { swapchain: 1, fifo: true, stand_in: false };
    const STAND_IN: FifoFrame = FifoFrame { swapchain: 2, fifo: true, stand_in: true };

    /// A window whose swapchain 1 asked for callback 1 at the instant.
    fn asked() -> (Drawn, Instant) {
        let (mut d, t) = (Drawn::new(false), Instant::now());
        assert_eq!(d.look(FIFO, t), Look::Go { ask: true });
        d.asked(1, 1, t);
        (d, t)
    }

    /// The same, found not drawn at the instant.
    fn undrawn() -> (Drawn, Instant) {
        let (mut d, t) = asked();
        let t = t + UNDRAWN_AFTER;
        assert_eq!(d.look(FIFO, t), Look::Undrawn);
        assert!(d.undrawn());
        (d, t)
    }

    #[test]
    fn a_drawn_window_waits_for_its_callback() {
        let (mut d, t) = asked();
        assert_eq!(d.look(FIFO, t + 7 * MS), Look::Wait(UNDRAWN_AFTER - 7 * MS));
        assert!(!d.done(9, t + 8 * MS), "another window's");
        assert!(d.done(1, t + 16 * MS));
        assert_eq!(d.look(FIFO, t + 16 * MS), Look::Go { ask: true });
        // The program changed to a mode that does not wait: the driver still
        // waits for the FIFO frame before, and asks for nothing after it.
        d.asked(2, 1, t + 16 * MS);
        let immediate = FifoFrame { fifo: false, ..FIFO };
        assert!(matches!(d.look(immediate, t + 17 * MS), Look::Wait(_)));
        assert!(d.done(2, t + 32 * MS));
        assert_eq!(d.look(immediate, t + 32 * MS), Look::Go { ask: false });
    }

    #[test]
    fn a_new_swapchain_does_not_wait_for_the_last_one() {
        let (mut d, t) = asked();
        assert_eq!(d.look(FifoFrame { swapchain: 3, ..FIFO }, t + MS), Look::Go { ask: true });
    }

    #[test]
    fn an_overdue_callback_makes_a_window_undrawn() {
        let (mut d, t) = asked();
        let last = t + UNDRAWN_AFTER - MS;
        assert!(!d.overdue(last) && !d.settle(last));
        assert!(d.overdue(last + MS) && d.settle(last + MS), "a wait for the last frame finds it too");
        assert!(!d.overdue(last + MS), "known");
        // The FIFO swapchain gets nothing more, at the slow pace.
        assert_eq!(d.look(FIFO, last + 2 * MS), Look::Wait(FRAME_TIMEOUT - MS));
        assert_eq!(d.look(FIFO, last + MS + FRAME_TIMEOUT), Look::Undrawn);
    }

    #[test]
    fn a_window_sdl_hid_is_undrawn_sooner() {
        let (mut d, t) = asked();
        d.hide();
        assert_eq!(d.look(FIFO, t + MS), Look::Wait(FRAME_TIMEOUT - MS));
        assert_eq!(d.look(FIFO, t + FRAME_TIMEOUT), Look::Undrawn);
        // A program that presents before it shows its window.
        let mut d = Drawn::new(true);
        assert_eq!(d.look(FIFO, t), Look::Go { ask: true });
        d.asked(1, 1, t);
        assert_eq!(d.look(FIFO, t + FRAME_TIMEOUT), Look::Undrawn);
    }

    #[test]
    fn an_undrawn_window_s_frames_go_slowly() {
        let (mut d, t) = undrawn();
        assert_eq!(d.look(STAND_IN, t + 10 * MS), Look::Wait(40 * MS));
        // The callback asked for long ago stays the only one.
        assert_eq!(d.look(STAND_IN, t + 50 * MS), Look::Go { ask: false });
        assert_eq!(d.look(STAND_IN, t + 60 * MS), Look::Wait(40 * MS));
    }

    #[test]
    fn two_prompt_callbacks_make_it_drawn_again() {
        let (mut d, mut t) = undrawn();
        t += 60_000 * MS;
        assert!(d.done(1, t), "late: the compositor drew it just now, or draws it now and then");
        // One callback a second is no drawn window.
        for key in 2..5 {
            assert_eq!(d.look(STAND_IN, t), Look::Go { ask: true });
            d.asked(key, 2, t);
            t += 1000 * MS;
            assert!(d.done(key, t) && d.undrawn());
        }
        for (key, undrawn) in [(5, true), (6, false)] {
            assert_eq!(d.look(STAND_IN, t), Look::Go { ask: true });
            d.asked(key, 2, t);
            t += 16 * MS;
            assert!(d.done(key, t));
            assert_eq!(d.undrawn(), undrawn);
        }
        // The stand-in's last frame, then a FIFO swapchain.
        assert_eq!(d.look(STAND_IN, t), Look::Go { ask: false });
        assert_eq!(d.look(FifoFrame { swapchain: 3, ..FIFO }, t), Look::Go { ask: true });
    }

    #[test]
    fn showing_the_window_asks_anew() {
        let (mut d, t) = undrawn();
        d.hide();
        assert_eq!(d.look(STAND_IN, t + 50 * MS), Look::Go { ask: false });
        assert!(d.shown(t + 51 * MS), "the callback of the hidden window is dropped");
        assert_eq!(d.look(STAND_IN, t + 51 * MS), Look::Go { ask: true }, "at once");
        // What comes for a hidden window says nothing.
        d.asked(2, 2, t + 51 * MS);
        d.hide();
        assert!(d.done(2, t + 52 * MS));
        assert_eq!(d.prompt, 0);
        // Hidden and shown between two presents: the callback has its time.
        let (mut d, t) = asked();
        d.hide();
        assert!(!d.shown(t + 400 * MS));
        assert_eq!(d.look(FIFO, t + 500 * MS), Look::Wait(UNDRAWN_AFTER - 100 * MS));
    }
}
