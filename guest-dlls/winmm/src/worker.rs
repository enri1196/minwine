//! The winmm worker thread (D513 item 2): one per process, in the MTA,
//! making every COM call. A program thread hands it one command at a time
//! and waits; a call made on the worker itself (from a callback it runs)
//! runs inline. One auto-reset event wakes it: every command, and every
//! client's buffer event, after which it services every stream
//! ([`crate::wave::service`]).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;

use crate::imports as k;
use crate::ptr::{self, call1};
use crate::{base, com, f, wave};

/// The wake event (0 until the worker starts).
static WAKE: AtomicU64 = AtomicU64::new(0);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// 1 once the worker's COM is up, 2 when it failed.
static READY: AtomicU32 = AtomicU32::new(0);
static START_LOCK: AtomicU64 = AtomicU64::new(0);

/// The command mailbox: one caller at a time (`CMD_LOCK`), a function of
/// the DLL and its argument, the sequence number asked and done.
static CMD_LOCK: AtomicU64 = AtomicU64::new(0);
static CMD_FN: AtomicU64 = AtomicU64::new(0);
static CMD_ARG: AtomicU64 = AtomicU64::new(0);
static CMD_RESULT: AtomicU64 = AtomicU64::new(0);
static CMD_SEQ: AtomicU32 = AtomicU32::new(0);
static CMD_DONE: AtomicU32 = AtomicU32::new(0);

const CREATE_SUSPENDED: u32 = 0x4;
const THREAD_PRIORITY_HIGHEST: i32 = 2;
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
const INFINITE: u32 = u32::MAX;
/// While streams are open the worker also wakes this often (ms), so that
/// a lost device is noticed with no event; headers still complete only
/// from the played position (D500 item 4).
const STREAM_POLL_MS: u32 = 50;

/// Is the caller the worker?
pub fn on_worker() -> bool {
    let t = THREAD_ID.load(Ordering::Acquire);
    t != 0 && t == k::GetCurrentThreadId()
}

/// The event clients signal (0 before the worker started).
pub fn wake_event() -> u64 {
    WAKE.load(Ordering::Acquire)
}

/// Wake the worker to service the streams.
pub fn poke() {
    let ev = WAKE.load(Ordering::Acquire);
    if ev != 0 {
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
    k::RtlAcquireSRWLockExclusive(base::addr(&START_LOCK));
    if THREAD_ID.load(Ordering::Acquire) == 0 && READY.load(Ordering::Acquire) == 0 {
        start();
    }
    k::RtlReleaseSRWLockExclusive(base::addr(&START_LOCK));
    loop {
        let r = READY.load(Ordering::Acquire);
        if r != 0 {
            return r == 1;
        }
        let mut v = 0u32;
        k::RtlWaitOnAddress(base::addr(&READY), ptr::addr_of(&mut v), 4, 0);
    }
}

fn start() {
    let ev = k::CreateEventW(0, 0, 0, 0);
    if ev == 0 {
        return fail();
    }
    WAKE.store(ev, Ordering::Release);
    let mut tid = 0u32;
    let h = k::CreateThread(0, 0, f!(thread), 0, CREATE_SUSPENDED, ptr::addr_of(&mut tid));
    if h == 0 {
        return fail();
    }
    let mut module = 0u64;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, f!(thread), ptr::addr_of(&mut module));
    k::SetThreadPriority(h, THREAD_PRIORITY_HIGHEST);
    THREAD_ID.store(tid, Ordering::Release);
    k::ResumeThread(h);
    k::CloseHandle(h);
}

fn fail() {
    base::once(8, &[b"winmm: the waveOut worker thread could not start; waveOut has no device (D513)"]);
    READY.store(2, Ordering::Release);
    k::RtlWakeAddressAll(base::addr(&READY));
}

/// Run `f(arg)` (an `extern "system" fn(u64) -> u64` of the DLL) on the
/// worker and give its result; `None` when the worker cannot run.
pub fn run(f: u64, arg: u64) -> Option<u64> {
    if on_worker() {
        return Some(call1(f, arg));
    }
    if !ensure() {
        return None;
    }
    k::RtlAcquireSRWLockExclusive(base::addr(&CMD_LOCK));
    CMD_FN.store(f, Ordering::Release);
    CMD_ARG.store(arg, Ordering::Release);
    let seq = CMD_SEQ.load(Ordering::Acquire).wrapping_add(1);
    CMD_SEQ.store(seq, Ordering::Release);
    poke();
    loop {
        let mut d = CMD_DONE.load(Ordering::Acquire);
        if d == seq {
            break;
        }
        k::RtlWaitOnAddress(base::addr(&CMD_DONE), ptr::addr_of(&mut d), 4, 0);
    }
    let r = CMD_RESULT.load(Ordering::Acquire);
    k::RtlReleaseSRWLockExclusive(base::addr(&CMD_LOCK));
    Some(r)
}

/// The worker (D513 item 2).
extern "system" fn thread(_param: Ptr) -> u32 {
    let ok = com::init();
    if ok.is_err() {
        base::once(16, &[b"winmm: COM or mmdevapi is not available to waveOut; waveOut has no device (D513)"]);
    }
    READY.store(1, Ordering::Release);
    k::RtlWakeAddressAll(base::addr(&READY));
    let ev = WAKE.load(Ordering::Acquire);
    loop {
        let ms = if wave::any_stream() { STREAM_POLL_MS } else { INFINITE };
        k::WaitForSingleObject(ev, ms);
        let seq = CMD_SEQ.load(Ordering::Acquire);
        if seq != CMD_DONE.load(Ordering::Acquire) {
            let r = call1(CMD_FN.load(Ordering::Acquire), CMD_ARG.load(Ordering::Acquire));
            CMD_RESULT.store(r, Ordering::Release);
            CMD_DONE.store(seq, Ordering::Release);
            k::RtlWakeAddressAll(base::addr(&CMD_DONE));
        }
        wave::service();
    }
}
