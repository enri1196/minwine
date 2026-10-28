//! msvcrt's allocations, on the process heap (D115): msvcrt keeps its own
//! state, but its blocks are process-heap blocks, as Windows' msvcrt's
//! are (`_get_heap_handle` is `GetProcessHeap`). `malloc` and friends are
//! not exported yet; the startup state allocates through here.

use core::sync::atomic::{AtomicU64, Ordering};

use crate::imports::{GetProcessHeap, RtlAllocateHeap, RtlFreeHeap, RtlReAllocateHeap, RtlSizeHeap};

/// `HEAP_ZERO_MEMORY`.
const ZERO: u32 = 0x8;

static HEAP: AtomicU64 = AtomicU64::new(0);

/// Called from `DLL_PROCESS_ATTACH`, first.
pub fn init() {
    HEAP.store(GetProcessHeap(), Ordering::Relaxed);
}

pub fn heap() -> u64 {
    HEAP.load(Ordering::Relaxed)
}

/// `size` bytes (at least one), zeroed if asked, or 0.
pub fn alloc(size: u64, zero: bool) -> u64 {
    RtlAllocateHeap(heap(), if zero { ZERO } else { 0 }, size.max(1))
}

/// Grow or shrink `block`; 0 on failure, with `block` left alone.
pub fn realloc(block: u64, size: u64) -> u64 {
    RtlReAllocateHeap(heap(), 0, block, size.max(1))
}

/// The usable size of `block`, or `u64::MAX` if it is not a heap block.
pub fn size(block: u64) -> u64 {
    RtlSizeHeap(heap(), 0, block)
}

pub fn release(block: u64) {
    if block != 0 {
        RtlFreeHeap(heap(), 0, block);
    }
}
