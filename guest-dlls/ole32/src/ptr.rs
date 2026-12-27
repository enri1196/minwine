//! ole32's own `unsafe` code (check-guest-unsafe): the lock of an object
//! several threads may use. The rest is guest-common's.

pub use guest_common::ptr::*;

use core::cell::UnsafeCell;
use core::fmt;
use core::sync::atomic::AtomicU64;

use guest_common::sync::SpinLock;

use crate::base::Call;
use crate::handle::{HGlobal, HKey};
use crate::imports as k;

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for HGlobal {}
// SAFETY: as above.
unsafe impl Pod for HKey {}

/// A `T` one thread at a time uses. Unlike a spin lock it may be held over
/// file accesses and over calls into the program (a program's `ILockBytes`
/// under a storage); a call that comes back to the same object on the same
/// thread gets `None` instead of waiting for itself. When the program ended the
/// call that held it with a crash, and caught that, the thread's next call takes
/// over: Windows goes on too (native runs 52162518846 and 52174655094).
pub struct Monitor<T> {
    /// An `SRWLOCK`.
    lock: AtomicU64,
    /// The call that holds it.
    holder: SpinLock<Option<Call>>,
    value: UnsafeCell<T>,
}

// SAFETY: the value is reached only in `with`, whose caller holds the lock
// exclusively and is not in `with` already, so there is one `&mut T` at a
// time; giving it to another thread needs `T: Send`.
unsafe impl<T: Send> Sync for Monitor<T> {}

struct Held<'a>(&'a AtomicU64, &'a SpinLock<Option<Call>>);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.1.with(|holder| *holder = None);
        k::RtlReleaseSRWLockExclusive(self.0.as_ptr() as u64);
    }
}

impl<T> Monitor<T> {
    pub const fn new(value: T) -> Monitor<T> {
        Monitor { lock: AtomicU64::new(0), holder: SpinLock::new(None), value: UnsafeCell::new(value) }
    }

    /// Run `f` on the value; `None` when this thread already does.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut mark = 0;
        let own = Call::new(GuestPtr::of(&mut mark));
        // Only this thread stores a call of its own, so what it sees of one is
        // exact.
        match self.holder.with(|holder| *holder) {
            Some(outer) if outer.encloses(&own) => return None,
            // It has ended, and the lock is still this thread's.
            Some(outer) if outer.is_of_same_thread(&own) => {}
            _ => k::RtlAcquireSRWLockExclusive(self.lock.as_ptr() as u64),
        }
        self.holder.with(|holder| *holder = Some(own));
        let _held = Held(&self.lock, &self.holder);
        // SAFETY: this thread has the lock exclusively, and no `with` of its own
        // that still runs (checked above): the only reference to the value.
        Some(f(unsafe { &mut *self.value.get() }))
    }
}

impl<T> fmt::Debug for Monitor<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Monitor")
    }
}
