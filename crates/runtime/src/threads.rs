//! Guest threads in the runtime (M6, D71 to D75): what the runtime keeps
//! per thread, the loader lock, and how the process's end is reported.
//!
//! - [`ThreadInfo`]: a guest thread's ids, TEB, park state (D72) and alert
//!   word (`NtWaitForAlertByThreadId`, D73), in the [`ThreadTable`].
//! - [`Current`]: the calling thread's own gateway, `CallCtx` and guest
//!   caller, in a thread-local; a thread without one (unit tests, the
//!   runtime's setup) uses the runtime's defaults.
//! - [`LoaderLock`]: re-entrant, owned by a guest thread id, held across
//!   loads, unloads, shutdown and thread attach and detach (D73).
//! - [`ProcessEnd`]: the first thread that ends the process records how;
//!   `run_guest` waits for it.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gateway::{CallCtx, NtGateway};
use sys::park::ParkState;

use crate::RunError;
use crate::dispatch::GuestCaller;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// A guest thread, as the runtime knows it.
#[derive(Debug)]
pub struct ThreadInfo {
    pub tid: u32,
    pub teb: u64,
    pub(crate) callbacks_attached: AtomicBool,
    /// The host thread id, once the thread runs (0 before).
    host_tid: AtomicU32,
    pub park: Arc<ParkState>,
    /// 1 when an alert is pending (`NtAlertThreadByThreadId`), else 0.
    alert: AtomicU32,
}

impl ThreadInfo {
    pub fn new(tid: u32, teb: u64) -> Arc<ThreadInfo> {
        Arc::new(ThreadInfo {
            tid,
            teb,
            callbacks_attached: AtomicBool::new(true),
            host_tid: AtomicU32::new(0),
            park: Arc::new(ParkState::default()),
            alert: AtomicU32::new(0),
        })
    }

    /// The host thread now running this guest thread.
    pub fn set_host_tid(&self, tid: u32) {
        self.host_tid.store(tid, Ordering::Release);
    }

    /// `NtAlertThreadByThreadId`: wake the thread, or let its next wait
    /// return at once.
    pub fn alert(&self) {
        self.alert.store(1, Ordering::Release);
        sys::futex::wake(&self.alert, 1);
    }

    /// `NtWaitForAlertByThreadId`: consume an alert, waiting for one until
    /// `deadline`. True if alerted, false on timeout.
    pub fn wait_for_alert(&self, deadline: Option<Instant>) -> bool {
        loop {
            if self.alert.swap(0, Ordering::AcqRel) == 1 {
                return true;
            }
            let left = match deadline {
                Some(d) => match d.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => Some(left),
                    _ => return false,
                },
                None => None,
            };
            sys::futex::wait(&self.alert, 0, left);
        }
    }
}

/// The live guest threads.
#[derive(Debug, Default)]
pub struct ThreadTable {
    threads: Mutex<Vec<Arc<ThreadInfo>>>,
}

/// How long the exiting thread waits for the others to park (D72).
pub const PARK_WAIT: Duration = Duration::from_millis(100);

impl ThreadTable {
    pub fn add(&self, t: Arc<ThreadInfo>) {
        lock(&self.threads).push(t);
    }

    pub fn remove(&self, tid: u32) {
        lock(&self.threads).retain(|t| {
            if t.tid == tid {
                t.callbacks_attached.store(false, Ordering::Release);
                false
            } else {
                true
            }
        });
    }

    pub fn detach_callbacks(&self) {
        for t in lock(&self.threads).iter() {
            t.callbacks_attached.store(false, Ordering::Release);
        }
    }

    pub fn get(&self, tid: u32) -> Option<Arc<ThreadInfo>> {
        lock(&self.threads).iter().find(|t| t.tid == tid).cloned()
    }

