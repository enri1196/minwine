//! The guest side of the fast path for process-local events and semaphores
//! (D421): [`nt_types::fastsync`]'s algorithms over the arena the runtime
//! maps at [`fs::BASE`], reached through `GuestPtr` projections of
//! [`fs::Arena`] (D720). Every access is an atomic of [`crate::ptr`]; the
//! callers (kernelbase's `SetEvent`, `ResetEvent`, `ReleaseSemaphore` and
//! non-alertable waits) fall back to the `Nt*` call whenever these return
//! `None`, and the `Nt*` exports themselves stay plain gate calls.

use nt_types::NtStatus;
use nt_types::fastsync::{self as fs, Alert, Arena, Slot, Waited};

use crate::field;
use crate::ptr::{self, GuestPtr};

/// The arena at its fixed guest address.
const ARENA: GuestPtr<Arena> = GuestPtr::new(fs::BASE);

/// Handle index `i`'s entry.
#[inline]
const fn entry(i: usize) -> GuestPtr<u64> {
    field!(ARENA, Arena.entries).cast::<u64>().add(i)
}

/// Slot `s`.
#[inline]
const fn slot(s: u32) -> GuestPtr<Slot> {
    field!(ARENA, Arena.slots).cast::<Slot>().add(s as usize)
}

/// Alert word `i`, as the one `u64` it is changed as.
#[inline]
const fn alert_word(i: usize) -> GuestPtr<u64> {
    field!(field!(ARENA, Arena.alerts).cast::<Alert>().add(i), Alert.word).cast::<u64>()
}

// The projections land on `docs/abi.md`'s addresses (the last of each
// table).
const _: () = {
    assert!(entry(fs::MAX_HANDLES - 1).addr() == 0x7FF1_FFF8);
    assert!(field!(slot(fs::MAX_SLOTS as u32 - 1), Slot.word).addr() == 0x7FF5_FFC0);
    assert!(field!(slot(fs::MAX_SLOTS as u32 - 1), Slot.max).addr() == 0x7FF5_FFC8);
    assert!(alert_word(fs::MAX_ALERTS - 1).addr() == 0x7FF9_FFC0);
};

/// The arena at its fixed guest address, as the algorithms see it.
struct Guest;

impl fs::Memory for Guest {
    #[inline]
    fn entry(&self, i: usize) -> u64 {
        ptr::load_u64(entry(i).addr())
    }

    #[inline]
    fn word(&self, s: u32) -> u64 {
        ptr::load_u64(field!(slot(s), Slot.word).addr())
    }

    #[inline]
    fn max(&self, s: u32) -> u32 {
        ptr::load_u32(field!(slot(s), Slot.max).addr())
    }

    #[inline]
    fn cas(&self, s: u32, old: u64, new: u64) -> Result<(), u64> {
        ptr::cas_u64_seen(field!(slot(s), Slot.word).addr(), old, new)
    }
}

impl fs::AlertMemory for Guest {
    #[inline]
    fn alert_word(&self, i: usize) -> u64 {
        ptr::load_u64(alert_word(i).addr())
    }

    #[inline]
    fn alert_cas(&self, i: usize, old: u64, new: u64) -> Result<(), u64> {
        ptr::cas_u64_seen(alert_word(i).addr(), old, new)
    }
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
    use nt_types::abi::{MinwineQpc, Peb};
    if crate::field!(ptr::peb(), Peb.number_of_processors).read() < 2 {
        return None;
    }
    let q = ptr::minwine_qpc();
    if ptr::read_u32_volatile(crate::field!(q, MinwineQpc.sequence).addr()) == 0 {
        return None;
    }
    Some(ptr::read_u64_atomic(crate::field!(q, MinwineQpc.scale).addr())).filter(|&s| s != 0)
}
