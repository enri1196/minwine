//! The callbacks of `AddSecureMemoryCacheCallback` (D1277). Windows calls them
//! when memory a driver has secured is freed or protected otherwise; nothing
//! secures memory here, so only `RtlFlushSecureMemoryCache` calls them.

use core::ffi::c_void;

use guest_common::ptr::{FnPtr, GuestFn};
use nt_types::NtStatus;

use crate::ptr::GuestPtr;
use crate::shared_list::SharedList;

/// `RTL_SECURE_MEMORY_CACHE_CALLBACK(PVOID Address, SIZE_T Length)`: not 0
/// when it held the memory and has let it go.
type Callback = extern "system" fn(GuestPtr<c_void>, usize) -> u8;

static CALLBACKS: SharedList<FnPtr<Callback>> = SharedList::new();

/// `NTSTATUS RtlRegisterSecureMemoryCacheCallback(PRTL_SECURE_MEMORY_CACHE_CALLBACK
/// Callback)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRegisterSecureMemoryCacheCallback(callback: FnPtr<Callback>) -> NtStatus {
    CALLBACKS.add(callback).map_or(NtStatus::NO_MEMORY, |_| NtStatus::SUCCESS)
}

/// `BOOLEAN RtlDeregisterSecureMemoryCacheCallback(PRTL_SECURE_MEMORY_CACHE_CALLBACK
/// Callback)`: FALSE for one that is not registered. One registered twice
/// goes once (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeregisterSecureMemoryCacheCallback(callback: FnPtr<Callback>) -> u8 {
    CALLBACKS.take(|_, &c| c == callback).is_some().into()
}

/// `BOOLEAN RtlFlushSecureMemoryCache(PVOID MemoryCache, SIZE_T MemoryLength)`:
/// each callback is told of the range; TRUE when one says it held it and has
/// let it go. That the first such ends it is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlushSecureMemoryCache(memory: GuestPtr<c_void>, length: usize) -> u8 {
    let mut at = 0;
    while let Some((cookie, callback)) = CALLBACKS.after(at, |c| *c) {
        at = cookie;
        let callback = GuestFn::<Callback>::new(callback.addr()); // raw-address: NULL is called, and faults
        if callback.call((memory, length)) != 0 {
            return 1;
        }
    }
    0
}
