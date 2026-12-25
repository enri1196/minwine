//! `malloc` and friends on the process heap, which `_get_heap_handle`
//! returns, as in UCRT (D104). A zero-byte request becomes one byte;
//! failure sets `ENOMEM`. The C++ new handler is `_set_new_handler`'s;
//! `_callnewh` calls it for `operator new` (D178) and failed allocations
//! under `_set_new_mode(1)` retry while it returns nonzero (D104, D211).
//! The OS CRT state has its own new mode and handler, which its `_o_`
//! twins and every allocation made in it use (D888).

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use guest_common::ptr::GuestPtr;
use nt_types::abi::{ProcessHeapEntry, Teb};

use crate::errno::{self, EINVAL, ENOMEM};
use crate::imports::{GetProcessHeap, RtlAllocateHeap, RtlFreeHeap, RtlReAllocateHeap, RtlSizeHeap};
use crate::invalid;

/// `HEAP_ZERO_MEMORY`.
const ZERO: u32 = 0x8;

static HEAP: AtomicU64 = AtomicU64::new(0);
/// `_set_new_mode`'s mode of each CRT state ([`errno::State::index`]): the
/// OS state has its own, starting at 0 (D888, r1 `newh-*`).
static NEW_MODE: [AtomicI32; 2] = [const { AtomicI32::new(0) }; 2];
/// `_set_new_handler`'s handler, `int (*)(size_t)`, or 0, of each CRT
/// state: the OS state's starts at none (D888).
static NEW_HANDLER: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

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

/// Is `size` a `size_t`? On x86 a product of two is not always (D1150).
fn fits(size: u64) -> bool {
    size <= usize::MAX as u64
}

/// [`alloc`] in `state` (D154): a failure retries under `state`'s new mode
/// and handler and sets `ENOMEM` in its `errno` (D888).
pub fn alloc_in(state: errno::State, size: u64, zero: bool) -> u64 {
    let p = crt::allocation::retry(
        || if fits(size) { RtlAllocateHeap(heap(), if zero { ZERO } else { 0 }, size.max(1)) } else { 0 },
        || retry_in(state, size),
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

/// Whether a failed allocation of `size` bytes in `state` is tried again:
/// `state`'s new mode is 1 and its new handler returned nonzero (D888: the
/// OS state's own mode and handler, never the application's).
fn retry_in(state: errno::State, size: u64) -> bool {
    NEW_MODE[state.index()].load(Ordering::Relaxed) != 0 && callnewh_in(state, size) != 0
}

fn malloc_in(st: errno::State, size: u64) -> u64 {
    alloc_in(st, size, false)
}

twin! {
    /// `void *malloc(size_t size)`
    malloc, _o_malloc => malloc_in(size: Ptr) -> u64
}

twin! {
    /// `void *_malloc_base(size_t size)`
    _malloc_base, _o__malloc_base => malloc_in(size: Ptr) -> u64
}

fn calloc_in(st: errno::State, count: u64, size: u64) -> u64 {
    match count.checked_mul(size) {
        Some(n) => alloc_in(st, n, true),
        None => {
            errno::set_in(st, ENOMEM);
            0
        }
    }
}

twin! {
    /// `void *calloc(size_t count, size_t size)`
    calloc, _o_calloc => calloc_in(count: Ptr, size: Ptr) -> u64
}

twin! {
    /// `void *_calloc_base(size_t count, size_t size)`
    _calloc_base, _o__calloc_base => calloc_in(count: Ptr, size: Ptr) -> u64
}

/// `void free(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn free(block: Ptr) {
    let block = nt_types::wide(block);
    release(block);
}

/// `void _free_base(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn _free_base(block: Ptr) {
    let block = nt_types::wide(block);
    release(block);
}

twin! {
    /// `void *realloc(void *block, size_t size)`: NULL allocates; size 0
    /// frees and returns NULL; failure leaves the block alone.
    realloc, _o_realloc => realloc_in(block: Ptr, size: Ptr) -> u64
}

/// [`realloc`] in `state` (D154): a failure retries under `state`'s new
/// mode and handler and sets `ENOMEM` in its `errno` (D888).
pub fn realloc_in(state: errno::State, block: u64, size: u64) -> u64 {
    if block == 0 {
        return alloc_in(state, size, false);
    }
    if size == 0 {
        release(block);
        return 0;
    }
    let p = crt::allocation::retry(
        || if fits(size) { RtlReAllocateHeap(heap(), 0, block, size) } else { 0 },
        || retry_in(state, size),
    );
    if p == 0 {
        errno::set_in(state, ENOMEM);
    }
    p
}

