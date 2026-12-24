//! winmm's guest-pointer boundary: guest_common's helpers, a function's
//! address, and the owners of the DLL's own state (D505 item 2): the
//! tables each kept for the process under an SRW lock, the worker's lent
//! argument blocks and PlaySound's job handed to its thread.

use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use alloc::boxed::Box;

pub use guest_common::ptr::*;

use crate::imports::{self as k, ProcessHeap};
use crate::sound::Job;

/// A `T` of the DLL's own on the process heap for the rest of the process,
/// once [`init`](Self::init) boxed it, reached only under its SRW lock:
/// the wave and PlaySound state, the period counts and the timer table. A
/// reference to it lives only as long as [`with`](Self::with)'s closure.
pub struct Locked<T> {
    lock: AtomicU64,
    value: AtomicPtr<T>,
}

impl<T: Send> Default for Locked<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send> Locked<T> {
    pub const fn new() -> Locked<T> {
        Locked { lock: AtomicU64::new(0), value: AtomicPtr::new(core::ptr::null_mut()) }
    }

    /// Box `v` on the process heap and keep it (at attach, once); false
    /// without memory.
    pub fn init(&self, v: T) -> bool {
        match guest_common::try_box!(v, ProcessHeap::new()) {
            Ok(b) => {
                self.value.store(core::ptr::from_mut(Box::leak(b)), Ordering::Release);
                true
            }
            Err(_) => false,
        }
    }

    /// Run `f` on the `T` under the SRW lock.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let lock = core::ptr::from_ref(&self.lock) as u64;
        k::RtlAcquireSRWLockExclusive(lock);
        let p = self.value.load(Ordering::Acquire);
        assert!(!p.is_null(), "winmm: a table used before the attach made it");
        // SAFETY: `p` is the leaked box `init` stored, never freed, and the
        // SRW lock held from here to the release makes this the only
        // reference to it; it does not outlive `f`.
        let r = f(unsafe { &mut *p });
        k::RtlReleaseSRWLockExclusive(lock);
        r
    }
}

/// Run `f` on the `T` at `addr`, an argument block a caller of
/// `worker::run` lent the worker: a local of that caller, which waits in
/// `run` until the command returns (or runs it inline, on the worker), and
/// touches the block only after. For the worker's commands only.
pub fn lent<T, R>(addr: u64, f: impl FnOnce(&mut T) -> R) -> R {
    // SAFETY: `addr` is the address of a live, initialised `T` the caller
    // of `worker::run` owns and does not use while the command runs, so
    // this is the only reference to it; it does not outlive `f`.
    f(unsafe { &mut *(addr as *mut T) })
}

/// PlaySound's job back in the box `play_sound` handed its thread with
/// `Box::into_raw_with_allocator`: only `async_thread`, which owns it, or
/// `play_sound` when the thread could not start.
pub(crate) fn job_from_raw(addr: u64) -> Box<Job, ProcessHeap> {
    // SAFETY: `addr` comes from `Box::into_raw_with_allocator` of a
    // `Box<Job, ProcessHeap>` in `play_sound`, and exactly one of the two
    // callers above takes it back, once.
    unsafe { Box::from_raw_in(addr as *mut Job, ProcessHeap::new()) }
}

/// `ISimpleAudioVolume::SetMasterVolume(this, level, ctx)`, whose `float`
/// goes in XMM1, which the integer call helpers do not set.
pub type SetMasterVolume = extern "system" fn(nt_types::Ptr, f32, nt_types::Ptr) -> u32;
