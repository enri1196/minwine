//! Heaps: `RtlCreateHeap` and friends over `rtl::heap` (D48). The process
//! heap is created by ntdll's process initialization ([`crate::dll_main`])
//! and stored in `PEB.ProcessHeap`.
//!
//! The heaps that the program made are in a list, [`HEAPS`]. Each heap has a recursive lock in its header,
//! taken around every operation unless the heap or the call has
//! `HEAP_NO_SERIALIZE`; `RtlLockHeap` takes it too (M6, D73).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use guest_common::field;
use guest_common::handle::{HHeap, Handle};
use nt_types::NtStatus;
use nt_types::abi::{Peb, RtlCriticalSection, RtlHeapWalkEntry, TebBlock};
use nt_types::layout::PAGE_SIZE;
use nt_types::memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READWRITE};
use rtl::heap::{self, Heap, Memory, RecursiveLock};

use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::shared_list::SharedList;
use crate::{stubs, sync};

/// The heaps that the program made, in their order. The process heap comes before
/// them all and is not in it: the list's own memory comes from there.
static HEAPS: SharedList<Listed> = SharedList::new();

/// A heap of the list. It is destroyed when no one uses it because of the list.
struct Listed {
    heap: HHeap,
    /// How many [`HeldHeap`]s there are of it.
    held: AtomicU32,
    /// Someone waits to destroy it: it is not held again.
    ending: AtomicBool,
}

impl Listed {
    /// Hold it, if it stays.
    fn hold(&self) -> Option<HHeap> {
        if self.ending.load(Ordering::Relaxed) {
            return None;
        }
        self.held.fetch_add(1, Ordering::Relaxed);
        Some(self.heap)
    }

    /// Let nobody hold it from now on: is it held by nobody already?
    fn end(&self) -> bool {
        self.ending.store(true, Ordering::Relaxed);
        self.held.load(Ordering::Relaxed) == 0
    }
}

/// A heap of the process that stays while this is held, its lock taken unless it
/// has none (D1426). The lock is not waited for meanwhile, for its owner may be
/// the one that destroys the heap.
pub(crate) struct HeldHeap {
    pub heap: HHeap,
    /// Its cookie in [`HEAPS`], 0 for the process heap.
    cookie: u64,
}

impl HeldHeap {
    /// The heap after the one of `cookie` in the list, with its own cookie.
    fn next(cookie: u64) -> Option<(u64, HeldHeap)> {
        let (mut at, mut tries) = (cookie, 0);
        loop {
            let (cookie, heap) = HEAPS.after(at, Listed::hold)?;
            let Some(heap) = heap else {
                at = cookie;
                continue;
            };
            let held = Unlocked { heap, cookie };
            if try_lock(heap) {
                return Some((cookie, held.locked()));
            }
            drop(held);
            sync::pause(&mut tries);
        }
    }
}

impl Drop for HeldHeap {
    fn drop(&mut self) {
        unlock(self.heap);
        if self.cookie != 0 {
            drop(Unlocked { heap: self.heap, cookie: self.cookie });
        }
    }
}

/// A [`HeldHeap`] of the list whose lock is not taken.
struct Unlocked {
    heap: HHeap,
    cookie: u64,
}

impl Unlocked {
    fn locked(self) -> HeldHeap {
        let this = core::mem::ManuallyDrop::new(self);
        HeldHeap { heap: this.heap, cookie: this.cookie }
    }
}

impl Drop for Unlocked {
    fn drop(&mut self) {
        // The first one after `cookie - 1` is itself, for it is listed while held.
        HEAPS.after(self.cookie - 1, |listed| listed.held.fetch_sub(1, Ordering::Relaxed));
    }
}

/// Each heap of the process in turn, held.
pub(crate) fn held_heaps() -> HeldHeaps {
    HeldHeaps { last: None }
}

/// The iterator of [`held_heaps`]. It has the cookie of the last heap, 0 for the
/// process heap.
pub(crate) struct HeldHeaps {
    last: Option<u64>,
}

