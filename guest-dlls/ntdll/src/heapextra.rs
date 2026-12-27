//! The rarer heap functions (D1277), over what `heap.rs` keeps: all heaps, and
//! what a heap holds. `rtl::heap`'s blocks have no user
//! value or flags and no tags, and take no memory of the program's.

use nt_types::abi::RtlHeapUsage;
use nt_types::memory::{PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READONLY, PAGE_READWRITE};
use nt_types::{Handle, NtStatus, Ptr, SPtr, narrow, wide, wide_s};
use rtl::heap::{Heap, Usage};

use crate::heap::{Guest, RtlValidateHeap, cache_flush, heaps, locked};
use crate::ptr::{GuestPtr, addr_of, call2, write_ptr, write_u32};
use crate::stubs;

/// `NTSTATUS RtlEnumProcessHeaps(PRTL_ENUM_HEAPS_ROUTINE EnumRoutine, PVOID
/// Parameter)`: that a status of failure ends it and is the answer is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumProcessHeaps(routine: Ptr, parameter: Ptr) -> u32 {
    heaps()
        .map(|h| call2(wide(routine), h, wide(parameter)) as u32)
        .find(|&s| (s as i32) < 0)
        .unwrap_or(NtStatus::SUCCESS.to_raw())
}

/// `BOOLEAN RtlValidateProcessHeaps(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateProcessHeaps() -> u8 {
    heaps().all(|h| RtlValidateHeap(narrow(h) as SPtr, 0, 0) != 0).into()
}

/// `VOID RtlFlushHeaps(VOID)`: give the calling thread's cached blocks (D393)
/// back to their heap. The other threads' stay theirs.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlushHeaps() {
    cache_flush();
}

fn usage(h: SPtr, flags: u32) -> Option<Usage> {
    let h = wide_s(h);
    locked(h, flags, || Heap(h).usage(&Guest)).ok()
}

/// `SIZE_T RtlCompactHeap(PVOID HeapHandle, ULONG Flags)`: the largest
/// committed free block. No two free blocks are made one (D48).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompactHeap(h: SPtr, flags: u32) -> u64 {
    usage(h, flags).map_or(0, |u| u.largest_free)
}

/// `HEAP_USAGE_ALLOCATED_BLOCKS`, `HEAP_USAGE_FREE_BUFFER`: the lists of
/// `RTL_HEAP_USAGE`.
const LISTS: u32 = 0x10 | 8;

