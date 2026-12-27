//! Heaps: `RtlCreateHeap` and friends over `rtl::heap` (D48). The process
//! heap is created by ntdll's process initialization ([`crate::dll_main`])
//! and stored in `PEB.ProcessHeap`.
//!
//! The heaps of the process are listed in a fixed table, for
//! `RtlGetProcessHeaps`. Each heap has a recursive lock in its header,
//! taken around every operation unless the heap or the call has
//! `HEAP_NO_SERIALIZE`; `RtlLockHeap` takes it too (M6, D73).

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{Peb, RtlHeapWalkEntry, TebBlock};
use nt_types::layout::PAGE_SIZE;
use nt_types::memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READWRITE};
use nt_types::{Handle, NtStatus};
use rtl::heap::{self, Heap, Memory, RecursiveLock};

use crate::ptr::{self, GuestPtr, GuestSlice, addr_of};
use crate::{stubs, sync};
use nt_types::{Ptr, SPtr};

/// Most heaps a process can have at once.
const MAX_HEAPS: usize = 64;

static HEAPS: [AtomicU64; MAX_HEAPS] = [const { AtomicU64::new(0) }; MAX_HEAPS];

/// Process exit has begun: a heap created from now on releases nothing
/// either (D1079).
static EXITING: AtomicBool = AtomicBool::new(false);

/// Guest memory, with address space from `NtAllocateVirtualMemory`.
pub(crate) struct Guest;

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
            nt_types::narrow(Handle::CURRENT_PROCESS.0),
            nt_types::narrow(addr_of(&mut base)),
            0,
            nt_types::narrow(addr_of(&mut sz)),
            MEM_RESERVE,
            PAGE_READWRITE,
        );
        (s == 0).then_some(base)
    }
    fn commit(&mut self, addr: u64, size: u64, execute: bool) -> bool {
        let (mut base, mut sz) = (addr, size);
        let s = stubs::NtAllocateVirtualMemory(
            nt_types::narrow(Handle::CURRENT_PROCESS.0),
            nt_types::narrow(addr_of(&mut base)),
            0,
            nt_types::narrow(addr_of(&mut sz)),
            MEM_COMMIT,
            if execute { PAGE_EXECUTE_READWRITE } else { PAGE_READWRITE },
        );
        s == 0
    }
    fn release(&mut self, base: u64) {
        let (mut b, mut sz) = (base, 0u64);
        stubs::NtFreeVirtualMemory(
            nt_types::narrow(Handle::CURRENT_PROCESS.0),
            nt_types::narrow(addr_of(&mut b)),
            nt_types::narrow(addr_of(&mut sz)),
            MEM_RELEASE,
        );
    }
    fn highest(&self) -> u64 {
        usize::MAX as u64
    }
    fn freed(&mut self, addr: u64, len: u64) {
        if cfg!(fill_freed) {
            GuestSlice::new(GuestPtr::<u64>::new(addr), len as usize / size_of::<u64>()).fill(FREED);
        }
    }
    fn reused(&mut self, addr: u64, len: u64) {
        if cfg!(fill_freed) {
            let words = GuestSlice::new(GuestPtr::<u64>::new(addr), len as usize / size_of::<u64>());
            if words.iter().any(|w| w != FREED) {
                written_after_free();
            }
        }
    }
}

/// What the test build writes over a freed block (`cargo xtask guest-dlls
/// --fill-freed`, D1406): the pattern of Windows' own heap checks.
const FREED: u64 = 0xFEEE_FEEE_FEEE_FEEE;

/// Somebody wrote to a block after it was freed: the process ends here, with
/// the stack of the allocation that found it. `FAST_FAIL_HEAP_METADATA_CORRUPTION`
/// (winnt.h) is what Windows' heap ends a process with.
#[cold]
fn written_after_free() -> ! {
    guest_common::log::log(&[b"heap: a freed block was written to before its reuse (D1406)"]);
    ptr::fast_fail(FAST_FAIL_HEAP_METADATA_CORRUPTION)
}

const FAST_FAIL_HEAP_METADATA_CORRUPTION: u32 = 50;

pub(crate) fn process_heap() -> u64 {
    nt_types::wide(field!(ptr::peb(), Peb.process_heap).read())
}

