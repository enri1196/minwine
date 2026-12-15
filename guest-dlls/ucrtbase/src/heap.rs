//! `malloc` and friends on the process heap, which `_get_heap_handle`
//! returns, as in UCRT (D104). A zero-byte request becomes one byte;
//! failure sets `ENOMEM`. The C++ new handler is `_set_new_handler`'s;
//! `_callnewh` calls it for `operator new` (D178) and failed allocations
//! under `_set_new_mode(1)` retry while it returns nonzero (D104, D211).

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use nt_types::abi::Teb;

use crate::errno::{self, EINVAL, ENOMEM};
use crate::imports::{GetProcessHeap, RtlAllocateHeap, RtlFreeHeap, RtlReAllocateHeap, RtlSizeHeap};
use crate::invalid;

/// `HEAP_ZERO_MEMORY`.
const ZERO: u32 = 0x8;

static HEAP: AtomicU64 = AtomicU64::new(0);
static NEW_MODE: AtomicI32 = AtomicI32::new(0);
/// `_set_new_handler`'s handler, `int (*)(size_t)`, or 0.
static NEW_HANDLER: AtomicU64 = AtomicU64::new(0);

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    HEAP.store(GetProcessHeap(), Ordering::Relaxed);
}

pub fn heap() -> u64 {
    HEAP.load(Ordering::Relaxed)
}

/// Internal allocation: `size` bytes (at least one), or 0 with `ENOMEM`.
pub fn alloc(size: u64, zero: bool) -> u64 {
    alloc_in(errno::State::App, size, zero)
}

/// [`alloc`] with the `ENOMEM` of a failure in `state`'s `errno` (D154).
pub fn alloc_in(state: errno::State, size: u64, zero: bool) -> u64 {
    let p = crt::allocation::retry(
        || RtlAllocateHeap(heap(), if zero { ZERO } else { 0 }, size.max(1)),
        || _query_new_mode() != 0 && _callnewh(size) != 0,
    );
    if p == 0 {
        errno::set_in(state, ENOMEM);
    }
    p
}

pub fn release(p: u64) {
    if p != 0 {
        RtlFreeHeap(heap(), 0, p);
    }
}

/// `void *malloc(size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn malloc(size: u64) -> u64 {
    alloc(size, false)
}

/// `void *_malloc_base(size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn _malloc_base(size: u64) -> u64 {
    alloc(size, false)
}

/// `void *calloc(size_t count, size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn calloc(count: u64, size: u64) -> u64 {
    match count.checked_mul(size) {
        Some(n) => alloc(n, true),
        None => {
            errno::set(ENOMEM);
            0
        }
    }
}

/// `void *_calloc_base(size_t count, size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn _calloc_base(count: u64, size: u64) -> u64 {
    calloc(count, size)
}

/// `void free(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn free(block: u64) {
    release(block);
}

/// `void _free_base(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn _free_base(block: u64) {
    release(block);
}

/// `void *realloc(void *block, size_t size)`: NULL allocates; size 0 frees
/// and returns NULL; failure leaves the block alone.
#[unsafe(no_mangle)]
pub extern "C" fn realloc(block: u64, size: u64) -> u64 {
    realloc_in(errno::State::App, block, size)
}

/// [`realloc`] with the `ENOMEM` of a failure in `state`'s `errno` (D154).
pub fn realloc_in(state: errno::State, block: u64, size: u64) -> u64 {
    if block == 0 {
        return alloc_in(state, size, false);
    }
    if size == 0 {
        release(block);
        return 0;
    }
    let p = crt::allocation::retry(
        || RtlReAllocateHeap(heap(), 0, block, size),
        || _query_new_mode() != 0 && _callnewh(size) != 0,
    );
    if p == 0 {
        errno::set_in(state, ENOMEM);
    }
    p
}

/// `void *_realloc_base(void *block, size_t size)`
#[unsafe(no_mangle)]
pub extern "C" fn _realloc_base(block: u64, size: u64) -> u64 {
    realloc(block, size)
}

twin! {
    /// `size_t _msize(void *block)`
    _msize, _o__msize => msize_in(block: u64) -> u64
}

fn msize_in(st: errno::State, block: u64) -> u64 {
    if block == 0 {
        invalid::parameter_for(st);
        errno::set_in(st, EINVAL);
        return u64::MAX;
    }
    RtlSizeHeap(heap(), 0, block)
}

/// `HEAP_REALLOC_IN_PLACE_ONLY`.
const IN_PLACE_ONLY: u32 = 0x10;

