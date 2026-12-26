//! The winmm worker thread (D513 item 2): one per process, in the MTA,
//! making every COM call. A program thread lends it one piece of work at a
//! time and waits; a call made on the worker itself (from a callback it
//! runs) runs inline. One auto-reset event wakes it: every piece of work,
//! and every client's buffer event, after which it services every stream
//! ([`crate::wave::service`]).

use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::Ptr;

use guest_common::atomic::Atomic;

use crate::imports::{self as k, RwLock};
use crate::ptr::{Errand, GuestPtr, Lent};
use crate::{Handle, base, com, f, wave};

/// The wake event (NULL until the worker starts).
static WAKE: Atomic<Handle> = Atomic::zero();
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// 1 once the worker's COM is up, 2 when it failed.
static READY: AtomicU32 = AtomicU32::new(0);
/// Held while the worker is started.
static STARTING: RwLock<()> = RwLock::new(());

/// The turn of the one caller whose work is with the worker: held until the
/// work is done.
static TURN: RwLock<()> = RwLock::new(());
/// That caller's work, until the worker takes it.
static WORK: RwLock<Option<Lent>> = RwLock::new(None);
/// Pieces of work done.
static DONE: AtomicU32 = AtomicU32::new(0);

const CREATE_SUSPENDED: u32 = 0x4;
const THREAD_PRIORITY_HIGHEST: i32 = 2;
const INFINITE: u32 = u32::MAX;
/// While streams are open the worker also wakes this often (ms), so that
/// a lost device is noticed with no event; headers still complete only
/// from the played position (D500 item 4).
const STREAM_POLL_MS: u32 = 50;

/// Is the caller the worker?
fn on_worker() -> bool {
    let t = THREAD_ID.load(Ordering::Acquire);
    t != 0 && t == k::GetCurrentThreadId()
}

/// The event clients signal (NULL before the worker started).
pub fn wake_event() -> Handle {
    WAKE.load()
}

/// Wake the worker to service the streams.
pub fn poke() {
    let ev = WAKE.load();
    if !ev.is_null() {
        k::SetEvent(ev);
    }
}

/// Start the worker once and wait until its COM is up; false when it
/// cannot run (then waveOut has no device).
fn ensure() -> bool {
    match READY.load(Ordering::Acquire) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    {
        let _starting = STARTING.write();
        if THREAD_ID.load(Ordering::Acquire) == 0 && READY.load(Ordering::Acquire) == 0 {
            start();
        }
    }
    loop {
        let r = READY.load(Ordering::Acquire);
        if r != 0 {
            return r == 1;
        }
        base::wait_on(&READY, 0);
    }
}

fn start() {
    let ev = Handle::from_wide(k::CreateEventW(0, 0, 0, 0));
    if ev.is_null() {
        return fail();
    }
    WAKE.store(ev);
    let mut tid = 0u32;
    let h = Handle::from_wide(k::CreateThread(0, 0, f!(thread), 0, CREATE_SUSPENDED, GuestPtr::of(&mut tid)));
    if h.is_null() {
        return fail();
    }
    base::pin(f!(thread));
    k::SetThreadPriority(h, THREAD_PRIORITY_HIGHEST);
    THREAD_ID.store(tid, Ordering::Release);
    k::ResumeThread(h);
    k::CloseHandle(h);
}

fn fail() {
    base::once(8, &[b"winmm: the waveOut worker thread could not start; waveOut has no device (D513)"]);
    READY.store(2, Ordering::Release);
    base::wake_all(&READY);
}

/// Do `work` on the worker and give its result; `None` when the worker
/// cannot run.
pub fn run<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    if on_worker() {
        return Some(work());
    }
    if !ensure() {
        return None;
    }
    let mut errand = Errand::new(work);
    let _turn = TURN.write();
    let before = DONE.load(Ordering::Acquire);
    *WORK.write() = Some(errand.lend());
    poke();
    while DONE.load(Ordering::Acquire) == before {
        base::wait_on(&DONE, before);
    }
    errand.result()
}

/// The worker (D513 item 2).
extern "system" fn thread(_param: Ptr) -> u32 {
    let ok = com::init();
    if ok.is_err() {
        base::once(16, &[b"winmm: COM or mmdevapi is not available to waveOut; waveOut has no device (D513)"]);
    }
    READY.store(1, Ordering::Release);
    base::wake_all(&READY);
    let ev = WAKE.load();
    loop {
        let ms = if wave::any_stream() { STREAM_POLL_MS } else { INFINITE };
        k::WaitForSingleObject(ev, ms);
        let work = WORK.write().take();
        if let Some(work) = work {
            work.run();
            DONE.fetch_add(1, Ordering::AcqRel);
            base::wake_all(&DONE);
        }
        wave::service();
    }
}