impl HeldHeaps {
    /// The next heap is the last one again, if it is still there.
    pub(crate) fn again(&mut self) {
        self.last = self.last.and_then(|cookie| cookie.checked_sub(1));
    }
}

impl Iterator for HeldHeaps {
    type Item = HeldHeap;

    fn next(&mut self) -> Option<HeldHeap> {
        let held = if let Some(last) = self.last {
            HeldHeap::next(last)?.1
        } else {
            let heap = process_heap();
            lock(heap);
            HeldHeap { heap, cookie: 0 }
        };
        self.last = Some(held.cookie);
        Some(held)
    }
}

/// The heaps of the process by name: another thread may destroy one at any time.
pub(crate) fn heaps() -> impl Iterator<Item = HHeap> {
    let mut at = 0;
    core::iter::once_with(process_heap).chain(core::iter::from_fn(move || {
        let (cookie, heap) = HEAPS.after(at, |listed| listed.heap)?;
        at = cookie;
        Some(heap)
    }))
}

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
        let (mut base, mut sz) = (GuestPtr::null(), size as usize);
        let s = stubs::NtAllocateVirtualMemory(
            Handle::CURRENT_PROCESS,
            GuestPtr::of(&mut base),
            0,
            GuestPtr::of(&mut sz),
            MEM_RESERVE,
            PAGE_READWRITE,
        );
        (s == NtStatus::SUCCESS).then_some(base.addr()) // raw-address: `Memory` has numbers
    }
    fn commit(&mut self, addr: u64, size: u64, execute: bool) -> bool {
        let (mut base, mut sz) = (GuestPtr::new(addr), size as usize); // raw-address: as above
        let s = stubs::NtAllocateVirtualMemory(
            Handle::CURRENT_PROCESS,
            GuestPtr::of(&mut base),
            0,
            GuestPtr::of(&mut sz),
            MEM_COMMIT,
            if execute { PAGE_EXECUTE_READWRITE } else { PAGE_READWRITE },
        );
        s == NtStatus::SUCCESS
    }
    fn release(&mut self, base: u64) {
        let (mut b, mut sz) = (GuestPtr::new(base), 0); // raw-address: as above
        stubs::NtFreeVirtualMemory(Handle::CURRENT_PROCESS, GuestPtr::of(&mut b), GuestPtr::of(&mut sz), MEM_RELEASE);
    }
    fn highest(&self) -> u64 {
        usize::MAX as u64
    }
    fn freed(&mut self, addr: u64, len: u64) {
        if cfg!(fill_freed) {
            GuestSlice::new(GuestPtr::<u64>::new(addr), len as usize / size_of::<u64>()).fill(FREED); // raw-address: `rtl`'s heap has numbers
        }
    }
    fn reused(&mut self, addr: u64, len: u64) {
        if cfg!(fill_freed) {
            let words = GuestSlice::new(GuestPtr::<u64>::new(addr), len as usize / size_of::<u64>()); // raw-address: `rtl`'s heap has numbers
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

pub(crate) fn process_heap() -> HHeap {
    HHeap::new(field!(ptr::peb(), Peb.process_heap).read())
}

/// The heap of a handle, which may be none.
fn heap(h: HHeap) -> Heap {
    Heap(h.wide()) // raw-address: `rtl`'s heap has numbers
}

/// The heap's lock, in its header.
fn lock_of(heap: Heap) -> GuestPtr<RecursiveLock> {
    GuestPtr::new(heap.lock_word()) // raw-address: `rtl`'s heap has numbers
}

/// The lock of heap `h`, if it is a heap and has `flags` that ask for one.
fn serialized(h: HHeap, flags: u32) -> Option<GuestPtr<RecursiveLock>> {
    let heap = heap(h);
    (heap.valid(&Guest) && heap.serialized(&Guest, flags)).then(|| lock_of(heap))
}

fn lock(h: HHeap) {
    if let Some(lock) = serialized(h, 0) {
        sync::lock_recursive(lock);
    }
}

/// [`lock`] if that needs no waiting. True too if there is nothing to lock.
fn try_lock(h: HHeap) -> bool {
    serialized(h, 0).is_none_or(sync::try_lock_recursive)
}

/// False if the caller does not hold the lock there is.
fn unlock(h: HHeap) -> bool {
    serialized(h, 0).is_none_or(sync::unlock_recursive)
}

/// Run `f` under heap `h`'s lock, unless `flags` or the heap say not to
/// serialize, or `h` is not a heap (then `f` fails on its own).
pub(crate) fn locked<R>(h: HHeap, flags: u32, f: impl FnOnce(Heap) -> R) -> R {
    let Some(lock) = serialized(h, flags) else { return f(heap(h)) };
    sync::lock_recursive(lock);
    let r = f(heap(h));
    sync::unlock_recursive(lock);
    r
}

/// ntdll's own blocks: heap `h` without the thread caches or the last
/// error `RtlAllocateHeap` and `RtlFreeHeap` add for the program. 0 on failure.
/// The numbers are `process_heap!`'s.
fn own_alloc(h: u64, flags: u32, size: u64) -> u64 {
    locked(HHeap::from_wide(h), flags, |heap| heap.alloc(&mut Guest, flags, size)).unwrap_or(0)
}

fn own_free(h: u64, flags: u32, p: u64) {
    locked(HHeap::from_wide(h), flags, |heap| heap.free(&mut Guest, p));
}

// ntdll.dll's ProcessHeap, SecretHeap and HeapBlock over its own heap, and
// its VirtualRegion (D682 items 1 and 2).
guest_common::process_heap!(own_alloc, own_free);
guest_common::virtual_memory!(allocate_pages, free_pages);

/// The macro's arguments are the slots of an import.
fn allocate_pages(process: u64, base: u64, zero_bits: usize, size: u64, kind: u32, protect: u32) -> u32 {
    let (base, size) = (GuestPtr::new(base), GuestPtr::new(size)); // raw-address: as above.
    stubs::NtAllocateVirtualMemory(Handle::from_wide(process), base, zero_bits, size, kind, protect).to_raw()
}

fn free_pages(process: u64, base: u64, size: u64, kind: u32) -> u32 {
    let (base, size) = (GuestPtr::new(base), GuestPtr::new(size)); // raw-address: as above.
    stubs::NtFreeVirtualMemory(Handle::from_wide(process), base, size, kind).to_raw()
}

/// Give the program `block` at `out`. If it cannot be written there, the block is
/// freed with the call's frame.
pub(crate) fn give<T>(out: GuestPtr<GuestPtr<T>>, block: HeapBlock) {
    let (block, ()) = ptr::keeping(block, |block| out.write(block.start()));
    let _ = block.into_raw();
}

/// Make the process heap, which the PEB names and no list has. It is said to have
/// the low-fragmentation front end from the start (native run 52290304004).
pub(crate) fn create_process_heap() -> Option<HHeap> {
    let h = create(heap::HEAP_GROWABLE, 0)?;
    heap(h).set_low_fragmentation(&mut Guest);
    Some(h)
}

/// Make a heap that is in no list yet.
fn create(flags: u32, reserve: u64) -> Option<HHeap> {
    let heap = heap::create(&mut Guest, flags, reserve)?;
    if EXITING.load(Ordering::Relaxed) {
        heap.begin_exit(&mut Guest);
    }
    Some(HHeap::from_wide(heap.0))
}

/// A thread's stack that its creator has not got yet (userproc.rs).
pub(crate) struct OwnedStack(GuestPtr<u8>);

impl OwnedStack {
    /// `reserve` bytes, all committed but the lowest page (D795).
    pub(crate) fn new(reserve: usize, zero_bits: usize) -> Result<OwnedStack, NtStatus> {
        let allocate = |at: GuestPtr<u8>, mut size: usize, kind: u32| {
            let (process, mut at) = (Handle::CURRENT_PROCESS, at.cast());
            let (start, size) = (GuestPtr::of(&mut at), GuestPtr::of(&mut size));
            match stubs::NtAllocateVirtualMemory(process, start, zero_bits, size, kind, PAGE_READWRITE) {
                NtStatus::SUCCESS => Ok(at.cast()),
                status => Err(status),
            }
        };
        let stack = OwnedStack(allocate(GuestPtr::null(), reserve, MEM_RESERVE)?);
        allocate(stack.0.add(PAGE_SIZE as usize), reserve - PAGE_SIZE as usize, MEM_COMMIT)?;
        Ok(stack)
    }

    /// Its lowest place.
    pub(crate) fn start(&self) -> GuestPtr<u8> {
        self.0
    }
}

impl Drop for OwnedStack {
    fn drop(&mut self) {
        free_stack(self.0);
    }
}

/// Release the stack at `base`.
pub(crate) fn free_stack(base: GuestPtr<u8>) -> NtStatus {
    let (mut base, mut size) = (base.cast(), 0);
    stubs::NtFreeVirtualMemory(Handle::CURRENT_PROCESS, GuestPtr::of(&mut base), GuestPtr::of(&mut size), MEM_RELEASE)
}

/// Is `p` a block of the process heap? Read only as far as it can be one.
pub(crate) fn is_heap_block<T>(p: GuestPtr<T>) -> bool {
    !p.is_null() && locked(process_heap(), 0, |heap| heap.validate(&Guest, p.addr())) // raw-address: `rtl`'s heap has numbers
}

/// Process exit has begun and the other threads are gone: from now on no
/// heap releases a block (D1079). A DLL's destructors may then read or free
/// a block another of them freed.
pub(crate) fn begin_exit() {
    EXITING.store(true, Ordering::Relaxed);
    for h in heaps() {
        heap(h).begin_exit(&mut Guest);
    }
}

/// `PVOID RtlCreateHeap(ULONG Flags, PVOID HeapBase, SIZE_T ReserveSize, SIZE_T CommitSize,
/// PVOID Lock, PRTL_HEAP_PARAMETERS Parameters)`. Heaps in caller-supplied
/// memory and caller-supplied locks are not supported.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateHeap(
    flags: u32,
    base: GuestPtr<u8>,
    reserve: usize,
    _commit: usize,
    lock: GuestPtr<RtlCriticalSection>,
    _params: GuestPtr<u8>,
) -> HHeap {
    if !base.is_null() || !lock.is_null() {
        return HHeap::NULL;
    }
    let Some(h) = create(flags, reserve as u64) else { return HHeap::NULL };
    let listed = Listed { heap: h, held: AtomicU32::new(0), ending: AtomicBool::new(false) };
    if HEAPS.add(listed).is_none() {
        heap(h).destroy(&mut Guest);
        return HHeap::NULL;
    }
    h
}

/// A failed allocation: `STATUS_NO_MEMORY` raised when the heap or the call
/// has `HEAP_GENERATE_EXCEPTIONS` (Learn, "HeapAlloc" and "HeapReAlloc"),
/// else 0 with the last error `ERROR_NOT_ENOUGH_MEMORY`, as Windows' heap
/// does. Called without the heap's lock: the program's handler runs, and may
/// allocate or never return.
#[cold]
fn no_memory(raises: bool) -> GuestPtr<u8> {
    if raises {
        crate::except::RtlRaiseStatus(NtStatus::NO_MEMORY);
    }
    crate::misc::RtlSetLastWin32ErrorAndNtStatusFromNtStatus(NtStatus::NO_MEMORY);
    GuestPtr::null()
}

/// `PVOID RtlDestroyHeap(PVOID HeapHandle)`: NULL on success, the heap
/// otherwise. The process heap cannot be destroyed.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyHeap(h: HHeap) -> HHeap {
    if h == process_heap() || !heap(h).valid(&Guest) {
        return h;
    }
    // Taken from the list first: a thread ended in the middle leaves no entry
    // naming memory it released, which `begin_exit` would touch.
    let mut tries = 0;
    while HEAPS.take(|_, listed| listed.heap == h && listed.end()).is_none() {
        // Held, or not there: another thread was quicker, or it is a heap of
        // the program's own making.
        if !heaps().any(|listed| listed == h) {
            return h;
        }
        sync::pause(&mut tries);
    }
    heap(h).destroy(&mut Guest);
    HHeap::NULL
}