twin! {
    /// `void *_realloc_base(void *block, size_t size)`
    _realloc_base, _o__realloc_base => realloc_in(block: Ptr, size: Ptr) -> u64
}

twin! {
    /// `size_t _msize(void *block)`
    _msize, _o__msize => msize_in(block: Ptr) -> u64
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
/// block and returns NULL, as `realloc`. Its twin (D154, D888) reports in
/// the OS state and retries under the OS new mode and handler.
fn recalloc_in(st: errno::State, block: u64, count: u64, size: u64) -> u64 {
    let Some(n) = crt::allocation::array_bytes(count, size) else {
        errno::set_in(st, ENOMEM);
        return 0;
    };
    let old = if block == 0 { 0 } else { RtlSizeHeap(heap(), 0, block) };
    let p = realloc_in(st, block, n);
    if p != 0
        && old != u64::MAX
        && let Some((at, len)) = crt::allocation::grown(old, n)
    {
        guest_common::ptr::fill(p + at, len, 0);
    }
    p
}

twin! {
    /// `void *_recalloc(void *block, size_t count, size_t size)`: see
    /// [`recalloc_in`].
    _recalloc, _o__recalloc => recalloc_in(block: Ptr, count: Ptr, size: Ptr) -> u64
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
    _expand, _o__expand => expand_in(block: Ptr, size: Ptr) -> u64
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
    i32::from(sp >= nt_types::wide(limit.saturating_add(nt_types::narrow(PAGE))))
}

/// `intptr_t _get_heap_handle(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_heap_handle() -> u64 {
    heap()
}

fn set_new_mode_in(st: errno::State, mode: i32) -> i32 {
    if mode != 0 && mode != 1 {
        return invalid::fail_in(st, -1);
    }
    NEW_MODE[st.index()].swap(mode, Ordering::Relaxed)
}

twin! {
    /// `int _set_new_mode(int mode)`: 0 or 1; returns the previous mode.
    /// The twin sets the OS state's own mode (D888).
    _set_new_mode, _o__set_new_mode => set_new_mode_in(mode: i32) -> i32
}

/// `int _query_new_mode(void)`: the application's mode.
#[unsafe(no_mangle)]
pub extern "C" fn _query_new_mode() -> i32 {
    NEW_MODE[errno::State::App.index()].load(Ordering::Relaxed)
}

fn set_new_handler_in(st: errno::State, handler: u64) -> u64 {
    NEW_HANDLER[st.index()].swap(handler, Ordering::AcqRel)
}

twin! {
    /// `_PNH _set_new_handler(_PNH handler)`: returns the previous handler.
    /// The twin sets the OS state's own handler (D888).
    _set_new_handler, _o__set_new_handler => set_new_handler_in(handler: Ptr) -> u64
}

/// `_PNH _query_new_handler(void)`: the application's handler.
#[unsafe(no_mangle)]
pub extern "C" fn _query_new_handler() -> u64 {
    NEW_HANDLER[errno::State::App.index()].load(Ordering::Acquire)
}

/// 0 when `st` has no new handler or it returned 0, else 1 (the caller
/// retries the allocation).
fn callnewh_in(st: errno::State, size: u64) -> i32 {
    let h = NEW_HANDLER[st.index()].load(Ordering::Acquire);
    if h == 0 || guest_common::ptr::cdecl::call1(h, size) as u32 == 0 { 0 } else { 1 }
}

twin! {
    /// `int _callnewh(size_t size)`: the application's handler; the twin
    /// calls only the OS state's (D888, r1 `newh-o-callnewh-app-handler`,
    /// `newh-callnewh-os-handler`).
    _callnewh, _o__callnewh => callnewh_in(size: Ptr) -> i32
}

/// `int _heapmin(void)`: a success stub (D182). Nothing is returned to the
/// operating system; corpus-python imports it.
#[unsafe(no_mangle)]
pub extern "C" fn _heapmin() -> i32 {
    0
}

/// `_HEAPOK`, `_HEAPBADNODE` (`malloc.h`).
const HEAPOK: i32 = -2;
const HEAPBADNODE: i32 = -4;

/// `int _heapchk(void)` (D892): `_HEAPOK` when the heap's validation
/// (`RtlValidateHeap`, `HeapValidate`'s) passes, else `_HEAPBADNODE`.
/// Learn's `ENOSYS` is for a heap that cannot be validated, which never
/// happens here, so no CRT state is touched and the twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn _heapchk() -> i32 {
    if crate::imports::RtlValidateHeap(heap(), 0, 0) != 0 { HEAPOK } else { HEAPBADNODE }
}

