//! Heaps: `RtlCreateHeap` and friends over `rtl::heap` (D48). The process
//! heap is created by ntdll's process initialization ([`crate::dll_main`])
//! and stored in `PEB.ProcessHeap`.
//!
//! The heaps of the process are listed in a fixed table, for
//! `RtlGetProcessHeaps`. Each heap has a recursive lock in its header,
//! taken around every operation unless the heap or the call has
//! `HEAP_NO_SERIALIZE`; `RtlLockHeap` takes it too (M6, D73).

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READWRITE};
use nt_types::{Handle, NtStatus};
use rtl::heap::{self, Heap, Memory};

use crate::ptr::{self, addr_of};
use crate::{stubs, sync};

/// Most heaps a process can have at once.
const MAX_HEAPS: usize = 64;

static HEAPS: [AtomicU64; MAX_HEAPS] = [const { AtomicU64::new(0) }; MAX_HEAPS];

/// Guest memory, with address space from `NtAllocateVirtualMemory`.
struct Guest;

impl Memory for Guest {
    fn read_u64(&self, addr: u64) -> u64 {
        ptr::read_u64(addr)
    }
    fn write_u64(&mut self, addr: u64, v: u64) {
        ptr::write_u64(addr, v)
    }
    fn zero(&mut self, addr: u64, len: u64) {
        ptr::fill(addr, len, 0)
    }
    fn copy(&mut self, dst: u64, src: u64, len: u64) {
        ptr::copy(dst, src, len)
    }
    fn reserve(&mut self, size: u64) -> Option<u64> {
        let (mut base, mut sz) = (0u64, size);
        let s = stubs::NtAllocateVirtualMemory(
            Handle::CURRENT_PROCESS.0,
            addr_of(&mut base),
            0,
            addr_of(&mut sz),
            MEM_RESERVE,
            PAGE_READWRITE,
        );
        (s == 0).then_some(base)
    }
    fn commit(&mut self, addr: u64, size: u64, execute: bool) -> bool {
        let (mut base, mut sz) = (addr, size);
        let s = stubs::NtAllocateVirtualMemory(
            Handle::CURRENT_PROCESS.0,
            addr_of(&mut base),
            0,
            addr_of(&mut sz),
            MEM_COMMIT,
            if execute { PAGE_EXECUTE_READWRITE } else { PAGE_READWRITE },
        );
        s == 0
    }
    fn release(&mut self, base: u64) {
        let (mut b, mut sz) = (base, 0u64);
        stubs::NtFreeVirtualMemory(Handle::CURRENT_PROCESS.0, addr_of(&mut b), addr_of(&mut sz), MEM_RELEASE);
    }
}

pub(crate) fn process_heap() -> u64 {
    ptr::read_u64(crate::peb() + nt_types::layout::peb::PROCESS_HEAP as u64)
}

/// Run `f` under heap `h`'s lock, unless `flags` or the heap say not to
/// serialize, or `h` is not a heap (then `f` fails on its own).
fn locked<R>(h: u64, flags: u32, f: impl FnOnce() -> R) -> R {
    let heap = Heap(h);
    if !heap.valid(&Guest) || !heap.serialized(&Guest, flags) {
        return f();
    }
    sync::lock_recursive(heap.lock_word());
    let r = f();
    sync::unlock_recursive(heap.lock_word());
    r
}

/// Allocate from the process heap; 0 on failure.
pub(crate) fn process_alloc(flags: u32, size: u64) -> u64 {
    let h = process_heap();
    locked(h, flags, || Heap(h).alloc(&mut Guest, flags, size).unwrap_or(0))
}

pub(crate) fn process_free(p: u64) {
    let h = process_heap();
    locked(h, 0, || Heap(h).free(&mut Guest, p));
}

/// A slot of the heap table being filled.
const CLAIMED: u64 = 1;

/// Create a heap and list it. 0 on failure.
pub(crate) fn create(flags: u32, reserve: u64) -> u64 {
    let Some(slot) = HEAPS.iter().find(|s| s.compare_exchange(0, CLAIMED, Ordering::AcqRel, Ordering::Relaxed).is_ok())
    else {
        return 0;
    };
    match heap::create(&mut Guest, flags, reserve) {
        Some(h) => {
            slot.store(h.0, Ordering::Release);
            h.0
        }
        None => {
            slot.store(0, Ordering::Release);
            0
        }
    }
}

/// `PVOID RtlCreateHeap(ULONG Flags, PVOID HeapBase, SIZE_T ReserveSize, SIZE_T CommitSize,
/// PVOID Lock, PRTL_HEAP_PARAMETERS Parameters)`. Heaps in caller-supplied
/// memory and caller-supplied locks are not supported.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateHeap(
    flags: u32,
    base: u64,
    reserve: u64,
    _commit: u64,
    lock: u64,
    _params: u64,
) -> u64 {
    if base != 0 || lock != 0 {
        return 0;
    }
    create(flags, reserve)
}

/// A failed allocation sets the last error to `ERROR_NOT_ENOUGH_MEMORY`,
/// as Windows' heap does.
fn or_no_memory(p: Option<u64>) -> u64 {
    p.unwrap_or_else(|| {
        crate::misc::RtlSetLastWin32ErrorAndNtStatusFromNtStatus(NtStatus::NO_MEMORY.to_raw());
        0
    })
}

