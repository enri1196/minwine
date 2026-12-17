//! Parking guest threads at process exit (M6, D72, D75).
//!
//! `ExitProcess` must stop every other thread before `DLL_PROCESS_DETACH`
//! runs, but a thread may only stop where it holds no runtime lock. The
//! runtime sends each other thread [`park_signal`]. Its handler, on the
//! alternate signal stack:
//! - parks the thread for good if it runs guest code or gate assembly;
//! - otherwise does nothing: the thread runs host Rust code, which may hold
//!   a lock, and parks when it next leaves that code ([`park_if_requested`],
//!   called by the gate and before entering guest code).
//!
//! "Runs host Rust code" is tracked per thread by the gate and the entry
//! path. A parked thread reports [`PARKED`] in its [`ParkState`] and sleeps
//! in `pause` until the process exits.
//!
//! The handler only reads thread-locals and stores atomics: it is
//! async-signal-safe.
//!
//! `getpid` and `pause` come from `rustix`. Installing a handler
//! (`sigaction`) is glibc's to do, and `rustix` 1.1.6 has no `tgkill`, so
//! those two go through `libc` (D724).

use std::cell::Cell;
use std::io;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// The thread runs (guest code or the runtime).
pub const RUNNING: u32 = 0;
/// The thread waits for a broker reply; after `NtTerminateProcess(NULL)`
/// that reply never comes, so it counts as parked.
pub const IN_BROKER: u32 = 1;
/// The thread is parked for good.
pub const PARKED: u32 = 2;

/// One thread's park state, shared with the thread that parks it.
#[derive(Debug, Default)]
pub struct ParkState {
    state: AtomicU32,
    requested: AtomicBool,
}

impl ParkState {
    /// [`RUNNING`], [`IN_BROKER`] or [`PARKED`].
    pub fn state(&self) -> u32 {
        self.state.load(Ordering::Acquire)
    }

    /// The thread enters (`true`) or leaves a broker call. A parked thread
    /// stays parked.
    pub fn set_in_broker(&self, on: bool) {
        let (from, to) = if on { (RUNNING, IN_BROKER) } else { (IN_BROKER, RUNNING) };
        let _ = self.state.compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire);
    }

    /// Ask the thread to park (before signalling it).
    pub fn request(&self) {
        self.requested.store(true, Ordering::Release);
    }

    pub fn requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }
}

thread_local! {
    /// This thread's park state (NULL: not a guest thread).
    static PARK: Cell<*const ParkState> = const { Cell::new(core::ptr::null()) };
    /// This thread runs host Rust code (the default for every host thread).
    static IN_HOST: Cell<bool> = const { Cell::new(true) };
}

/// Mark the thread as running guest code (false) or host Rust code (true);
/// returns the previous mode.
pub(crate) fn set_in_host(on: bool) -> bool {
    IN_HOST.with(|h| h.replace(on))
}

/// Is the current thread running host Rust code (the fault handler's
/// test, M7)?
pub(crate) fn in_host() -> bool {
    IN_HOST.with(Cell::get)
}

/// Was the current thread asked to park (a fault then parks instead of
/// dispatching, D76)?
pub(crate) fn park_requested() -> bool {
    let p = PARK.with(Cell::get);
    // SAFETY: as in `park_now`: `p` stays valid while it is registered.
    !p.is_null() && unsafe { &*p }.requested()
}

/// The current thread's registration. Dropping it unregisters the thread.
#[derive(Debug)]
pub struct ParkGuard {
    _state: Arc<ParkState>,
    _not_send: PhantomData<*const ()>,
}

/// Register the current thread's park state.
pub fn register(state: Arc<ParkState>) -> ParkGuard {
    PARK.with(|p| p.set(Arc::as_ptr(&state)));
    ParkGuard { _state: state, _not_send: PhantomData }
}

impl Drop for ParkGuard {
    fn drop(&mut self) {
        PARK.with(|p| p.set(core::ptr::null()));
    }
}

/// The reserved real-time signal (glibc's `SIGRTMIN`).
pub fn park_signal() -> i32 {
    libc::SIGRTMIN()
}