/// `void *_recalloc(void *block, size_t count, size_t size)` (D865, Learn
/// "_recalloc"): `realloc` to `count * size` bytes, the bytes past the
/// block's old `_msize` zeroed. A product that overflows or exceeds
/// `_HEAP_MAXREQ` is `ENOMEM` without the handler; a size of 0 frees the
/// block and returns NULL, as `realloc`.
#[unsafe(no_mangle)]
pub extern "C" fn _recalloc(block: u64, count: u64, size: u64) -> u64 {
    let Some(n) = crt::allocation::array_bytes(count, size) else {
        errno::set(ENOMEM);
        return 0;
    };
    let old = if block == 0 { 0 } else { RtlSizeHeap(heap(), 0, block) };
    let p = realloc(block, n);
    if p != 0
        && old != u64::MAX
        && let Some((at, len)) = crt::allocation::grown(old, n)
    {
        guest_common::ptr::fill(p + at, len, 0);
    }
    p
}

/// `void *_expand(void *block, size_t size)` (D865, Learn "_expand"): the
/// block resized without moving, `HeapReAlloc` with
/// `HEAP_REALLOC_IN_PLACE_ONLY`. The heap shrinks a block in place, and
/// grows it within the room its size class leaves; past that the answer is
/// NULL with `ENOMEM` (Learn: "errno indicates the nature of the failure";
/// `ENOMEM` inferred). A NULL block is an invalid parameter (`EINVAL`); a
/// size above `_HEAP_MAXREQ` is `ENOMEM`. The block is resized in place,
/// so the new handler is never called and its twin (D154, D887) differs
/// only in the `errno` and handler it reports to.
fn expand_in(st: errno::State, block: u64, size: u64) -> u64 {
    if block == 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(n) = crt::allocation::expand_bytes(size) else {
        errno::set_in(st, ENOMEM);
        return 0;
    };
    let p = RtlReAllocateHeap(heap(), IN_PLACE_ONLY, block, n);
    if p == 0 {
        errno::set_in(st, ENOMEM);
    }
    p
}

twin! {
    /// `void *_expand(void *block, size_t size)`: see [`expand_in`].
    _expand, _o__expand => expand_in(block: u64, size: u64) -> u64
}

/// The page size.
const PAGE: u64 = 0x1000;

/// `int _resetstkoflw(void)` (D865, Learn "_resetstkoflw"): restores the
/// stack's guard page after a stack overflow; nonzero on success, 0 when
/// there is not a page of stack left above the stack limit to run in
/// (Learn's failure case). minwine commits a thread's whole stack and
/// keeps the page below it reserved (never committed), so an overflow
/// changes no page's protection and there is nothing to restore: the
/// answer is only the room left (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn _resetstkoflw() -> i32 {
    let mut here = 0u8;
    let sp = guest_common::ptr::addr_of(&mut here);
    let limit = guest_common::field!(guest_common::ptr::this_teb(), Teb.stack_limit).read();
    i32::from(sp >= limit.saturating_add(PAGE))
}

/// `intptr_t _get_heap_handle(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_heap_handle() -> u64 {
    heap()
}

/// `int _set_new_mode(int mode)`: 0 or 1; returns the previous mode.
#[unsafe(no_mangle)]
pub extern "C" fn _set_new_mode(mode: i32) -> i32 {
    if mode != 0 && mode != 1 {
        invalid::parameter();
        errno::set(EINVAL);
        return -1;
    }
    NEW_MODE.swap(mode, Ordering::Relaxed)
}

/// `int _query_new_mode(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _query_new_mode() -> i32 {
    NEW_MODE.load(Ordering::Relaxed)
}

/// `_PNH _set_new_handler(_PNH handler)`: returns the previous handler.
#[unsafe(no_mangle)]
pub extern "C" fn _set_new_handler(handler: u64) -> u64 {
    NEW_HANDLER.swap(handler, Ordering::AcqRel)
}

/// `_PNH _query_new_handler(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _query_new_handler() -> u64 {
    NEW_HANDLER.load(Ordering::Acquire)
}

/// `int _callnewh(size_t size)`: 0 when there is no new handler or it
/// returned 0, else 1 (the caller retries the allocation).
#[unsafe(no_mangle)]
pub extern "C" fn _callnewh(size: u64) -> i32 {
    let h = NEW_HANDLER.load(Ordering::Acquire);
    if h == 0 || guest_common::ptr::call1(h, size) as u32 == 0 { 0 } else { 1 }
}

/// `int _heapmin(void)`: a success stub (D182). Nothing is returned to the
/// operating system; corpus-python imports it.
#[unsafe(no_mangle)]
pub extern "C" fn _heapmin() -> i32 {
    0
}