/// `PVOID RtlAllocateHeap(PVOID HeapHandle, ULONG Flags, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHeap(h: HHeap, flags: u32, size: usize) -> GuestPtr<u8> {
    let size = size as u64;
    if let Some(p) = cache_alloc(h, flags, size) {
        return GuestPtr::new(p); // raw-address: `rtl`'s heap has numbers
    }
    locked(h, flags, |heap| heap.alloc(&mut Guest, flags, size))
        .map_or_else(|| no_memory(heap(h).raises(&Guest, flags)), GuestPtr::new)
}

/// `BOOLEAN RtlFreeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeHeap(h: HHeap, flags: u32, p: GuestPtr<u8>) -> u8 {
    (cache_free(h, p.addr()) || locked(h, flags, |heap| heap.free(&mut Guest, p.addr()))).into() // raw-address: `rtl`'s heap has numbers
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
    field!(ptr::this_teb().cast::<TebBlock>(), TebBlock.heap_cache)
}

/// The calling thread's cache of heap `h`, made at its first use; NULL when
/// `h` is not the process heap or a cache cannot be made.
fn cache_of(h: HHeap) -> CachePtr {
    if h.is_null() || h != process_heap() {
        return CachePtr::null();
    }
    let c = cache_slot().read();
    if c != 0 {
        return CachePtr::new(c); // raw-address: `rtl`'s heap has numbers
    }
    let c = locked(h, 0, |heap| heap.alloc(&mut Guest, heap::HEAP_ZERO_MEMORY, size_of::<HeapCache>() as u64))
        .map_or(CachePtr::null(), CachePtr::new);
    if !c.is_null() {
        field!(c, HeapCache.heap).write(h.wide()); // raw-address: the TEB's and the cache's layout have numbers
        cache_slot().write(c.addr()); // raw-address: the TEB's and the cache's layout have numbers
    }
    c
}

