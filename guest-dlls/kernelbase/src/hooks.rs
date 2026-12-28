//! Callbacks minwine has no event for (D1305).

use guest_common::sync::SpinLock;

use crate::answer::{Win32, boolean, or};
use crate::list::{List, Node};
use crate::ptr::{FnPtr, GuestPtr};

/// `PBAD_MEMORY_CALLBACK_ROUTINE`.
pub type BadMemoryRoutine = extern "system" fn();

/// What `RegisterBadMemoryNotification` gives: where the entry of the list is.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Registration(usize);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Registration {}

impl Registration {
    fn of<T>(entry: &T) -> Registration {
        Registration(core::ptr::from_ref(entry).addr())
    }
}

static BAD_MEMORY: SpinLock<List<FnPtr<BadMemoryRoutine>>> = SpinLock::new(List::new());

/// `PVOID RegisterBadMemoryNotification(PBAD_MEMORY_CALLBACK_ROUTINE
/// Callback)`: a handle for the callback Windows calls when memory pages go
/// bad. Linux ends or signals a process whose pages did, and minwine does not
/// tell the program (`limit bad-memory-events`). NULL is
/// taken too (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterBadMemoryNotification(callback: FnPtr<BadMemoryRoutine>) -> Registration {
    or(
        Node::new(callback).map(|node| {
            let mut all = BAD_MEMORY.lock();
            all.push(node);
            all.iter().next().map_or(Registration(0), Registration::of)
        }),
        Registration(0),
    )
}

/// `BOOL UnregisterBadMemoryNotification(PVOID RegistrationHandle)`: another
/// value than a handle is `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterBadMemoryNotification(registration: Registration) -> u32 {
    let found = BAD_MEMORY.lock().take(|callback| Registration::of(callback) == registration);
    boolean(found.map(drop).ok_or(Win32::INVALID_HANDLE))
}

/// `FARPROC DelayLoadFailureHook(LPCSTR pszDllName, LPCSTR pszProcName)`: the
/// function to call in place of a delay-loaded one that is not there. Windows
/// has such functions for DLLs of its own that an edition may lack. minwine
/// has none, so the answer is NULL (inferred), with which
/// `LdrResolveDelayLoadedAPI` reports the failure to the program.
#[unsafe(no_mangle)]
pub extern "system" fn DelayLoadFailureHook(
    _dll: GuestPtr<u8>,
    _procedure: GuestPtr<u8>,
) -> FnPtr<extern "system" fn()> {
    FnPtr::null()
}
