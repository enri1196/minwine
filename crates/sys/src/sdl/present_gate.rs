//! Keeps SDL's hide or show of a window and the driver's presents of it
//! apart (D1089).
//!
//! SDL hides and shows a window in several requests, on its owner thread: it
//! destroys the window's `xdg_surface`, or makes a new one and waits for its
//! first configure. A Vulkan driver commits the same `wl_surface` on the
//! thread that presents. A commit in between is a protocol error, and the
//! compositor closes the connection.
//!
//! So a present says which windows it shows ([`presenting`]), and a change
//! names its window ([`changing`]). While a window changes, new presents of
//! it wait; before it changes, the owner waits for the presents of it under
//! way. A present of other windows waits for nothing.
//!
//! No two threads can wait for each other here:
//!
//! - The owner waits for presents, but for [`FRAME_TIMEOUT`] at most. A
//!   driver may block for good in a present of a window that is not drawn
//!   (FIFO without `wp_fifo_v1`); the change then goes on, unprotected
//!   against that one present.
//! - A present waits for the owner only before it enters the driver, holding
//!   nothing, for as long as SDL's one call takes. In that call the owner
//!   waits for the compositor, never for another thread of the process.
//! - A present names all of its windows at once, under the one lock, and
//!   waits with none of them taken: there is no order to get wrong.
//! - Both ends are guards, so a present that fails and a panic end them too.
//!   A present that never ends costs each later change of its window the
//!   limit, no more.
//!
//! Nothing is kept for a window between calls, so giving it back and the
//! shutdown, which hides every window first, need nothing of their own.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::shm_present::plan::FRAME_TIMEOUT;

static GATE: Gate = Gate::new(FRAME_TIMEOUT);

#[derive(Debug)]
struct Gate {
    state: Mutex<State>,
    /// A change ended, or a present during one.
    moved: Condvar,
    /// The longest a change waits.
    limit: Duration,
}

#[derive(Debug)]
struct State {
    /// The windows of the presents under way, one entry per present.
    presenting: Vec<u64>,
    /// The window SDL hides or shows: one at most, there is one owner.
    changing: Option<u64>,
}

/// The driver presents these windows until this drops.
#[derive(Debug)]
#[must_use]
pub struct Presenting<'a> {
    gate: &'static Gate,
    windows: &'a [u64],
}

/// The window changes until this drops.
#[derive(Debug)]
#[must_use]
pub(super) struct Changing {
    gate: &'static Gate,
}

/// Before the driver presents `windows`: waits while one of them changes.
pub fn presenting(windows: &[u64]) -> Presenting<'_> {
    GATE.presenting(windows)
}

/// Before SDL hides or shows window `id`: waits for its presents under way.
pub(super) fn changing(id: u64) -> Changing {
    GATE.changing(id)
}

impl Gate {
    const fn new(limit: Duration) -> Gate {
        Gate { state: Mutex::new(State { presenting: Vec::new(), changing: None }), moved: Condvar::new(), limit }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn presenting<'a>(&'static self, windows: &'a [u64]) -> Presenting<'a> {
        let held = |s: &mut State| s.changing.is_some_and(|id| windows.contains(&id));
        let mut s = self.moved.wait_while(self.lock(), held).unwrap_or_else(PoisonError::into_inner);
        s.presenting.extend_from_slice(windows);
        Presenting { gate: self, windows }
    }

    fn changing(&'static self, id: u64) -> Changing {
        let mut s = self.lock();
        s.changing = Some(id);
        let under_way = |s: &mut State| s.presenting.contains(&id);
        drop(self.moved.wait_timeout_while(s, self.limit, under_way));
        Changing { gate: self }
    }
}

impl Drop for Presenting<'_> {
    fn drop(&mut self) {
        let mut s = self.gate.lock();
        for id in self.windows {
            if let Some(i) = s.presenting.iter().position(|p| p == id) {
                s.presenting.swap_remove(i);
            }
        }
        if s.changing.is_some() {
            self.gate.moved.notify_all();
        }
    }
}