/// The heap's lock, in its header.
fn lock_of(heap: Heap) -> GuestPtr<RecursiveLock> {
    GuestPtr::new(heap.lock_word())
}

/// Run `f` under heap `h`'s lock, unless `flags` or the heap say not to
/// serialize, or `h` is not a heap (then `f` fails on its own).
pub(crate) fn locked<R>(h: u64, flags: u32, f: impl FnOnce() -> R) -> R {
    let heap = Heap(h);
    if !heap.valid(&Guest) || !heap.serialized(&Guest, flags) {
        return f();
    }
    sync::lock_recursive(lock_of(heap));
    let r = f();
    sync::unlock_recursive(lock_of(heap));
    r
}

/// Allocate from the process heap; 0 on failure.
/// ntdll's own blocks: heap `h` without the thread caches or the last
/// error `RtlAllocateHeap` and `RtlFreeHeap` add for the program.
fn own_alloc(h: u64, flags: u32, size: u64) -> u64 {
    locked(h, flags, || Heap(h).alloc(&mut Guest, flags, size).unwrap_or(0))
}

fn own_free(h: u64, flags: u32, p: u64) {
    locked(h, flags, || Heap(h).free(&mut Guest, p));
}

// ntdll.dll's ProcessHeap, SecretHeap and HeapBlock over its own heap, and
// its VirtualRegion (D682 items 1 and 2).
guest_common::process_heap!(own_alloc, own_free);
guest_common::virtual_memory!(stubs::NtAllocateVirtualMemory, stubs::NtFreeVirtualMemory);

/// A slot of the heap table being filled, or whose heap is being destroyed.
const CLAIMED: u64 = 1;

/// Create a heap and list it. 0 on failure.
pub(crate) fn create(flags: u32, reserve: u64) -> u64 {
    let Some(slot) = HEAPS.iter().find(|s| s.compare_exchange(0, CLAIMED, Ordering::AcqRel, Ordering::Relaxed).is_ok())
    else {
        return 0;
    };
    match heap::create(&mut Guest, flags, reserve) {
        Some(h) => {
            if EXITING.load(Ordering::Relaxed) {
                h.begin_exit(&mut Guest);
            }
            slot.store(h.0, Ordering::Release);
            h.0
        }
        None => {
            slot.store(0, Ordering::Release);
            0
        }
    }
}

/// `reserve` bytes for a thread's stack, all committed but the lowest page
/// (userproc.rs, D795): where they are.
pub(crate) fn commit_stack(reserve: u64, zero_bits: Ptr) -> Result<u64, u32> {
    let allocate = |mut base: u64, mut size: u64, kind: u32| {
        let s = stubs::NtAllocateVirtualMemory(
            nt_types::narrow(Handle::CURRENT_PROCESS.0),
            nt_types::narrow(addr_of(&mut base)),
            zero_bits,
            nt_types::narrow(addr_of(&mut size)),
            kind,
            PAGE_READWRITE,
        );
        if s == 0 { Ok(base) } else { Err(s) }
    };
    let base = allocate(0, reserve, MEM_RESERVE)?;
    allocate(base + PAGE_SIZE, reserve - PAGE_SIZE, MEM_COMMIT).inspect_err(|_| {
        free_stack(base);
    })?;
    Ok(base)
}

/// Release the stack at `base`.
pub(crate) fn free_stack(mut base: u64) -> u32 {
    let mut size = 0u64;
    stubs::NtFreeVirtualMemory(
        nt_types::narrow(Handle::CURRENT_PROCESS.0),
        nt_types::narrow(addr_of(&mut base)),
        nt_types::narrow(addr_of(&mut size)),
        MEM_RELEASE,
    )
}

/// Is `p` a block of the process heap? Read only as far as it can be one.
pub(crate) fn is_heap_block(p: u64) -> bool {
    let h = process_heap();
    p != 0 && locked(h, 0, || Heap(h).validate(&Guest, p))
}

/// The heaps of the process.
pub(crate) fn heaps() -> impl Iterator<Item = u64> {
    HEAPS.iter().map(|s| s.load(Ordering::Acquire)).filter(|&h| h > CLAIMED)
}

