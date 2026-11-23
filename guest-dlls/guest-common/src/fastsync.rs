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