/// An allocation from the thread's cache, refilled under the lock when its
/// class is empty; `None` sends the call to the locked path (not the
/// process heap, flags the cache does not serve, a size past the small
/// classes, or a heap with no block to give).
fn cache_alloc(h: HHeap, flags: u32, size: u64) -> Option<u64> {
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
        let (taken, n) = locked(h, 0, |heap| heap.cache_take(&mut Guest, class, CACHE_BATCH));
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
    Some(heap(h).cached_to_busy(&mut Guest, head, flags, size))
}

/// A free into the thread's cache: true if it took the block. Only a busy
/// small block of the process heap, swapped to cached atomically, so a
/// second free of the same block (or one racing it) fails as before. A
/// full class gives a batch back under the lock first.
fn cache_free(h: HHeap, p: u64) -> bool {
    if p == 0 {
        return false;
    }
    let c = cache_of(h);
    if c.is_null() {
        return false;
    }
    let Some((block, busy)) = heap(h).cacheable(&Guest, p) else { return false };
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
        let rest = locked(h, 0, |heap| heap.cache_give(&mut Guest, head_at.read(), n));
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
    let c = CachePtr::new(cache_slot().read()); // raw-address: the TEB's and the cache's layout have numbers
    if c.is_null() {
        return;
    }
    let h = HHeap::from_wide(field!(c, HeapCache.heap).read());
    cache_slot().write(0);
    locked(h, 0, |heap| {
        for class in 0..CACHE_CLASSES {
            let head = field!(class_in(c, class), CacheClass.head).read();
            heap.cache_give(&mut Guest, head, u64::MAX);
        }
        heap.free(&mut Guest, c.addr()) // raw-address: `rtl`'s heap has numbers
    });
}

