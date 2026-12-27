//! `malloc` and friends on the process heap, which `_get_heap_handle`
//! returns, as in UCRT (D104). A zero-byte request becomes one byte;
//! failure sets `ENOMEM`. The C++ new handler is `_set_new_handler`'s;
//! `_callnewh` calls it for `operator new` (D178) and failed allocations
//! under `_set_new_mode(1)` retry while it returns nonzero (D104, D211).
//! The OS CRT state has its own new mode and handler, which its `_o_`
//! twins and every allocation made in it use (D888).

use core::sync::atomic::{AtomicI32, Ordering};

use crt::abi::StdExceptionData;
use crt::allocation::HEAP_MAXREQ;
use crt_text::invalid;
use crt_text::memory::{HeapInfo, expand_in, heapchk, heapwalk_in, msize_in};
use crt_text::unit::clear_units;
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::{self, FnPtr, GuestPtr};
use guest_common::typeinfo::{self, NameList, TypeInfoData};
use nt_types::abi::Teb;

use crate::errno::{self, ENOMEM, State};
use crate::imports::{
    GetProcessHeap, RtlAllocateHeap, RtlFreeHeap, RtlInterlockedFlushSList, RtlInterlockedPushEntrySList,
    RtlReAllocateHeap, RtlSizeHeap,
};

/// `HEAP_ZERO_MEMORY`.
const ZERO: u32 = 0x8;

/// `_PNH`: called with the size that could not be had; nonzero asks for another
/// attempt.
pub type NewHandler = extern "C" fn(usize) -> i32;

/// The process heap.
static HEAP: Atomic<Handle> = Atomic::zero();
/// `_set_new_mode`'s mode of each CRT state ([`State::index`]): the
/// OS state has its own, starting at 0 (D888, r1 `newh-*`).
static NEW_MODE: [AtomicI32; 2] = [const { AtomicI32::new(0) }; 2];
/// `_set_new_handler`'s handler of each CRT state: the OS state's starts at
/// none (D888).
static NEW_HANDLER: [Atomic<FnPtr<NewHandler>>; 2] = [const { Atomic::zero() }; 2];

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    HEAP.store(GetProcessHeap());
}

/// Whether the heap is asked for `size` bytes: no more than [`HEAP_MAXREQ`].
fn fits(size: usize) -> bool {
    size as u64 <= HEAP_MAXREQ
}

/// `attempt` until it gives a block or `state`'s new handler gives up; then
/// `ENOMEM` in `state` (D154, D888). `errno` is left alone until then, so a
/// handler that finds memory never sees one (D211).
fn try_in(state: State, size: usize, attempt: impl Fn(Handle) -> GuestPtr<u8>) -> GuestPtr<u8> {
    loop {
        let block = if fits(size) { attempt(HEAP.load()) } else { GuestPtr::null() };
        if !block.is_null() {
            return block;
        }
        if NEW_MODE[state.index()].load(Ordering::Relaxed) == 0 || callnewh_in(state, size) == 0 {
            errno::set_in(state, ENOMEM);
            return block;
        }
    }
}

/// `size` bytes, at least one, zeroed if asked, or NULL with `ENOMEM` in
/// `state`.
pub fn alloc_in(state: State, size: usize, zero: bool) -> GuestPtr<u8> {
    let flags = if zero { ZERO } else { 0 };
    try_in(state, size, |heap| RtlAllocateHeap(heap, flags, size.max(1)))
}

/// Give back a block of [`alloc_in`]; NULL is none.
pub fn release(block: GuestPtr<u8>) {
    if !block.is_null() {
        RtlFreeHeap(HEAP.load(), 0, block);
    }
}

fn malloc_in(st: State, size: usize) -> GuestPtr<u8> {
    alloc_in(st, size, false)
}

twin! {
    /// `void *malloc(size_t size)`
    malloc, _o_malloc => malloc_in(size: usize) -> GuestPtr<u8>
}

twin! {
    /// `void *_malloc_base(size_t size)`
    _malloc_base, _o__malloc_base => malloc_in(size: usize) -> GuestPtr<u8>
}

fn calloc_in(st: State, count: usize, size: usize) -> GuestPtr<u8> {
    let Some(n) = count.checked_mul(size) else {
        errno::set_in(st, ENOMEM);
        return GuestPtr::null();
    };
    alloc_in(st, n, true)
}

