//! Heaps: `RtlCreateHeap` and friends over `rtl::heap` (D48). The process
//! heap is created by ntdll's process initialization ([`crate::dll_main`])
//! and stored in `PEB.ProcessHeap`.
//!
//! The heaps of the process are listed in a fixed table, for
//! `RtlGetProcessHeaps`. Nothing is serialized until M6 adds threads.

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE};
use nt_types::{Handle, NtStatus};
use rtl::heap::{self, Heap, Memory};

use crate::ptr::{self, addr_of};
use crate::stubs;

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
    fn commit(&mut self, addr: u64, size: u64) -> bool {
        let (mut base, mut sz) = (addr, size);
        let s = stubs::NtAllocateVirtualMemory(
            Handle::CURRENT_PROCESS.0,
            addr_of(&mut base),
            0,
            addr_of(&mut sz),
            MEM_COMMIT,
            PAGE_READWRITE,
        );
        s == 0
    }
    fn release(&mut self, base: u64) {
        let (mut b, mut sz) = (base, 0u64);
        stubs::NtFreeVirtualMemory(Handle::CURRENT_PROCESS.0, addr_of(&mut b), addr_of(&mut sz), MEM_RELEASE);
    }
}

fn process_heap() -> u64 {
    ptr::read_u64(crate::peb() + nt_types::layout::peb::PROCESS_HEAP as u64)
}

/// Allocate from the process heap; 0 on failure.
pub(crate) fn process_alloc(flags: u32, size: u64) -> u64 {
    Heap(process_heap()).alloc(&mut Guest, flags, size).unwrap_or(0)
}

pub(crate) fn process_free(p: u64) {
    Heap(process_heap()).free(&mut Guest, p);
}

/// Create a heap and list it. 0 on failure.
pub(crate) fn create(flags: u32, reserve: u64) -> u64 {
    let Some(slot) = HEAPS.iter().find(|s| s.load(Ordering::Relaxed) == 0) else { return 0 };
    match heap::create(&mut Guest, flags, reserve) {
        Some(h) => {
            slot.store(h.0, Ordering::Relaxed);
            h.0
        }
        None => 0,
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
    let Some(slot) = HEAPS.iter().find(|s| s.load(Ordering::Relaxed) == h && h != 0) else { return h };
    if !Heap(h).destroy(&mut Guest) {
        return h;
    }
    slot.store(0, Ordering::Relaxed);
    0
}

/// `PVOID RtlAllocateHeap(PVOID HeapHandle, ULONG Flags, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHeap(h: u64, flags: u32, size: u64) -> u64 {
    or_no_memory(Heap(h).alloc(&mut Guest, flags, size))
}

/// `BOOLEAN RtlFreeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeHeap(h: u64, _flags: u32, p: u64) -> u8 {
    Heap(h).free(&mut Guest, p) as u8
}

/// `PVOID RtlReAllocateHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReAllocateHeap(h: u64, flags: u32, p: u64, size: u64) -> u64 {
    or_no_memory(Heap(h).realloc(&mut Guest, flags, p, size))
}

/// `SIZE_T RtlSizeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`:
/// `(SIZE_T)-1` for anything that is not a block of the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSizeHeap(h: u64, _flags: u32, p: u64) -> u64 {
    Heap(h).size(&Guest, p).unwrap_or(u64::MAX)
}

/// `BOOLEAN RtlValidateHeap(PVOID HeapHandle, ULONG Flags, LPCVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateHeap(h: u64, _flags: u32, p: u64) -> u8 {
    Heap(h).validate(&Guest, p) as u8
}

/// `BOOLEAN RtlLockHeap(PVOID HeapHandle)`. There is one thread until M6,
/// so locking only checks the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockHeap(h: u64) -> u8 {
    Heap(h).valid(&Guest) as u8
}

/// `BOOLEAN RtlUnlockHeap(PVOID HeapHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockHeap(h: u64) -> u8 {
    Heap(h).valid(&Guest) as u8
}

/// `ULONG RtlGetProcessHeaps(ULONG NumberOfHeaps, PVOID *ProcessHeaps)`: the
/// number of heaps; up to `NumberOfHeaps` of them are stored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProcessHeaps(count: u32, out: u64) -> u32 {
    let mut n = 0u32;
    for h in HEAPS.iter().map(|s| s.load(Ordering::Relaxed)).filter(|&h| h != 0) {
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