/// Process exit has begun and the other threads are gone: from now on no
/// heap releases a block (D1079). A DLL's destructors may then read or free
/// a block another of them freed.
pub(crate) fn begin_exit() {
    EXITING.store(true, Ordering::Relaxed);
    for h in heaps() {
        Heap(h).begin_exit(&mut Guest);
    }
}

/// `PVOID RtlCreateHeap(ULONG Flags, PVOID HeapBase, SIZE_T ReserveSize, SIZE_T CommitSize,
/// PVOID Lock, PRTL_HEAP_PARAMETERS Parameters)`. Heaps in caller-supplied
/// memory and caller-supplied locks are not supported.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateHeap(
    flags: u32,
    base: Ptr,
    reserve: Ptr,
    _commit: Ptr,
    lock: Ptr,
    _params: Ptr,
) -> u64 {
    let base = nt_types::wide(base);
    let reserve = nt_types::wide(reserve);
    let _commit = nt_types::wide(_commit);
    let lock = nt_types::wide(lock);
    let _params = nt_types::wide(_params);
    if base != 0 || lock != 0 {
        return 0;
    }
    create(flags, reserve)
}

/// A failed allocation: `STATUS_NO_MEMORY` raised when the heap or the call
/// has `HEAP_GENERATE_EXCEPTIONS` (Learn, "HeapAlloc" and "HeapReAlloc"),
/// else 0 with the last error `ERROR_NOT_ENOUGH_MEMORY`, as Windows' heap
/// does. Called without the heap's lock: the program's handler runs, and may
/// allocate or never return.
#[cold]
fn no_memory(raises: bool) -> u64 {
    if raises {
        crate::except::RtlRaiseStatus(NtStatus::NO_MEMORY.to_raw());
    }
    crate::misc::RtlSetLastWin32ErrorAndNtStatusFromNtStatus(NtStatus::NO_MEMORY.to_raw());
    0
}

/// `PVOID RtlDestroyHeap(PVOID HeapHandle)`: NULL on success, the heap
/// otherwise. The process heap cannot be destroyed.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyHeap(h: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    if h == process_heap() {
        return h;
    }
    // Claimed first: a thread ended in the middle leaves no slot naming
    // memory it released, which `begin_exit` would touch.
    let claim = |s: &&AtomicU64| s.compare_exchange(h, CLAIMED, Ordering::AcqRel, Ordering::Relaxed).is_ok();
    let Some(slot) = HEAPS.iter().find(|s| h > CLAIMED && claim(s)) else { return h };
    if !Heap(h).destroy(&mut Guest) {
        slot.store(h, Ordering::Release);
        return h;
    }
    slot.store(0, Ordering::Release);
    0
}

/// `PVOID RtlAllocateHeap(PVOID HeapHandle, ULONG Flags, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHeap(h: SPtr, flags: u32, size: Ptr) -> u64 {
    let h = nt_types::wide_s(h);
    let size = nt_types::wide(size);
    if let Some(p) = cache_alloc(h, flags, size) {
        return p;
    }
    locked(h, flags, || Heap(h).alloc(&mut Guest, flags, size))
        .unwrap_or_else(|| no_memory(Heap(h).raises(&Guest, flags)))
}

/// `BOOLEAN RtlFreeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeHeap(h: SPtr, flags: u32, p: Ptr) -> u8 {
    let h = nt_types::wide_s(h);
    let p = nt_types::wide(p);
    if cache_free(h, p) {
        return 1;
    }
    locked(h, flags, || Heap(h).free(&mut Guest, p)) as u8
}

// ------------------------------------------------ the thread caches (D393)
//
// Each thread keeps, for the process heap only, a few free blocks of each
// small class (at most 1 KiB with the header): an allocation pops one and
// a free pushes one without the heap's lock, so threads that allocate at
// the same time stop serializing on it. The cache refills and empties in
// batches under the lock. Its blocks are `CACHED` in the heap's own
// headers: free for every heap operation, on no free list. The cache is
// the thread's (its TEB holds it): only the thread itself touches it.