/// `_HEAPBADBEGIN`, `_HEAPEND`, `_HEAPBADPTR` (`malloc.h`).
const HEAPBADBEGIN: i32 = -3;
const HEAPEND: i32 = -5;
const HEAPBADPTR: i32 = -6;
/// `ERROR_NO_MORE_ITEMS`.
const NO_MORE_ITEMS: u32 = 259;

/// `_HEAPINFO` (`malloc.h`).
#[repr(C)]
struct HeapInfo {
    /// `_pentry`: the block, NULL to begin.
    entry: Ptr,
    /// `_size`: its size.
    size: Ptr,
    /// `_useflag`: `_FREEENTRY` 0 or `_USEDENTRY` 1.
    used: i32,
}

/// `int _heapwalk(_HEAPINFO *entryinfo)` (D1271, Learn "_heapwalk"): the
/// block after `entryinfo`'s, `_HEAPOK`; `_HEAPEND` after the last. The
/// walk is `HeapWalk`'s over the CRT's heap, the process heap, its blocks
/// only: a segment and its uncommitted end are no blocks. A used block that
/// is none of the heap's is `_HEAPBADNODE`, a heap that cannot be begun
/// `_HEAPBADBEGIN`, a NULL argument an invalid parameter (`_HEAPBADPTR`).
#[unsafe(no_mangle)]
pub extern "C" fn _heapwalk(info: Ptr) -> i32 {
    let info = GuestPtr::<HeapInfo>::new(nt_types::wide(info));
    if info.is_null() {
        return invalid::fail(HEAPBADPTR);
    }
    let from = field!(info, HeapInfo.entry).read();
    let mut e = ProcessHeapEntry { data: from, ..Default::default() };
    if from != 0 && field!(info, HeapInfo.used).read() == 1 {
        if crate::imports::RtlValidateHeap(heap(), 0, nt_types::wide(from)) == 0 {
            return HEAPBADNODE;
        }
        e.flags = ProcessHeapEntry::BUSY;
    }
    loop {
        if crate::imports::HeapWalk(heap(), guest_common::ptr::addr_of(&mut e)) == 0 {
            return match crate::imports::GetLastError() {
                NO_MORE_ITEMS => HEAPEND,
                _ if from == 0 => HEAPBADBEGIN,
                _ => HEAPBADNODE,
            };
        }
        if e.flags & (ProcessHeapEntry::REGION | ProcessHeapEntry::UNCOMMITTED_RANGE) == 0 {
            field!(info, HeapInfo.entry).write(e.data);
            field!(info, HeapInfo.size).write(e.cb_data as Ptr);
            field!(info, HeapInfo.used).write(i32::from(e.flags & ProcessHeapEntry::BUSY != 0));
            return HEAPOK;
        }
    }
}

/// `void __std_type_info_destroy_list(__type_info_node *root)` (D892):
/// ucrtbase's own copy of vcruntime140's (D772): the list, an
/// `SLIST_HEADER`, is flushed at once and each node freed (they are
/// `malloc`'s). No CRT state: the twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_destroy_list(root: Ptr) {
    let root = nt_types::wide(root);
    let mut node = crate::imports::RtlInterlockedFlushSList(root);
    while node != 0 {
        let next = guest_common::ptr::read_ptr(node);
        release(node);
        node = next;
    }
}

/// `const char *__std_type_info_name(__std_type_info_data *data,
/// __type_info_node *root)` (D897): guest-common's core, the one
/// vcruntime140's export runs, with `malloc`'s nodes. No CRT state: the
/// twin is an alias (r3 `typeinfo-same-object-*-then-* second=same`, the
/// second call's depth change 0).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_name(data: Ptr, root: Ptr) -> u64 {
    let data = nt_types::wide(data);
    let root = nt_types::wide(root);
    guest_common::typeinfo::name(
        data,
        root,
        |n| alloc(n, false),
        release,
        |h, e| {
            crate::imports::RtlInterlockedPushEntrySList(h, e);
        },
    )
}

/// `void __std_exception_copy(const __std_exception_data *from,
/// __std_exception_data *to)` (D894): ucrtbase's own copy of
/// vcruntime140's, over the same core (`guest_common::stdexcept`), the
/// message copied with `malloc`. The twin is an alias: `malloc` reads no
/// state the OS copy owns (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_copy(from: Ptr, to: Ptr) {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    guest_common::stdexcept::copy(from, to, |n| alloc_in(errno::State::App, n, false));
}

/// `void __std_exception_destroy(__std_exception_data *data)` (D894): an
/// owned message freed, then `{NULL, false}`; the twin an alias.
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_destroy(data: Ptr) {
    let data = nt_types::wide(data);
    guest_common::stdexcept::destroy(data, release);
}
