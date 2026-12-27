//! `HINTERNET`, the program's context value and the events winhttp.dll waits
//! on, each as a type of its own (D1351).

pub(crate) use guest_common::handle::Handle;

use crate::imports as k;
use crate::ptr::{GuestFn, GuestPtr};

guest_common::handle_types! {
    /// An `HINTERNET`: the address of an [`Inet`](crate::object::Inet), which
    /// says whether it is a session, a connection or a request.
    HInternet;
    /// `dwContext`: the program's own value for a handle, which its status
    /// callback gets back. minwine only asks whether it is 0.
    Context;
    /// A `WINHTTP_STATUS_CALLBACK`: the program's function, or NULL.
    StatusCallback;
}

impl StatusCallback {
    /// `WINHTTP_INVALID_STATUS_CALLBACK`.
    pub const INVALID: StatusCallback = StatusCallback::new(nt_types::Ptr::MAX);

    /// Call the program's function. No lock may be held.
    pub(crate) fn call(self, h: HInternet, context: Context, status: u32, info: GuestPtr<u8>, len: u32) {
        type Function = extern "system" fn(HInternet, Context, u32, GuestPtr<u8>, u32);
        GuestFn::<Function>::new(self.wide()).call((h, context, status, info, len));
    }
}

/// `EVENT_ALL_ACCESS`, and `SynchronizationEvent`: one that resets itself
/// when a wait ends.
const EVENT_ALL_ACCESS: u32 = 0x1F_0003;
const SYNCHRONIZATION_EVENT: u32 = 1;

/// An event that resets itself, closed when dropped.
pub(crate) struct Event(Handle);

impl Event {
    /// A new one, not set; `None` if there is no memory for it.
    pub(crate) fn new() -> Option<Event> {
        let mut h = Handle::NULL;
        let status =
            k::NtCreateEvent(GuestPtr::of(&mut h), EVENT_ALL_ACCESS, GuestPtr::null(), SYNCHRONIZATION_EVENT, 0);
        // `then`, not `then_some`: that would close NULL.
        (status == 0).then(|| Event(h))
    }

    /// Its handle, for another thread or the host, valid while this lives.
    pub(crate) fn handle(&self) -> Handle {
        self.0
    }

    pub(crate) fn wait(&self) {
        wait(self.0, 0);
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        k::NtClose(self.0);
    }
}

/// Wait for `event`, for at most `ms` milliseconds unless that is 0.
pub(crate) fn wait(event: Handle, ms: u32) {
    // Relative, in 100 ns units.
    let mut timeout = -(i64::from(ms) * 10_000);
    let timeout = if ms == 0 { GuestPtr::null() } else { GuestPtr::of(&mut timeout) };
    k::NtWaitForSingleObject(event, 0, timeout);
}
