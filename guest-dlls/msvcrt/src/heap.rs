//! msvcrt's allocations, on the process heap (D115): msvcrt keeps its own
//! state, but its blocks are process-heap blocks. Windows' msvcrt has a heap of
//! its own (`_get_heap_handle` is not `GetProcessHeap`: native run 52106714478);
//! every program that works there works here (D1418). A zero-byte request
//! becomes one byte, so it returns a distinct non-NULL block; a failed
//! `malloc`, `calloc` or `realloc` sets `ENOMEM`, after the new handler if
//! `_startupinfo.newmode` or `_set_new_mode` asks for it (D1329).

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use nt_types::Ptr;

use crt::allocation::HEAP_MAXREQ;
use crt_text::memory::{
    HeapInfo, aligned_free, aligned_malloc_in, aligned_offset_malloc_in, aligned_offset_realloc_in, aligned_realloc_in,
    expand_in, heapchk, heapwalk_in, msize_in,
};
use guest_common::ptr::{GuestPtr, cdecl};

use crate::errno::{self, EINVAL, ENOMEM};
use crate::imports::{GetProcessHeap, HeapCompact, RtlAllocateHeap, RtlFreeHeap, RtlReAllocateHeap, RtlSizeHeap};
use crate::text::Vc;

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

/// Is the heap asked for `size`? On x86 a sum or product of two can be more than
/// a `size_t`.
fn fits(size: u64) -> bool {
    size <= HEAP_MAXREQ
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

/// The usable size of `block`, or `usize::MAX` if it is not a heap block.
pub fn size(block: u64) -> u64 {
    RtlSizeHeap(heap(), 0, block)
}

pub fn release(block: u64) {
    if block != 0 {
        RtlFreeHeap(heap(), 0, block);
    }
}

/// [`_set_new_mode`]'s mode, `_startupinfo.newmode` at first, and
/// [`_set_new_handler`]'s function, `int (*)(size_t)`, 0 for none.
static NEW_MODE: AtomicI32 = AtomicI32::new(0);
static NEW_HANDLER: AtomicU64 = AtomicU64::new(0);

/// `allocate` for a program's `size` bytes: tried again while it fails and
/// the new handler, under mode 1, returns nonzero; then `ENOMEM`.
pub fn program_block(size: u64, allocate: impl FnMut() -> u64) -> u64 {
    let p = crt::allocation::retry(allocate, || {
        NEW_MODE.load(Ordering::Relaxed) != 0 && _callnewh(nt_types::narrow(size)) != 0
    });
    if p == 0 {
        errno::set(ENOMEM);
    }
    p
}

/// `int _callnewh(size_t size)`: the new handler for `operator new`: 0 when
/// there is none or it returned 0, else 1 (the caller tries again).
#[unsafe(no_mangle)]
pub extern "C" fn _callnewh(size: Ptr) -> i32 {
    let handler = NEW_HANDLER.load(Ordering::Acquire);
    i32::from(handler != 0 && cdecl::call1(handler, nt_types::wide(size)) as u32 != 0)
}

/// `_PNH _set_new_handler(_PNH handler)`: the previous handler.
pub extern "C" fn set_new_handler(handler: Ptr) -> u64 {
    NEW_HANDLER.swap(nt_types::wide(handler), Ordering::AcqRel)
}

/// `_PNH _query_new_handler(void)`
pub extern "C" fn query_new_handler() -> u64 {
    NEW_HANDLER.load(Ordering::Acquire)
}

/// `int _set_new_mode(int mode)`: the previous mode; -1 with `EINVAL` for one
/// that is neither 0 nor 1.
pub extern "C" fn set_new_mode(mode: i32) -> i32 {
    if mode != 0 && mode != 1 {
        errno::set(EINVAL);
        return -1;
    }
    NEW_MODE.swap(mode, Ordering::Relaxed)
}

/// `int _query_new_mode(void)`
pub extern "C" fn query_new_mode() -> i32 {
    NEW_MODE.load(Ordering::Relaxed)
}

// The C++ names of both widths; the others are in `exception64` and `vc6`.
cxx_name!("minwine_set_new_mode", set_new_mode);
cxx_name!("minwine_query_new_mode", query_new_mode);

/// `void *malloc(size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn malloc(size: Ptr) -> u64 {
    let size = nt_types::wide(size);
    program_block(size, || alloc(size, false))
}

/// `void *calloc(size_t count, size_t size)`: an overflowing product is
/// `ENOMEM`.
#[unsafe(no_mangle)]
pub extern "C" fn calloc(count: Ptr, size: Ptr) -> u64 {
    let count = nt_types::wide(count);
    let size = nt_types::wide(size);
    let Some(n) = count.checked_mul(size) else {
        errno::set(ENOMEM);
        return 0;
    };
    program_block(n, || alloc(n, true))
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
    program_block(size, || resize(block, size))
}

text! {
    _msize => msize_in(block: GuestPtr<u8>) -> usize;
    _expand => expand_in(block: GuestPtr<u8>, size: usize) -> GuestPtr<u8>;
    _heapwalk => heapwalk_in(entry: GuestPtr<HeapInfo>) -> i32;
    _aligned_malloc => aligned_malloc_in(size: usize, align: usize) -> GuestPtr<u8>;
    _aligned_offset_malloc => aligned_offset_malloc_in(size: usize, align: usize, offset: usize) -> GuestPtr<u8>;
    _aligned_realloc => aligned_realloc_in(block: GuestPtr<u8>, size: usize, align: usize) -> GuestPtr<u8>;
    _aligned_offset_realloc => aligned_offset_realloc_in(block: GuestPtr<u8>, size: usize, align: usize, offset: usize) -> GuestPtr<u8>;
    _aligned_free => aligned_free(block: GuestPtr<u8>);
}

/// `int _heapset(unsigned int fill)`: the heap's check, as `_heapchk`. The
/// free entries are not filled (Learn has it write `fill` over them): they
/// are the process heap's, which keeps its lists in them and which every DLL
/// shares.
#[unsafe(no_mangle)]
pub extern "C" fn _heapset(_fill: u32) -> i32 {
    heapchk()
}

/// `int _heapmin(void)`: unused memory of the heap back to the system,
/// `HeapCompact`'s work (Learn, "_heapmin": 0, or -1 when it cannot).
#[unsafe(no_mangle)]
pub extern "C" fn _heapmin() -> i32 {
    if HeapCompact(heap(), 0) == 0 && heapchk() != crt_text::memory::HEAPOK { -1 } else { 0 }
}

/// What `_malloca` writes before a block (`<malloc.h>`): the marker of one that
/// `malloc` gave, and the marker's room.
const HEAP_MARKER: u32 = 0xdddd;
const MARKER_SIZE: u64 = 2 * size_of::<Ptr>() as u64;

/// `void _freea(void *memblock)` (Learn, and the inline form in `<malloc.h>`): a
/// `_malloca` block from the heap is freed, one on the stack goes with its
/// function. NULL is ignored.
#[unsafe(no_mangle)]
pub extern "C" fn _freea(block: Ptr) {
    let block = nt_types::wide(block);
    if block == 0 {
        return;
    }
    let start = block.wrapping_sub(MARKER_SIZE);
    if GuestPtr::<u32>::new(start).read() == HEAP_MARKER {
        release(start);
    }
}
