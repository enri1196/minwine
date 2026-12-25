//! The callbacks of `AddSecureMemoryCacheCallback` (D1167). Windows calls them
//! when memory a driver has secured is freed or protected otherwise; nothing
//! secures memory here, so only `RtlFlushSecureMemoryCache` calls them.

use nt_types::{NtStatus, Ptr, wide};

use crate::ptr::call2;
use crate::shared_list::SharedList;

static CALLBACKS: SharedList<u64> = SharedList::new();

/// `NTSTATUS RtlRegisterSecureMemoryCacheCallback(PRTL_SECURE_MEMORY_CACHE_CALLBACK
/// Callback)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRegisterSecureMemoryCacheCallback(callback: Ptr) -> u32 {
    match CALLBACKS.add(wide(callback)) {
        Some(_) => NtStatus::SUCCESS.to_raw(),
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}

/// `BOOLEAN RtlDeregisterSecureMemoryCacheCallback(PRTL_SECURE_MEMORY_CACHE_CALLBACK
/// Callback)`: FALSE for one that is not registered. One registered twice
/// goes once (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeregisterSecureMemoryCacheCallback(callback: Ptr) -> u8 {
    CALLBACKS.take(|_, &c| c == wide(callback)).is_some().into()
}

/// `BOOLEAN RtlFlushSecureMemoryCache(PVOID MemoryCache, SIZE_T MemoryLength)`:
/// each callback is told of the range; TRUE when one says it held it and has
/// let it go. That the first such ends it is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlushSecureMemoryCache(memory: Ptr, length: Ptr) -> u8 {
    let mut at = 0;
    while let Some((cookie, callback)) = CALLBACKS.after(at, |c| *c) {
        at = cookie;
        if call2(callback, wide(memory), wide(length)) as u8 != 0 {
            return 1;
        }
    }
    0
}
