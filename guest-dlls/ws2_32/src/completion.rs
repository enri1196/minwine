//! The program's `OVERLAPPED`: what it asks for, and how an overlapped call
//! that ended left it (D914). The NT layer writes those of the socket calls
//! (D1657); an asynchronous lookup writes its own here (D1325, D1441).
//!
//! A lookup's end comes from a thread of this DLL's own. What the program has
//! freed since must not be an exception there, where no program could handle
//! it, so such a thread writes through [`kernel::write`].

use guest_common::field;
use nt_types::abi::Overlapped;
use nt_types::{Ptr, SPtr};
use winsock::overlapped::{Ended, STATUS_PENDING};

use crate::error::*;
use crate::handle::Handle;
use crate::imports as im;
use crate::kernel::{self, Owned};
use crate::ptr::GuestPtr;

/// The event of the block `at`, NULL for none. Its low bit only keeps a
/// completion packet away (Learn).
pub fn event_of(at: GuestPtr<Overlapped>) -> Handle {
    Handle::from_wide(nt_types::wide_s(field!(at, Overlapped.event).read()) & !1)
}

/// The event of the block `at`, reset; NULL for none. A handle that is no
/// event's is `WSA_INVALID_HANDLE` (Learn has the code; that it is looked at
/// when the call begins is inferred).
pub fn reset_event(at: GuestPtr<Overlapped>) -> R<Handle> {
    let h = event_of(at);
    if !h.is_null() {
        kernel::success(im::NtResetEvent(h, GuestPtr::null())).map_err(|_| WSA_INVALID_HANDLE)?;
    }
    Ok(h)
}

/// The event that a call sets at its end, looked up when the call began: the
/// program may close or replace its handle meanwhile.
pub struct Event(Owned);

impl Event {
    /// The event that the block `at` names now, for a thread of this DLL's own;
    /// `None` for none, or if the block is gone.
    pub fn now_in(at: GuestPtr<Overlapped>) -> Option<Event> {
        let mut h = [0u8; size_of::<Ptr>()];
        if !kernel::read(field!(at, Overlapped.event).cast(), &mut h) {
            return None;
        }
        let h = Handle::from_wide(nt_types::wide_s(SPtr::from_ne_bytes(h)));
        if h.is_null() { None } else { Event::keep(h).ok() }
    }

    fn keep(h: Handle) -> R<Event> {
        kernel::duplicate(h).map(Event).map_err(|_| WSA_INVALID_HANDLE)
    }

    pub fn set(&self) {
        im::NtSetEvent(self.0.handle(), GuestPtr::null());
    }
}

/// The call of the block `at` is on its way: whether the block is still there.
/// Nobody may look at a block before the call that it was given to returns, so
/// this need not be one store, as the status in [`end`] must.
pub fn begin(at: GuestPtr<Overlapped>) -> bool {
    write_value(field!(at, Overlapped.internal), nt_types::narrow(STATUS_PENDING.into()))
}

/// It has ended; all else it gives is written already.
///
/// The program may watch the status (`HasOverlappedIoCompleted`), as
/// [`ended`] does. The runtime copies byte by byte, so a watcher could take half
/// of the new status and half of `STATUS_PENDING` for the end. The runtime
/// therefore only finds out whether the block is there, by writing
/// `STATUS_PENDING` once more, and the status is one store. A program that takes
/// its block away between the two is wrong, and gets an exception on this thread.
pub fn end(at: GuestPtr<Overlapped>, ended: Ended) {
    if begin(at) {
        field!(at, Overlapped.internal).store(nt_types::narrow(ended.status().into()));
    }
}

/// How the call of the block `at` ended; `None` while it is on its way.
pub fn ended(at: GuestPtr<Overlapped>) -> Option<Ended> {
    Ended::from_status(nt_types::wide(field!(at, Overlapped.internal).load()) as u32)
}

/// The bytes that the ended call of the block `at` moved.
pub fn moved(at: GuestPtr<Overlapped>) -> u32 {
    nt_types::wide(field!(at, Overlapped.internal_high).read()) as u32
}

/// Write a pointer-sized value of the program's where an exception must not be:
/// whether its place was still there. It is written byte by byte, so this is for
/// what nobody may look at yet: before the call returns, or before [`end`].
pub fn write_value(at: GuestPtr<Ptr>, value: Ptr) -> bool {
    kernel::write(at.cast(), &value.to_ne_bytes())
}

/// The end with the result `r` of a lookup.
pub fn ended_with(r: R<()>) -> Ended {
    Ended::of(r.map_err(WsaError::code))
}

/// `void CALLBACK CompletionRoutine(DWORD dwError, DWORD cbTransferred,
/// LPWSAOVERLAPPED lpOverlapped, DWORD dwFlags)`.
pub type Routine = extern "system" fn(WsaError, u32, GuestPtr<Overlapped>, u32);
