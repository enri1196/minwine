//! Which frames of a window a Vulkan surface holds may go, and when: the pure
//! decisions of [`super::frame_pace`].
//!
//! [`Drawn`] is whether the compositor draws a window that is presented in
//! FIFO order (D1090). Without `wp_fifo_v1` a driver's FIFO present asks for a
//! frame callback, and its next present of the swapchain waits for it, for
//! good when the compositor does not draw the window. So minwine asks for a
//! callback of its own with each such present and waits for that one first:
//!
//! - once it came, the driver's came too, and the driver does not wait;
//! - when it does not come for [`UNDRAWN_AFTER`], the window is not drawn: the
//!   driver gets no further FIFO present, and the program a swapchain that
//!   does not wait;
//! - the window is drawn again once [`PROMPT`] callbacks in a row came in
//!   less than that time.
//!
//! [`Swaps`] is the same for the frames of `SwapBuffers`, which a driver never
//! waits in (D1089).
//!
//! The frames of a window that is not drawn go at the pace of its display, by
//! the [`Clock`] (D1091).

use std::time::{Duration, Instant};

use super::shm_present::plan::FRAME_TIMEOUT;

/// How long a shown window's callback may take. A visible window's comes when
/// the compositor has drawn the frame, which waits for the GPU: a slow frame
/// is no hidden window. A compositor that sends hidden windows a callback now
/// and then (about one a second) is slower than this.
pub(super) const UNDRAWN_AFTER: Duration = Duration::from_millis(500);

/// The callbacks in a row that make a window drawn again.
const PROMPT: u8 = 2;

/// How long after its first frame a window just shown is held to the pace of
/// its display: a compositor may answer every commit at once meanwhile (sway
/// does for 8 ms, 130 frames; D1091).
const SETTLE: Duration = Duration::from_millis(100);

/// The pace of a window's display, for the frames no callback paces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Clock {
    /// The time from one frame to the next.
    period: Duration,
    /// When the last frame was let go, or should have been.
    last: Option<Instant>,
    settle: Settle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settle {
    /// Shown, and no frame since.
    Shown,
    /// The first frame since then.
    Since(Instant),
    Over,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock::new(0)
    }
}

impl Clock {
    /// The clock of a window on a display with this refresh rate in
    /// thousandths of a hertz, 60 Hz when it is 0: not known.
    pub(super) fn new(refresh_mhz: u32) -> Clock {
        let mut c = Clock { period: Duration::ZERO, last: None, settle: Settle::Shown };
        c.set_refresh(refresh_mhz);
        c
    }

    pub(super) fn set_refresh(&mut self, refresh_mhz: u32) {
        let mhz = if refresh_mhz == 0 { 60_000 } else { refresh_mhz };
        self.period = Duration::from_nanos(1_000_000_000_000 / u64::from(mhz));
    }

    /// SDL is about to show the window.
    fn shown(&mut self) {
        self.settle = Settle::Shown;
    }

    /// How long a frame at `now` still waits for its turn.
    fn left(&self, now: Instant) -> Option<Duration> {
        remaining(self.last?, self.period, now)
    }

    /// The same for a window that is drawn: nothing, but after a show.
    fn settling(&self, now: Instant) -> Option<Duration> {
        match self.settle {
            Settle::Shown => self.left(now),
            Settle::Since(at) if remaining(at, SETTLE, now).is_some() => self.left(now),
            _ => None,
        }
    }

    /// A frame goes at `now`. One a little late does not delay the next.
    fn go(&mut self, now: Instant) {
        self.settle = match self.settle {
            Settle::Shown => Settle::Since(now),
            Settle::Since(at) if remaining(at, SETTLE, now).is_none() => Settle::Over,
            s => s,
        };
        let due = self.last.map(|at| at + self.period);
        self.last = due.filter(|&d| d <= now && now < d + self.period).or(Some(now));
    }
}

/// Whether the compositor draws a window `SwapBuffers` presents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Swaps {
    /// The callback asked for, not yet done, and when.
    pending: Option<(u64, Instant)>,
    /// SDL has the window hidden.
    hidden: bool,
    undrawn: bool,
}

/// What a swap does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Swap {
    /// It goes, with a new frame callback when `ask`.
    Go { ask: bool },
    /// It waits for the callback or its turn, this long at most.
    Wait(Duration),
}

impl Swaps {
    pub(super) fn new(hidden: bool) -> Swaps {
        Swaps { hidden, undrawn: hidden, ..Swaps::default() }
    }

    /// The next swap goes although a callback is pending, which may be on the
    /// socket still.
    pub(super) fn overdue(&self, now: Instant) -> bool {
        self.pending.is_some_and(|(_, at)| self.undrawn || remaining(at, FRAME_TIMEOUT, now).is_none())
    }