/// `NTSTATUS RtlUsageHeap(PVOID HeapHandle, ULONG Flags, PRTL_HEAP_USAGE
/// Usage)`: the four sums. The lists of blocks are `STATUS_NOT_SUPPORTED`. The
/// statuses, and that the most a heap may reserve is what it has, are inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUsageHeap(h: SPtr, flags: u32, out: Ptr) -> u32 {
    let out = GuestPtr::<RtlHeapUsage>::new(wide(out));
    if guest_common::field!(out, RtlHeapUsage.length).read() != size_of::<RtlHeapUsage>() as u32 {
        return NtStatus::INFO_LENGTH_MISMATCH.to_raw();
    }
    if flags & LISTS != 0 {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    let Some(u) = usage(h, flags) else { return NtStatus::INVALID_HANDLE.to_raw() };
    out.write(RtlHeapUsage {
        length: size_of::<RtlHeapUsage>() as u32,
        bytes_allocated: narrow(u.allocated),
        bytes_committed: narrow(u.committed),
        bytes_reserved: narrow(u.reserved),
        bytes_reserved_maximum: narrow(u.reserved),
        ..Default::default()
    });
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlZeroHeap(PVOID HeapHandle, ULONG Flags)`: the memory of the
/// free blocks, but for those in a thread's cache. `STATUS_INVALID_HANDLE` for
/// what is no heap is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlZeroHeap(h: SPtr, flags: u32) -> u32 {
    let h = wide_s(h);
    match locked(h, flags, || Heap(h).zero_free(&mut Guest)) {
        Ok(()) => NtStatus::SUCCESS.to_raw(),
        Err(_) => NtStatus::INVALID_HANDLE.to_raw(),
    }
}

/// `VOID RtlProtectHeap(PVOID HeapHandle, BOOLEAN MakeReadOnly)`: the pages of
/// the heap but for its large blocks (D1416), its header and lock with them, so
/// nothing can use a heap that is read-only but to read its blocks. No lock is
/// taken: the caller sees to it
/// that no other thread uses the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlProtectHeap(h: SPtr, read_only: u8) {
    let heap = Heap(wide_s(h));
    if !heap.valid(&Guest) {
        return;
    }
    let protection = match (read_only != 0, heap.is_executable(&Guest)) {
        (true, false) => PAGE_READONLY,
        (true, true) => PAGE_EXECUTE_READ,
        (false, false) => PAGE_READWRITE,
        (false, true) => PAGE_EXECUTE_READWRITE,
    };
    heap.ranges(&Guest, |mut base, mut size| {
        let mut old = 0u32;
        stubs::NtProtectVirtualMemory(
            narrow(Handle::CURRENT_PROCESS.0) as SPtr,
            narrow(addr_of(&mut base)),
            narrow(addr_of(&mut size)),
            protection,
            narrow(addr_of(&mut old)),
        );
    });
}

/// `NTSTATUS RtlExtendHeap(PVOID HeapHandle, ULONG Flags, PVOID Base, SIZE_T
/// Size)`: no heap takes the program's memory, as `RtlCreateHeap` does not.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExtendHeap(h: SPtr, _flags: u32, _base: Ptr, _size: Ptr) -> u32 {
    if !Heap(wide_s(h)).valid(&Guest) {
        return NtStatus::INVALID_HANDLE.to_raw();
    }
    NtStatus::NOT_IMPLEMENTED.to_raw()
}

/// `BOOLEAN RtlGetUserInfoHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress,
/// PVOID *UserValue, PULONG UserFlags)`: a block has neither, so both are 0 for
/// one of the heap. Windows keeps both for a block allocated with
/// `HEAP_SETTABLE_USER_VALUE`, 0x100 (D1416): `limit heap-user-value`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUserInfoHeap(h: SPtr, flags: u32, p: Ptr, value: Ptr, user_flags: Ptr) -> u8 {
    if p == 0 || RtlValidateHeap(h, flags, p) == 0 {
        return 0;
    }
    if value != 0 {
        write_ptr(wide(value), 0);
    }
    if user_flags != 0 {
        write_u32(wide(user_flags), 0);
    }
    1
}

/// `BOOLEAN RtlSetUserValueHeap(PVOID HeapHandle, ULONG Flags, PVOID
/// BaseAddress, PVOID UserValue)`: FALSE, for a block has no room for one
/// (`limit heap-user-value`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetUserValueHeap(_h: SPtr, _flags: u32, _p: Ptr, _value: Ptr) -> u8 {
    0
}

/// `BOOLEAN RtlSetUserFlagsHeap(PVOID HeapHandle, ULONG Flags, PVOID
/// BaseAddress, ULONG UserFlagsReset, ULONG UserFlagsSet)`: FALSE, as
/// [`RtlSetUserValueHeap`].
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetUserFlagsHeap(_h: SPtr, _flags: u32, _p: Ptr, _reset: u32, _set: u32) -> u8 {
    0
}

/// `ULONG RtlCreateTagHeap(PVOID HeapHandle, ULONG Flags, PCWSTR TagPrefix,
/// PCWSTR TagNames)`: heaps have tags when `FLG_HEAP_ENABLE_TAGGING` is set
/// (Learn, GFlags), which it never is here: no tag, 0 (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTagHeap(_h: SPtr, _flags: u32, _prefix: Ptr, _names: Ptr) -> u32 {
    0
}

/// `PWSTR RtlQueryTagHeap(PVOID HeapHandle, ULONG Flags, USHORT TagIndex,
/// BOOLEAN ResetCounters, PRTL_HEAP_TAG_INFO TagInfo)`: there is no tag, NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryTagHeap(_h: SPtr, _flags: u32, _tag: u16, _reset: u8, _info: Ptr) -> u64 {
    0
}
