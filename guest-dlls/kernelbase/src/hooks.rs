//! Callbacks minwine has no event for (D1305).

use alloc::vec::Vec;

use guest_common::ptr::write_u64;
use guest_common::sync::SpinLock;
use nt_types::{Ptr, narrow, wide};

use crate::base::{TRUE, err, fail};
use crate::imports::{HeapBlock, ProcessHeap};

/// The registered callbacks; the address of a block is its handle.
static BAD_MEMORY: SpinLock<Option<Vec<HeapBlock, ProcessHeap>>> = SpinLock::new(None);

/// `PVOID RegisterBadMemoryNotification(PBAD_MEMORY_CALLBACK_ROUTINE
/// Callback)`: a handle for the callback Windows calls when memory pages go
/// bad. Linux ends or signals a process whose pages did, and minwine does not
/// tell the program (`limit bad-memory-events`). NULL is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterBadMemoryNotification(callback: Ptr) -> Ptr {
    if callback == 0 {
        return narrow(fail(err::INVALID_PARAMETER).into());
    }
    let kept = HeapBlock::new(8).and_then(|block| {
        let handle = block.addr();
        write_u64(handle, wide(callback));
        let mut all = BAD_MEMORY.lock();
        let all = all.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
        all.try_reserve(1).ok()?;
        all.push(block);
        Some(handle)
    });
    narrow(kept.unwrap_or_else(|| fail(err::NOT_ENOUGH_MEMORY).into()))
}

/// `BOOL UnregisterBadMemoryNotification(PVOID RegistrationHandle)`: another
/// value than a handle is `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterBadMemoryNotification(handle: Ptr) -> u32 {
    let mut all = BAD_MEMORY.lock();
    let found = all.as_mut().and_then(|all| {
        let at = all.iter().position(|b| b.addr() == wide(handle))?;
        Some(all.swap_remove(at))
    });
    drop(all);
    if found.is_some() { TRUE } else { fail(err::INVALID_HANDLE) }
}

/// `FARPROC DelayLoadFailureHook(LPCSTR pszDllName, LPCSTR pszProcName)`: the
/// function to call in place of a delay-loaded one that is not there. Windows
/// has such functions for DLLs of its own that an edition may lack. minwine
/// has none, so the answer is NULL (inferred), with which
/// `LdrResolveDelayLoadedAPI` reports the failure to the program.
#[unsafe(no_mangle)]
pub extern "system" fn DelayLoadFailureHook(_dll: Ptr, _procedure: Ptr) -> Ptr {
    0
}
