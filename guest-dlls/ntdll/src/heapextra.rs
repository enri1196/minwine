//! The rarer heap functions (D1277), over what `heap.rs` keeps: all heaps, and
//! what a heap holds. `rtl::heap`'s blocks have no user
//! value or flags and no tags, and take no memory of the program's.

use guest_common::handle::{HHeap, Handle};
use nt_types::abi::RtlHeapUsage;
use nt_types::memory::{PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READONLY, PAGE_READWRITE};
use nt_types::{NtStatus, narrow};
use rtl::heap::{Heap, Usage};

use crate::heap::{Guest, RtlValidateHeap, cache_flush, heaps, held_heaps, locked};
use crate::ptr::{FnPtr, GuestFn, GuestPtr};
use crate::stubs;

/// `NTSTATUS RtlEnumProcessHeaps(PRTL_ENUM_HEAPS_ROUTINE EnumRoutine, PVOID
/// Parameter)`: the routine's last answer, which ends it when it is no success
/// (native run 52290304004); in 32 bits a success is always `STATUS_SUCCESS` (the
/// same run). The routine may make and destroy heaps (native run A22).
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumProcessHeaps(routine: FnPtr<HeapRoutine>, parameter: GuestPtr<u8>) -> NtStatus {
    // NULL is called too, as Windows does: an access violation.
    let routine = GuestFn::<HeapRoutine>::new(routine.addr()); // raw-address: NULL is called, and faults
    let mut last = NtStatus::SUCCESS;
    for h in heaps() {
        last = routine.call((h, parameter));
        if (last.to_raw() as i32).is_negative() {
            return last;
        }
    }
    if cfg!(target_pointer_width = "64") { last } else { NtStatus::SUCCESS }
}

/// `PRTL_ENUM_HEAPS_ROUTINE`: a heap, and the caller's parameter.
type HeapRoutine = extern "system" fn(HHeap, GuestPtr<u8>) -> NtStatus;

/// `BOOLEAN RtlValidateProcessHeaps(VOID)`: it waits for a heap that another
/// thread holds (native run A22), but not while it keeps the heap from ending.
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateProcessHeaps() -> u8 {
    held_heaps().all(|held| RtlValidateHeap(held.heap, 0, GuestPtr::null()) != 0).into()
}

/// `VOID RtlFlushHeaps(VOID)`: give the calling thread's cached blocks (D393)
/// back to their heap. The other threads' stay theirs.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlushHeaps() {
    cache_flush();
}

fn usage(h: HHeap, flags: u32) -> Option<Usage> {
    locked(h, flags, |heap| heap.usage(&Guest)).ok()
}

/// `SIZE_T RtlCompactHeap(PVOID HeapHandle, ULONG Flags)`: the largest
/// committed free block. No two free blocks are made one (D48).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompactHeap(h: HHeap, flags: u32) -> usize {
    usage(h, flags).map_or(0, |u| u.largest_free as usize)
}

/// `HEAP_USAGE_ALLOCATED_BLOCKS`, `HEAP_USAGE_FREE_BUFFER`: the lists of
/// `RTL_HEAP_USAGE`.
const LISTS: u32 = 0x10 | 8;

