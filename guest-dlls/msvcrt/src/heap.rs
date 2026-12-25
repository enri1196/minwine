//! msvcrt's allocations, on the process heap (D115): msvcrt keeps its own
//! state, but its blocks are process-heap blocks, as Windows' msvcrt's
//! are (`_get_heap_handle` is `GetProcessHeap`). A zero-byte request
//! becomes one byte, so it returns a distinct non-NULL block; a failed
//! `malloc`, `calloc` or `realloc` sets `ENOMEM`. `_startupinfo.newmode`
//! would call the new handler first, but msvcrt has no `_set_new_handler`
//! in this subset, so there is none to call.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use crate::errno::{self, ENOMEM};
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

/// Does a `size_t` hold `size`? On x86 a sum or product of two does not
/// always fit.
fn fits(size: u64) -> bool {
    size <= usize::MAX as u64
}

/// `size` bytes (at least one), zeroed if asked, or 0.
pub fn alloc(size: u64, zero: bool) -> u64 {
    if !fits(size) {
        return 0;
    }
    RtlAllocateHeap(heap(), if zero { ZERO } else { 0 }, size.max(1))
}

/// Grow or shrink `block`; 0 on failure, with `block` left alone.
pub fn resize(block: u64, size: u64) -> u64 {
    if !fits(size) {
        return 0;
    }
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

fn or_enomem(p: u64) -> u64 {
    if p == 0 {
        errno::set(ENOMEM);
    }
    p
}

/// `void *malloc(size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn malloc(size: Ptr) -> u64 {
    let size = nt_types::wide(size);
    or_enomem(alloc(size, false))
}

/// `void *calloc(size_t count, size_t size)`: an overflowing product is
/// `ENOMEM`.
#[unsafe(no_mangle)]
pub extern "C" fn calloc(count: Ptr, size: Ptr) -> u64 {
    let count = nt_types::wide(count);
    let size = nt_types::wide(size);
    or_enomem(count.checked_mul(size).map_or(0, |n| alloc(n, true)))
}

/// `void free(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn free(block: Ptr) {
    let block = nt_types::wide(block);
    release(block);
}

/// `void *realloc(void *block, size_t size)`: NULL allocates; size 0 frees
/// and returns NULL; failure leaves the block alone.
#[unsafe(no_mangle)]
pub extern "C" fn realloc(block: Ptr, size: Ptr) -> u64 {
    let block = nt_types::wide(block);
    let size = nt_types::wide(size);
    if block == 0 {
        return malloc(nt_types::narrow(size));
    }
    if size == 0 {
        release(block);
        return 0;
    }
    or_enomem(RtlReAllocateHeap(heap(), 0, block, size))
}