/// Park the current thread for good.
pub fn park_now() -> ! {
    let p = PARK.with(Cell::get);
    if !p.is_null() {
        // SAFETY: `p` was registered by `register` from an `Arc` the guard
        // keeps alive, and the guard is never dropped: this never returns.
        unsafe { &*p }.state.store(PARKED, Ordering::Release);
    }
    loop {
        rustix::event::pause();
    }
}

/// Park now if another thread asked this one to (from host code that holds
/// no lock).
pub fn park_if_requested() {
    let p = PARK.with(Cell::get);
    // SAFETY: as in `park_now`: `p` stays valid while it is registered.
    if !p.is_null() && unsafe { &*p }.requested() {
        park_now();
    }
}

extern "C" fn on_park(_sig: i32, _info: *mut core::ffi::c_void, _ctx: *mut core::ffi::c_void) {
    // A direct Vulkan call (D827) runs the host's driver without the gate:
    // the thread parks as the call returns, through the gate.
    if !IN_HOST.with(Cell::get) && !crate::vulkan::defer_park() {
        park_now();
    }
}

/// Install the park signal's handler for the process. Each guest thread
/// needs an alternate signal stack (`crate::signals::install_fault_handlers`).
pub fn install_handler() -> io::Result<()> {
    let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_park;
    // SAFETY: all-zero bytes are a valid `struct sigaction`: no handler, an
    // empty mask, no flags, no restorer.
    let mut act: libc::sigaction = unsafe { std::mem::zeroed() };
    // Behind the WoW64 prologue, which gives the handler the host's FS base
    // when 32-bit code was interrupted (D1107).
    act.sa_sigaction = crate::wow64::hook(park_signal(), handler) as libc::sighandler_t;
    act.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESTART;
    // SAFETY: `act` is a valid `struct sigaction` whose handler is the
    // prologue, which calls an async-signal-safe `extern "C"` function with
    // the SA_SIGINFO signature.
    let r = unsafe { libc::sigaction(park_signal(), &act, core::ptr::null_mut()) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Send the park signal to host thread `tid` of this process.
pub fn signal_thread(tid: u32) -> io::Result<()> {
    let pid = rustix::process::getpid().as_raw_nonzero().get();
    // SAFETY: tgkill only sends a signal to a thread of this process.
    let r = unsafe { libc::syscall(libc::SYS_tgkill, pid, tid as libc::pid_t, park_signal()) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_for(s: &ParkState, want: u32) -> bool {
        let t = Instant::now();
        while s.state() != want {
            if t.elapsed() > Duration::from_secs(2) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }

    #[test]
    fn host_code_parks_when_it_leaves() {
        install_handler().unwrap();
        let s = Arc::new(ParkState::default());
        let s2 = s.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        // Detached: a parked thread never ends.
        std::thread::spawn(move || {
            let _alt = crate::signals::install_fault_handlers().unwrap();
            let _g = register(s2.clone());
            tx.send(crate::thread::gettid()).unwrap();
            // Host code: the signal only flags it.
            while !s2.requested() {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(20));
            assert_eq!(s2.state(), RUNNING);
            park_if_requested();
            unreachable!();
        });
        let tid = rx.recv().unwrap();
        s.request();
        signal_thread(tid).unwrap();
        assert!(wait_for(&s, PARKED));
    }

    #[test]
    fn code_outside_host_rust_parks_in_the_handler() {
        install_handler().unwrap();
        let s = Arc::new(ParkState::default());
        let s2 = s.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _alt = crate::signals::install_fault_handlers().unwrap();
            let _g = register(s2);
            set_in_host(false);
            tx.send(crate::thread::gettid()).unwrap();
            // Stands in for guest code: a loop the signal interrupts.
            loop {
                std::hint::spin_loop();
            }
        });
        let tid = rx.recv().unwrap();
        s.request();
        signal_thread(tid).unwrap();
        assert!(wait_for(&s, PARKED));
        // The broker state never overrides a park.
        s.set_in_broker(false);
        assert_eq!(s.state(), PARKED);
    }
}
