//! Frames of a window a Vulkan surface holds, one per frame of the
//! compositor (D1089).
//!
//! The driver commits such a window, on a thread of the program or of its
//! Vulkan. [`next_frame`] is called on the program's thread before a frame:
//! it waits until the compositor drew the last one, by the rules GDI's
//! frames have ([`plan::Pace`], D1034), and asks for a frame callback that
//! the driver's next commit carries. A window the compositor does not draw
//! gets no callback, so its frames go 50 ms apart; nothing waits longer.
//!
//! [`fifo_frame`] is the same for a driver's FIFO present, which waits for the
//! last one's callback itself, but for good (D1090, [`super::drawn`]).
//!
//! The wait holds no lock: SDL's owner thread ends it when the window is
//! hidden, shown, resized or given back, and never waits for it.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::os::fd::OwnedFd;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};
use wayland_client::backend::ReadEventsGuard;
use wayland_client::protocol::{wl_callback, wl_surface};

use super::drawn::{Drawn, FifoFrame, Look};
use super::shm_present::plan::Pace;
use super::shm_present::wayland::Link;

/// The windows Vulkan surfaces hold, by id.
static WINDOWS: Mutex<BTreeMap<u64, Arc<Window>>> = Mutex::new(BTreeMap::new());

struct Window {
    state: Mutex<State>,
    /// Ends a wait under way.
    wake: OwnedFd,
}

#[derive(Default)]
struct State {
    /// SDL's `wl_display` and the window's `wl_surface`, until the first
    /// [`next_frame`] wraps them.
    raw: Option<(u64, u64)>,
    on: Option<(Link, wl_surface::WlSurface)>,
    pace: Pace,
    callback: Option<wl_callback::WlCallback>,
    /// FIFO presents (D1090) and the callback of the last one.
    drawn: Drawn,
    fifo_callback: Option<wl_callback::WlCallback>,
    last_key: u64,
}

/// What a look at the window says.
enum Step {
    /// The frame may go.
    Go,
    /// Nothing paces the window (any more).
    Off,
    /// The compositor does not draw the window (D1090).
    Undrawn,
    Wait(ReadEventsGuard, Duration),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    /// Stop waiting for the pending frame callback, if any.
    fn cancel(&mut self) {
        self.pace.cancel();
        if let (Some(c), Some((link, _))) = (self.callback.take(), &self.on) {
            link.drop_callback(&c);
        }
    }

    /// Wrap the window's Wayland objects.
    fn start(&mut self) -> Result<(), String> {
        let Some((display, surface)) = self.raw.take() else { return Ok(()) };
        let ptr = |p: u64| NonNull::new(p as *mut c_void).ok_or("frame pacing: a null Wayland object");
        // SAFETY: `open`'s contract: SDL's live display, until `close` drops
        // the link.
        let link = unsafe { Link::open(ptr(display)?) }?;
        // SAFETY: likewise the window's surface, on that display.
        let surface = unsafe { link.surface(ptr(surface)?) }?;
        self.on = Some((link, surface));
        Ok(())
    }

    /// The callbacks done, of those read.
    fn dispatch(&mut self, now: Instant) -> Result<(), String> {
        let Some((link, _)) = &mut self.on else { return Ok(()) };
        for key in link.done()? {
            if self.pace.done(key) {
                self.callback = None;
            } else if self.drawn.done(key, now) {
                self.fifo_callback = None;
            }
        }
        Ok(())
    }

    fn step(&mut self) -> Result<Step, String> {
        self.start()?;
        loop {
            let now = Instant::now();
            self.dispatch(now)?;
            let Some((link, surface)) = &mut self.on else { return Ok(Step::Off) };
            if let Some(left) = self.pace.left(now) {
                match link.prepare_read() {
                    Some(read) => return Ok(Step::Wait(read, left)),
                    None => continue,
                }
            }
            self.last_key += 1;
            let callback = link.frame(surface, self.last_key);
            self.cancel();
            self.callback = Some(callback);
            self.pace.requested(self.last_key, now);
            return Ok(Step::Go);
        }
    }