    /// Ask every thread but `me` to park, signal them, and wait at most
    /// [`PARK_WAIT`] until each is parked or waits for a broker reply that
    /// will not come (D72, D75).
    pub fn park_others(&self, me: u32) {
        let others: Vec<Arc<ThreadInfo>> = lock(&self.threads).iter().filter(|t| t.tid != me).cloned().collect();
        for t in &others {
            t.park.request();
            let host = t.host_tid.load(Ordering::Acquire);
            if host != 0 {
                let _ = sys::park::signal_thread(host);
            }
        }
        let deadline = Instant::now() + PARK_WAIT;
        while others.iter().any(|t| t.park.state() == sys::park::RUNNING) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The calling thread's own way to the broker and into guest code.
pub struct Current {
    pub gw: Arc<dyn NtGateway>,
    pub ctx: CallCtx,
    pub caller: Arc<dyn GuestCaller>,
    pub info: Arc<ThreadInfo>,
}

impl std::fmt::Debug for Current {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Current").field("ctx", &self.ctx).field("info", &self.info).finish_non_exhaustive()
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Current>>> = const { RefCell::new(None) };
}

/// Make `c` the calling thread's context until the guard drops.
pub fn enter(c: Current) -> CurrentGuard {
    CURRENT.with(|cur| *cur.borrow_mut() = Some(Arc::new(c)));
    CurrentGuard(std::marker::PhantomData)
}

/// The calling thread's context, if it is a guest thread.
pub fn current() -> Option<Arc<Current>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Clears the thread's context on drop.
#[derive(Debug)]
pub struct CurrentGuard(std::marker::PhantomData<*const ()>);

impl Drop for CurrentGuard {
    fn drop(&mut self) {
        CURRENT.with(|c| {
            if let Some(current) = c.borrow_mut().take() {
                current.info.callbacks_attached.store(false, Ordering::Release);
            }
        });
    }
}

/// The loader lock (D73): re-entrant, owned by a guest thread id.
#[derive(Debug, Default)]
pub struct LoaderLock {
    /// (owner, recursion count); owner 0 when free.
    state: Mutex<(u32, u32)>,
    freed: Condvar,
}

/// `LDR_LOCK_LOADER_LOCK_DISPOSITION_LOCK_ACQUIRED`, `_NOT_ACQUIRED`.
pub const LOCK_ACQUIRED: u32 = 1;
pub const LOCK_NOT_ACQUIRED: u32 = 2;

impl LoaderLock {
    /// Take the lock for `tid`, waiting while another thread holds it.
    /// Returns the recursion count now held.
    pub fn acquire(&self, tid: u32) -> u32 {
        let mut s = lock(&self.state);
        while s.0 != 0 && s.0 != tid {
            s = self.freed.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        s.0 = tid;
        s.1 += 1;
        s.1
    }

    /// Take the lock for `tid` if that needs no waiting.
    pub fn try_acquire(&self, tid: u32) -> Option<u32> {
        let mut s = lock(&self.state);
        if s.0 != 0 && s.0 != tid {
            return None;
        }
        s.0 = tid;
        s.1 += 1;
        Some(s.1)
    }

    /// Release one level held by `tid`. False if `tid` does not hold it.
    pub fn release(&self, tid: u32) -> bool {
        let mut s = lock(&self.state);
        if s.0 != tid || s.1 == 0 {
            return false;
        }
        s.1 -= 1;
        if s.1 == 0 {
            s.0 = 0;
            self.freed.notify_one();
        }
        true
    }

    /// Does `tid` hold the lock at recursion level `count` or deeper?
    pub fn held_at(&self, tid: u32, count: u32) -> bool {
        let s = lock(&self.state);
        s.0 == tid && s.1 >= count && count > 0
    }

    /// Hold the lock for `tid` until the guard drops.
    pub fn guard(&self, tid: u32) -> LoaderGuard<'_> {
        self.acquire(tid);
        LoaderGuard { lock: self, tid }
    }
}

/// One level of the loader lock, released on drop.
#[derive(Debug)]
pub struct LoaderGuard<'a> {
    lock: &'a LoaderLock,
    tid: u32,
}

impl Drop for LoaderGuard<'_> {
    fn drop(&mut self) {
        self.lock.release(self.tid);
    }
}

