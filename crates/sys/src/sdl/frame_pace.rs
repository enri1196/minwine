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
//! The wait holds no lock: SDL's owner thread ends it when the window is
//! hidden, shown, resized or given back, and never waits for it.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::os::fd::OwnedFd;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};
use wayland_client::backend::ReadEventsGuard;
use wayland_client::protocol::{wl_callback, wl_surface};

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
    last_key: u64,
}

/// What a look at the window says.
enum Step {
    /// The frame may go.
    Go,
    /// Nothing paces the window (any more).
    Off,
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

    fn step(&mut self) -> Result<Step, String> {
        self.start()?;
        loop {
            let Some((link, surface)) = &mut self.on else { return Ok(Step::Off) };
            for key in link.done()? {
                if self.pace.done(key) {
                    self.callback = None;
                }
            }
            let now = Instant::now();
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
}

impl Window {
    /// Wait until the socket has events, the wait is ended, or `left` is over.
    fn wait(&self, read: ReadEventsGuard, left: Duration) {
        let ready = {
            let mut fds =
                [PollFd::from_borrowed_fd(read.connection_fd(), PollFlags::IN), PollFd::new(&self.wake, PollFlags::IN)];
            let left = rustix::event::Timespec { tv_sec: 0, tv_nsec: left.subsec_nanos().into() };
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
            Step::Off => return Ok(false),
            Step::Wait(read, left) => w.wait(read, left),
        }
    }
}

/// A Vulkan surface takes window `id`; again for one it has is nothing.
///
/// # Safety
///
/// `display` is SDL's live `wl_display` and `surface` the window's live
/// `wl_surface`; both stay live until [`close`].
pub(super) unsafe fn open(id: u64, display: u64, surface: u64) {
    let Ok(wake) = crate::notify::wake_eventfd() else { return };
    let state = Mutex::new(State { raw: Some((display, surface)), ..State::default() });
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
        assert_eq!(next_frame(ID), Ok(false), "no Vulkan surface holds it");
        // SAFETY: null objects are refused before they are used.
        unsafe { open(ID, 0, 0) };
        cancel(ID);
        assert!(next_frame(ID).is_err());
        assert_eq!(next_frame(ID), Ok(false), "reported once");
        close(ID);
        assert!(!lock(&WINDOWS).contains_key(&ID));
        close(ID);
        cancel(ID);
    }
}