/// Blocks a class of one thread's cache holds at most.
const CACHE_CAP: u64 = 16;
/// Blocks a refill takes and a full class gives back under the lock.
const CACHE_BATCH: u64 = 8;
/// The bytes one thread's cache holds at most, headers included: a
/// thread that frees much more than it allocates gives the rest back.
const CACHE_BUDGET: u64 = 64 << 10;
/// The small classes, by index (2 to 64 are used).
const CACHE_CLASSES: usize = 65;

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A class of a thread's cache: its first cached block (the blocks link
    /// through [`Heap::link_word`]) and how many it holds.
    #[repr(C)]
    struct CacheClass {
        head: u64 = 0,
        count: u64 = 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 1056, no_padding)]
    /// A thread's cache: the heap, the bytes it holds, then a head and a count
    /// per class. A process-heap block (made zeroed) a program can see in a
    /// heap walk, so its 1056 bytes stay (D688 rule 3); only its thread
    /// touches it, through field projections.
    #[repr(C)]
    struct HeapCache {
        heap: u64 = 0,
        held: u64 = 8,
        classes: [CacheClass; CACHE_CLASSES] = 16,
    }
}

type CachePtr = GuestPtr<HeapCache>;

/// Class `class` (below [`CACHE_CLASSES`]) of cache `c`.
fn class_in(c: CachePtr, class: usize) -> GuestPtr<CacheClass> {
    field!(c, HeapCache.classes).cast::<CacheClass>().add(class)
}

/// `TebBlock.heap_cache`: the calling thread's cache, or NULL.
fn cache_slot() -> GuestPtr<u64> {
    field!(GuestPtr::<TebBlock>::new(ptr::teb()), TebBlock.heap_cache)
}

/// The calling thread's cache of heap `h`, made at its first use; NULL when
/// `h` is not the process heap or a cache cannot be made.
fn cache_of(h: u64) -> CachePtr {
    if h == 0 || h != process_heap() {
        return CachePtr::null();
    }
    let c = cache_slot().read();
    if c != 0 {
        return CachePtr::new(c);
    }
    let c = locked(h, 0, || Heap(h).alloc(&mut Guest, heap::HEAP_ZERO_MEMORY, size_of::<HeapCache>() as u64))
        .map_or(CachePtr::null(), CachePtr::new);
    if !c.is_null() {
        field!(c, HeapCache.heap).write(h);
        cache_slot().write(c.addr());
    }
    c
}

/// An allocation from the thread's cache, refilled under the lock when its
/// class is empty; `None` sends the call to the locked path (not the
/// process heap, flags the cache does not serve, a size past the small
/// classes, or a heap with no block to give).
fn cache_alloc(h: u64, flags: u32, size: u64) -> Option<u64> {
    if flags & !(heap::HEAP_ZERO_MEMORY | heap::HEAP_NO_SERIALIZE | heap::HEAP_GENERATE_EXCEPTIONS) != 0 {
        return None;
    }
    let class = Heap::cache_class(size)?;
    let c = cache_of(h);
    if c.is_null() {
        return None;
    }
    let k = class_in(c, class);
    let (head_at, count_at, held) =
        (field!(k, CacheClass.head), field!(k, CacheClass.count), field!(c, HeapCache.held));
    let bytes = Heap::class_bytes(class);
    let mut head = head_at.read();
    if head == 0 {
        let (taken, n) = locked(h, 0, || Heap(h).cache_take(&mut Guest, class, CACHE_BATCH));
        if n == 0 {
            return None;
        }
        head = taken;
        count_at.write(n);
        held.write(held.read() + n * bytes);
    }
    head_at.write(ptr::read_u64(Heap::link_word(head)));
    count_at.write(count_at.read() - 1);
    held.write(held.read() - bytes);
    Some(Heap(h).cached_to_busy(&mut Guest, head, flags, size))
}