/// How the process ended: recorded once, by the first thread to end it.
#[derive(Debug, Default)]
pub struct ProcessEnd {
    result: Mutex<Option<Result<u32, RunError>>>,
    ended: Condvar,
}

impl ProcessEnd {
    /// Record the end, unless one was recorded already.
    pub fn set(&self, r: Result<u32, RunError>) {
        let mut g = lock(&self.result);
        if g.is_none() {
            let r = match r {
                Ok(code) => Ok(sys::terminal::select(sys::terminal::Kind::Guest, code)),
                Err(e) => {
                    let (kind, code) = sys::terminal::outcome(sys::terminal::Kind::Startup, e.terminal_status());
                    if kind == sys::terminal::Kind::Startup { Err(e) } else { Ok(code) }
                }
            };
            *g = Some(r);
            self.ended.notify_all();
        }
    }

    /// Wait until the process has ended.
    pub fn wait(&self) -> Result<u32, RunError> {
        let mut g = lock(&self.result);
        loop {
            if let Some(r) = &*g {
                // Errors are terminal too. Never consume the decision or let
                // a later thread replace it after the first waiter returns.
                return r.clone();
            }
            g = self.ended.wait(g).unwrap_or_else(|p| p.into_inner());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loader_lock_is_reentrant_and_exclusive() {
        let l = Arc::new(LoaderLock::default());
        assert_eq!(l.acquire(16), 1);
        assert_eq!(l.acquire(16), 2, "re-entrant");
        assert_eq!(l.try_acquire(20), None);
        assert!(!l.release(20), "not the owner");
        let l2 = l.clone();
        let other = std::thread::spawn(move || {
            let _g = l2.guard(20);
            l2.held_at(20, 1)
        });
        std::thread::sleep(Duration::from_millis(20));
        assert!(!other.is_finished(), "waits for the owner");
        assert!(l.release(16));
        assert!(l.held_at(16, 1));
        assert!(l.release(16));
        assert!(other.join().unwrap());
        assert_eq!(l.try_acquire(24), Some(1), "free again");
    }

    #[test]
    fn alerts_are_consumed_once_and_wake_a_waiter() {
        let t = ThreadInfo::new(16, 0);
        assert!(!t.wait_for_alert(Some(Instant::now() + Duration::from_millis(10))));
        t.alert();
        assert!(t.wait_for_alert(None), "a pending alert returns at once");
        assert!(!t.wait_for_alert(Some(Instant::now())), "and only once");
        let t2 = t.clone();
        let waiter = std::thread::spawn(move || t2.wait_for_alert(None));
        std::thread::sleep(Duration::from_millis(10));
        t.alert();
        assert!(waiter.join().unwrap());
    }

    #[test]
    fn the_first_end_wins() {
        let e = ProcessEnd::default();
        e.set(Ok(3));
        e.set(Ok(4));
        assert_eq!(e.wait().unwrap(), 3);
        assert_eq!(e.wait().unwrap(), 3);
    }

    #[test]
    fn a_startup_error_is_terminal_for_every_waiter() {
        let e = ProcessEnd::default();
        e.set(Err(RunError::GuestRange("occupied".into())));
        assert_eq!(e.wait().unwrap_err().to_string(), "occupied");
        e.set(Ok(0));
        assert_eq!(e.wait().unwrap_err().to_string(), "occupied");
    }

    #[test]
    fn concurrent_waiters_observe_one_full_width_status() {
        let end = Arc::new(ProcessEnd::default());
        let waiters: Vec<_> = (0..8)
            .map(|_| {
                let e = end.clone();
                std::thread::spawn(move || e.wait().unwrap())
            })
            .collect();
        end.set(Ok(0xC123_4500));
        end.set(Ok(0));
        for waiter in waiters {
            assert_eq!(waiter.join().unwrap(), 0xC123_4500);
        }
    }
}
