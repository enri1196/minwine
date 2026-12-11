//! dsound's guest-pointer boundary: guest_common's helpers, and the owner
//! of the DLL's own state ([`Locked`]): one table for the process under an
//! SRW lock, which the program's threads and every device's mixing thread
//! reach only through [`Locked::with`].

use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use alloc::boxed::Box;

pub use guest_common::ptr::*;

use crate::imports::{self as k, ProcessHeap};

/// A `T` of the DLL's own on the process heap for the rest of the process,
/// once [`init`](Self::init) boxed it, reached only under its SRW lock (as
/// winmm's, D505 item 2). A reference to it lives only as long as
/// [`with`](Self::with)'s closure. No program pointer reaches it: the COM
/// objects the program holds are separate blocks (`state::Object`) that
/// name a slot of it.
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
        assert!(!p.is_null(), "dsound: the state used before the attach made it");
        // SAFETY: `p` is the leaked box `init` stored, never freed, and the
        // SRW lock held from here to the release makes this the only
        // reference to it; it does not outlive `f`.
        let r = f(unsafe { &mut *p });
        k::RtlReleaseSRWLockExclusive(lock);
        r
    }
}