/// A free into the thread's cache: true if it took the block. Only a busy
/// small block of the process heap, swapped to cached atomically, so a
/// second free of the same block (or one racing it) fails as before. A
/// full class gives a batch back under the lock first.
fn cache_free(h: u64, p: u64) -> bool {
    if p == 0 {
        return false;
    }
    let c = cache_of(h);
    if c.is_null() {
        return false;
    }
    let Some((block, busy)) = Heap(h).cacheable(&Guest, p) else { return false };
    let class = Heap::class_of_tag(busy);
    let bytes = Heap::class_bytes(class);
    let k = class_in(c, class);
    let (head_at, count_at, held_at) =
        (field!(k, CacheClass.head), field!(k, CacheClass.count), field!(c, HeapCache.held));
    let mut count = count_at.read();
    let mut held = held_at.read();
    if count >= CACHE_CAP || held + bytes > CACHE_BUDGET {
        // Full, or over the budget: a batch of this class goes back first;
        // with none of this class to give, the block goes the locked way.
        if count == 0 {
            return false;
        }
        let n = count.min(CACHE_BATCH);
        let rest = locked(h, 0, || Heap(h).cache_give(&mut Guest, head_at.read(), n));
        head_at.write(rest);
        count -= n;
        held -= n * bytes;
        if held + bytes > CACHE_BUDGET {
            count_at.write(count);
            held_at.write(held);
            return false;
        }
    }
    if !ptr::cas_u64(Heap::tag_word(block), busy, Heap::cached_tag(busy)) {
        count_at.write(count);
        held_at.write(held);
        return false;
    }
    Heap::freed(&mut Guest, block, class);
    // `p` is the block's first user word: its link in the cache.
    ptr::write_u64(Heap::link_word(block), head_at.read());
    head_at.write(block);
    count_at.write(count + 1);
    held_at.write(held + bytes);
    true
}

/// Give the calling thread's cache back to its heap, and the cache's own
/// memory: when the thread exits (after its DLL detach notifications and
/// FLS callbacks, which may still free).
pub(crate) fn cache_flush() {
    let c = CachePtr::new(cache_slot().read());
    if c.is_null() {
        return;
    }
    let h = field!(c, HeapCache.heap).read();
    cache_slot().write(0);
    locked(h, 0, || {
        for class in 0..CACHE_CLASSES {
            let head = field!(class_in(c, class), CacheClass.head).read();
            Heap(h).cache_give(&mut Guest, head, u64::MAX);
        }
        Heap(h).free(&mut Guest, c.addr())
    });
}

/// `PVOID RtlReAllocateHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReAllocateHeap(h: SPtr, flags: u32, p: Ptr, size: Ptr) -> u64 {
    let h = nt_types::wide_s(h);
    let p = nt_types::wide(p);
    let size = nt_types::wide(size);
    // Only for a block of the heap: a pointer that is none is no lack of
    // memory.
    let of_heap = || locked(h, flags, || Heap(h).size(&Guest, p)).is_some();
    locked(h, flags, || Heap(h).realloc(&mut Guest, flags, p, size))
        .unwrap_or_else(|| no_memory(Heap(h).raises(&Guest, flags) && of_heap()))
}

/// `SIZE_T RtlSizeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`:
/// `(SIZE_T)-1` for anything that is not a block of the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSizeHeap(h: SPtr, flags: u32, p: Ptr) -> u64 {
    let h = nt_types::wide_s(h);
    let p = nt_types::wide(p);
    locked(h, flags, || Heap(h).size(&Guest, p)).unwrap_or(u64::MAX)
}

/// `ULONG RtlMultipleAllocateHeap(PVOID HeapHandle, ULONG Flags, SIZE_T Size,
/// ULONG Count, PVOID *Array)`: how many blocks there are in `Array`; the
/// first failure ends it (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultipleAllocateHeap(h: SPtr, flags: u32, size: Ptr, count: u32, array: Ptr) -> u32 {
    let array = GuestPtr::<Ptr>::new(nt_types::wide(array));
    for i in 0..count {
        match RtlAllocateHeap(h, flags, size) {
            0 => return i,
            p => array.add(i as usize).write(nt_types::narrow(p)),
        }
    }
    count
}

/// `ULONG RtlMultipleFreeHeap(PVOID HeapHandle, ULONG Flags, ULONG Count, PVOID
/// *Array)`: how many blocks were freed; the first failure ends it (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultipleFreeHeap(h: SPtr, flags: u32, count: u32, array: Ptr) -> u32 {
    let array = GuestPtr::<Ptr>::new(nt_types::wide(array));
    (0..count).find(|&i| RtlFreeHeap(h, flags, array.add(i as usize).read()) == 0).unwrap_or(count)
}