/// `PVOID RtlReAllocateHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress, SIZE_T Size)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReAllocateHeap(h: HHeap, flags: u32, p: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
    // Only for a block of the heap: a pointer that is none is no lack of
    // memory.
    let of_heap = || locked(h, flags, |heap| heap.size(&Guest, p.addr())).is_some(); // raw-address: `rtl`'s heap has numbers
    locked(h, flags, |heap| heap.realloc(&mut Guest, flags, p.addr(), size as u64)) // raw-address: `rtl`'s heap has numbers
        .map_or_else(|| no_memory(heap(h).raises(&Guest, flags) && of_heap()), GuestPtr::new)
}

/// `SIZE_T RtlSizeHeap(PVOID HeapHandle, ULONG Flags, PVOID BaseAddress)`:
/// `(SIZE_T)-1` for anything that is not a block of the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSizeHeap(h: HHeap, flags: u32, p: GuestPtr<u8>) -> usize {
    locked(h, flags, |heap| heap.size(&Guest, p.addr())).map_or(usize::MAX, |n| n as usize) // raw-address: `rtl`'s heap has numbers
}

/// `ULONG RtlMultipleAllocateHeap(PVOID HeapHandle, ULONG Flags, SIZE_T Size,
/// ULONG Count, PVOID *Array)`: how many blocks there are in `Array`; the
/// first failure ends it (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultipleAllocateHeap(
    h: HHeap,
    flags: u32,
    size: usize,
    count: u32,
    array: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    for i in 0..count {
        let to = array.add(i as usize);
        // Bad memory raises its exception before there is a block to lose.
        to.probe_write();
        let p = RtlAllocateHeap(h, flags, size);
        if p.is_null() {
            return i;
        }
        to.write(p);
    }
    count
}