impl Drop for Changing {
    fn drop(&mut self) {
        self.gate.lock().changing = None;
        self.gate.moved.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Instant;

    use super::*;

    const A: u64 = 1;
    const B: u64 = 2;
    const SOON: Duration = Duration::from_secs(10);
    const NOT_YET: Duration = Duration::from_millis(100);

    fn gate_with(limit: Duration) -> &'static Gate {
        Box::leak(Box::new(Gate::new(limit)))
    }

    /// A gate whose changes wait long enough for any present that ends.
    fn gate() -> &'static Gate {
        gate_with(SOON)
    }

    #[test]
    fn a_present_waits_while_one_of_its_windows_changes() {
        for windows in [&[A][..], &[B, A], &[A, B]] {
            let g = gate();
            let hide = g.changing(A);
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _p = g.presenting(windows);
                tx.send(()).unwrap();
            });
            assert!(rx.recv_timeout(NOT_YET).is_err(), "{windows:?} is held");
            assert!(g.lock().presenting.is_empty(), "and holds nothing meanwhile");
            drop(hide);
            rx.recv_timeout(SOON).expect("it goes on after the change");
        }
    }

    #[test]
    fn a_present_of_other_windows_is_not_held() {
        let g = gate();
        let _hide = g.changing(A);
        // These would hang.
        drop(g.presenting(&[B]));
        drop(g.presenting(&[]));
    }

    #[test]
    fn a_change_waits_for_the_presents_of_its_window_only() {
        let g = gate();
        let (first, other) = (g.presenting(&[B, A]), g.presenting(&[B]));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            drop(first);
        });
        let start = Instant::now();
        let hide = g.changing(A);
        assert_eq!(g.lock().presenting, [B], "the other present is under way still");
        assert!(start.elapsed() < SOON);
        drop((hide, other));
    }

    #[test]
    fn a_present_that_never_ends_costs_a_change_the_limit() {
        let limit = Duration::from_millis(20);
        let g = gate_with(limit);
        let stuck = g.presenting(&[A]);
        for _ in 0..2 {
            let start = Instant::now();
            drop(g.changing(A));
            assert!(start.elapsed() >= limit);
        }
        // The change is over: presents go on beside the one that is stuck.
        drop(g.presenting(&[A]));
        assert_eq!(g.lock().presenting, [A]);
        drop(stuck);
        assert!(g.lock().presenting.is_empty());
    }

    #[test]
    fn a_failure_and_a_panic_end_both_sides() {
        let g = gate();
        let failed = |fails: bool| -> Result<(), ()> {
            let _p = g.presenting(&[A, B]);
            if fails { Err(()) } else { Ok(()) }
        };
        assert!(failed(true).is_err() && failed(false).is_ok());
        let present = std::thread::spawn(move || {
            let _p = g.presenting(&[A, B]);
            panic!("expected by this test");
        });
        assert!(present.join().is_err());
        assert!(g.lock().presenting.is_empty());
        let hide = std::thread::spawn(move || {
            let _c = g.changing(A);
            panic!("expected by this test");
        });
        assert!(hide.join().is_err());
        assert_eq!(g.lock().changing, None);
        drop(g.presenting(&[A]));
    }

    #[test]
    fn presents_and_changes_from_many_threads_all_end() {
        let g = gate();
        std::thread::scope(|scope| {
            for windows in [&[A, B][..], &[B, A], &[A], &[B]] {
                scope.spawn(move || {
                    for _ in 0..2000 {
                        drop(g.presenting(windows));
                    }
                });
            }
            for i in 0..2000 {
                let id = [A, B][i % 2];
                let _c = g.changing(id);
                assert!(!g.lock().presenting.contains(&id), "no present of it is under way");
            }
        });
        let s = g.lock();
        assert_eq!((s.presenting.len(), s.changing), (0, None));
    }
}
