//! msvcrt's allocations, on the process heap (D115): msvcrt keeps its own
//! state, but its blocks are process-heap blocks. Windows' msvcrt has a heap of
//! its own (`_get_heap_handle` is not `GetProcessHeap`: native run 52106714478);
//! every program that works there works here (D1418). A zero-byte request
//! becomes one byte, so it returns a distinct non-NULL block; a failed
//! `malloc`, `calloc` or `realloc` sets `ENOMEM`, after the new handler if
//! `_startupinfo.newmode` or `_set_new_mode` asks for it (D1329).

use core::sync::atomic::{AtomicI32, Ordering};

use crt::allocation::HEAP_MAXREQ;
use crt_text::memory::{
    HeapInfo, aligned_free, aligned_malloc_in, aligned_offset_malloc_in, aligned_offset_realloc_in, aligned_realloc_in,
    expand_in, heapchk, heapwalk_in, msize_in,
};
use guest_common::atomic::Atomic;
use guest_common::handle::Handle;
use guest_common::ptr::{FnPtr, GuestPtr};

use crate::errno::{self, EINVAL, ENOMEM};
use crate::imports::{GetProcessHeap, HeapCompact, RtlAllocateHeap, RtlFreeHeap, RtlReAllocateHeap};
use crate::text::Vc;

/// `HEAP_ZERO_MEMORY`.
const ZERO: u32 = 0x8;

/// `_PNH`: called with the size that could not be had; nonzero asks for another
/// attempt.
pub type NewHandler = extern "C" fn(usize) -> i32;

/// The process heap.
static HEAP: Atomic<Handle> = Atomic::zero();
/// `_set_new_mode`'s mode, `_startupinfo.newmode` at first.
static NEW_MODE: AtomicI32 = AtomicI32::new(0);
/// `_set_new_handler`'s function, NULL for none.
static NEW_HANDLER: Atomic<FnPtr<NewHandler>> = Atomic::zero();

/// Called from `DLL_PROCESS_ATTACH`, first.
pub fn init() {
    HEAP.store(GetProcessHeap());
}

/// `attempt` until it gives a block or the new handler, which only mode 1
/// asks, gives up; then `ENOMEM`.
fn try_for(size: usize, attempt: impl Fn(Handle) -> GuestPtr<u8>) -> GuestPtr<u8> {
    loop {
        // On x86 a sum or product of two can be more than the heap is asked for.
        let block = if size as u64 <= HEAP_MAXREQ { attempt(HEAP.load()) } else { GuestPtr::null() };
        if !block.is_null() {
            return block;
        }
        if NEW_MODE.load(Ordering::Relaxed) == 0 || _callnewh(size) == 0 {
            errno::set(ENOMEM);
            return block;
        }
    }
}

/// `size` bytes, at least one, zeroed if asked, or NULL with `ENOMEM`.
pub fn alloc(size: usize, zero: bool) -> GuestPtr<u8> {
    let flags = if zero { ZERO } else { 0 };
    try_for(size, |heap| RtlAllocateHeap(heap, flags, size.max(1)))
}

/// Another size for `block`, or NULL, with `block` left alone. The program's new
/// handler is not asked and `errno` not set, so a lock may be held.
pub fn resize(block: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
    RtlReAllocateHeap(HEAP.load(), 0, block, size)
}

/// Give back a block of [`alloc`]; NULL is none.
pub fn release(block: GuestPtr<u8>) {
    if !block.is_null() {
        RtlFreeHeap(HEAP.load(), 0, block);
    }
}

/// `int _callnewh(size_t size)`: the new handler for `operator new`: 0 when
/// there is none or it returned 0, else 1 (the caller tries again).
#[unsafe(no_mangle)]
pub extern "C" fn _callnewh(size: usize) -> i32 {
    let handler = NEW_HANDLER.load().get();
    handler.is_some_and(|handler| handler.call((size,)) != 0).into()
}

/// `_PNH _set_new_handler(_PNH handler)`: the previous handler.
pub extern "C" fn set_new_handler(handler: FnPtr<NewHandler>) -> FnPtr<NewHandler> {
    NEW_HANDLER.swap(handler)
}

/// `_PNH _query_new_handler(void)`
pub extern "C" fn query_new_handler() -> FnPtr<NewHandler> {
    NEW_HANDLER.load()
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
pub extern "C" fn malloc(size: usize) -> GuestPtr<u8> {
    alloc(size, false)
}

/// `void *calloc(size_t count, size_t size)`: an overflowing product is
/// `ENOMEM`.
#[unsafe(no_mangle)]
pub extern "C" fn calloc(count: usize, size: usize) -> GuestPtr<u8> {
    let Some(n) = count.checked_mul(size) else {
        errno::set(ENOMEM);
        return GuestPtr::null();
    };
    alloc(n, true)
}

/// `void free(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn free(block: GuestPtr<u8>) {
    release(block);
}

/// `void *realloc(void *block, size_t size)`: NULL allocates; size 0 frees
/// and returns NULL; failure leaves the block alone.
#[unsafe(no_mangle)]
pub extern "C" fn realloc(block: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
    if block.is_null() {
        return alloc(size, false);
    }
    if size == 0 {
        release(block);
        return GuestPtr::null();
    }
    try_for(size, |heap| RtlReAllocateHeap(heap, 0, block, size))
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
    if HeapCompact(HEAP.load(), 0) == 0 && heapchk() != crt_text::memory::HEAPOK { -1 } else { 0 }
}

/// What `_malloca` writes before a block (`<malloc.h>`): the marker of one that
/// `malloc` gave, and the marker's room.
const HEAP_MARKER: u32 = 0xdddd;
const MARKER_SIZE: usize = 2 * size_of::<usize>();

/// `void _freea(void *memblock)` (Learn, and the inline form in `<malloc.h>`): a
/// `_malloca` block from the heap is freed, one on the stack goes with its
/// function. NULL is ignored.
#[unsafe(no_mangle)]
pub extern "C" fn _freea(block: GuestPtr<u8>) {
    if block.is_null() {
        return;
    }
    let start = block.sub(MARKER_SIZE);
    if start.cast::<u32>().read() == HEAP_MARKER {
        release(start);
    }
}