/// `ULONG RtlMultipleFreeHeap(PVOID HeapHandle, ULONG Flags, ULONG Count, PVOID
/// *Array)`: how many blocks were freed; the first failure ends it (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultipleFreeHeap(h: HHeap, flags: u32, count: u32, array: GuestPtr<GuestPtr<u8>>) -> u32 {
    (0..count).find(|&i| RtlFreeHeap(h, flags, array.add(i as usize).read()) == 0).unwrap_or(count)
}

/// `BOOLEAN RtlValidateHeap(PVOID HeapHandle, ULONG Flags, LPCVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateHeap(h: HHeap, flags: u32, p: GuestPtr<u8>) -> u8 {
    locked(h, flags, |heap| heap.validate(&Guest, p.addr())).into() // raw-address: `rtl`'s heap has numbers
}

/// `BOOLEAN RtlLockHeap(PVOID HeapHandle)`: recursive, as Windows' heap
/// lock. A heap without serialization only checks the heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockHeap(h: HHeap) -> u8 {
    if !heap(h).valid(&Guest) {
        return 0;
    }
    lock(h);
    1
}

/// [`RtlLockHeap`] of the process heap if that needs no waiting. True too
/// if there is nothing to lock.
pub(crate) fn try_lock_process_heap() -> bool {
    try_lock(process_heap())
}

/// The thread that holds the process heap's lock, 0 for none.
pub(crate) fn process_heap_owner() -> u64 {
    sync::recursive_owner(lock_of(heap(process_heap())))
}