/// `NTSTATUS RtlUsageHeap(PVOID HeapHandle, ULONG Flags, PRTL_HEAP_USAGE
/// Usage)`: the four sums. The lists of blocks are `STATUS_NOT_SUPPORTED`. The
/// statuses, and that the most a heap may reserve is what it has, are inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUsageHeap(h: HHeap, flags: u32, out: GuestPtr<RtlHeapUsage>) -> NtStatus {
    if guest_common::field!(out, RtlHeapUsage.length).read() != size_of::<RtlHeapUsage>() as u32 {
        return NtStatus::INFO_LENGTH_MISMATCH;
    }
    if flags & LISTS != 0 {
        return NtStatus::NOT_SUPPORTED;
    }
    let Some(u) = usage(h, flags) else { return NtStatus::INVALID_HANDLE };
    out.write(RtlHeapUsage {
        length: size_of::<RtlHeapUsage>() as u32,
        bytes_allocated: narrow(u.allocated),
        bytes_committed: narrow(u.committed),
        bytes_reserved: narrow(u.reserved),
        bytes_reserved_maximum: narrow(u.reserved),
        ..Default::default()
    });
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlZeroHeap(PVOID HeapHandle, ULONG Flags)`: the memory of the
/// free blocks, but for those in a thread's cache. `STATUS_INVALID_HANDLE` for
/// what is no heap is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlZeroHeap(h: HHeap, flags: u32) -> NtStatus {
    match locked(h, flags, |heap| heap.zero_free(&mut Guest)) {
        Ok(()) => NtStatus::SUCCESS,
        Err(_) => NtStatus::INVALID_HANDLE,
    }
}

/// `VOID RtlProtectHeap(PVOID HeapHandle, BOOLEAN MakeReadOnly)`: the pages of
/// the heap but for its large blocks (D1416), its header and lock with them, so
/// nothing can use a heap that is read-only but to read its blocks. No lock is
/// taken: the caller sees to it
/// that no other thread uses the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlProtectHeap(h: HHeap, read_only: u8) {
    let heap = Heap(h.wide()); // raw-address: `rtl`'s heap has numbers
    if !heap.valid(&Guest) {
        return;
    }
    let protection = match (read_only != 0, heap.is_executable(&Guest)) {
        (true, false) => PAGE_READONLY,
        (true, true) => PAGE_EXECUTE_READ,
        (false, false) => PAGE_READWRITE,
        (false, true) => PAGE_EXECUTE_READWRITE,
    };
    heap.ranges(&Guest, |base, size| {
        let mut base = GuestPtr::new(base); // raw-address: `Memory` has numbers
        let (mut size, mut old) = (size as usize, 0u32);
        stubs::NtProtectVirtualMemory(
            Handle::CURRENT_PROCESS,
            GuestPtr::of(&mut base),
            GuestPtr::of(&mut size),
            protection,
            GuestPtr::of(&mut old),
        );
    });
}

/// `NTSTATUS RtlExtendHeap(PVOID HeapHandle, ULONG Flags, PVOID Base, SIZE_T
/// Size)`: no heap takes the program's memory, as `RtlCreateHeap` does not.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExtendHeap(h: HHeap, _flags: u32, _base: GuestPtr<u8>, _size: usize) -> NtStatus {
    if Heap(h.wide()).valid(&Guest) { NtStatus::NOT_IMPLEMENTED } else { NtStatus::INVALID_HANDLE } // raw-address: `rtl`'s heap has numbers
}

/// `BOOLEAN RtlGetUserInfoHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress,
/// PVOID *UserValue, PULONG UserFlags)`: a block has neither, so both are 0 for
/// one of the heap. Windows keeps both for a block allocated with
/// `HEAP_SETTABLE_USER_VALUE`, 0x100 (D1416): `limit heap-user-value`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUserInfoHeap(
    h: HHeap,
    flags: u32,
    p: GuestPtr<u8>,
    value: GuestPtr<usize>,
    user_flags: GuestPtr<u32>,
) -> u8 {
    if p.is_null() || RtlValidateHeap(h, flags, p) == 0 {
        return 0;
    }
    if !value.is_null() {
        value.write(0);
    }
    if !user_flags.is_null() {
        user_flags.write(0);
    }
    1
}

/// `BOOLEAN RtlSetUserValueHeap(PVOID HeapHandle, ULONG Flags, PVOID
/// BaseAddress, PVOID UserValue)`: FALSE, for a block has no room for one
/// (`limit heap-user-value`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetUserValueHeap(_h: HHeap, _flags: u32, _p: GuestPtr<u8>, _value: usize) -> u8 {
    0
}

/// `BOOLEAN RtlSetUserFlagsHeap(PVOID HeapHandle, ULONG Flags, PVOID
/// BaseAddress, ULONG UserFlagsReset, ULONG UserFlagsSet)`: FALSE, as
/// [`RtlSetUserValueHeap`].
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetUserFlagsHeap(_h: HHeap, _flags: u32, _p: GuestPtr<u8>, _reset: u32, _set: u32) -> u8 {
    0
}

/// `ULONG RtlCreateTagHeap(PVOID HeapHandle, ULONG Flags, PCWSTR TagPrefix,
/// PCWSTR TagNames)`: heaps have tags when `FLG_HEAP_ENABLE_TAGGING` is set
/// (Learn, GFlags), which it never is here: no tag, 0 (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTagHeap(_h: HHeap, _flags: u32, _prefix: GuestPtr<u16>, _names: GuestPtr<u16>) -> u32 {
    0
}

/// `PWSTR RtlQueryTagHeap(PVOID HeapHandle, ULONG Flags, USHORT TagIndex,
/// BOOLEAN ResetCounters, PRTL_HEAP_TAG_INFO TagInfo)`: there is no tag, NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryTagHeap(
    _h: HHeap,
    _flags: u32,
    _tag: u16,
    _reset: u8,
    _info: GuestPtr<u8>,
) -> GuestPtr<u16> {
    GuestPtr::null()
}