    pub(super) fn look(&mut self, clock: &mut Clock, now: Instant) -> Swap {
        if !self.undrawn {
            if let Some((_, at)) = self.pending {
                if let Some(left) = remaining(at, FRAME_TIMEOUT, now) {
                    return Swap::Wait(left);
                }
                self.undrawn = true;
            } else if let Some(left) = clock.settling(now) {
                return Swap::Wait(left);
            }
        }
        if self.undrawn
            && let Some(left) = clock.left(now)
        {
            return Swap::Wait(left);
        }
        clock.go(now);
        Swap::Go { ask: self.pending.is_none() }
    }

    /// A swap at `now` asks for callback `key`.
    pub(super) fn asked(&mut self, key: u64, now: Instant) {
        self.pending = Some((key, now));
    }

    /// Callback `key` is done; whether it was this window's.
    pub(super) fn done(&mut self, key: u64, now: Instant) -> bool {
        let Some((_, at)) = self.pending.filter(|p| p.0 == key) else { return false };
        self.pending = None;
        if !self.hidden && remaining(at, FRAME_TIMEOUT, now).is_some() {
            self.undrawn = false;
        }
        true
    }

    /// The pending callback may never come: the next swap asks for another.
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    /// SDL is about to show the window, or to hide it.
    pub(super) fn visibility(&mut self, shown: bool) {
        *self = Swaps::new(!shown);
    }
}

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
    fn left(&self, clock: &Clock, now: Instant) -> Option<Duration> {
        let limit = if self.hidden { clock.period } else { UNDRAWN_AFTER };
        remaining(self.pending?.at, limit, now)
    }

    /// The callback should have come by now.
    pub(super) fn overdue(&self, clock: &Clock, now: Instant) -> bool {
        !self.undrawn && self.pending.is_some() && self.left(clock, now).is_none()
    }

    /// A window with an overdue callback is not drawn. Whether it is not.
    pub(super) fn settle(&mut self, clock: &mut Clock, now: Instant) -> bool {
        if self.overdue(clock, now) {
            (self.undrawn, self.prompt) = (true, 0);
            clock.go(now);
        }
        self.undrawn
    }

    pub(super) fn look(&mut self, f: FifoFrame, clock: &mut Clock, now: Instant) -> Look {
        if !self.undrawn {
            // A new swapchain of the driver waits for no callback.
            if self.pending.is_some_and(|p| p.swapchain == f.swapchain) {
                if let Some(left) = self.left(clock, now) {
                    return Look::Wait(left);
                }
                self.settle(clock, now);
                return Look::Undrawn;
            }
            if f.fifo {
                if let Some(left) = clock.settling(now) {
                    return Look::Wait(left);
                }
                clock.go(now);
            }
            return Look::Go { ask: f.fifo && !f.stand_in };
        }
        if let Some(left) = clock.left(now) {
            return Look::Wait(left);
        }
        clock.go(now);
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
    pub(super) fn shown(&mut self, clock: &mut Clock, now: Instant) -> bool {
        self.hidden = false;
        clock.shown();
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

    /// The clock of a display that shows a frame every 10 ms, long after a
    /// show.
    fn clock() -> Clock {
        Clock { settle: Settle::Over, ..Clock::new(100_000) }
    }

    /// A window whose swapchain 1 asked for callback 1 at the instant.
    fn asked() -> (Drawn, Clock, Instant) {
        let (mut d, mut c, t) = (Drawn::new(false), clock(), Instant::now());
        assert_eq!(d.look(FIFO, &mut c, t), Look::Go { ask: true });
        d.asked(1, 1, t);
        (d, c, t)
    }

    /// The same, found not drawn at the instant.
    fn undrawn() -> (Drawn, Clock, Instant) {
        let (mut d, mut c, t) = asked();
        let t = t + UNDRAWN_AFTER;
        assert_eq!(d.look(FIFO, &mut c, t), Look::Undrawn);
        assert!(d.undrawn());
        (d, c, t)
    }

    #[test]
    fn the_clock_has_the_display_s_period() {
        assert_eq!(Clock::new(144_000).period, Duration::from_nanos(6_944_444));
        assert_eq!(Clock::default().period, Duration::from_nanos(16_666_666), "60 Hz when not known");
        let (mut c, t) = (clock(), Instant::now());
        assert_eq!(c.left(t), None);
        c.go(t);
        assert_eq!(c.left(t + 3 * MS), Some(7 * MS));
        // A frame 2 ms late: the next is due 10 ms after it should have gone.
        assert_eq!(c.left(t + 12 * MS), None);
        c.go(t + 12 * MS);
        assert_eq!(c.left(t + 12 * MS), Some(8 * MS));
        // One much later starts anew, and no frame follows at once.
        c.go(t + 100 * MS);
        assert_eq!(c.left(t + 100 * MS), Some(10 * MS));
    }

    #[test]
    fn a_drawn_window_waits_for_its_callback() {
        let (mut d, mut c, t) = asked();
        assert_eq!(d.look(FIFO, &mut c, t + 7 * MS), Look::Wait(UNDRAWN_AFTER - 7 * MS));
        assert!(!d.done(9, t + 8 * MS), "another window's");
        assert!(d.done(1, t + 8 * MS));
        assert_eq!(d.look(FIFO, &mut c, t + 8 * MS), Look::Go { ask: true }, "sooner than the clock says");
        // The program changed to a mode that does not wait: the driver still
        // waits for the FIFO frame before, and asks for nothing after it.
        d.asked(2, 1, t + 8 * MS);
        let immediate = FifoFrame { fifo: false, ..FIFO };
        assert!(matches!(d.look(immediate, &mut c, t + 9 * MS), Look::Wait(_)));
        assert!(d.done(2, t + 16 * MS));
        assert_eq!(d.look(immediate, &mut c, t + 16 * MS), Look::Go { ask: false });
    }

    #[test]
    fn a_new_swapchain_does_not_wait_for_the_last_one() {
        let (mut d, mut c, t) = asked();
        assert_eq!(d.look(FifoFrame { swapchain: 3, ..FIFO }, &mut c, t + MS), Look::Go { ask: true });
    }

    #[test]
    fn an_overdue_callback_makes_a_window_undrawn() {
        let (mut d, mut c, t) = asked();
        let last = t + UNDRAWN_AFTER - MS;
        assert!(!d.overdue(&c, last) && !d.settle(&mut c, last));
        assert!(d.overdue(&c, last + MS) && d.settle(&mut c, last + MS), "a wait for the last frame finds it too");
        assert!(!d.overdue(&c, last + MS), "known");
        // The FIFO swapchain gets nothing more, at the pace of the display.
        assert_eq!(d.look(FIFO, &mut c, last + 2 * MS), Look::Wait(9 * MS));
        assert_eq!(d.look(FIFO, &mut c, last + 11 * MS), Look::Undrawn);
    }

    #[test]
    fn a_window_sdl_hid_is_undrawn_after_a_frame() {
        let (mut d, mut c, t) = asked();
        d.hide();
        assert_eq!(d.look(FIFO, &mut c, t + MS), Look::Wait(9 * MS));
        assert_eq!(d.look(FIFO, &mut c, t + 10 * MS), Look::Undrawn);
        // A program that presents before it shows its window.
        let (mut d, mut c) = (Drawn::new(true), clock());
        assert_eq!(d.look(FIFO, &mut c, t), Look::Go { ask: true });
        d.asked(1, 1, t);
        assert_eq!(d.look(FIFO, &mut c, t + 10 * MS), Look::Undrawn);
    }

    #[test]
    fn an_undrawn_window_s_frames_go_at_the_display_s_pace() {
        let (mut d, mut c, t) = undrawn();
        assert_eq!(d.look(STAND_IN, &mut c, t + 4 * MS), Look::Wait(6 * MS));
        // The callback asked for long ago stays the only one.
        assert_eq!(d.look(STAND_IN, &mut c, t + 11 * MS), Look::Go { ask: false });
        assert_eq!(d.look(STAND_IN, &mut c, t + 11 * MS), Look::Wait(9 * MS));
    }

    #[test]
    fn two_prompt_callbacks_make_it_drawn_again() {
        let (mut d, mut c, mut t) = undrawn();
        t += 60_000 * MS;
        assert!(d.done(1, t), "late: the compositor drew it just now, or draws it now and then");
        // One callback a second is no drawn window.
        for key in 2..5 {
            assert_eq!(d.look(STAND_IN, &mut c, t), Look::Go { ask: true });
            d.asked(key, 2, t);
            t += 1000 * MS;
            assert!(d.done(key, t) && d.undrawn());
        }
        for (key, undrawn) in [(5, true), (6, false)] {
            assert_eq!(d.look(STAND_IN, &mut c, t), Look::Go { ask: true });
            d.asked(key, 2, t);
            t += 16 * MS;
            assert!(d.done(key, t));
            assert_eq!(d.undrawn(), undrawn);
        }
        // The stand-in's last frame, then a FIFO swapchain.
        assert_eq!(d.look(STAND_IN, &mut c, t), Look::Go { ask: false });
        assert_eq!(d.look(FifoFrame { swapchain: 3, ..FIFO }, &mut c, t), Look::Go { ask: true });
    }

    #[test]
    fn showing_the_window_asks_anew() {
        let (mut d, mut c, t) = undrawn();
        d.hide();
        assert_eq!(d.look(STAND_IN, &mut c, t + 10 * MS), Look::Go { ask: false });
        assert!(d.shown(&mut c, t + 11 * MS), "the callback of the hidden window is dropped");
        assert_eq!(d.look(STAND_IN, &mut c, t + 11 * MS), Look::Wait(9 * MS));
        assert_eq!(d.look(STAND_IN, &mut c, t + 20 * MS), Look::Go { ask: true });
        // What comes for a hidden window says nothing.
        d.asked(2, 2, t + 20 * MS);
        d.hide();
        assert!(d.done(2, t + 21 * MS));
        assert_eq!(d.prompt, 0);
        // Hidden and shown between two presents: the callback has its time.
        let (mut d, mut c, t) = asked();
        d.hide();
        assert!(!d.shown(&mut c, t + 400 * MS));
        assert_eq!(d.look(FIFO, &mut c, t + 500 * MS), Look::Wait(UNDRAWN_AFTER - 100 * MS));
    }

    #[test]
    fn a_window_just_shown_is_no_faster_than_its_display() {
        let (mut c, t) = (clock(), Instant::now());
        let (mut d, mut s) = (Drawn::new(false), Swaps::new(false));
        c.shown();
        // The compositor answers at once: 100 ms of frames 10 ms apart.
        for i in 0..10 {
            let at = t + i * 10 * MS;
            assert_eq!(d.look(FIFO, &mut c, at), Look::Go { ask: true });
            assert_eq!(d.look(FIFO, &mut c, at + MS), Look::Wait(9 * MS));
            assert_eq!(s.look(&mut c, at + MS), Swap::Wait(9 * MS));
            let immediate = FifoFrame { fifo: false, ..FIFO };
            assert_eq!(d.look(immediate, &mut c, at + MS), Look::Go { ask: false }, "not asked to wait");
        }
        assert_eq!(d.look(FIFO, &mut c, t + 100 * MS), Look::Go { ask: true });
        assert_eq!(d.look(FIFO, &mut c, t + 101 * MS), Look::Go { ask: true }, "the callbacks pace it from here");
    }

    #[test]
    fn swaps_wait_for_the_callback_then_for_the_clock() {
        let (mut s, mut c, t) = (Swaps::new(false), clock(), Instant::now());
        assert_eq!(s.look(&mut c, t), Swap::Go { ask: true });
        s.asked(1, t);
        assert_eq!(s.look(&mut c, t + 20 * MS), Swap::Wait(30 * MS));
        assert!(!s.overdue(t + 49 * MS) && s.overdue(t + 50 * MS));
        // Not drawn: one callback stays, and the frames go at the clock's pace.
        assert_eq!(s.look(&mut c, t + 50 * MS), Swap::Go { ask: false });
        assert_eq!(s.look(&mut c, t + 51 * MS), Swap::Wait(9 * MS));
        assert!(s.overdue(t + 60 * MS), "it may be on the socket at every swap");
        assert_eq!(s.look(&mut c, t + 60 * MS), Swap::Go { ask: false });
        // It comes, late: the next is asked for, and only a prompt one paces.
        assert!(!s.done(2, t + 61 * MS) && s.done(1, t + 61 * MS));
        assert_eq!(s.look(&mut c, t + 61 * MS), Swap::Wait(9 * MS));
        assert_eq!(s.look(&mut c, t + 70 * MS), Swap::Go { ask: true });
        s.asked(2, t + 70 * MS);
        assert!(s.done(2, t + 78 * MS));
        assert_eq!(s.look(&mut c, t + 78 * MS), Swap::Go { ask: true });
        // A resize: the pending one is given up.
        s.asked(3, t + 78 * MS);
        s.cancel();
        assert_eq!(s.look(&mut c, t + 79 * MS), Swap::Go { ask: true });
    }

    #[test]
    fn a_hidden_window_s_swaps_wait_for_the_clock_at_once() {
        let (mut s, mut c, t) = (Swaps::new(true), clock(), Instant::now());
        assert_eq!(s.look(&mut c, t), Swap::Go { ask: true });
        s.asked(1, t);
        assert_eq!(s.look(&mut c, t), Swap::Wait(10 * MS));
        assert!(s.done(1, t + MS));
        assert_eq!(s.look(&mut c, t + MS), Swap::Wait(9 * MS), "hidden all the same");
        s.asked(2, t + 10 * MS);
        s.visibility(true);
        assert_eq!(s.look(&mut c, t + 20 * MS), Swap::Go { ask: true });
    }
}