    /// [`State::step`] for a FIFO present (D1090).
    fn fifo_step(&mut self, f: FifoFrame, read: bool) -> Result<Step, String> {
        self.start()?;
        loop {
            let now = Instant::now();
            self.dispatch(now)?;
            let Some((link, surface)) = &mut self.on else { return Ok(Step::Off) };
            // One roundtrip, for the process's first FIFO present.
            if *HAS_FIFO.get_or_init(|| link.has_fifo().unwrap_or(false)) {
                return Ok(Step::Off);
            }
            // Nobody may have read the callback off the socket yet.
            if !read && self.drawn.overdue(now) {
                match link.prepare_read() {
                    Some(read) => return Ok(Step::Wait(read, Duration::ZERO)),
                    None => continue,
                }
            }
            match self.drawn.look(f, now) {
                Look::Wait(left) => match link.prepare_read() {
                    Some(read) => return Ok(Step::Wait(read, left)),
                    None => continue,
                },
                Look::Undrawn => return Ok(Step::Undrawn),
                Look::Go { ask: false } => return Ok(Step::Go),
                Look::Go { ask: true } => {
                    self.last_key += 1;
                    let callback = link.frame(surface, self.last_key);
                    if let Some(old) = self.fifo_callback.replace(callback) {
                        link.drop_callback(&old);
                    }
                    self.drawn.asked(self.last_key, f.swapchain, now);
                    return Ok(Step::Go);
                }
            }
        }
    }
}

/// The compositor has `wp_fifo_v1`: a driver's FIFO presents wait for nothing
/// a hidden window does not get (D1090).
static HAS_FIFO: OnceLock<bool> = OnceLock::new();

impl Window {
    /// Wait until the socket has events, the wait is ended, or `left` is over.
    fn wait(&self, read: ReadEventsGuard, left: Duration) {
        let ready = {
            let mut fds =
                [PollFd::from_borrowed_fd(read.connection_fd(), PollFlags::IN), PollFd::new(&self.wake, PollFlags::IN)];
            let left = rustix::event::Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() };
            let _ = rustix::event::poll(&mut fds, Some(&left));
            !fds[0].revents().is_empty()
        };
        let _ = crate::notify::drain(&self.wake);
        if ready {
            // An error comes back at the next look.
            let _ = read.read();
        }
    }

    fn end_wait(&self, state: impl FnOnce(&mut State)) {
        state(&mut lock(&self.state));
        let _ = crate::notify::signal(&self.wake);
    }
}

/// Before a frame of window `id` that Vulkan presents: returns when it may
/// go, and true when it was paced (the module documentation); false for a
/// window no Vulkan surface holds. An error is reported once.
pub fn next_frame(id: u64) -> Result<bool, String> {
    let Some(w) = lock(&WINDOWS).get(&id).cloned() else { return Ok(false) };
    loop {
        let step = {
            let mut s = lock(&w.state);
            s.step().inspect_err(|_| *s = State::default())?
        };
        match step {
            Step::Go => return Ok(true),
            Step::Off | Step::Undrawn => return Ok(false),
            Step::Wait(read, left) => w.wait(read, left),
        }
    }
}

/// Before the driver's present `f` of window `id`, on a swapchain whose
/// program named a FIFO mode (D1090): returns once the driver does not wait
/// in it, and true; false when the compositor does not draw the window, and
/// the driver must not get the present.
pub fn fifo_frame(id: u64, f: FifoFrame) -> Result<bool, String> {
    let Some(w) = lock(&WINDOWS).get(&id).cloned() else { return Ok(true) };
    let mut read = false;
    loop {
        let step = {
            let mut s = lock(&w.state);
            s.fifo_step(f, read).inspect_err(|_| *s = State::default())?
        };
        match step {
            Step::Go | Step::Off => return Ok(true),
            Step::Undrawn => return Ok(false),
            Step::Wait(guard, left) => {
                w.wait(guard, left);
                read = left.is_zero();
            }
        }
    }
}

