//! The guest side of the fast path for process-local events and semaphores
//! (D421): [`nt_types::fastsync`]'s algorithms over the arena the runtime
//! maps at [`fs::BASE`]. Every access is an atomic of [`crate::ptr`]; the
//! callers (kernelbase's `SetEvent`, `ResetEvent`, `ReleaseSemaphore` and
//! non-alertable waits) fall back to the `Nt*` call whenever these return
//! `None`, and the `Nt*` exports themselves stay plain gate calls.

use nt_types::NtStatus;
use nt_types::fastsync::{self as fs, Waited};

use crate::ptr;

/// The arena at its fixed guest address.
struct Guest;

impl fs::Memory for Guest {
    #[inline]
    fn entry(&self, i: usize) -> u64 {
        ptr::load_u64(fs::entry_addr(i))
    }

    #[inline]
    fn word(&self, s: u32) -> u64 {
        ptr::load_u64(fs::word_addr(s))
    }

    #[inline]
    fn max(&self, s: u32) -> u32 {
        ptr::load_u32(fs::max_addr(s))
    }

    #[inline]
    fn cas(&self, s: u32, old: u64, new: u64) -> Result<(), u64> {
        ptr::cas_u64_seen(fs::word_addr(s), old, new)
    }
}

impl fs::AlertMemory for Guest {
    #[inline]
    fn alert_word(&self, i: usize) -> u64 {
        ptr::load_u64(fs::alert_addr(i))
    }

    #[inline]
    fn alert_cas(&self, i: usize, old: u64, new: u64) -> Result<(), u64> {
        ptr::cas_u64_seen(fs::alert_addr(i), old, new)
    }
}

/// `NtAlertThreadByThreadId(tid)` for a thread that is not asleep: the
/// alert pends on its word without the gateway (D423). False: make the call.
#[inline]
pub fn alert_thread(tid: u32) -> bool {
    fs::alert(&Guest, tid)
}

/// The calling thread `tid` takes an alert already pending on its word
/// (D423), as `NtWaitForAlertByThreadId` would at once. False: make the
/// call.
#[inline]
pub fn take_alert(tid: u32) -> bool {
    fs::take_alert(&Guest, tid)
}

/// `SetEvent`'s fast path: `Some` if the event was set without the
/// gateway.
#[inline]
pub fn set_event(h: u64) -> Option<u32> {
    fs::set_event(&Guest, h)
}

/// `ResetEvent`'s fast path.
#[inline]
pub fn reset_event(h: u64) -> Option<u32> {
    fs::reset_event(&Guest, h)
}

/// `ReleaseSemaphore`'s fast path with no previous-count pointer: the
/// previous count or `STATUS_SEMAPHORE_LIMIT_EXCEEDED`.
#[inline]
pub fn release_semaphore(h: u64, count: i32) -> Option<Result<u32, NtStatus>> {
    fs::release_semaphore(&Guest, h, count)
}

/// A non-alertable wait-any's fast path (`WaitForSingleObject` is one
/// handle): the `WAIT_*` value, `WAIT_OBJECT_0 + i` or `WAIT_TIMEOUT`.
#[inline]
pub fn wait_any(handles: &[u64], zero_timeout: bool) -> Option<u32> {
    match fs::wait_any(&Guest, handles, zero_timeout)? {
        Waited::Object(i) => Some(i),
        Waited::Timeout => Some(NtStatus::TIMEOUT.to_raw()),
    }
}

/// How long a wait that would block watches its words before the gateway
/// (D422), in performance-counter units (100 ns): 2 µs, the engine's own
/// spin before it sleeps (D110). Windows does not spin on dispatcher
/// objects; this is a bounded timing difference only.
const SPIN_TICKS: u64 = 20;
/// A bound on the scans of one spin, whatever the counter does.
const SPIN_ROUNDS: u32 = 1 << 14;

/// [`wait_any`] for a wait with a timeout that is not zero: the same fast
/// path, then, on a multiprocessor, a spin of about [`SPIN_TICKS`] that
/// watches the words with plain reads, so a signaller on another processor
/// still sets them with its CAS and nothing has to be woken (D422). `None`
/// for the gateway.
pub fn wait_any_or_spin(handles: &[u64]) -> Option<u32> {
    if let Some(r) = wait_any(handles, false) {
        return Some(r);
    }
    let scale = spin_clock()?;
    let start = ptr::rdtsc_ordered();
    let elapsed = || (((ptr::rdtsc_ordered().wrapping_sub(start)) as u128 * scale as u128) >> 64) as u64;
    let relax = || {
        core::hint::spin_loop();
        elapsed() < SPIN_TICKS
    };
    match fs::wait_any_spinning(&Guest, handles, SPIN_ROUNDS, relax)? {
        Waited::Object(i) => Some(i),
        Waited::Timeout => None,
    }
}

/// The TSC-to-counter scale of `KUSER_SHARED_DATA`'s mapping (D109), when
/// there is one and more than one processor to spin on; `None` otherwise.
fn spin_clock() -> Option<u64> {
    use nt_types::layout::{KUSER_SHARED_DATA, kuser_shared_data as kusd, peb, teb};
    let peb = ptr::read_u64(ptr::teb() + teb::PEB as u64);
    if ptr::read_u32(peb + peb::NUMBER_OF_PROCESSORS as u64) < 2 {
        return None;
    }
    let at = KUSER_SHARED_DATA + kusd::MINWINE_QPC as u64;
    if ptr::read_u32_volatile(at + kusd::MINWINE_QPC_SEQUENCE as u64) == 0 {
        return None;
    }
    Some(ptr::read_u64_atomic(at + kusd::MINWINE_QPC_SCALE as u64)).filter(|&s| s != 0)
}
