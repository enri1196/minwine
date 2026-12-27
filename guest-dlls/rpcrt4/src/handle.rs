//! `RPC_BINDING_HANDLE` as a type of its own (D1353), and the owned event that
//! a thread waits on.

pub(crate) use guest_common::handle::Handle;

guest_common::handle_types! {
    /// An `RPC_BINDING_HANDLE`: the address of a
    /// [`Binding`](crate::binding::Binding), which says whether it is a
    /// client's binding or the server's handle for one call.
    BindingHandle;
}

#[cfg(not(target_arch = "x86"))]
pub(crate) use event::*;

/// The server runtime's, which the i686 build does not have (D1148).
#[cfg(not(target_arch = "x86"))]
mod event {
    use super::Handle;
    use crate::imports as k;
    use crate::ptr::GuestPtr;

    /// An event that one thread waits on, closed when dropped.
    pub(crate) struct Event(Handle);

    impl Event {
        /// A new one, not set; `None` if there is no memory for it.
        pub(crate) fn new() -> Option<Event> {
            let event = k::CreateEventW(GuestPtr::null(), 0, 0, GuestPtr::null());
            // `then`, not `then_some`: that would close NULL.
            (!event.is_null()).then(|| Event(event))
        }

        /// Its handle, for the thread that [`signal`]s it, which must do so
        /// before this drops.
        pub(crate) fn handle(&self) -> Handle {
            self.0
        }

        pub(crate) fn wait(&self) {
            /// `INFINITE`.
            const FOREVER: u32 = u32::MAX;
            k::WaitForSingleObject(self.0, FOREVER);
        }
    }

    impl Drop for Event {
        fn drop(&mut self) {
            k::CloseHandle(self.0);
        }
    }

    /// End the wait for `event`, which the waiting thread owns.
    pub(crate) fn signal(event: Handle) {
        k::SetEvent(event);
    }
}