twin! {
    /// `void *calloc(size_t count, size_t size)`
    calloc, _o_calloc => calloc_in(count: usize, size: usize) -> GuestPtr<u8>
}

twin! {
    /// `void *_calloc_base(size_t count, size_t size)`
    _calloc_base, _o__calloc_base => calloc_in(count: usize, size: usize) -> GuestPtr<u8>
}

/// `void free(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn free(block: GuestPtr<u8>) {
    release(block);
}

/// `void _free_base(void *block)`
#[unsafe(no_mangle)]
pub extern "C" fn _free_base(block: GuestPtr<u8>) {
    release(block);
}

/// [`alloc_in`] for NULL; size 0 frees and gives NULL; a failure leaves the
/// block alone.
pub fn realloc_in(state: State, block: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
    if block.is_null() {
        return alloc_in(state, size, false);
    }
    if size == 0 {
        release(block);
        return GuestPtr::null();
    }
    try_in(state, size, |heap| RtlReAllocateHeap(heap, 0, block, size))
}

twin! {
    /// `void *realloc(void *block, size_t size)`: see [`realloc_in`].
    realloc, _o_realloc => realloc_in(block: GuestPtr<u8>, size: usize) -> GuestPtr<u8>
}

twin! {
    /// `void *_realloc_base(void *block, size_t size)`
    _realloc_base, _o__realloc_base => realloc_in(block: GuestPtr<u8>, size: usize) -> GuestPtr<u8>
}

twin! {
    /// `size_t _msize(void *block)`
    _msize, _o__msize => msize_in(block: GuestPtr<u8>) -> usize
}

/// `void *_recalloc(void *block, size_t count, size_t size)` (D865, Learn
/// "_recalloc"): `realloc` to `count * size` bytes, the bytes past the
/// block's old `_msize` zeroed. A product that overflows or exceeds
/// `_HEAP_MAXREQ` is `ENOMEM` without the handler; a size of 0 frees the
/// block and returns NULL, as `realloc`. Its twin (D154, D888) reports in
/// the OS state and retries under the OS new mode and handler.
fn recalloc_in(st: State, block: GuestPtr<u8>, count: usize, size: usize) -> GuestPtr<u8> {
    let Some(n) = count.checked_mul(size).filter(|&n| fits(n)) else {
        errno::set_in(st, ENOMEM);
        return GuestPtr::null();
    };
    // `usize::MAX`, for what is no block of the heap's, is more than any size.
    let old = if block.is_null() { 0 } else { RtlSizeHeap(HEAP.load(), 0, block) };
    let resized = realloc_in(st, block, n);
    if !resized.is_null() && n > old {
        clear_units(resized.add(old), n - old);
    }
    resized
}

twin! {
    /// `void *_recalloc(void *block, size_t count, size_t size)`: see
    /// [`recalloc_in`].
    _recalloc, _o__recalloc => recalloc_in(block: GuestPtr<u8>, count: usize, size: usize) -> GuestPtr<u8>
}

twin! {
    /// `void *_expand(void *block, size_t size)`: see [`crt_text::memory::expand_in`].
    _expand, _o__expand => expand_in(block: GuestPtr<u8>, size: usize) -> GuestPtr<u8>
}

/// The page size.
const PAGE: usize = 0x1000;

/// `int _resetstkoflw(void)` (D865, Learn "_resetstkoflw"): restores the
/// stack's guard page after a stack overflow; nonzero on success, 0 when
/// there is not a page of stack left above the stack limit to run in
/// (Learn's failure case). minwine commits a thread's whole stack and
/// keeps the page below it reserved (never committed), so an overflow
/// changes no page's protection and there is nothing to restore: the
/// answer is only the room left (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn _resetstkoflw() -> i32 {
    let here = GuestPtr::of(&mut 0u8);
    let limit = GuestPtr::<u8>::new(nt_types::wide(field!(ptr::this_teb(), Teb.stack_limit).read())); // raw-address: the TEB's plain field
    i32::from(here.count_from(limit) >= PAGE)
}

/// `intptr_t _get_heap_handle(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_heap_handle() -> Handle {
    HEAP.load()
}