/// `PVOID RtlDestroyHeap(PVOID HeapHandle)`: NULL on success, the heap
/// otherwise. The process heap cannot be destroyed.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyHeap(h: u64) -> u64 {
    if h == process_heap() {
        return h;
    }
    let Some(slot) = HEAPS.iter().find(|s| s.load(Ordering::Acquire) == h && h > CLAIMED) else { return h };
    if !Heap(h).destroy(&mut Guest) {
        return h;
    }
    slot.store(0, Ordering::Release);
    0
}

/// `PVOID RtlAllocateHeap(PVOID HeapHandle, ULONG Flags, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHeap(h: u64, flags: u32, size: u64) -> u64 {
    or_no_memory(locked(h, flags, || Heap(h).alloc(&mut Guest, flags, size)))
}

/// `BOOLEAN RtlFreeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeHeap(h: u64, flags: u32, p: u64) -> u8 {
    locked(h, flags, || Heap(h).free(&mut Guest, p)) as u8
}

/// `PVOID RtlReAllocateHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReAllocateHeap(h: u64, flags: u32, p: u64, size: u64) -> u64 {
    or_no_memory(locked(h, flags, || Heap(h).realloc(&mut Guest, flags, p, size)))
}

/// `SIZE_T RtlSizeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`:
/// `(SIZE_T)-1` for anything that is not a block of the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSizeHeap(h: u64, flags: u32, p: u64) -> u64 {
    locked(h, flags, || Heap(h).size(&Guest, p)).unwrap_or(u64::MAX)
}

/// `BOOLEAN RtlValidateHeap(PVOID HeapHandle, ULONG Flags, LPCVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateHeap(h: u64, flags: u32, p: u64) -> u8 {
    locked(h, flags, || Heap(h).validate(&Guest, p)) as u8
}

/// `BOOLEAN RtlLockHeap(PVOID HeapHandle)`: recursive, as Windows' heap
/// lock. A heap without serialization only checks the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockHeap(h: u64) -> u8 {
    let heap = Heap(h);
    if !heap.valid(&Guest) {
        return 0;
    }
    if heap.serialized(&Guest, 0) {
        sync::lock_recursive(heap.lock_word());
    }
    1
}

/// `BOOLEAN RtlUnlockHeap(PVOID HeapHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockHeap(h: u64) -> u8 {
    let heap = Heap(h);
    if !heap.valid(&Guest) {
        return 0;
    }
    (!heap.serialized(&Guest, 0) || sync::unlock_recursive(heap.lock_word())) as u8
}

/// `ULONG RtlGetProcessHeaps(ULONG NumberOfHeaps, PVOID *ProcessHeaps)`: the
/// number of heaps; up to `NumberOfHeaps` of them are stored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProcessHeaps(count: u32, out: u64) -> u32 {
    let mut n = 0u32;
    for h in HEAPS.iter().map(|s| s.load(Ordering::Acquire)).filter(|&h| h > CLAIMED) {
        if n < count {
            ptr::write_u64(out + 8 * n as u64, h);
        }
        n += 1;
    }
    n
}

/// `HEAP_INFORMATION_CLASS`.
const HEAP_COMPATIBILITY_INFORMATION: u32 = 0;
const HEAP_ENABLE_TERMINATION_ON_CORRUPTION: u32 = 1;

/// `NTSTATUS RtlQueryHeapInformation(PVOID HeapHandle, HEAP_INFORMATION_CLASS
/// HeapInformationClass, PVOID HeapInformation, SIZE_T HeapInformationLength,
/// PSIZE_T ReturnLength)`: the compatibility class only, which is 0 (a
/// standard heap: there is no low-fragmentation front end).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryHeapInformation(h: u64, class: u32, info: u64, len: u64, ret: u64) -> u32 {
    if class != HEAP_COMPATIBILITY_INFORMATION {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if !Heap(h).valid(&Guest) {
        return NtStatus::INVALID_HANDLE.to_raw();
    }
    if ret != 0 {
        ptr::write_u64(ret, 4);
    }
    if len < 4 {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    ptr::write_u32(info, 0);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlSetHeapInformation(PVOID HeapHandle, HEAP_INFORMATION_CLASS
/// HeapInformationClass, PVOID HeapInformation, SIZE_T HeapInformationLength)`:
/// termination on corruption (the heap fails closed anyway) and the
/// compatibility hints (accepted, the heap is unchanged).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetHeapInformation(h: u64, class: u32, info: u64, len: u64) -> u32 {
    match class {
        HEAP_ENABLE_TERMINATION_ON_CORRUPTION => NtStatus::SUCCESS.to_raw(),
        HEAP_COMPATIBILITY_INFORMATION => {
            if !Heap(h).valid(&Guest) {
                return NtStatus::INVALID_HANDLE.to_raw();
            }
            if len < 4 {
                return NtStatus::BUFFER_TOO_SMALL.to_raw();
            }
            match ptr::read_u32(info) {
                0 | 2 => NtStatus::SUCCESS.to_raw(),
                _ => NtStatus::INVALID_PARAMETER.to_raw(),
            }
        }
        _ => NtStatus::NOT_IMPLEMENTED.to_raw(),
    }
}