/// `BOOLEAN RtlValidateHeap(PVOID HeapHandle, ULONG Flags, LPCVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateHeap(h: SPtr, flags: u32, p: Ptr) -> u8 {
    let h = nt_types::wide_s(h);
    let p = nt_types::wide(p);
    locked(h, flags, || Heap(h).validate(&Guest, p)) as u8
}

/// `BOOLEAN RtlLockHeap(PVOID HeapHandle)`: recursive, as Windows' heap
/// lock. A heap without serialization only checks the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockHeap(h: SPtr) -> u8 {
    let h = nt_types::wide_s(h);
    let heap = Heap(h);
    if !heap.valid(&Guest) {
        return 0;
    }
    if heap.serialized(&Guest, 0) {
        sync::lock_recursive(lock_of(heap));
    }
    1
}

/// [`RtlLockHeap`] of the process heap if that needs no waiting. True too
/// if there is nothing to lock.
pub(crate) fn try_lock_process_heap() -> bool {
    let heap = Heap(process_heap());
    !heap.valid(&Guest) || !heap.serialized(&Guest, 0) || sync::try_lock_recursive(lock_of(heap))
}

/// The thread that holds the process heap's lock, 0 for none.
pub(crate) fn process_heap_owner() -> u64 {
    sync::recursive_owner(lock_of(Heap(process_heap())))
}

/// `BOOLEAN RtlUnlockHeap(PVOID HeapHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockHeap(h: SPtr) -> u8 {
    let h = nt_types::wide_s(h);
    let heap = Heap(h);
    if !heap.valid(&Guest) {
        return 0;
    }
    (!heap.serialized(&Guest, 0) || sync::unlock_recursive(lock_of(heap))) as u8
}

/// `NTSTATUS RtlWalkHeap(PVOID HeapHandle, PRTL_HEAP_WALK_ENTRY Entry)`: the
/// entry after `Entry`, or the first one if its `DataAddress` is NULL;
/// `STATUS_NO_MORE_ENTRIES` at the end, which leaves `Entry` as it was. An
/// entry that is not one of the heap is `STATUS_INVALID_PARAMETER`, a handle
/// that is no heap `STATUS_INVALID_HANDLE` (both inferred). Each call takes
/// the heap's lock; a program that wants one picture of the heap holds it
/// over the walk (`HeapLock`). That does not stop other threads' small
/// allocations and frees, which their caches serve without the lock (D393):
/// such a block turns busy or free, but never moves or goes away.
#[unsafe(no_mangle)]
pub extern "system" fn RtlWalkHeap(h: SPtr, entry: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let entry = nt_types::wide(entry);
    if !Heap(h).valid(&Guest) {
        return NtStatus::INVALID_HANDLE.to_raw();
    }
    let entry = GuestPtr::<RtlHeapWalkEntry>::new(entry);
    let from = entry.read();
    match locked(h, 0, || Heap(h).walk(&Guest, &from)) {
        Ok(Some(next)) => {
            entry.write(next);
            NtStatus::SUCCESS.to_raw()
        }
        Ok(None) => NtStatus::NO_MORE_ENTRIES.to_raw(),
        Err(heap::BadEntry) => NtStatus::INVALID_PARAMETER.to_raw(),
    }
}

/// `ULONG RtlGetProcessHeaps(ULONG NumberOfHeaps, PVOID *ProcessHeaps)`: the
/// number of heaps; up to `NumberOfHeaps` of them are stored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProcessHeaps(count: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let mut n = 0u32;
    for h in heaps() {
        if n < count {
            GuestPtr::<nt_types::Ptr>::new(out).add(n as usize).write(nt_types::narrow(h));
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
pub extern "system" fn RtlQueryHeapInformation(h: Ptr, class: u32, info: Ptr, len: Ptr, ret: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let info = nt_types::wide(info);
    let len = nt_types::wide(len);
    let ret = nt_types::wide(ret);
    if class != HEAP_COMPATIBILITY_INFORMATION {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if !Heap(h).valid(&Guest) {
        return NtStatus::INVALID_HANDLE.to_raw();
    }
    if ret != 0 {
        ptr::write_ptr(ret, 4);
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
pub extern "system" fn RtlSetHeapInformation(h: Ptr, class: u32, info: Ptr, len: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let info = nt_types::wide(info);
    let len = nt_types::wide(len);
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
