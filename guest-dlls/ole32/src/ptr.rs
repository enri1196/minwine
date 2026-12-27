//! ole32's own `unsafe` code (check-guest-unsafe): the lock of an object
//! several threads may use. The rest is guest-common's.

pub use guest_common::ptr::*;

use core::cell::UnsafeCell;
use core::fmt;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::handle::{HGlobal, HKey};
use crate::imports as k;

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for HGlobal {}
// SAFETY: as above.
unsafe impl Pod for HKey {}

/// A `T` one thread at a time uses. Unlike a spin lock it may be held over
/// file accesses and over calls into the program (a program's `ILockBytes`
/// under a storage); a call that comes back to the same object on the same
/// thread gets `None` instead of waiting for itself.
pub struct Monitor<T> {
    /// An `SRWLOCK`.
    lock: AtomicU64,
    /// The thread that holds it, or 0.
    owner: AtomicU32,
    value: UnsafeCell<T>,
}

// SAFETY: the value is reached only in `with`, whose caller holds the lock
// exclusively and is not in `with` already, so there is one `&mut T` at a
// time; giving it to another thread needs `T: Send`.
unsafe impl<T: Send> Sync for Monitor<T> {}

struct Held<'a>(&'a AtomicU64, &'a AtomicU32);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.1.store(0, Ordering::Relaxed);
        k::RtlReleaseSRWLockExclusive(self.0.as_ptr() as u64);
    }
}

impl<T> Monitor<T> {
    pub const fn new(value: T) -> Monitor<T> {
        Monitor { lock: AtomicU64::new(0), owner: AtomicU32::new(0), value: UnsafeCell::new(value) }
    }

    /// Run `f` on the value; `None` when this thread already does.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let me = k::GetCurrentThreadId();
        // Only this thread stores its own id, so the read is exact.
        if self.owner.load(Ordering::Relaxed) == me {
            return None;
        }
        k::RtlAcquireSRWLockExclusive(self.lock.as_ptr() as u64);
        self.owner.store(me, Ordering::Relaxed);
        let _held = Held(&self.lock, &self.owner);
        // SAFETY: the lock is held exclusively, and by no outer `with` of
        // this thread (checked above): the only reference to the value.
        Some(f(unsafe { &mut *self.value.get() }))
    }
}

impl<T> fmt::Debug for Monitor<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Monitor")
    }
}
