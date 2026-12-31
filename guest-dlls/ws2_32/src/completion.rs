//! How an overlapped call and an asynchronous lookup say that they have ended:
//! the status in the program's `OVERLAPPED`, then its event (D914, D1325,
//! D1441).
//!
//! The end comes from a thread of this DLL's own, or from another thread of
//! the program. What the program has freed since must not be an exception
//! there, where no program could handle it, so such a thread writes through
//! [`kernel::write`].

use guest_common::field;
use nt_types::abi::Overlapped;
use nt_types::{Ptr, SPtr};
use winsock::overlapped::{Ended, STATUS_PENDING};

use crate::error::*;
use crate::handle::Handle;
use crate::imports as im;
use crate::kernel::{self, Owned};
use crate::ptr::{FnPtr, GuestFn, GuestPtr};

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

// ------------------------------------------------------- overlapped socket calls

/// The end with the result `r` of a transfer.
pub fn ended_with(r: R<()>) -> Ended {
    Ended::of(r.map_err(WsaError::code))
}

/// `void CALLBACK CompletionRoutine(DWORD dwError, DWORD cbTransferred,
/// LPWSAOVERLAPPED lpOverlapped, DWORD dwFlags)`.
pub type Routine = extern "system" fn(WsaError, u32, GuestPtr<Overlapped>, u32);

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
    Routine(GuestFn<Routine>),
}

impl Completion {
    /// The `OVERLAPPED` at `block`, touched, and its event, reset, unless there
    /// is a `routine` (Learn: `hEvent` is the program's own then). To be made
    /// before the call takes a turn or a lock: it touches the program's memory
    /// and may take the loader's lock.
    pub fn new(block: GuestPtr<Overlapped>, routine: FnPtr<Routine>) -> R<Completion> {
        block.probe_write();
        // The routine's APC, or the thread that ends the call, runs code of this
        // DLL after the call.
        kernel::pin();
        let notify = if let Some(routine) = routine.get() {
            Notify::Routine(routine)
        } else {
            let event = reset_event(block)?;
            if event.is_null() { Notify::Nobody } else { Notify::Event(event) }
        };
        Ok(Completion { block, notify })
    }

    /// The call ended before it returned, with `moved` bytes.
    pub fn now(self, moved: usize, ended: Ended) {
        field!(self.block, Overlapped.internal_high).write(nt_types::narrow(moved as u64));
        field!(self.block, Overlapped.internal).store(nt_types::narrow(ended.status().into()));
        match self.notify {
            Notify::Nobody => {}
            Notify::Event(event) => {
                im::NtSetEvent(event, GuestPtr::null());
            }
            Notify::Routine(routine) => queue_routine(kernel::CURRENT_THREAD, routine, self.block, ended),
        }
    }

    /// The call will end later: the block says so, and what is told then is held
    /// on to. Others wait for the caller's turn, so a block that is gone by now is
    /// `WSAEFAULT` and not an exception.
    pub fn later(self) -> R<Ending> {
        let notify = match self.notify {
            Notify::Nobody => Later::Nobody,
            Notify::Event(event) => Later::Event(Event::keep(event)?),
            Notify::Routine(routine) => {
                Later::Routine(routine, kernel::duplicate(kernel::CURRENT_THREAD).map_err(WsaError::of)?)
            }
        };
        if !write_value(field!(self.block, Overlapped.internal_high), 0) || !begin(self.block) {
            return Err(WSAEFAULT);
        }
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
    Routine(GuestFn<Routine>, Owned),
}

impl Ending {
    /// The end of something the program is not told of.
    pub const UNTOLD: Ending = Ending { block: GuestPtr::null(), notify: Later::Nobody };

    /// The call ended with `moved` bytes: the block is written, and the
    /// completion routine queued. The event is still to be set.
    pub fn tell(self, moved: usize, ended: Ended) -> Option<Event> {
        if !self.block.is_null() {
            write_value(field!(self.block, Overlapped.internal_high), nt_types::narrow(moved as u64));
            end(self.block, ended);
        }
        match self.notify {
            Later::Nobody => None,
            Later::Event(event) => Some(event),
            Later::Routine(routine, thread) => {
                queue_routine(thread.handle(), routine, self.block, ended);
                None
            }
        }
    }

    /// Whether the call was given the block `at`, which is only compared.
    pub fn is_of(&self, at: GuestPtr<Overlapped>) -> bool {
        self.block == at
    }

    /// The thread of the call is gone, and with it who would run a routine.
    pub fn without_routine(self) -> Ending {
        let notify = if let Later::Routine(..) = self.notify { Later::Nobody } else { self.notify };
        Ending { block: self.block, notify }
    }
}

/// Have `thread` run the completion routine. For a thread that has ended there
/// is nobody to call.
fn queue_routine(thread: Handle, routine: GuestFn<Routine>, block: GuestPtr<Overlapped>, ended: Ended) {
    im::NtQueueApcThread(
        thread,
        FnPtr::of(routine_apc as Apc),
        FnPtr::new(routine.addr()),
        block,
        ended.error().into(),
    );
}

/// The APC that runs a completion routine: the routine, the block and the error.
pub type Apc = extern "system" fn(FnPtr<Routine>, GuestPtr<Overlapped>, WsaError);

/// The APC of a completion routine. The program leaves the block alone until the
/// routine has run (Learn), so the bytes are still there.
extern "system" fn routine_apc(routine: FnPtr<Routine>, block: GuestPtr<Overlapped>, error: WsaError) {
    if let Some(routine) = routine.get() {
        routine.call((error, moved(block), block, 0));
    }
}