/// `BOOLEAN RtlUnlockHeap(PVOID HeapHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockHeap(h: HHeap) -> u8 {
    (heap(h).valid(&Guest) && unlock(h)).into()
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
pub extern "system" fn RtlWalkHeap(h: HHeap, entry: GuestPtr<RtlHeapWalkEntry>) -> NtStatus {
    if !heap(h).valid(&Guest) {
        return NtStatus::INVALID_HANDLE;
    }
    let from = entry.read();
    match locked(h, 0, |heap| heap.walk(&Guest, &from)) {
        Ok(Some(next)) => {
            entry.write(next);
            NtStatus::SUCCESS
        }
        Ok(None) => NtStatus::NO_MORE_ENTRIES,
        Err(heap::BadEntry) => NtStatus::INVALID_PARAMETER,
    }
}

/// `ULONG RtlGetProcessHeaps(ULONG NumberOfHeaps, PVOID *ProcessHeaps)`: the
/// number of heaps; up to `NumberOfHeaps` of them are stored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProcessHeaps(count: u32, out: GuestPtr<HHeap>) -> u32 {
    let mut n = 0u32;
    for h in heaps() {
        if n < count {
            out.add(n as usize).write(h);
        }
        n += 1;
    }
    n
}

/// `HEAP_INFORMATION_CLASS`.
const HEAP_COMPATIBILITY_INFORMATION: u32 = 0;
const HEAP_ENABLE_TERMINATION_ON_CORRUPTION: u32 = 1;

/// The low-fragmentation heap, of `HeapCompatibilityInformation`.
const LOW_FRAGMENTATION: u32 = 2;

/// `NTSTATUS RtlQueryHeapInformation(PVOID HeapHandle, HEAP_INFORMATION_CLASS
/// HeapInformationClass, PVOID HeapInformation, SIZE_T HeapInformationLength,
/// PSIZE_T ReturnLength)`: the compatibility class: 2 for the process heap and one
/// that was set to it, 0 for another (native run 52290304004); and 1 for the
/// class of termination on corruption, set or not (native run 52296322397).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryHeapInformation(
    h: HHeap,
    class: u32,
    info: GuestPtr<u8>,
    len: usize,
    ret: GuestPtr<usize>,
) -> NtStatus {
    if !matches!(class, HEAP_COMPATIBILITY_INFORMATION | HEAP_ENABLE_TERMINATION_ON_CORRUPTION) {
        return NtStatus::INVALID_PARAMETER;
    }
    if !heap(h).valid(&Guest) {
        return NtStatus::INVALID_HANDLE;
    }
    if !ret.is_null() {
        ret.write(size_of::<u32>());
    }
    if len < size_of::<u32>() {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    info.cast::<u32>().write(match class {
        HEAP_ENABLE_TERMINATION_ON_CORRUPTION => 1,
        _ if heap(h).low_fragmentation(&Guest) => LOW_FRAGMENTATION,
        _ => 0,
    });
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlSetHeapInformation(PVOID HeapHandle, HEAP_INFORMATION_CLASS
/// HeapInformationClass, PVOID HeapInformation, SIZE_T HeapInformationLength)`:
/// termination on corruption (the heap fails closed anyway) and the
/// compatibility hints (accepted, the heap is unchanged).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetHeapInformation(h: HHeap, class: u32, info: GuestPtr<u8>, len: usize) -> NtStatus {
    match class {
        HEAP_ENABLE_TERMINATION_ON_CORRUPTION => NtStatus::SUCCESS,
        HEAP_COMPATIBILITY_INFORMATION => {
            if !heap(h).valid(&Guest) {
                return NtStatus::INVALID_HANDLE;
            }
            if len < size_of::<u32>() {
                return NtStatus::BUFFER_TOO_SMALL;
            }
            // The statuses are Windows' (native run 52290304004).
            if info.cast::<u32>().read() != LOW_FRAGMENTATION {
                NtStatus::UNSUCCESSFUL
            } else if locked(h, 0, |heap| heap.set_low_fragmentation(&mut Guest)) {
                NtStatus::SUCCESS
            } else {
                NtStatus::INVALID_PARAMETER
            }
        }
        _ => NtStatus::NOT_IMPLEMENTED,
    }
}
