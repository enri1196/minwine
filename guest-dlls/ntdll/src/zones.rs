//! ntdll's memory zones and block lookasides (D1275), over [`rtl::zone`].

use nt_types::status::NtStatus;
use nt_types::{Ptr, wide};
use rtl::zone;

use crate::mem::{Guest, locked_at};
use crate::ptr::write_ptr;

/// Run `f` with the lock of the zone at `at` held.
fn with_zone<R>(at: u64, f: impl FnOnce(&mut Guest) -> R) -> R {
    locked_at(zone::lock::<Guest>(at), || f(&mut Guest))
}

/// Run `f` with the lock of the lookaside at `at` held, on its zone.
fn with_lookaside<R>(at: u64, f: impl FnOnce(&mut Guest, u64) -> R) -> R {
    locked_at(zone::lookaside_lock::<Guest>(at), || f(&mut Guest, zone::lookaside_zone(&Guest, at)))
}

/// Store what a function answers at `out`.
fn answer(out: Ptr, result: Result<u64, NtStatus>) -> u32 {
    match result {
        Ok(at) => {
            write_ptr(wide(out), at);
            NtStatus::SUCCESS.0
        }
        Err(status) => status.0,
    }
}

/// `NTSTATUS RtlCreateMemoryZone(PRTL_MEMORY_ZONE *MemoryZone, SIZE_T InitialSize, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateMemoryZone(out: Ptr, size: Ptr, flags: u32) -> u32 {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.0;
    }
    answer(out, zone::create(&mut Guest, wide(size)))
}

/// `NTSTATUS RtlDestroyMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyMemoryZone(at: Ptr) -> u32 {
    zone::destroy(&mut Guest, wide(at));
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlAllocateMemoryZone(PRTL_MEMORY_ZONE MemoryZone, SIZE_T BlockSize, PVOID *Block)`:
/// NULL with a failure.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateMemoryZone(at: Ptr, size: Ptr, block: Ptr) -> u32 {
    let at = wide(at);
    write_ptr(wide(block), 0);
    answer(block, with_zone(at, |m| zone::allocate(m, at, wide(size))))
}

/// `NTSTATUS RtlExtendMemoryZone(PRTL_MEMORY_ZONE MemoryZone, SIZE_T RequestedSize)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlExtendMemoryZone(at: Ptr, size: Ptr) -> u32 {
    let at = wide(at);
    with_zone(at, |m| zone::extend(m, at, wide(size))).0
}

/// `NTSTATUS RtlResetMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlResetMemoryZone(at: Ptr) -> u32 {
    let at = wide(at);
    with_zone(at, |m| zone::reset(m, at));
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlLockMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockMemoryZone(at: Ptr) -> u32 {
    let at = wide(at);
    with_zone(at, |m| zone::pin(m, at, true)).0
}

/// `NTSTATUS RtlUnlockMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockMemoryZone(at: Ptr) -> u32 {
    let at = wide(at);
    with_zone(at, |m| zone::pin(m, at, false)).0
}

/// `NTSTATUS RtlCreateMemoryBlockLookaside(PVOID *MemoryBlockLookaside, ULONG Flags, SIZE_T InitialSize, SIZE_T MinimumBlockSize, SIZE_T MaximumBlockSize)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateMemoryBlockLookaside(out: Ptr, flags: u32, size: Ptr, min: Ptr, max: Ptr) -> u32 {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.0;
    }
    answer(out, zone::lookaside_create(&mut Guest, wide(size), wide(min), wide(max)))
}

/// `NTSTATUS RtlDestroyMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyMemoryBlockLookaside(at: Ptr) -> u32 {
    zone::lookaside_destroy(&mut Guest, wide(at));
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlAllocateMemoryBlockLookaside(PVOID MemoryBlockLookaside, SIZE_T BlockSize, PVOID *Block)`:
/// `Block` stays with a failure.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateMemoryBlockLookaside(at: Ptr, size: Ptr, block: Ptr) -> u32 {
    let at = wide(at);
    answer(block, with_lookaside(at, |m, _| zone::lookaside_allocate(m, at, wide(size))))
}

/// `NTSTATUS RtlFreeMemoryBlockLookaside(PVOID MemoryBlockLookaside, PVOID Block)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeMemoryBlockLookaside(at: Ptr, block: Ptr) -> u32 {
    let at = wide(at);
    with_lookaside(at, |m, _| zone::lookaside_free(m, at, wide(block))).0
}

/// `NTSTATUS RtlExtendMemoryBlockLookaside(PVOID MemoryBlockLookaside, SIZE_T Increment)`:
/// bytes, for the zone.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExtendMemoryBlockLookaside(at: Ptr, increment: Ptr) -> u32 {
    with_lookaside(wide(at), |m, zone| zone::extend(m, zone, wide(increment))).0
}

/// `NTSTATUS RtlResetMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlResetMemoryBlockLookaside(at: Ptr) -> u32 {
    let at = wide(at);
    with_lookaside(at, |m, _| zone::lookaside_reset(m, at));
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlLockMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockMemoryBlockLookaside(at: Ptr) -> u32 {
    with_lookaside(wide(at), |m, zone| zone::pin(m, zone, true)).0
}

/// `NTSTATUS RtlUnlockMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockMemoryBlockLookaside(at: Ptr) -> u32 {
    with_lookaside(wide(at), |m, zone| zone::pin(m, zone, false)).0
}
