//! The contexts of `ADL2_Main_Control_Create`, up to sixteen at once. Each step is
//! one with the lock: of two calls that destroy a context, one does (D1506).

use guest_common::handle_types;
use guest_common::ptr::{FnPtr, GuestFn, GuestPtr};
use guest_common::sync::SpinLock;

/// `ADL_MAIN_MALLOC_CALLBACK`.
pub type Malloc = extern "system" fn(i32) -> GuestPtr<u8>;

handle_types! {
    /// An `ADL_CONTEXT_HANDLE`: the address of the context's marker.
    AdlContext;
}

const CONTEXTS: usize = 16;

/// What the handles point at.
static MARKERS: [u64; CONTEXTS] = [0; CONTEXTS];
/// The callback of each context that lives; NULL for a free place. The callback
/// is not called under the lock.
static CALLBACKS: SpinLock<[FnPtr<Malloc>; CONTEXTS]> = SpinLock::new([const { FnPtr::null() }; CONTEXTS]);

impl AdlContext {
    /// A new context; `None` when all are taken.
    pub fn create(malloc: GuestFn<Malloc>) -> Option<AdlContext> {
        let mut callbacks = CALLBACKS.lock();
        let i = callbacks.iter().position(|c| c.is_null())?;
        callbacks[i] = FnPtr::new(malloc.addr());
        Some(AdlContext::from_wide(core::ptr::from_ref(&MARKERS[i]) as u64))
    }

    fn place(self) -> Option<usize> {
        MARKERS.iter().position(|m| core::ptr::from_ref(m) as u64 == self.wide())
    }

    /// The callback; `None` for a handle that is no live context's.
    pub fn malloc(self) -> Option<GuestFn<Malloc>> {
        let i = self.place()?;
        let callbacks = CALLBACKS.lock();
        callbacks[i].get()
    }

    /// End it; false when it is none.
    pub fn destroy(self) -> bool {
        let Some(i) = self.place() else { return false };
        let mut callbacks = CALLBACKS.lock();
        !core::mem::replace(&mut callbacks[i], FnPtr::null()).is_null()
    }
}
