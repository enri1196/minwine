//! What ws2_32 asks of the kernel besides sockets (D1441): handles of its
//! own, events, threads, and writes into the program's memory from a thread
//! of its own.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use nt_types::{NtStatus, Ptr};

use crate::handle::Handle;
use crate::imports as im;
use crate::ptr::{self, FnPtr, GuestPtr};

/// `NtCurrentProcess()` and `NtCurrentThread()`.
pub const CURRENT_PROCESS: Handle = Handle::from_wide(!0);
pub const CURRENT_THREAD: Handle = Handle::from_wide(!1);

const DUPLICATE_SAME_ACCESS: u32 = 2;
const EVENT_ALL_ACCESS: u32 = 0x1F_0003;
/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 1 | 4;
/// `WaitForSingleObject`'s `INFINITE`, and its answer for the object itself.
pub const INFINITE: u32 = u32::MAX;
pub const WAIT_OBJECT_0: u32 = 0;

/// A handle of this DLL's own, closed when dropped.
#[derive(Debug)]
pub struct Owned(Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        im::NtClose(self.0);
    }
}

impl Owned {
    /// A handle just made; `None` for NULL.
    pub fn new(h: Handle) -> Option<Owned> {
        (!h.is_null()).then_some(Owned(h))
    }

    /// The handle, to be closed by who gets it.
    pub fn into_handle(self) -> Handle {
        core::mem::ManuallyDrop::new(self).0
    }

    pub fn handle(&self) -> Handle {
        self.0
    }

    /// Wait for the object, at most `ms` milliseconds: whether it is signaled.
    pub fn wait(&self, ms: u32) -> bool {
        im::WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0
    }
}

/// `Ok` for a success status.
pub fn success(status: NtStatus) -> Result<(), NtStatus> {
    if status.is_success() { Ok(()) } else { Err(status) }
}

/// Another handle of `h`'s object, not inherited, with the same access.
pub fn duplicate(h: Handle) -> Result<Owned, NtStatus> {
    let mut to = Handle::NULL;
    let at = GuestPtr::of(&mut to);
    success(im::NtDuplicateObject(CURRENT_PROCESS, h, CURRENT_PROCESS, at, 0, 0, DUPLICATE_SAME_ACCESS))?;
    Owned::new(to).ok_or(NtStatus::INVALID_HANDLE)
}

/// Write `bytes` into the program's memory at `to`, from a thread the program
/// does not know of: whether all of it was there, instead of an exception.
pub fn write(to: GuestPtr<u8>, bytes: &[u8]) -> bool {
    let from = ptr::start_of(bytes);
    im::NtWriteVirtualMemory(CURRENT_PROCESS, to, from, bytes.len() as u64, GuestPtr::null()).to_raw() == 0
}

/// Fill `bytes` with the program's memory at `from`: whether all of it was
/// there, instead of an exception while other threads wait for this one.
pub fn read(from: GuestPtr<u8>, bytes: &mut [u8]) -> bool {
    let len = bytes.len() as u64;
    im::NtReadVirtualMemory(CURRENT_PROCESS, from, ptr::start_of_mut(bytes), len, GuestPtr::null()).to_raw() == 0
}

/// A count of something that threads wait for, which only goes up.
pub struct Changes(AtomicU32);

impl Changes {
    pub const fn new() -> Changes {
        Changes(AtomicU32::new(0))
    }

    pub fn now(&self) -> u32 {
        self.0.load(Ordering::SeqCst)
    }

    /// One more: every waiting thread looks again.
    pub fn tell(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        im::RtlWakeAddressAll(self.address());
    }

    /// Wait until the count is not `seen` any more, at most `ms` milliseconds.
    /// It may end early: look again.
    pub fn wait(&self, seen: u32, ms: u32) {
        let mut seen = seen;
        // In units of 100 ns, from now.
        let mut relative = -(i64::from(ms) * 10_000);
        let limit = if ms == INFINITE { GuestPtr::null() } else { GuestPtr::of(&mut relative) };
        im::RtlWaitOnAddress(self.address(), GuestPtr::of(&mut seen), size_of::<u32>() as u64, limit);
    }

    fn address(&self) -> u64 {
        core::ptr::from_ref(&self.0) as u64
    }
}

/// `NtCreateEvent`'s `EVENT_TYPE`.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum EventKind {
    /// `NotificationEvent`: reset by hand.
    Manual = 0,
    /// `SynchronizationEvent`: reset by the wait it ends.
    Auto = 1,
}

/// A new unnamed event, not signaled.
pub fn event(kind: EventKind) -> Result<Owned, NtStatus> {
    let mut h = Handle::NULL;
    success(im::NtCreateEvent(GuestPtr::of(&mut h), EVENT_ALL_ACCESS, 0, kind as u32, 0))?;
    Owned::new(h).ok_or(NtStatus::INVALID_HANDLE)
}

/// ws2_32 stays loaded from now on: code of it runs later, on a thread of its
/// own or as an APC of the program's. So kernelbase may have a function of it for
/// `CancelIo` (D1453), and has it before a call can wait.
pub fn pin() {
    static PINNED: AtomicBool = AtomicBool::new(false);
    if PINNED.load(Ordering::Acquire) {
        return;
    }
    let mut module = crate::handle::HModule::NULL;
    let here = GuestPtr::new(ptr::fn_addr(pin as *const ()));
    if im::GetModuleHandleExW(PIN_FROM_ADDRESS, here, GuestPtr::of(&mut module)) != 0 {
        im::minwine_cancel_on_socket(FnPtr::of(crate::pending::cancel as crate::pending::Cancel));
        PINNED.store(true, Ordering::Release);
    }
}

/// A thread's start routine.
pub type Start = extern "system" fn(Ptr) -> u32;

/// A thread of this DLL's own that runs `start(argument)`; `None` when it cannot
/// be made. The DLL must be [`pin`]ned: that takes the loader's lock, so it is
/// done before the caller's own.
pub fn thread(start: Start, argument: u64) -> Option<Owned> {
    Owned::new(im::CreateThread(0, 0, FnPtr::of(start), argument, 0, GuestPtr::null()))
}