fn set_new_mode_in(st: State, mode: i32) -> i32 {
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
    NEW_MODE[State::App.index()].load(Ordering::Relaxed)
}

fn set_new_handler_in(st: State, handler: FnPtr<NewHandler>) -> FnPtr<NewHandler> {
    NEW_HANDLER[st.index()].swap(handler)
}

twin! {
    /// `_PNH _set_new_handler(_PNH handler)`: returns the previous handler.
    /// The twin sets the OS state's own handler (D888).
    _set_new_handler, _o__set_new_handler => set_new_handler_in(handler: FnPtr<NewHandler>) -> FnPtr<NewHandler>
}

/// `_PNH _query_new_handler(void)`: the application's handler.
#[unsafe(no_mangle)]
pub extern "C" fn _query_new_handler() -> FnPtr<NewHandler> {
    NEW_HANDLER[State::App.index()].load()
}

/// 0 when `st` has no new handler or it returned 0, else 1 (the caller
/// retries the allocation).
fn callnewh_in(st: State, size: usize) -> i32 {
    let answer = NEW_HANDLER[st.index()].load().get().map_or(0, |handler| handler.call((size,)));
    i32::from(answer != 0)
}

twin! {
    /// `int _callnewh(size_t size)`: the application's handler; the twin
    /// calls only the OS state's (D888, r1 `newh-o-callnewh-app-handler`,
    /// `newh-callnewh-os-handler`).
    _callnewh, _o__callnewh => callnewh_in(size: usize) -> i32
}

/// `int _heapmin(void)`: a success stub (D182). Nothing is returned to the
/// operating system; corpus-python imports it.
#[unsafe(no_mangle)]
pub extern "C" fn _heapmin() -> i32 {
    0
}

/// `int _heapchk(void)` (D892): `_HEAPOK` when the heap's validation
/// (`RtlValidateHeap`, `HeapValidate`'s) passes, else `_HEAPBADNODE`.
/// Learn's `ENOSYS` is for a heap that cannot be validated, which never
/// happens here, so no CRT state is touched and the twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn _heapchk() -> i32 {
    heapchk()
}

/// `int _heapwalk(_HEAPINFO *entryinfo)` (D1271): see
/// [`crt_text::memory::heapwalk_in`].
#[unsafe(no_mangle)]
pub extern "C" fn _heapwalk(info: GuestPtr<HeapInfo>) -> i32 {
    heapwalk_in(State::App, info)
}

/// `void __std_type_info_destroy_list(__type_info_node *root)` (D892):
/// ucrtbase's own copy of vcruntime140's (D772): the list, an
/// `SLIST_HEADER`, is flushed at once and each node freed (they are
/// `malloc`'s). No CRT state: the twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_destroy_list(root: GuestPtr<NameList>) {
    typeinfo::free_names(RtlInterlockedFlushSList(root), |node| release(node.cast()));
}

/// `const char *__std_type_info_name(__std_type_info_data *data,
/// __type_info_node *root)` (D897): guest-common's core, the one
/// vcruntime140's export runs, with `malloc`'s nodes. No CRT state: the
/// twin is an alias (r3 `typeinfo-same-object-*-then-* second=same`, the
/// second call's depth change 0).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_name(data: GuestPtr<TypeInfoData>, root: GuestPtr<NameList>) -> GuestPtr<u8> {
    typeinfo::name(
        data,
        root,
        |size| alloc_in(State::App, size, false).cast(),
        |node| release(node.cast()),
        |list, node| {
            RtlInterlockedPushEntrySList(list, node);
        },
    )
}

/// `void __std_exception_copy(const __std_exception_data *from,
/// __std_exception_data *to)` (D894): ucrtbase's own copy of
/// vcruntime140's, over the same core (`guest_common::stdexcept`), the
/// message copied with `malloc`. The twin is an alias: `malloc` reads no
/// state the OS copy owns (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_copy(from: GuestPtr<StdExceptionData>, to: GuestPtr<StdExceptionData>) {
    guest_common::stdexcept::copy(from, to, |size| alloc_in(State::App, size, false));
}

/// `void __std_exception_destroy(__std_exception_data *data)` (D894): an
/// owned message freed, then `{NULL, false}`; the twin an alias.
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_destroy(data: GuestPtr<StdExceptionData>) {
    guest_common::stdexcept::destroy(data, release);
}
