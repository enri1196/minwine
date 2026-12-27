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
use winsock::overlapped::{self as ov, STATUS_PENDING};

use crate::error::*;
use crate::handle::Handle;
use crate::imports as im;
use crate::kernel::{self, Owned};
use crate::ptr::{self, GuestFn, GuestPtr};

/// The event of the block `at`, NULL for none. Its low bit only keeps a
/// completion packet away (Learn).
pub fn event_of(at: GuestPtr<Overlapped>) -> Handle {
    Handle::from_wide(nt_types::wide_s(field!(at, Overlapped.event).read()) & !1)
}

/// The event of the block `at`, reset; NULL for none. A handle that is no
/// event's is `WSA_INVALID_HANDLE` (Learn has the code; that it is looked at
/// when the call begins is inferred).
fn reset_event(at: GuestPtr<Overlapped>) -> R<Handle> {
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
    /// The event of the block `at`, reset; `None` for none.
    pub fn of(at: GuestPtr<Overlapped>) -> R<Option<Event>> {
        let h = reset_event(at)?;
        if h.is_null() { Ok(None) } else { Event::keep(h).map(Some) }
    }

    fn keep(h: Handle) -> R<Event> {
        kernel::duplicate(h).map(Event).map_err(|_| WSA_INVALID_HANDLE)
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

// ------------------------------------------------------- overlapped socket calls

/// `void CALLBACK CompletionRoutine(DWORD dwError, DWORD cbTransferred,
/// LPWSAOVERLAPPED lpOverlapped, DWORD dwFlags)`.
type Routine = extern "system" fn(WsaError, u32, GuestPtr<Overlapped>, u32);

/// How a transfer ended: well, with an error, or not at all (`Err(None)`), its
/// socket closed or its thread gone.
pub type Outcome = Result<(), Option<WsaError>>;

/// How the program hears of the end of an overlapped call, as the call gave it.
pub struct Completion {
    block: GuestPtr<Overlapped>,
    notify: Notify,
}

#[derive(Clone, Copy)]
enum Notify {
    Nobody,
    Event(Handle),
    /// A completion routine, which the calling thread runs in an alertable wait.
    Routine(Ptr),
}

impl Completion {
    /// The `OVERLAPPED` at `block`, touched, and its event, reset, unless there
    /// is a `routine` (Learn: `hEvent` is the program's own then).
    pub fn new(block: GuestPtr<Overlapped>, routine: Ptr) -> R<Completion> {
        block.probe_write();
        let notify = if routine != 0 {
            Notify::Routine(routine)
        } else {
            let event = reset_event(block)?;
            if event.is_null() { Notify::Nobody } else { Notify::Event(event) }
        };
        Ok(Completion { block, notify })
    }

    /// The call ended before it returned, with `moved` bytes.
    pub fn now(self, moved: usize, r: R<()>) {
        field!(self.block, Overlapped.internal_high).write(nt_types::narrow(moved as u64));
        let status = ov::completion_status(r.map_err(|e| Some(e.code())));
        ptr::store_ptr_release(field!(self.block, Overlapped.internal).addr(), u64::from(status));
        match self.notify {
            Notify::Nobody => {}
            Notify::Event(event) => {
                im::NtSetEvent(event, GuestPtr::null());
            }
            Notify::Routine(routine) => queue_routine(kernel::CURRENT_THREAD, routine, self.block, r.map_err(Some)),
        }
    }

    /// The call will end later: the block says so, and what is told then is held
    /// on to.
    pub fn later(self) -> R<Ending> {
        // The routine's APC, or the thread that ends the call, runs code of this
        // DLL after the call.
        kernel::pin();
        let notify = match self.notify {
            Notify::Nobody => Later::Nobody,
            Notify::Event(event) => Later::Event(Event::keep(event)?),
            Notify::Routine(routine) => {
                Later::Routine(routine, kernel::duplicate(kernel::CURRENT_THREAD).map_err(WsaError::of)?)
            }
        };
        field!(self.block, Overlapped.internal_high).write(0);
        begin(self.block);
        Ok(Ending { block: self.block, notify })
    }
}

/// How the program hears of the end of a pending call.
pub struct Ending {
    block: GuestPtr<Overlapped>,
    notify: Later,
}

enum Later {
    Nobody,
    Event(Event),
    /// The routine and the thread that runs it.
    Routine(Ptr, Owned),
}

impl Ending {
    /// The end of something the program is not told of.
    pub const UNTOLD: Ending = Ending { block: GuestPtr::null(), notify: Later::Nobody };

    /// The call ended with `moved` bytes: the block is written, and the
    /// completion routine queued. The event is still to be set.
    pub fn tell(self, moved: usize, r: Outcome) -> Option<Event> {
        if !self.block.is_null() {
            write_value(field!(self.block, Overlapped.internal_high), nt_types::narrow(moved as u64));
            end(self.block, ov::completion_status(r.map_err(|e| e.map(WsaError::code))));
        }
        match self.notify {
            Later::Nobody => None,
            Later::Event(event) => Some(event),
            Later::Routine(routine, thread) => {
                queue_routine(thread.handle(), routine, self.block, r);
                None
            }
        }
    }

    /// The thread of the call is gone, and with it who would run a routine.
    pub fn without_routine(self) -> Ending {
        let notify = if let Later::Routine(..) = self.notify { Later::Nobody } else { self.notify };
        Ending { block: self.block, notify }
    }
}

/// Have `thread` run the completion routine. For a thread that has ended there
/// is nobody to call.
fn queue_routine(thread: Handle, routine: Ptr, block: GuestPtr<Overlapped>, r: Outcome) {
    kernel::pin();
    let error = match r {
        Ok(()) => WsaError::NONE,
        Err(None) => WSA_OPERATION_ABORTED,
        Err(Some(e)) => e,
    };
    im::NtQueueApcThread(thread, ptr::fn_addr(routine_apc as *const ()), routine, block, error);
}

/// The APC of a completion routine. The program leaves the block alone until the
/// routine has run (Learn), so the bytes are still there.
extern "system" fn routine_apc(routine: Ptr, block: GuestPtr<Overlapped>, error: WsaError) {
    let moved = field!(block, Overlapped.internal_high).read() as u32;
    GuestFn::<Routine>::new(nt_types::wide(routine)).call((error, moved, block, 0));
}
