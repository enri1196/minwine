//! How an overlapped call and an asynchronous lookup say that they have ended:
//! the status in the program's `OVERLAPPED`, then its event (D914, D1325,
//! D1441).
//!
//! The end comes from a thread of this DLL's own, or from another thread of
//! the program. What the program has freed since must not be an exception
//! there, where no program could handle it, so such a thread writes through
//! [`kernel::write`].

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::Overlapped;
use winsock::overlapped::STATUS_PENDING;

use crate::error::*;
use crate::handle::Handle;
use crate::imports as im;
use crate::kernel::{self, Owned};
use crate::ptr::{self, GuestPtr};

/// The event of the block `at`, NULL for none. Its low bit only keeps a
/// completion packet away (Learn).
pub fn event_of(at: GuestPtr<Overlapped>) -> Handle {
    Handle::from_wide(nt_types::wide_s(field!(at, Overlapped.event).read()) & !1)
}

/// The event that a call sets at its end, looked up when the call began: the
/// program may close or replace its handle meanwhile.
pub struct Event(Owned);

impl Event {
    /// The event of the block `at`, reset; `None` for no event. A handle that is
    /// no event's is `WSA_INVALID_HANDLE` (Learn has the code; that it is looked
    /// at when the call begins is inferred).
    pub fn of(at: GuestPtr<Overlapped>) -> R<Option<Event>> {
        let h = event_of(at);
        if h.is_null() {
            return Ok(None);
        }
        kernel::success(im::NtResetEvent(h, GuestPtr::null())).map_err(|_| WSA_INVALID_HANDLE)?;
        kernel::duplicate(h).map(|h| Some(Event(h))).map_err(|_| WSA_INVALID_HANDLE)
    }

    pub fn set(&self) {
        im::NtSetEvent(self.0.handle(), GuestPtr::null());
    }
}

/// The call of the block `at` is on its way.
pub fn begin(at: GuestPtr<Overlapped>) {
    ptr::store_ptr_release(field!(at, Overlapped.internal).addr(), u64::from(STATUS_PENDING));
}

/// It has ended with `status`; all else it gives is written already. Whether
/// the block was still there.
pub fn end(at: GuestPtr<Overlapped>, status: u32) -> bool {
    let internal = field!(at, Overlapped.internal);
    // The kernel looks whether the block is there; the status itself is stored
    // in one piece, for a program that watches it.
    let there = kernel::write(internal.cast(), &nt_types::narrow(u64::from(STATUS_PENDING)).to_ne_bytes());
    if there {
        ptr::store_ptr_release(internal.addr(), u64::from(status));
    }
    there
}

/// The status in the block `at`.
pub fn status(at: GuestPtr<Overlapped>) -> u32 {
    ptr::load_ptr(field!(at, Overlapped.internal).addr()) as u32
}

/// Write a pointer-sized value of the program's from a thread of this DLL's
/// own: whether its place was still there.
pub fn write_value(at: GuestPtr<Ptr>, value: Ptr) -> bool {
    kernel::write(at.cast(), &value.to_ne_bytes())
}