/// Whether window `id` was found not drawn, by [`fifo_frame`] or [`look`],
/// and nothing since says otherwise.
pub fn undrawn(id: u64) -> bool {
    lock(&WINDOWS).get(&id).is_some_and(|w| lock(&w.state).drawn.undrawn())
}

/// [`undrawn`] for a program that waits for its last frame, not for the next:
/// looks whether the callback of that frame is overdue.
pub fn look(id: u64) -> bool {
    let Some(w) = lock(&WINDOWS).get(&id).cloned() else { return false };
    let read = lock(&w.state).on.as_ref().and_then(|(link, _)| link.prepare_read());
    if let Some(read) = read {
        w.wait(read, Duration::ZERO);
    }
    let mut s = lock(&w.state);
    let now = Instant::now();
    s.dispatch(now).is_ok() && s.drawn.settle(now)
}

/// SDL is about to show window `id`, or to hide it.
pub(super) fn visibility(id: u64, shown: bool) {
    if let Some(w) = lock(&WINDOWS).get(&id) {
        w.end_wait(|s| {
            if !shown {
                s.drawn.hide();
            } else if s.drawn.shown(Instant::now())
                && let (Some(c), Some((link, _))) = (s.fifo_callback.take(), &s.on)
            {
                link.drop_callback(&c);
            }
        });
    }
}

/// A Vulkan surface takes window `id`; again for one it has is nothing.
///
/// # Safety
///
/// `display` is SDL's live `wl_display` and `surface` the window's live
/// `wl_surface`; both stay live until [`close`].
pub(super) unsafe fn open(id: u64, display: u64, surface: u64, hidden: bool) {
    let Ok(wake) = crate::notify::wake_eventfd() else { return };
    let state = State { raw: Some((display, surface)), drawn: Drawn::new(hidden), ..State::default() };
    let state = Mutex::new(state);
    lock(&WINDOWS).entry(id).or_insert_with(|| Arc::new(Window { state, wake }));
}

/// The frame callback of window `id` may never come, or late: its next frame
/// goes at once, one that waits too.
pub(super) fn cancel(id: u64) {
    if let Some(w) = lock(&WINDOWS).get(&id) {
        w.end_wait(State::cancel);
    }
}

/// Window `id` is given back.
pub(super) fn close(id: u64) {
    let w = lock(&WINDOWS).remove(&id);
    if let Some(w) = w {
        w.end_wait(|s| {
            s.cancel();
            *s = State::default();
        });
    }
}

/// SDL is about to disconnect the display: every window is given back, and
/// no thread is left that waits on it.
pub(super) fn close_all() {
    let windows = std::mem::take(&mut *lock(&WINDOWS));
    for w in windows.into_values() {
        w.end_wait(|s| {
            s.cancel();
            *s = State::default();
        });
        while Arc::strong_count(&w) > 1 {
            std::thread::yield_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_cannot_be_paced_is_not_waited_for() {
        const ID: u64 = u64::MAX;
        const FIFO: FifoFrame = FifoFrame { swapchain: 1, fifo: true, stand_in: false };
        assert_eq!(next_frame(ID), Ok(false), "no Vulkan surface holds it");
        // SAFETY: null objects are refused before they are used.
        unsafe { open(ID, 0, 0, false) };
        cancel(ID);
        assert!(next_frame(ID).is_err());
        assert_eq!(next_frame(ID), Ok(false), "reported once");
        assert_eq!((fifo_frame(ID, FIFO), undrawn(ID), look(ID)), (Ok(true), false, false));
        close(ID);
        assert!(!lock(&WINDOWS).contains_key(&ID));
        assert_eq!((fifo_frame(ID, FIFO), undrawn(ID), look(ID)), (Ok(true), false, false));
        visibility(ID, true);
        close(ID);
        cancel(ID);
    }
}
