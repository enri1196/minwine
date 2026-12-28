//! The heap behind `RtlCreateHeap`/`RtlAllocateHeap` (plan M3, D48).
//!
//! A segregated-fit allocator with no coalescing, kept simple and bounded:
//!
//! - Every block starts with a 16-byte header: the requested size, then a
//!   tag (`MAGIC`, state, size class). User pointers are 16-byte aligned,
//!   as on Windows x64.
//! - Blocks up to [`LARGE`] bytes come from size classes: multiples of 16
//!   up to 1 KiB, then four classes per power of two up to 512 KiB. A freed
//!   block goes on its class's free list and is reused for the same class.
//!   Only when no more memory is to be had are free blocks of other sizes cut
//!   or joined for a request (D1426).
//! - New blocks are carved from segments: [`SEGMENT`] bytes of reserved
//!   address space, committed 64 KiB at a time.
//! - Larger blocks get their own reservation, on a doubly linked list so
//!   `RtlDestroyHeap` can release them.
//! - A fixed-size heap (not `HEAP_GROWABLE`, with a reserve size) is one
//!   segment of that size and has no large blocks, so requests that do not
//!   fit fail, as on Windows. Its size classes go up to [`FIXED_LARGE`] in a
//!   64-bit process.
//! - Once process exit has begun ([`Heap::begin_exit`]) nothing is released:
//!   a free or a destroy succeeds, and the memory keeps its contents (D1079).
//!
//! The heap state lives in guest memory, behind the [`Memory`] trait, so
//! ntdll runs it on guest pointers and the tests on a mock. The header has
//! room for a lock (two words, [`Heap::lock_word`]); ntdll takes it around
//! every operation unless `HEAP_NO_SERIALIZE` says not to (M6, D73).

use core::mem::{offset_of, size_of};
use core::sync::atomic::AtomicU64;

use nt_types::abi::RtlHeapWalkEntry;
use nt_types::{narrow, wide};

mod usage;
pub use usage::Usage;

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A recursive lock in two words (ntdll's `sync::lock_recursive`): the
    /// owner's thread id, with bit 0 set while threads wait, then the
    /// recursion count. The heap header holds one (its `lock` field,
    /// [`Heap::lock_word`]); ntdll's FLS and resource-satellite locks are
    /// statics of it. ntdll reaches its words only through their addresses,
    /// with atomics (the step 7 audit's §D unit 11).
    #[repr(C)]
    #[derive(Debug, Default)]
    pub struct RecursiveLock {
        pub owner: AtomicU64 = 0,
        pub count: AtomicU64 = 8,
    }
}

impl RecursiveLock {
    /// Free: no owner, no recursion.
    pub const fn new() -> RecursiveLock {
        RecursiveLock { owner: AtomicU64::new(0), count: AtomicU64::new(0) }
    }
}

/// Guest memory and address space, as the heap uses them.
pub trait Memory {
    fn read_u64(&self, addr: u64) -> u64;
    fn write_u64(&mut self, addr: u64, v: u64);
    fn zero(&mut self, addr: u64, len: u64);
    /// Copy `len` bytes; the ranges do not overlap.
    fn copy(&mut self, dst: u64, src: u64, len: u64);
    /// Reserve `size` bytes of address space (64 KiB aligned).
    fn reserve(&mut self, size: u64) -> Option<u64>;
    /// Commit `[addr, addr + size)` read-write, or read-write-execute.
    fn commit(&mut self, addr: u64, size: u64, execute: bool) -> bool;
    /// Release a reservation, given its base.
    fn release(&mut self, base: u64);
    /// The highest address of the space: no reservation can be larger, and
    /// [`Memory::reserve`] is never asked for one that is.
    fn highest(&self) -> u64;
    /// The `len` bytes of a small block's contents at `addr` were just freed.
    /// ntdll's test build overwrites them (D1406); nothing else does anything.
    fn freed(&mut self, _addr: u64, _len: u64) {}
    /// The `len` bytes at `addr`, which [`Memory::freed`] was told about, are
    /// about to be handed out: nobody may have written to them since.
    fn reused(&mut self, _addr: u64, _len: u64) {}
}

pub const HEAP_NO_SERIALIZE: u32 = 0x1;
pub const HEAP_GROWABLE: u32 = 0x2;
pub const HEAP_GENERATE_EXCEPTIONS: u32 = 0x4;
pub const HEAP_ZERO_MEMORY: u32 = 0x8;
pub const HEAP_REALLOC_IN_PLACE_ONLY: u32 = 0x10;
pub const HEAP_CREATE_ENABLE_EXECUTE: u32 = 0x0004_0000;

/// Size of the first segment's reservation.
pub const SEGMENT: u64 = 4 << 20;
/// The largest reservation a later segment doubles to (D826): each later
/// segment reserves twice the one before, so a heap of gigabytes has a few
/// dozen segments, not hundreds, and the ownership check that walks them
/// on every free stays short. Only `COMMIT_STEP`s in use are committed.
pub const MAX_SEGMENT: u64 = 256 << 20;
/// The largest block served from a size class.
pub const LARGE: u64 = 512 << 10;
/// The largest block, header included, of a fixed-size heap in a 64-bit
/// process: "slightly less than 1,024 KB" (Learn, `HeapCreate`); run r1 has one
/// of half a megabyte and a bit (D1400), and that the slight difference is a
/// page is inferred. In a 32-bit process it is [`LARGE`].
pub const FIXED_LARGE: u64 = (1 << 20) - 0x1000;
/// Requests above this fail (`MAXIMUM_ALLOCATION` on a 64-bit Windows is
/// about the address space; this bounds the guest's single requests).
pub const MAX_REQUEST: u64 = 1 << 40;
const COMMIT_STEP: u64 = 0x1_0000;
const MAGIC: u64 = 0x4D57_4842; // "MWHB"
const HEAP_MAGIC: u64 = 0x0130_5041_4548_574D; // "MWHEAP0\x01"

const BUSY: u64 = 1;
const FREE: u64 = 2;
const LARGE_BUSY: u64 = 3;
/// In a thread's cache (D393): free as far as every heap operation is
/// concerned, but on no free list of the heap; its first user word links
/// the cache's list.
const CACHED: u64 = 4;

/// The smallest block, header included.
const MIN_BLOCK: u64 = 32;
/// Small classes: 16 * n bytes for n in 2..=64, index n.
const SMALL_MAX: u64 = 1024;
/// Then 4 classes per power of two from 2^10 to 2^20; those above 2^19 are
/// a fixed-size heap's.
const CLASSES: usize = 65 + 10 * 4;

nt_types::abi_struct! {
    #[layout(size = 928, no_padding)]
    /// The heap header, at the heap's base: the heap handle is its address
    /// (D688 rule 4), and it lies in memory the program can reach and other
    /// threads touch. Reached by address only, word by word through
    /// [`Memory`], at offsets this struct supplies (D688 rule 1): never built
    /// in Rust.
    #[allow(dead_code)]
    #[repr(C)]
    struct HeapHeader {
        magic: u64 = 0,
        flags: u64 = 8,
        /// Segments after the first: a list through each segment's first
        /// word ([`SegmentHeader::next`]).
        segments: u64 = 16,
        bump: u64 = 24,
        committed: u64 = 32,
        segment_end: u64 = 40,
        large: u64 = 48,
        /// How far blocks were carved in the first segment, once a later one
        /// is current (the current segment's is `bump`).
        first_used: u64 = 56,
        /// The heap lock: a [`RecursiveLock`] (ntdll's).
        lock: RecursiveLock = 64,
        /// One free list per size class.
        free: [u64; CLASSES] = 80,
        /// The layout sequence (D393): odd while the segment list or the
        /// current segment changes, so [`Heap::cacheable`] can check ownership
        /// without the lock; odd for good once process exit has begun (D1079).
        layout: u64 = 920,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// Every block's header, before the user pointer: the requested size
    /// (what `HeapSize` returns), then the tag (`MAGIC`, state, size class),
    /// which a thread cache swaps atomically (D393). Its 16 bytes are part of
    /// every block a program can walk (D688 rule 3). Reached by address only
    /// (D688 rule 1): never built in Rust.
    #[allow(dead_code)]
    #[repr(C)]
    struct BlockHeader {
        size: u64 = 0,
        tag: u64 = 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A later segment's header, at its base, before its blocks. Reached by
    /// address only (D688 rule 1): never built in Rust.
    #[allow(dead_code)]
    #[repr(C)]
    struct SegmentHeader {
        /// The next older segment, or 0.
        next: u64 = 0,
        /// The reservation's size.
        size: u64 = 8,
        /// How far blocks were carved, once it is not current.
        carved: u64 = 16,
        _unused: u64 = 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A large block's own header, at its reservation's base, before its
    /// [`BlockHeader`]: the heap's doubly linked list of large blocks.
    /// Reached by address only (D688 rule 1): never built in Rust.
    #[allow(dead_code)]
    #[repr(C)]
    struct LargeHeader {
        next: u64 = 0,
        prev: u64 = 8,
        /// The reservation's size.
        reservation: u64 = 16,
        _unused: u64 = 24,
    }
}

const HEADER: u64 = size_of::<BlockHeader>() as u64;
const H_SIZE: u64 = size_of::<HeapHeader>() as u64;
/// Where blocks start in the first segment.
const FIRST_BLOCK: u64 = H_SIZE.next_multiple_of(HEADER);
const SEGMENT_HEADER: u64 = size_of::<SegmentHeader>() as u64;
const LARGE_HEADER: u64 = size_of::<LargeHeader>() as u64;

/// A field of [`HeapHeader`], for [`Heap::get`] and [`Heap::set`]: its
/// offset, which only the struct supplies.
#[derive(Clone, Copy)]
struct HeapField(usize);

const H_MAGIC: HeapField = HeapField(offset_of!(HeapHeader, magic));
const H_FLAGS: HeapField = HeapField(offset_of!(HeapHeader, flags));
const H_SEGMENTS: HeapField = HeapField(offset_of!(HeapHeader, segments));
const H_BUMP: HeapField = HeapField(offset_of!(HeapHeader, bump));
const H_COMMITTED: HeapField = HeapField(offset_of!(HeapHeader, committed));
const H_SEGMENT_END: HeapField = HeapField(offset_of!(HeapHeader, segment_end));
const H_LARGE: HeapField = HeapField(offset_of!(HeapHeader, large));
const H_FIRST_USED: HeapField = HeapField(offset_of!(HeapHeader, first_used));
const H_LAYOUT: HeapField = HeapField(offset_of!(HeapHeader, layout));

/// The free list of `class`: an element of [`HeapHeader`]'s `free`.
fn free_list(class: usize) -> HeapField {
    HeapField(offset_of!(HeapHeader, free) + class * size_of::<u64>())
}

/// The class of a block of `total` bytes (header included, a multiple of
/// 16): its index and size.
fn class_of(total: u64) -> (usize, u64) {
    if total <= SMALL_MAX {
        let size = total.max(MIN_BLOCK);
        return ((size / 16) as usize, size);
    }
    let k = 63 - (total - 1).leading_zeros() as u64; // 2^k < total <= 2^(k+1)
    let step = (1u64 << k) / 4;
    let size = total.next_multiple_of(step);
    let sub = (size - (1 << k)) / step; // 1..=4
    (65 + (k as usize - 10) * 4 + sub as usize - 1, size)
}

fn class_size(index: usize) -> u64 {
    if index <= 64 {
        return index as u64 * 16;
    }
    let (k, sub) = ((index - 65) / 4 + 10, (index - 65) % 4 + 1);
    (1u64 << k) + sub as u64 * ((1u64 << k) / 4)
}

fn tag(state: u64, class: usize) -> u64 {
    MAGIC << 32 | state << 16 | class as u64
}

/// The reservation of the segment after one of `newest` bytes, for a block
/// of `size`: twice `newest` up to [`MAX_SEGMENT`], or what the block needs.
fn next_segment(newest: u64, size: u64) -> u64 {
    let grown = newest.saturating_mul(2).clamp(SEGMENT, MAX_SEGMENT);
    grown.max((size + SEGMENT_HEADER).next_multiple_of(COMMIT_STEP))
}

/// Reserve a segment of `wanted` bytes, or of the half, and so on down to what a
/// block of `size` needs, for the address space may be nearly full: how many
/// they are, and where.
fn reserve_segment<M: Memory>(m: &mut M, wanted: u64, size: u64) -> Option<(u64, u64)> {
    let least = (size + SEGMENT_HEADER).next_multiple_of(COMMIT_STEP);
    let mut bytes = wanted;
    loop {
        if let Some(base) = m.reserve(bytes) {
            return Some((bytes, base));
        }
        if bytes == least {
            return None;
        }
        bytes = (bytes / 2).next_multiple_of(COMMIT_STEP).max(least);
    }
}

/// A heap at `base`, valid if its header says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heap(pub u64);

/// [`Heap::walk`] was given an entry that is not one of the heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadEntry;

/// A segment, as [`Heap::walk`] sees it.
#[derive(Clone, Copy)]
struct Segment {
    base: u64,
    /// Where its first block is.
    first: u64,
    /// Where its next block will be.
    carved: u64,
    /// The end of its committed memory.
    committed: u64,
    /// The end of its reservation.
    end: u64,
    /// 0 for the heap's first segment, then by age.
    index: u64,
}

impl Segment {
    fn entry(self) -> RtlHeapWalkEntry {
        RtlHeapWalkEntry {
            data_address: narrow(self.base),
            data_size: narrow(self.end - self.base),
            segment_index: index_byte(self.index),
            flags: RtlHeapWalkEntry::SEGMENT,
            committed_size: u32::try_from(self.committed - self.base).unwrap_or(u32::MAX),
            uncommitted_size: u32::try_from(self.end - self.committed).unwrap_or(u32::MAX),
            first_entry: narrow(self.first),
            last_entry: narrow(self.end),
            ..Default::default()
        }
    }
}

/// How far the segment at `base` is committed: whole [`COMMIT_STEP`]s up to
/// where its blocks end, which is all [`Heap::bump`] ever commits.
fn committed(base: u64, carved: u64) -> u64 {
    base + (carved - base).next_multiple_of(COMMIT_STEP)
}

/// Is the block with tag `t` busy, and its class; `None` if `t` is no tag of
/// a block in a segment.
fn small_tag(t: u64) -> Option<(bool, usize)> {
    let (state, class) = (t >> 16 & 0xFFFF, (t & 0xFFFF) as usize);
    (t >> 32 == MAGIC && matches!(state, BUSY | FREE | CACHED) && (2..CLASSES).contains(&class))
        .then_some((state == BUSY, class))
}

/// The walk entry of the block at `block` that takes `bytes`, header
/// included: busy with `busy` bytes requested, or free. An overhead or an
/// index past a byte is 255 (inferred: the field cannot say more).
fn block_entry(block: u64, bytes: u64, busy: Option<u64>, index: u64) -> RtlHeapWalkEntry {
    let size = busy.unwrap_or(bytes - HEADER);
    RtlHeapWalkEntry {
        data_address: narrow(block + HEADER),
        data_size: narrow(size),
        overhead_bytes: index_byte(bytes.saturating_sub(size)),
        segment_index: index_byte(index),
        flags: if busy.is_some() { RtlHeapWalkEntry::BUSY } else { 0 },
        ..Default::default()
    }
}

fn index_byte(n: u64) -> u8 {
    u8::try_from(n).unwrap_or(u8::MAX)
}

/// Set in the stored flags of a fixed-size heap.
const FIXED: u64 = 1 << 63;
/// Set in the stored flags of a heap that is said to have the low-fragmentation
/// front end.
const LOW_FRAGMENTATION: u64 = 1 << 62;

/// `RtlCreateHeap`: a heap in fresh memory, growable unless `flags` lacks
/// `HEAP_GROWABLE` and `reserve` is not 0 (then it is `reserve` bytes,
/// rounded up to 64 KiB). With `HEAP_CREATE_ENABLE_EXECUTE` all of its
/// memory is committed read-write-execute (D98).
pub fn create<M: Memory>(m: &mut M, flags: u32, reserve: u64) -> Option<Heap> {
    if reserve > MAX_REQUEST {
        return None;
    }
    let fixed = flags & HEAP_GROWABLE == 0 && reserve != 0;
    let size = if fixed { reserve.next_multiple_of(COMMIT_STEP) } else { SEGMENT };
    let base = reserve_within(m, size)?;
    if !m.commit(base, COMMIT_STEP, flags & HEAP_CREATE_ENABLE_EXECUTE != 0) {
        m.release(base);
        return None;
    }
    let heap = Heap(base);
    m.zero(base, H_SIZE);
    heap.set(m, H_MAGIC, HEAP_MAGIC);
    heap.set(m, H_FLAGS, flags as u64 | if fixed { FIXED } else { 0 });
    heap.set(m, H_BUMP, base + FIRST_BLOCK);
    heap.set(m, H_COMMITTED, base + COMMIT_STEP);
    heap.set(m, H_SEGMENT_END, base + size);
    Some(heap)
}

/// Reserve `size` bytes, or `None` when the address space has no room for
/// them: on x86 a request near 4 GiB passes 32 bits once the headers and the
/// rounding are added, and its low half alone would be a tiny reservation.
fn reserve_within<M: Memory>(m: &mut M, size: u64) -> Option<u64> {
    if size > m.highest() { None } else { m.reserve(size) }
}

impl Heap {
    /// The address of the heap's [`RecursiveLock`].
    pub fn lock_word(self) -> u64 {
        self.0 + offset_of!(HeapHeader, lock) as u64
    }

    /// The address of the tag of the block whose header is at `block`: the
    /// header's second word, after the requested size. A thread cache swaps
    /// it atomically (D393).
    pub fn tag_word(block: u64) -> u64 {
        block + offset_of!(BlockHeader, tag) as u64
    }

    /// The address of the requested size of the block whose header is at
    /// `block`: the header's first word.
    fn size_word(block: u64) -> u64 {
        block + offset_of!(BlockHeader, size) as u64
    }

    /// The address of the link of the cached block whose header is at
    /// `block`: its first user word, after the header, which links a
    /// thread cache's list (D393).
    pub fn link_word(block: u64) -> u64 {
        block + size_of::<BlockHeader>() as u64
    }

    /// Tell the memory that the block of `class` whose header is at `block` is
    /// free now, before its link is written (D1406).
    pub fn freed<M: Memory>(m: &mut M, block: u64, class: usize) {
        m.freed(block + HEADER, class_size(class) - HEADER);
    }

    /// Tell the memory that the free block of `class` whose header is at
    /// `block` is about to be used: all of it but the link word (D1406).
    fn reused<M: Memory>(m: &mut M, block: u64, class: usize) {
        let link = size_of::<u64>() as u64;
        m.reused(block + HEADER + link, class_size(class) - HEADER - link);
    }

    /// Must an operation with `flags` take the heap's lock? Not if the heap
    /// or the call has `HEAP_NO_SERIALIZE`.
    pub fn serialized<M: Memory>(self, m: &M, flags: u32) -> bool {
        (self.get(m, H_FLAGS) as u32 | flags) & HEAP_NO_SERIALIZE == 0
    }

    /// Must a failed operation with `flags` raise `STATUS_NO_MEMORY`? If the
    /// heap or the call has `HEAP_GENERATE_EXCEPTIONS`.
    pub fn raises<M: Memory>(self, m: &M, flags: u32) -> bool {
        self.valid(m) && (self.get(m, H_FLAGS) as u32 | flags) & HEAP_GENERATE_EXCEPTIONS != 0
    }

    /// Does `self` point at a heap? Checked before every operation, so a
    /// bad heap handle fails instead of corrupting memory.
    pub fn valid<M: Memory>(self, m: &M) -> bool {
        self.0 != 0 && self.0.is_multiple_of(COMMIT_STEP) && self.get(m, H_MAGIC) == HEAP_MAGIC
    }

    /// The address of `field` of the heap's header.
    fn field(self, field: HeapField) -> u64 {
        self.0 + field.0 as u64
    }

    fn get<M: Memory>(self, m: &M, field: HeapField) -> u64 {
        m.read_u64(self.field(field))
    }

    fn set<M: Memory>(self, m: &mut M, field: HeapField, v: u64) {
        m.write_u64(self.field(field), v)
    }

    fn fixed<M: Memory>(self, m: &M) -> bool {
        self.get(m, H_FLAGS) & FIXED != 0
    }

    /// Is the heap said to have the low-fragmentation front end? Its blocks come
    /// from size classes either way.
    pub fn low_fragmentation<M: Memory>(self, m: &M) -> bool {
        self.get(m, H_FLAGS) & LOW_FRAGMENTATION != 0
    }

    /// Say so from now on, under the heap's lock. False for a heap that cannot
    /// have it: one of fixed size or without a lock (Learn, `HeapSetInformation`).
    pub fn set_low_fragmentation<M: Memory>(self, m: &mut M) -> bool {
        let can = !self.fixed(m) && self.serialized(m, 0);
        if can {
            self.set(m, H_FLAGS, self.get(m, H_FLAGS) | LOW_FRAGMENTATION);
        }
        can
    }

    fn executable<M: Memory>(self, m: &M) -> bool {
        self.get(m, H_FLAGS) & HEAP_CREATE_ENABLE_EXECUTE as u64 != 0
    }

    /// Carve `size` bytes from the current segment, starting a new one if
    /// needed.
    fn bump<M: Memory>(self, m: &mut M, size: u64) -> Option<u64> {
        let (mut at, mut committed, mut end) =
            (self.get(m, H_BUMP), self.get(m, H_COMMITTED), self.get(m, H_SEGMENT_END));
        if at + size > end {
            if self.fixed(m) {
                return None;
            }
            // Twice the newest segment, as the NT heap doubles its
            // segments' reserve (Windows Internals; inferred, D826).
            let newest = match self.get(m, H_SEGMENTS) {
                0 => end - self.0,
                seg => m.read_u64(seg + offset_of!(SegmentHeader, size) as u64),
            };
            let (seg_size, seg) = reserve_segment(m, next_segment(newest, size), size)?;
            if !m.commit(seg, COMMIT_STEP, self.executable(m)) {
                m.release(seg);
                return None;
            }
            // Odd while the segments change: an unlocked ownership check
            // retries or gives up (D393). It stays odd after exit began.
            let layout = self.get(m, H_LAYOUT);
            self.set(m, H_LAYOUT, layout | 1);
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::Release);
            match self.get(m, H_SEGMENTS) {
                0 => self.set(m, H_FIRST_USED, at),
                old => m.write_u64(old + offset_of!(SegmentHeader, carved) as u64, at),
            }
            m.write_u64(seg + offset_of!(SegmentHeader, next) as u64, self.get(m, H_SEGMENTS));
            m.write_u64(seg + offset_of!(SegmentHeader, size) as u64, seg_size);
            m.write_u64(seg + offset_of!(SegmentHeader, carved) as u64, 0);
            self.set(m, H_SEGMENTS, seg);
            (at, committed, end) = (seg + SEGMENT_HEADER, seg + COMMIT_STEP, seg + seg_size);
            self.set(m, H_SEGMENT_END, end);
            // The new segment is current and empty before the sequence
            // moves on.
            self.set(m, H_BUMP, at);
            self.set(m, H_COMMITTED, committed);
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::Release);
            self.set(m, H_LAYOUT, layout + 2);
        }
        if at + size > committed {
            let new_committed = (at + size).next_multiple_of(COMMIT_STEP).min(end);
            if !m.commit(committed, new_committed - committed, self.executable(m)) {
                return None;
            }
            committed = new_committed;
        }
        self.set(m, H_BUMP, at + size);
        self.set(m, H_COMMITTED, committed);
        Some(at)
    }

    /// `RtlAllocateHeap`.
    pub fn alloc<M: Memory>(self, m: &mut M, flags: u32, size: u64) -> Option<u64> {
        if !self.valid(m) || size > MAX_REQUEST {
            return None;
        }
        let total = (size + HEADER).next_multiple_of(HEADER);
        let fixed = total > LARGE && self.fixed(m);
        if total > if fixed && m.highest() > u32::MAX.into() { FIXED_LARGE } else { LARGE } {
            if fixed {
                return None;
            }
            let reservation = (total + LARGE_HEADER).next_multiple_of(0x1000);
            let base = reserve_within(m, reservation)?;
            if !m.commit(base, reservation, self.executable(m)) {
                m.release(base);
                return None;
            }
            let head = self.get(m, H_LARGE);
            m.write_u64(base + offset_of!(LargeHeader, next) as u64, head);
            m.write_u64(base + offset_of!(LargeHeader, prev) as u64, 0);
            m.write_u64(base + offset_of!(LargeHeader, reservation) as u64, reservation);
            if head != 0 {
                m.write_u64(head + offset_of!(LargeHeader, prev) as u64, base);
            }
            self.set(m, H_LARGE, base);
            let block = base + LARGE_HEADER;
            m.write_u64(Heap::size_word(block), size);
            m.write_u64(Heap::tag_word(block), tag(LARGE_BUSY, 0));
            return Some(block + HEADER);
        }
        let (class, csize) = class_of(total);
        let list = free_list(class);
        let (block, class) = match self.get(m, list) {
            0 => match self.bump(m, csize) {
                Some(b) => (b, class),
                None => self.spare(m, class)?,
            },
            _ => (self.pop(m, class), class),
        };
        m.write_u64(Heap::size_word(block), size);
        m.write_u64(Heap::tag_word(block), tag(BUSY, class));
        if flags & HEAP_ZERO_MEMORY != 0 {
            m.zero(block + HEADER, size);
        }
        Some(block + HEADER)
    }

    /// The first block of `class`'s free list, which has one, off it.
    fn pop<M: Memory>(self, m: &mut M, class: usize) -> u64 {
        let list = free_list(class);
        let block = self.get(m, list);
        self.set(m, list, m.read_u64(Heap::link_word(block)));
        Heap::reused(m, block, class);
        block
    }

    /// Put the block of `class` at `block` on its free list.
    fn push<M: Memory>(self, m: &mut M, block: u64, class: usize) {
        let list = free_list(class);
        Heap::freed(m, block, class);
        m.write_u64(Heap::tag_word(block), tag(FREE, class));
        m.write_u64(Heap::link_word(block), self.get(m, list));
        self.set(m, list, block);
    }

    /// A free block for a request of `class` that the heap has no memory for: one
    /// of a larger class, or free blocks side by side made one (D1426). With the
    /// class it is of, which is a larger one when the rest is too small for a
    /// block.
    #[cold]
    fn spare<M: Memory>(self, m: &mut M, class: usize) -> Option<(u64, usize)> {
        let larger = |m: &M| (class..CLASSES).find(|&c| self.get(m, free_list(c)) != 0);
        let found = match larger(m) {
            Some(c) => c,
            None if self.join(m) => larger(m)?,
            None => return None,
        };
        let block = self.pop(m, found);
        let (size, all) = (class_size(class), class_size(found));
        if all - size < MIN_BLOCK {
            return Some((block, found));
        }
        self.cut(m, block + size, all - size);
        Some((block, class))
    }

    /// Make free blocks of the `len` free bytes at `at`: the largest that fit,
    /// one after another.
    fn cut<M: Memory>(self, m: &mut M, mut at: u64, mut len: u64) {
        let largest = if self.fixed(m) { class_size(CLASSES - 1) } else { LARGE };
        while len >= MIN_BLOCK {
            let (mut class, size) = class_of(len.min(largest));
            // The class may be larger than what there is, and what is left must be
            // nothing or a block.
            if size > len {
                class -= 1;
            }
            if (1..MIN_BLOCK).contains(&(len - class_size(class))) {
                class -= 1;
            }
            self.push(m, at, class);
            at += class_size(class);
            len -= class_size(class);
        }
    }

    /// Make each run of free blocks new blocks, as large as there can be. False
    /// if the heap is damaged; nothing is changed then.
    fn join<M: Memory>(self, m: &mut M) -> bool {
        // By number: the segments stay the same.
        let segments = 1 + self.later_segments(m).count();
        let segment = |m: &M, i: usize| match i {
            0 => Some(self.first_segment(m)),
            i => self.later_segments(m).nth(i - 1).map(|(base, _)| self.later_segment(m, base)),
        };
        let next = |m: &M, at: u64| {
            let t = m.read_u64(Heap::tag_word(at));
            small_tag(t).map(|(_, class)| (t == tag(FREE, class), at + class_size(class)))
        };
        for i in 0..segments {
            let Some(s) = segment(m, i) else { return false };
            let mut at = s.first;
            while at < s.carved {
                let Some((_, end)) = next(m, at) else { return false };
                at = end;
            }
            if at != s.carved {
                return false;
            }
        }
        for class in 0..CLASSES {
            self.set(m, free_list(class), 0);
        }
        for i in 0..segments {
            let Some(s) = segment(m, i) else { return false };
            let (mut run, mut at) = (s.first, s.first);
            while at < s.carved {
                let Some((free, end)) = next(m, at) else { return false };
                if !free {
                    self.cut(m, run, at - run);
                    run = end;
                }
                at = end;
            }
            self.cut(m, run, at - run);
        }
        true
    }

    /// Is `block` where a block of this heap can start: in the carved part
    /// of a segment, or a large block? Checked before a block header is
    /// read, so a pointer the heap never gave out fails instead of
    /// faulting.
    fn owns<M: Memory>(self, m: &M, block: u64) -> bool {
        if self.in_segments(m, block) {
            return true;
        }
        let mut large = self.get(m, H_LARGE);
        while large != 0 {
            if block == large + LARGE_HEADER {
                return true;
            }
            large = m.read_u64(large + offset_of!(LargeHeader, next) as u64);
        }
        false
    }

    /// Is `block` in the carved part of a segment?
    fn in_segments<M: Memory>(self, m: &M, block: u64) -> bool {
        let head = self.get(m, H_SEGMENTS);
        let first_end = if head == 0 { self.get(m, H_BUMP) } else { self.get(m, H_FIRST_USED) };
        if (self.0 + FIRST_BLOCK..first_end).contains(&block) {
            return true;
        }
        let mut seg = head;
        while seg != 0 {
            let end = if seg == head {
                self.get(m, H_BUMP)
            } else {
                m.read_u64(seg + offset_of!(SegmentHeader, carved) as u64)
            };
            if (seg + SEGMENT_HEADER..end).contains(&block) {
                return true;
            }
            seg = m.read_u64(seg + offset_of!(SegmentHeader, next) as u64);
        }
        false
    }

    /// The header of a busy block, or `None` for anything else.
    fn busy<M: Memory>(self, m: &M, ptr: u64) -> Option<(u64, u64, u64)> {
        if !self.valid(m) || !ptr.is_multiple_of(HEADER) || ptr < HEADER || !self.owns(m, ptr - HEADER) {
            return None;
        }
        let block = ptr - HEADER;
        let t = m.read_u64(Heap::tag_word(block));
        let state = t >> 16 & 0xFFFF;
        (t >> 32 == MAGIC && (state == BUSY || state == LARGE_BUSY))
            .then(|| (block, m.read_u64(Heap::size_word(block)), t))
    }

    /// Process exit has begun, and only the exiting thread is left: from now
    /// on the heap releases nothing (D1079). The layout sequence turns odd for
    /// good, which sends every free to [`Heap::free`] without a test of its
    /// own on the thread caches' path.
    pub fn begin_exit<M: Memory>(self, m: &mut M) {
        if self.valid(m) {
            self.set(m, H_LAYOUT, self.get(m, H_LAYOUT) | 1);
        }
    }

    /// Has process exit begun? Under the heap's lock, where the segments are
    /// not changing.
    fn exiting<M: Memory>(self, m: &M) -> bool {
        self.get(m, H_LAYOUT) & 1 != 0
    }

    /// `RtlFreeHeap`. NULL is fine; anything that is not a busy block of a
    /// heap fails. Once process exit has begun a busy block stays busy, with
    /// its contents (D1079).
    pub fn free<M: Memory>(self, m: &mut M, ptr: u64) -> bool {
        if ptr == 0 {
            return self.valid(m);
        }
        let Some((block, _, t)) = self.busy(m, ptr) else { return false };
        let (large, class) = (t >> 16 & 0xFFFF == LARGE_BUSY, (t & 0xFFFF) as usize);
        if !large && class >= CLASSES {
            return false;
        }
        if self.exiting(m) {
            return true;
        }
        if large {
            let base = block - LARGE_HEADER;
            let (next, prev) = (
                m.read_u64(base + offset_of!(LargeHeader, next) as u64),
                m.read_u64(base + offset_of!(LargeHeader, prev) as u64),
            );
            if prev == 0 {
                self.set(m, H_LARGE, next);
            } else {
                m.write_u64(prev + offset_of!(LargeHeader, next) as u64, next);
            }
            if next != 0 {
                m.write_u64(next + offset_of!(LargeHeader, prev) as u64, prev);
            }
            m.write_u64(Heap::tag_word(block), 0);
            m.release(base);
            return true;
        }
        self.push(m, block, class);
        true
    }

    /// `RtlSizeHeap`: the size last requested for the block.
    pub fn size<M: Memory>(self, m: &M, ptr: u64) -> Option<u64> {
        self.busy(m, ptr).map(|(_, size, _)| size)
    }

    /// The bytes a block can hold without moving.
    fn capacity<M: Memory>(self, m: &M, block: u64, t: u64) -> u64 {
        if t >> 16 & 0xFFFF == LARGE_BUSY {
            m.read_u64(block - LARGE_HEADER + offset_of!(LargeHeader, reservation) as u64) - LARGE_HEADER - HEADER
        } else {
            class_size((t & 0xFFFF) as usize) - HEADER
        }
    }

    /// `RtlReAllocateHeap`.
    pub fn realloc<M: Memory>(self, m: &mut M, flags: u32, ptr: u64, size: u64) -> Option<u64> {
        if size > MAX_REQUEST {
            return None;
        }
        let (block, old, t) = self.busy(m, ptr)?;
        if size <= self.capacity(m, block, t) {
            if flags & HEAP_ZERO_MEMORY != 0 && size > old {
                m.zero(ptr + old, size - old);
            }
            m.write_u64(Heap::size_word(block), size);
            return Some(ptr);
        }
        if flags & HEAP_REALLOC_IN_PLACE_ONLY != 0 {
            return None;
        }
        let new = self.alloc(m, flags, size)?;
        m.copy(new, ptr, old.min(size));
        self.free(m, ptr);
        Some(new)
    }

    // ------------------------------------------------ the thread caches (D393)

    /// The size class of a request a thread cache can serve: one of the
    /// small classes (blocks of at most 1 KiB, header included).
    pub fn cache_class(size: u64) -> Option<usize> {
        // Before the sum: a size near 2^64 would wrap to the smallest class.
        (size <= SMALL_MAX - HEADER).then(|| class_of((size + HEADER).next_multiple_of(HEADER)).0)
    }

    /// Under the heap's lock: up to `n` blocks of `class` for a thread's
    /// cache, from the class's free list and then carved, marked cached and
    /// linked through their first user word. The list's head and length
    /// (0 and 0 when the heap has none to give).
    pub fn cache_take<M: Memory>(self, m: &mut M, class: usize, n: u64) -> (u64, u64) {
        if !self.valid(m) || !(2..=64).contains(&class) {
            return (0, 0);
        }
        let list = free_list(class);
        let (mut head, mut got) = (0u64, 0u64);
        while got < n {
            let block = match self.get(m, list) {
                0 => match self.bump(m, class_size(class)) {
                    Some(b) => {
                        // It goes to a cache, whose blocks are all freed ones.
                        Heap::freed(m, b, class);
                        b
                    }
                    None => break,
                },
                b => {
                    self.set(m, list, m.read_u64(Heap::link_word(b)));
                    b
                }
            };
            m.write_u64(Heap::size_word(block), 0);
            m.write_u64(Heap::tag_word(block), tag(CACHED, class));
            m.write_u64(Heap::link_word(block), head);
            head = block;
            got += 1;
        }
        (head, got)
    }

    /// Under the heap's lock: give back up to `n` cached blocks from the
    /// list at `head` (all of one class), onto their class's free list. The
    /// rest of the list.
    pub fn cache_give<M: Memory>(self, m: &mut M, mut head: u64, n: u64) -> u64 {
        for _ in 0..n {
            if head == 0 {
                break;
            }
            let next = m.read_u64(Heap::link_word(head));
            let class = (m.read_u64(Heap::tag_word(head)) & 0xFFFF) as usize;
            let list = free_list(class);
            m.write_u64(Heap::tag_word(head), tag(FREE, class));
            m.write_u64(Heap::link_word(head), self.get(m, list));
            self.set(m, list, head);
            head = next;
        }
        head
    }

    /// Without the lock, on the thread that owns the cache: a cached block
    /// handed out as a busy block of `size` bytes. The user pointer.
    pub fn cached_to_busy<M: Memory>(self, m: &mut M, block: u64, flags: u32, size: u64) -> u64 {
        let class = (m.read_u64(Heap::tag_word(block)) & 0xFFFF) as usize;
        Heap::reused(m, block, class);
        m.write_u64(Heap::size_word(block), size);
        m.write_u64(Heap::tag_word(block), tag(BUSY, class));
        if flags & HEAP_ZERO_MEMORY != 0 {
            m.zero(block + HEADER, size);
        }
        block + HEADER
    }

    /// Without the lock: is `ptr` a busy small block of this heap, which a
    /// thread's cache may take? Its block and the tag it has now (the
    /// caller swaps that tag for [`Heap::cached_tag`] atomically). The
    /// ownership check reads the segments between two reads of the layout
    /// sequence; any doubt (a change meanwhile, a large block, anything
    /// that is not a busy small block) is `None`, and the caller takes the
    /// lock. A foreign pointer is never read.
    pub fn cacheable<M: Memory>(self, m: &M, ptr: u64) -> Option<(u64, u64)> {
        use core::sync::atomic::{Ordering, compiler_fence};
        if !self.valid(m) || !ptr.is_multiple_of(HEADER) || ptr < self.0 + FIRST_BLOCK + HEADER {
            return None;
        }
        let block = ptr - HEADER;
        let before = self.get(m, H_LAYOUT);
        compiler_fence(Ordering::Acquire);
        let inside = before & 1 == 0 && self.in_segments(m, block);
        compiler_fence(Ordering::Acquire);
        if !inside || self.get(m, H_LAYOUT) != before {
            return None;
        }
        let t = m.read_u64(Heap::tag_word(block));
        let class = (t & 0xFFFF) as usize;
        (t == tag(BUSY, class) && (2..=64).contains(&class)).then_some((block, t))
    }

    /// The bytes a block of small class `class` takes, header included.
    pub fn class_bytes(class: usize) -> u64 {
        class_size(class)
    }

    /// The tag of a cached block of the class of busy tag `busy`.
    pub fn cached_tag(busy: u64) -> u64 {
        tag(CACHED, (busy & 0xFFFF) as usize)
    }

    /// The class of a cached or busy block's tag.
    pub fn class_of_tag(t: u64) -> usize {
        (t & 0xFFFF) as usize
    }

    /// `RtlValidateHeap`: the heap header, one block, or every free list.
    pub fn validate<M: Memory>(self, m: &M, ptr: u64) -> bool {
        if ptr != 0 {
            return self.busy(m, ptr).is_some();
        }
        if !self.valid(m) {
            return false;
        }
        (0..CLASSES).all(|class| {
            let mut b = self.get(m, free_list(class));
            // A free list longer than this is a cycle.
            for _ in 0..1u64 << 26 {
                if b == 0 {
                    return true;
                }
                if m.read_u64(Heap::tag_word(b)) != tag(FREE, class) {
                    return false;
                }
                b = m.read_u64(Heap::link_word(b));
            }
            false
        })
    }

    // ------------------------------------------------ the walk

    /// `RtlWalkHeap`, under the heap's lock: the entry after `from`, or the
    /// first one if its `data_address` is 0. `Ok(None)` at the end of the
    /// heap, `Err` if `from` is no entry of this heap (or a header on the way
    /// is overwritten).
    ///
    /// The heap keeps nothing for this: blocks lie one after another in a
    /// segment, and each block's tag gives its size. Each segment, the oldest
    /// first, is a segment entry, its blocks by address, the committed bytes
    /// no block was carved from yet (one free block, whose header is not
    /// written), and its uncommitted range. Then the large blocks, each with
    /// a segment index of its own and no segment entry, as Learn describes
    /// `HeapWalk`'s. A block in a thread's cache is free.
    pub fn walk<M: Memory>(self, m: &M, from: &RtlHeapWalkEntry) -> Result<Option<RtlHeapWalkEntry>, BadEntry> {
        if !self.valid(m) {
            return Err(BadEntry);
        }
        let at = wide(from.data_address);
        if at == 0 {
            return Ok(Some(self.first_segment(m).entry()));
        }
        if from.flags & (RtlHeapWalkEntry::SEGMENT | RtlHeapWalkEntry::UNCOMMITTED_RANGE) != 0 {
            let s = self.segment_of(m, at).ok_or(BadEntry)?;
            if from.flags & RtlHeapWalkEntry::SEGMENT != 0 {
                return if at == s.base { self.walk_from(m, s, s.first) } else { Err(BadEntry) };
            }
            return if at == s.committed { Ok(self.after_segment(m, s)) } else { Err(BadEntry) };
        }
        let block = at.checked_sub(HEADER).filter(|b| b.is_multiple_of(HEADER)).ok_or(BadEntry)?;
        let Some(s) = self.segment_of(m, block) else {
            // A large block: the next one of the list.
            return self.large_entry(m, |base| base + LARGE_HEADER == block, true);
        };
        if block == s.carved {
            return Ok(self.after_blocks(m, s));
        }
        if !(s.first..s.carved).contains(&block) {
            return Err(BadEntry);
        }
        let (_, class) = small_tag(m.read_u64(Heap::tag_word(block))).ok_or(BadEntry)?;
        self.walk_from(m, s, block + class_size(class))
    }

    /// The entry at `block`, where the last one of segment `s` ended.
    fn walk_from<M: Memory>(self, m: &M, s: Segment, block: u64) -> Result<Option<RtlHeapWalkEntry>, BadEntry> {
        if block > s.carved {
            return Err(BadEntry);
        }
        if block == s.carved {
            // What is committed but not carved: at least a header, or
            // nothing (blocks and commits are multiples of 16).
            let left = s.committed - block;
            return Ok(if left == 0 { self.after_blocks(m, s) } else { Some(block_entry(block, left, None, s.index)) });
        }
        let (busy, class) = small_tag(m.read_u64(Heap::tag_word(block))).ok_or(BadEntry)?;
        let size = busy.then(|| m.read_u64(Heap::size_word(block)));
        Ok(Some(block_entry(block, class_size(class), size, s.index)))
    }

    /// The entry after the last block of segment `s`: its uncommitted range,
    /// if it has one.
    fn after_blocks<M: Memory>(self, m: &M, s: Segment) -> Option<RtlHeapWalkEntry> {
        if s.committed == s.end {
            return self.after_segment(m, s);
        }
        Some(RtlHeapWalkEntry {
            data_address: narrow(s.committed),
            data_size: narrow(s.end - s.committed),
            segment_index: index_byte(s.index),
            flags: RtlHeapWalkEntry::UNCOMMITTED_RANGE,
            ..Default::default()
        })
    }

    /// The entry after segment `s`: the next newer segment, or the first
    /// large block.
    fn after_segment<M: Memory>(self, m: &M, s: Segment) -> Option<RtlHeapWalkEntry> {
        // The list goes from the newest to the oldest.
        let older = if s.base == self.0 { 0 } else { s.base };
        match self.later_segments(m).find(|&(_, next)| next == older) {
            Some((base, _)) => Some(self.later_segment(m, base).entry()),
            None => self.large_entry(m, |_| true, false).ok().flatten(),
        }
    }

    /// The first large block `found` accepts, or the one after it.
    fn large_entry<M: Memory>(
        self,
        m: &M,
        found: impl Fn(u64) -> bool,
        after: bool,
    ) -> Result<Option<RtlHeapWalkEntry>, BadEntry> {
        let mut large = self.get(m, H_LARGE);
        let mut index = 1 + self.later_segments(m).count() as u64;
        let mut hit = false;
        while large != 0 {
            if hit || (found(large) && !after) {
                let block = large + LARGE_HEADER;
                let bytes = m.read_u64(large + offset_of!(LargeHeader, reservation) as u64) - LARGE_HEADER;
                return Ok(Some(block_entry(block, bytes, Some(m.read_u64(Heap::size_word(block))), index)));
            }
            hit = found(large);
            large = m.read_u64(large + offset_of!(LargeHeader, next) as u64);
            index += 1;
        }
        if hit || !after { Ok(None) } else { Err(BadEntry) }
    }

    /// The later segments, the newest first: each one's base and the next
    /// older one's (0 at the end).
    fn later_segments<M: Memory>(self, m: &M) -> impl Iterator<Item = (u64, u64)> {
        let mut seg = self.get(m, H_SEGMENTS);
        core::iter::from_fn(move || {
            let base = (seg != 0).then_some(seg)?;
            seg = m.read_u64(base + offset_of!(SegmentHeader, next) as u64);
            Some((base, seg))
        })
    }

    /// The segment whose reservation holds `at`.
    fn segment_of<M: Memory>(self, m: &M, at: u64) -> Option<Segment> {
        let first = self.first_segment(m);
        if (first.base..first.end).contains(&at) {
            return Some(first);
        }
        self.later_segments(m).map(|(base, _)| self.later_segment(m, base)).find(|s| (s.base..s.end).contains(&at))
    }

    fn first_segment<M: Memory>(self, m: &M) -> Segment {
        let current = self.get(m, H_SEGMENTS) == 0;
        // Only a growable heap has later segments, and its first one is
        // `SEGMENT` bytes.
        let end = if current { self.get(m, H_SEGMENT_END) } else { self.0 + SEGMENT };
        let carved = self.get(m, if current { H_BUMP } else { H_FIRST_USED });
        Segment {
            base: self.0,
            first: self.0 + FIRST_BLOCK,
            carved,
            committed: committed(self.0, carved),
            end,
            index: 0,
        }
    }

    /// The later segment at `base`: index 1 is the oldest.
    fn later_segment<M: Memory>(self, m: &M, base: u64) -> Segment {
        let current = self.get(m, H_SEGMENTS) == base;
        let carved =
            if current { self.get(m, H_BUMP) } else { m.read_u64(base + offset_of!(SegmentHeader, carved) as u64) };
        Segment {
            base,
            first: base + SEGMENT_HEADER,
            carved,
            committed: committed(base, carved),
            end: base + m.read_u64(base + offset_of!(SegmentHeader, size) as u64),
            index: self.later_segments(m).skip_while(|&(b, _)| b != base).count() as u64,
        }
    }

    /// `RtlDestroyHeap`: release every reservation of the heap. Once process
    /// exit has begun the heap only stops being one: its memory stays (D1079).
    pub fn destroy<M: Memory>(self, m: &mut M) -> bool {
        if !self.valid(m) {
            return false;
        }
        if self.exiting(m) {
            self.set(m, H_MAGIC, 0);
            return true;
        }
        let mut large = self.get(m, H_LARGE);
        while large != 0 {
            let next = m.read_u64(large + offset_of!(LargeHeader, next) as u64);
            m.release(large);
            large = next;
        }
        let mut seg = self.get(m, H_SEGMENTS);
        while seg != 0 {
            let next = m.read_u64(seg + offset_of!(SegmentHeader, next) as u64);
            m.release(seg);
            seg = next;
        }
        self.set(m, H_MAGIC, 0);
        m.release(self.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::abi::BuffPtr;

    /// Memory as a list of reservations, each a byte vector. Uncommitted
    /// pages are tracked, so touching one panics.
    #[derive(Default)]
    struct Mock {
        mem: std::collections::BTreeMap<u64, (u64, std::vec::Vec<u8>, std::vec::Vec<bool>)>,
        next: u64,
        released: usize,
        /// Every commit: base, size, executable.
        commits: std::vec::Vec<(u64, u64, bool)>,
        /// A 32-bit address space: a size loses its upper half on its way to
        /// the kernel, as in x86's ntdll.
        x86: bool,
        /// Overwrite freed blocks, as ntdll's test build does (D1406).
        fill: bool,
        /// How much can be reserved at a time, all together.
        room: Option<u64>,
    }

    const FILL: u8 = 0xEE;

    /// The most the mock reserves at once.
    const MOCK_ROOM: u64 = 1 << 30;

    extern crate std;

    impl Mock {
        fn at(&self, addr: u64) -> (u64, usize) {
            let (&b, r) = self.mem.range(..=addr).next_back().expect("reserved");
            let off = (addr - b) as usize;
            assert!(off < r.1.len(), "{addr:#x} outside its reservation");
            assert!(r.2[off / 0x1000], "{addr:#x} not committed");
            (b, off)
        }
    }

    impl Memory for Mock {
        fn read_u64(&self, addr: u64) -> u64 {
            let (b, o) = self.at(addr);
            u64::from_le_bytes(self.mem[&b].1[o..o + 8].try_into().unwrap())
        }
        fn write_u64(&mut self, addr: u64, v: u64) {
            let (b, o) = self.at(addr);
            self.mem.get_mut(&b).unwrap().1[o..o + 8].copy_from_slice(&v.to_le_bytes());
        }
        fn zero(&mut self, addr: u64, len: u64) {
            for i in 0..len {
                let (b, o) = self.at(addr + i);
                self.mem.get_mut(&b).unwrap().1[o] = 0;
            }
        }
        fn copy(&mut self, dst: u64, src: u64, len: u64) {
            for i in 0..len {
                let (b, o) = self.at(src + i);
                let v = self.mem[&b].1[o];
                let (b, o) = self.at(dst + i);
                self.mem.get_mut(&b).unwrap().1[o] = v;
            }
        }
        fn reserve(&mut self, size: u64) -> Option<u64> {
            let size = if self.x86 { size & u64::from(u32::MAX) } else { size };
            let used: u64 = self.mem.values().map(|r| r.0).sum();
            if size > MOCK_ROOM || self.room.is_some_and(|room| used + size > room) {
                return None;
            }
            let base = 0x10_0000 + self.next;
            self.next += size.next_multiple_of(0x1_0000) + 0x1_0000;
            let pages = size.div_ceil(0x1000) as usize;
            self.mem.insert(base, (size, std::vec![0; size as usize], std::vec![false; pages]));
            Some(base)
        }
        fn commit(&mut self, addr: u64, size: u64, execute: bool) -> bool {
            self.commits.push((addr, size, execute));
            let (&b, r) = self.mem.range_mut(..=addr).next_back().unwrap();
            for p in ((addr - b) / 0x1000)..((addr - b + size).div_ceil(0x1000)) {
                r.2[p as usize] = true;
            }
            true
        }
        fn release(&mut self, base: u64) {
            self.mem.remove(&base).expect("a reservation base");
            self.released += 1;
        }
        fn highest(&self) -> u64 {
            if self.x86 { u64::from(u32::MAX) } else { u64::MAX }
        }
        fn freed(&mut self, addr: u64, len: u64) {
            for i in (0..len).filter(|_| self.fill) {
                let (b, o) = self.at(addr + i);
                self.mem.get_mut(&b).unwrap().1[o] = FILL;
            }
        }
        fn reused(&mut self, addr: u64, len: u64) {
            for i in (0..len).filter(|_| self.fill) {
                let (b, o) = self.at(addr + i);
                assert_eq!(self.mem[&b].1[o], FILL, "{:#x} was written to after its free", addr + i);
            }
        }
    }

    /// D1406: every byte of a freed block but its link is overwritten, whether
    /// it goes to the heap or to a thread's cache, a block that is handed out
    /// again was not written to in between, and the block beside it is intact.
    #[test]
    fn a_test_build_overwrites_freed_blocks_and_checks_them_at_reuse() {
        for size in [1, 16, 17, 24, 1000, 1008, 1009, 5000, LARGE - HEADER] {
            let mut m = Mock { fill: true, ..Mock::default() };
            let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
            let (p, beside) = (h.alloc(&mut m, 0, size).unwrap(), h.alloc(&mut m, 0, size).unwrap());
            let word = u64::from_le_bytes([FILL; 8]);
            m.write_u64(beside, 7);
            assert!(h.free(&mut m, p));
            let room = class_of((size + HEADER).next_multiple_of(HEADER)).1 - HEADER;
            assert_eq!(m.read_u64(p), 0, "the link: the only free block");
            for at in (p + 8..p + room).step_by(8) {
                assert_eq!(m.read_u64(at), word, "{size}: byte {}", at - p);
            }
            assert_eq!(m.read_u64(beside), 7);
            assert_eq!(h.size(&m, beside), Some(size));
            // Through a cache and out again, the freed one and carved ones.
            if let Some(class) = Heap::cache_class(size) {
                let (mut head, n) = h.cache_take(&mut m, class, 3);
                assert_eq!(n, 3);
                while head != 0 {
                    let next = m.read_u64(Heap::link_word(head));
                    let q = h.cached_to_busy(&mut m, head, 0, size);
                    assert_eq!(h.size(&m, q), Some(size));
                    head = next;
                }
            } else {
                assert_eq!(h.alloc(&mut m, 0, size), Some(p));
            }
            assert_eq!(h.realloc(&mut m, 0, beside, size * 3).map(|q| m.read_u64(q)), Some(7));
        }
    }

    /// The free lists have each free block once, and the blocks of every segment
    /// follow one another to its end.
    fn check(m: &Mock, h: Heap) {
        assert!(h.validate(m, 0));
        let (mut free, mut entry) = (0, RtlHeapWalkEntry::default());
        while let Some(e) = h.walk(m, &entry).expect("a whole heap") {
            let block =
                u64::from(e.flags & (RtlHeapWalkEntry::BUSY | RtlHeapWalkEntry::SEGMENT) == 0 && e.data_size != 0);
            let is_block = block != 0 && {
                let t = m.read_u64(Heap::tag_word(nt_types::wide(e.data_address) - HEADER));
                small_tag(t).is_some_and(|(_, class)| t == tag(FREE, class))
            };
            free += u64::from(is_block);
            entry = e;
        }
        let mut listed = 0;
        for class in 0..CLASSES {
            let mut b = h.get(m, free_list(class));
            while b != 0 {
                listed += 1;
                b = m.read_u64(Heap::link_word(b));
            }
        }
        assert_eq!(listed, free);
    }

    /// D1426: once the address space is full, memory that was freed in one size
    /// serves another, smaller or larger, and blocks in use are left alone.
    #[test]
    fn a_full_address_space_does_not_refuse_what_was_freed_in_another_size() {
        let sizes =
            [(100_000, 40), (100_000, 24), (40, 100_000), (24, 1000), (1008, 992), (1000, 5000), (300, 300_000)];
        for (fixed, sizes) in [(false, &sizes[..1]), (true, &sizes)] {
            for &(freed, wanted) in sizes {
                let mut m = Mock { fill: fixed, room: Some(SEGMENT), ..Mock::default() };
                let h = create(&mut m, if fixed { 0 } else { HEAP_GROWABLE }, 768 << 10).unwrap();
                let kept = h.alloc(&mut m, 0, 24).unwrap();
                m.write_u64(kept, 77);
                let blocks: std::vec::Vec<u64> = std::iter::from_fn(|| h.alloc(&mut m, 0, freed)).collect();
                // What the last segment has left.
                while h.alloc(&mut m, 0, wanted).is_some() {}
                let (beside, rest) = blocks.split_last().unwrap();
                m.write_u64(*beside, 78);
                for &p in rest {
                    assert!(h.free(&mut m, p));
                }
                check(&m, h);
                let got: std::vec::Vec<u64> = std::iter::from_fn(|| h.alloc(&mut m, 0, wanted)).collect();
                check(&m, h);
                let bytes = |n: usize, size: u64| n as u64 * class_of((size + HEADER).next_multiple_of(HEADER)).1;
                assert!(
                    bytes(got.len(), wanted) * 10 >= bytes(rest.len(), freed) * 6,
                    "{freed} to {wanted}: {} of {} bytes",
                    bytes(got.len(), wanted),
                    bytes(rest.len(), freed)
                );
                assert_eq!((m.read_u64(kept), m.read_u64(*beside)), (77, 78));
                assert!(got.iter().all(|&p| h.size(&m, p) == Some(wanted) && h.free(&mut m, p)));
                check(&m, h);
            }
        }
    }

    #[test]
    fn a_heap_with_a_lock_that_grows_can_have_the_front_end() {
        for (flags, reserve, can) in [
            (HEAP_GROWABLE, 0, true),
            (HEAP_GROWABLE | HEAP_CREATE_ENABLE_EXECUTE, 0, true),
            (HEAP_GROWABLE | HEAP_NO_SERIALIZE, 0, false),
            (0, 0x4_0000, false),
        ] {
            let mut m = Mock::default();
            let h = create(&mut m, flags, reserve).unwrap();
            assert!(!h.low_fragmentation(&m));
            assert_eq!(h.set_low_fragmentation(&mut m), can);
            assert_eq!(h.low_fragmentation(&m), can);
            assert_eq!(h.serialized(&m, 0), flags & HEAP_NO_SERIALIZE == 0);
        }
    }

    /// Every number of bytes that can be left over is cut into blocks that fill
    /// it.
    #[test]
    fn what_is_left_over_is_cut_into_blocks_without_a_gap() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        for len in (MIN_BLOCK..6000).step_by(16).chain([
            LARGE - 16,
            LARGE,
            LARGE + 16,
            LARGE + 32,
            LARGE + 1040,
            3 * LARGE + 48,
        ]) {
            let at = h.0 + 0x1_0000;
            assert!(m.commit(at, len, false));
            h.cut(&mut m, at, len);
            let mut end = at;
            while end < at + len {
                let (_, class) = small_tag(m.read_u64(Heap::tag_word(end))).expect("a block");
                assert!(class_size(class) <= LARGE);
                end += class_size(class);
            }
            assert_eq!(end, at + len);
            for class in 0..CLASSES {
                h.set(&mut m, free_list(class), 0);
            }
        }
    }

    /// A segment as large as the last one doubled may have no room where a smaller
    /// one has.
    #[test]
    fn a_segment_is_as_small_as_the_address_space_asks_for() {
        let mut m = Mock { room: Some(SEGMENT + (3 << 20)), ..Mock::default() };
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let n = std::iter::from_fn(|| h.alloc(&mut m, 0, 100_000)).count() as u64;
        assert!(n * 100_000 > 6 << 20, "{n} blocks");
        check(&m, h);
    }

    /// Nothing is moved when a block's header is damaged.
    #[test]
    fn a_damaged_heap_is_not_joined() {
        let mut m = Mock { room: Some(SEGMENT), ..Mock::default() };
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let blocks: std::vec::Vec<u64> = std::iter::from_fn(|| h.alloc(&mut m, 0, 100)).collect();
        for p in &blocks[..100] {
            assert!(h.free(&mut m, *p));
        }
        let stamp = blocks[200] - 8;
        m.write_u64(stamp, 0);
        assert_eq!(h.alloc(&mut m, 0, 5000), None);
        assert!(h.validate(&m, 0));
        assert_eq!(h.alloc(&mut m, 0, 100), Some(blocks[99]));
    }

    #[test]
    #[should_panic(expected = "was written to after its free")]
    fn a_write_after_the_free_is_found_when_the_block_is_reused() {
        let mut m = Mock { fill: true, ..Mock::default() };
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let p = h.alloc(&mut m, 0, 40).unwrap();
        assert!(h.free(&mut m, p));
        let third_word = p + 16;
        m.write_u64(third_word, 1);
        h.alloc(&mut m, 0, 40);
    }

    /// Sizes around every bound a request meets: the thread caches' largest,
    /// the size classes' largest, and the ones that wrap once a header, a
    /// large block's header or the rounding is added, for a `size_t` of
    /// `bits` bits.
    fn boundary_sizes(bits: u32) -> std::vec::Vec<u64> {
        let top = u64::MAX >> (64 - bits);
        let mut v = std::vec![0, 1, SMALL_MAX - HEADER, SMALL_MAX - HEADER + 1, SMALL_MAX];
        v.extend([LARGE - HEADER, LARGE - HEADER + 1, LARGE, LARGE + 1]);
        v.extend([top / 2, top / 2 + 1]);
        v.extend((0..0x50).map(|n| top - n));
        // Whole pages of slack: where the reservation's rounding wraps.
        v.extend([0xFCF, 0xFD0, 0xFFF, 0x1000, 0x102F, 0x1030, 0x1031, 0xFFFF, 0x1_0000].map(|n| top - n));
        v
    }

    /// A huge request fails; it never gets a block smaller than it asked for,
    /// and never the smallest class.
    #[test]
    fn a_request_near_the_top_of_size_t_fails_in_both_widths() {
        for (bits, x86) in [(32, true), (64, false)] {
            for size in boundary_sizes(bits) {
                let mut m = Mock { x86, ..Mock::default() };
                let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
                let small = size <= LARGE + 1;
                match Heap::cache_class(size) {
                    Some(c) => assert!(Heap::class_bytes(c) >= size + HEADER, "{size:#x}: class {c}"),
                    None => assert!(size > SMALL_MAX - HEADER, "{size:#x}"),
                }
                let p = h.alloc(&mut m, 0, size);
                assert_eq!(p.is_some(), small, "x86 {x86}: alloc {size:#x}");
                let old = h.alloc(&mut m, 0, 24).unwrap();
                m.write_u64(old, 0x1122_3344);
                let q = h.realloc(&mut m, 0, old, size);
                assert_eq!(q.is_some(), small, "x86 {x86}: realloc {size:#x}");
                for (block, whole) in [(p, size), (q, size)] {
                    if let Some(b) = block {
                        assert_eq!(h.size(&m, b), Some(whole));
                        if whole != 0 {
                            m.zero(b + whole - 1, 1);
                        }
                    }
                }
                if !small {
                    assert_eq!(m.read_u64(old), 0x1122_3344, "a failed realloc leaves the block alone");
                    assert_eq!(h.size(&m, old), Some(24));
                    assert_eq!(h.realloc(&mut m, HEAP_REALLOC_IN_PLACE_ONLY, old, size), None);
                }
                assert!(h.validate(&m, 0));
            }
        }
    }

    /// A fixed heap whose size passes the address space once rounded.
    #[test]
    fn a_heap_larger_than_the_address_space_is_not_made() {
        for (x86, top) in [(true, u64::from(u32::MAX)), (false, u64::MAX)] {
            for reserve in [top, top - 1, top - 0xFFFE, top - 0xFFFF] {
                let mut m = Mock { x86, ..Mock::default() };
                assert_eq!(create(&mut m, 0, reserve), None, "x86 {x86}: {reserve:#x}");
                assert!(m.mem.is_empty());
            }
        }
    }

    /// `HEAP_GENERATE_EXCEPTIONS`, the heap's or the call's.
    #[test]
    fn a_failure_raises_if_the_heap_or_the_call_says_so() {
        let mut m = Mock::default();
        let quiet = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let loud = create(&mut m, HEAP_GENERATE_EXCEPTIONS, 0x1_0000).unwrap();
        assert!(!quiet.raises(&m, HEAP_ZERO_MEMORY));
        assert!(quiet.raises(&m, HEAP_GENERATE_EXCEPTIONS));
        assert!(loud.raises(&m, 0));
        assert!(!Heap(0).raises(&m, HEAP_GENERATE_EXCEPTIONS), "no heap: the call fails");
    }

    #[test]
    fn classes_cover_every_size() {
        for total in (16..=1 << 20).step_by(16) {
            let (c, size) = class_of(total);
            assert!(c < CLASSES && size >= total && size == class_size(c), "{total}");
            assert!(size - total < total / 4 + 32, "waste bounded for {total}");
        }
        assert_eq!(class_of(1 << 20).0, CLASSES - 1);
    }

    /// D393: blocks a thread's cache holds are free for every operation of
    /// the heap, come from the free list first, go back to it, and an
    /// unlocked ownership check accepts only busy small blocks of the heap.
    #[test]
    fn thread_caches_take_and_give_blocks_and_cached_blocks_are_free() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let class = Heap::cache_class(24).unwrap();
        assert_eq!(class, 3, "24 + 16 bytes: the 48-byte class");
        assert_eq!(Heap::cache_class(1008), Some(64));
        assert_eq!(Heap::cache_class(1009), None, "only the small classes");
        // A freed block is taken first, then new ones are carved.
        let freed = h.alloc(&mut m, 0, 24).unwrap();
        assert!(h.free(&mut m, freed));
        let (head, n) = h.cache_take(&mut m, class, 4);
        assert_eq!(n, 4);
        let mut blocks = std::vec::Vec::new();
        let mut b = head;
        while b != 0 {
            blocks.push(b);
            b = m.read_u64(Heap::link_word(b));
        }
        assert_eq!(blocks.len(), 4);
        assert!(blocks.contains(&(freed - HEADER)), "the free list first");
        for &b in &blocks {
            let p = b + HEADER;
            // Cached is free: no second free, no size, not valid, no realloc.
            assert!(!h.free(&mut m, p), "{p:#x}");
            assert_eq!(h.size(&m, p), None);
            assert!(!h.validate(&m, p));
            assert_eq!(h.realloc(&mut m, 0, p, 8), None);
            assert_eq!(h.cacheable(&m, p), None, "a cached block is not busy");
        }
        assert!(h.validate(&m, 0), "the free lists hold no cached block");
        // Handed out: a busy block like any other.
        let p = h.cached_to_busy(&mut m, blocks[0], HEAP_ZERO_MEMORY, 20);
        assert_eq!(h.size(&m, p), Some(20));
        assert_eq!(m.read_u64(p), 0, "zeroed");
        let (block, t) = h.cacheable(&m, p).unwrap();
        assert_eq!((block, Heap::class_of_tag(t)), (blocks[0], class));
        // ntdll's cache reaches the tag and the link through the accessors.
        assert_eq!(m.read_u64(Heap::tag_word(block)), t);
        assert_eq!(Heap::link_word(block), p, "the link is the first user word");
        m.write_u64(Heap::tag_word(block), Heap::cached_tag(t));
        assert!(!h.free(&mut m, p), "taken by a cache: no longer busy");
        // Given back: on the free list, reused by the locked path.
        let rest = h.cache_give(&mut m, blocks[1], 3);
        assert_eq!(rest, 0);
        assert!(h.validate(&m, 0));
        let again = h.alloc(&mut m, 0, 24).unwrap();
        assert!(blocks[1..].contains(&(again - HEADER)));
        // Not for a cache: large blocks, foreign or misaligned pointers, a
        // heap whose segments are changing.
        let large = h.alloc(&mut m, 0, LARGE * 2).unwrap();
        let busy = h.alloc(&mut m, 0, 100).unwrap();
        for q in [large, 0x10, 0x20_0000_0000, busy + 8, h.0 + 16] {
            assert_eq!(h.cacheable(&m, q), None, "{q:#x}");
        }
        assert!(h.cacheable(&m, busy).is_some());
        let layout = h.get(&m, H_LAYOUT);
        h.set(&mut m, H_LAYOUT, layout | 1);
        assert_eq!(h.cacheable(&m, busy), None, "odd: the segments are changing");
        h.set(&mut m, H_LAYOUT, layout);
        // A new segment moves the sequence on and keeps it even.
        for _ in 0..(SEGMENT / (64 << 10)) + 2 {
            h.alloc(&mut m, 0, 60 << 10).unwrap();
        }
        assert_ne!(h.get(&m, H_SEGMENTS), 0);
        assert!(h.get(&m, H_LAYOUT) > layout && h.get(&m, H_LAYOUT) % 2 == 0);
        assert!(h.cacheable(&m, busy).is_some(), "blocks of the first segment stay known");
        // A fixed heap with no room left gives what it has.
        let fixed = create(&mut m, 0, 0x1_0000).unwrap();
        let (_, got) = fixed.cache_take(&mut m, 64, 1 << 20);
        assert!(got > 0 && got < 1 << 20);
    }

    #[test]
    fn allocate_free_reuse_and_size() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let a = h.alloc(&mut m, 0, 24).unwrap();
        let b = h.alloc(&mut m, HEAP_ZERO_MEMORY, 100).unwrap();
        assert_eq!(a % 16, 0);
        assert_eq!(h.size(&m, a), Some(24));
        assert_eq!(h.size(&m, b), Some(100));
        // The block's words, the last of them zeroed too.
        assert_eq!(m.read_u64(BuffPtr::<u64>::new(b).add(12).addr()), 0);
        assert!(h.free(&mut m, a));
        assert!(!h.free(&mut m, a), "double free");
        assert_eq!(h.alloc(&mut m, 0, 20), Some(a), "same class, reused");
        assert!(h.free(&mut m, 0), "NULL");
        assert!(!h.free(&mut m, b + 8), "not a block");
        assert_eq!(h.size(&m, b + 16), None);
        assert!(h.validate(&m, 0) && h.validate(&m, b) && !h.validate(&m, b + 16));
    }

    #[test]
    fn later_segments_double_up_to_the_cap() {
        let mut m = Mock::default();
        let h = create(&mut m, 0, 0).unwrap();
        let mut sizes = std::vec::Vec::new();
        let mut seen = 0;
        // Blocks of 256 KiB fill segments until three later ones exist.
        while sizes.len() < 3 {
            h.alloc(&mut m, 0, 256 << 10).unwrap();
            let head = h.get(&m, H_SEGMENTS);
            if head != seen {
                seen = head;
                sizes.push(m.read_u64(head + offset_of!(SegmentHeader, size) as u64));
            }
        }
        assert_eq!(sizes, [8 << 20, 16 << 20, 32 << 20]);
        assert_eq!(next_segment(128 << 20, 64), MAX_SEGMENT);
        assert_eq!(next_segment(MAX_SEGMENT, 64), MAX_SEGMENT, "the cap");
        assert_eq!(next_segment(MAX_SEGMENT, MAX_SEGMENT), MAX_SEGMENT + COMMIT_STEP, "a block's own need");
    }

    #[test]
    fn segments_grow_and_large_blocks_have_their_own_memory() {
        let mut m = Mock::default();
        let h = create(&mut m, 0, 0).unwrap();
        let mut last = 0;
        for _ in 0..20 {
            last = h.alloc(&mut m, 0, 400 * 1024).unwrap();
        }
        assert!(last > h.0 + SEGMENT, "a second segment");
        let big = h.alloc(&mut m, HEAP_ZERO_MEMORY, 3 << 20).unwrap();
        assert_eq!(h.size(&m, big), Some(3 << 20));
        let big2 = h.alloc(&mut m, 0, 1 << 20).unwrap();
        assert!(h.free(&mut m, big));
        assert_eq!(m.released, 1);
        assert!(h.destroy(&mut m));
        assert!(m.mem.is_empty(), "everything released, big2 at {big2:#x} too");
    }

    #[test]
    fn realloc_in_place_and_moving() {
        let mut m = Mock::default();
        let h = create(&mut m, 0, 0).unwrap();
        let a = h.alloc(&mut m, 0, 20).unwrap();
        m.write_u64(a, 0x1122_3344);
        assert_eq!(h.realloc(&mut m, 0, a, 8), Some(a), "shrinks in place");
        assert_eq!(h.realloc(&mut m, HEAP_ZERO_MEMORY, a, 16), Some(a), "fits the class");
        assert_eq!(m.read_u64(BuffPtr::<u64>::new(a).add(1).addr()), 0, "grown part zeroed");
        assert_eq!(h.realloc(&mut m, HEAP_REALLOC_IN_PLACE_ONLY, a, 4000), None);
        let b = h.realloc(&mut m, 0, a, 4000).unwrap();
        assert_ne!(b, a);
        assert_eq!(m.read_u64(b), 0x1122_3344);
        assert_eq!(h.size(&m, a), None, "old block freed");
        let big = h.realloc(&mut m, 0, b, 1 << 20).unwrap();
        assert_eq!(m.read_u64(big), 0x1122_3344);
        assert_eq!(h.realloc(&mut m, 0, big, (1 << 20) + 100), Some(big), "the reservation has room");
    }

    /// D1079: a free after process exit began succeeds and changes nothing,
    /// so a second free of the same block does too, and pointers that are no
    /// busy block fail as ever.
    #[test]
    fn nothing_is_released_once_exit_has_begun() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let class = Heap::cache_class(40).unwrap();
        let small = h.alloc(&mut m, 0, 40).unwrap();
        let large = h.alloc(&mut m, 0, LARGE * 2).unwrap();
        let freed = h.alloc(&mut m, 0, 40).unwrap();
        assert!(h.free(&mut m, freed));
        let (cached, _) = h.cache_take(&mut m, Heap::cache_class(100).unwrap(), 1);
        for p in [small, large] {
            m.write_u64(p, 0);
            m.write_u64(BuffPtr::<u64>::new(p).add(1).addr(), 0x1122_3344);
        }
        assert!(h.cacheable(&m, small).is_some());
        h.begin_exit(&mut m);
        h.begin_exit(&mut m);
        assert_eq!(h.cacheable(&m, small), None, "no thread cache takes a block");
        for p in [small, large] {
            for _ in 0..2 {
                assert!(h.free(&mut m, p), "{p:#x}");
                assert_eq!(m.read_u64(p), 0);
                assert_eq!(m.read_u64(BuffPtr::<u64>::new(p).add(1).addr()), 0x1122_3344);
                assert!(h.validate(&m, p), "still a busy block");
            }
        }
        assert_eq!(m.released, 0);
        for p in [freed, cached + HEADER, small + 16, small + 8, large + 16, 0x10, 0x20_0000_0000] {
            assert!(!h.free(&mut m, p), "{p:#x}");
        }
        assert!(h.free(&mut m, 0), "NULL");
        // New blocks still come from what was free before, never from a block
        // freed since.
        assert_eq!(h.alloc(&mut m, 0, 40), Some(freed));
        assert_ne!(h.alloc(&mut m, 0, 40), Some(small));
        assert_eq!(h.cache_take(&mut m, class, 2).1, 2);
        // A moving realloc leaves the old block as it was.
        let moved = h.realloc(&mut m, 0, small, 4000).unwrap();
        assert_ne!(moved, small);
        for p in [small, moved] {
            assert_eq!(m.read_u64(BuffPtr::<u64>::new(p).add(1).addr()), 0x1122_3344);
        }
        // A new segment does not undo it.
        for _ in 0..(SEGMENT / (64 << 10)) + 2 {
            h.alloc(&mut m, 0, 60 << 10).unwrap();
        }
        assert_ne!(h.get(&m, H_SEGMENTS), 0);
        assert_eq!(h.cacheable(&m, moved), None);
        assert!(h.free(&mut m, moved) && h.free(&mut m, moved));
        // A destroyed heap is no heap, and its memory stays.
        assert!(h.destroy(&mut m));
        assert!(!h.destroy(&mut m) && !h.free(&mut m, small));
        assert_eq!(m.read_u64(BuffPtr::<u64>::new(small).add(1).addr()), 0x1122_3344);
        assert_eq!(m.released, 0);
        // Not a heap: nothing is written.
        Heap(0).begin_exit(&mut m);
    }

    /// Every entry of `h`, checked against the heap's own fields.
    fn walk_all(m: &Mock, h: Heap) -> std::vec::Vec<RtlHeapWalkEntry> {
        let mut all = std::vec::Vec::new();
        let mut at = RtlHeapWalkEntry::default();
        while let Some(e) = h.walk(m, &at).unwrap() {
            all.push(e);
            assert!(all.len() < 10_000, "the walk ends");
            at = e;
        }
        all
    }

    const SEG: u16 = RtlHeapWalkEntry::SEGMENT;
    const UNCOMMITTED: u16 = RtlHeapWalkEntry::UNCOMMITTED_RANGE;

    fn flags_of(all: &[RtlHeapWalkEntry], p: u64) -> Option<(u16, u64)> {
        all.iter().find(|e| e.flags & (SEG | UNCOMMITTED) == 0 && e.data_address == p).map(|e| (e.flags, e.data_size))
    }

    /// The entries of each segment tile it: header, blocks, uncommitted
    /// range, with no gap and no overlap.
    fn assert_tiled(m: &Mock, all: &[RtlHeapWalkEntry]) {
        for (n, (i, s)) in all.iter().enumerate().filter(|(_, e)| e.flags == SEG).enumerate() {
            assert_eq!(s.segment_index as usize, n);
            let mut at = s.first_entry;
            for e in all[i + 1..].iter().take_while(|e| e.flags != SEG) {
                if at == s.last_entry {
                    break; // the large blocks after the last segment
                }
                assert_eq!(e.segment_index, s.segment_index);
                if e.flags == UNCOMMITTED {
                    assert_eq!(e.data_address, at);
                    assert_eq!(e.data_size, s.uncommitted_size as u64);
                    at += e.data_size;
                    continue;
                }
                assert_eq!(e.data_address, at + HEADER);
                let t = m.read_u64(Heap::tag_word(at));
                at = match small_tag(t) {
                    Some((busy, class)) => {
                        assert_eq!(busy, e.flags == RtlHeapWalkEntry::BUSY);
                        at + class_size(class)
                    }
                    // The rest of what is committed.
                    None => {
                        assert_eq!((t, e.flags), (0, 0));
                        s.data_address + s.committed_size as u64
                    }
                };
            }
            assert_eq!(at, s.last_entry, "segment {i} is covered");
            assert_eq!(s.data_address + s.data_size, s.last_entry);
            assert_eq!((s.committed_size + s.uncommitted_size) as u64, s.data_size);
        }
    }

    #[test]
    fn a_walk_reports_every_block_as_it_is() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        // An empty heap: its segment, the free rest and what is uncommitted.
        let all = walk_all(&m, h);
        assert_eq!(all.iter().map(|e| e.flags).collect::<std::vec::Vec<_>>(), [SEG, 0, UNCOMMITTED]);
        assert_eq!((all[0].data_address, all[0].data_size), (h.0, SEGMENT));
        assert_eq!(all[1].data_size, COMMIT_STEP - FIRST_BLOCK - HEADER);
        assert_eq!(all[2].data_address, h.get(&m, H_COMMITTED));
        assert_tiled(&m, &all);

        let a = h.alloc(&mut m, 0, 24).unwrap();
        let b = h.alloc(&mut m, 0, 100).unwrap();
        let empty = h.alloc(&mut m, 0, 0).unwrap();
        let c = h.alloc(&mut m, 0, 5000).unwrap();
        let big = h.alloc(&mut m, 0, LARGE * 2).unwrap();
        let big2 = h.alloc(&mut m, 0, LARGE * 3 + 5).unwrap();
        assert!(h.free(&mut m, b));
        let (cached, _) = h.cache_take(&mut m, Heap::cache_class(40).unwrap(), 1);
        let all = walk_all(&m, h);
        assert_tiled(&m, &all);
        let busy = RtlHeapWalkEntry::BUSY;
        assert_eq!(flags_of(&all, a), Some((busy, 24)));
        assert_eq!(flags_of(&all, b), Some((0, 112)), "freed: what the 128-byte class can hold");
        assert_eq!(flags_of(&all, empty), Some((busy, 0)));
        assert_eq!(flags_of(&all, c), Some((busy, 5000)));
        assert_eq!(flags_of(&all, cached + HEADER), Some((0, 48)), "in a thread's cache");
        assert_eq!(flags_of(&all, big), Some((busy, LARGE * 2)));
        assert_eq!(flags_of(&all, big2), Some((busy, LARGE * 3 + 5)));
        assert_eq!(all.iter().filter(|e| e.flags & busy != 0).count(), 5, "nothing else is busy");
        // Large blocks come last, each its own region.
        let large: std::vec::Vec<_> = all[all.len() - 2..].iter().map(|e| (e.data_address, e.segment_index)).collect();
        assert_eq!(large, [(big2, 1), (big, 2)]);
        // A released block is no entry any more; the last one ends the walk.
        assert!(h.free(&mut m, big));
        assert_eq!(h.walk(&m, all.last().unwrap()), Err(BadEntry), "released since");
        assert_eq!(h.walk(&m, &all[all.len() - 2]), Ok(None));
    }

    #[test]
    fn a_walk_goes_through_the_segments_oldest_first() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let mut blocks = std::vec::Vec::new();
        let mut i = 0;
        while h.later_segments(&m).count() < 3 {
            blocks.push((h.alloc(&mut m, 0, (60 << 10) + i).unwrap(), (60 << 10) + i));
            i += 1;
        }
        let all = walk_all(&m, h);
        assert_tiled(&m, &all);
        let segments: std::vec::Vec<_> = all.iter().filter(|e| e.flags == SEG).map(|e| e.data_size).collect();
        assert_eq!(segments, [4 << 20, 8 << 20, 16 << 20, 32 << 20]);
        let found: std::vec::Vec<_> =
            all.iter().filter(|e| e.flags == RtlHeapWalkEntry::BUSY).map(|e| (e.data_address, e.data_size)).collect();
        assert_eq!(found, blocks, "in the order they were carved");
        // The committed end is computed; the heap keeps the current one.
        let last = all.iter().rfind(|e| e.flags == SEG).unwrap();
        assert_eq!(last.data_address + last.committed_size as u64, h.get(&m, H_COMMITTED));
    }

    #[test]
    fn a_walk_covers_full_fixed_heaps_and_refuses_what_is_no_entry() {
        let mut m = Mock::default();
        let h = create(&mut m, 0, 0x2_0000).unwrap();
        while h.alloc(&mut m, 0, 0).is_some() {}
        let all = walk_all(&m, h);
        assert_tiled(&m, &all);
        assert_eq!(all.len() as u64, 1 + (0x2_0000 - FIRST_BLOCK) / 32, "no free rest and no uncommitted range");
        let at = |data_address, flags| RtlHeapWalkEntry { data_address, flags, ..Default::default() };
        let other = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let theirs = other.alloc(&mut m, 0, 32).unwrap();
        for bad in [
            at(8, 0),
            at(h.0, 0),
            at(h.0 + 8, SEG),
            at(h.0 + 0x1000, UNCOMMITTED),
            at(all[1].data_address + 8, 1),
            at(all[1].data_address + 16, 1),
            at(theirs, 1),
            at(0x20_0000_0000, 1),
            at(u64::MAX, 1),
        ] {
            assert_eq!(h.walk(&m, &bad), Err(BadEntry), "{bad:x?}");
        }
        assert_eq!(Heap(0).walk(&m, &at(0, 0)), Err(BadEntry));
        // A header the program wrote over ends the walk.
        m.write_u64(Heap::tag_word(all[3].data_address - HEADER), 0);
        assert_eq!(h.walk(&m, &all[2]), Err(BadEntry));
    }

    #[test]
    fn usage_counts_what_the_heap_holds() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let empty = Usage {
            allocated: 0,
            committed: COMMIT_STEP,
            reserved: SEGMENT,
            largest_free: COMMIT_STEP - FIRST_BLOCK - HEADER,
        };
        assert_eq!(h.usage(&m), Ok(empty));
        let (a, b) = (h.alloc(&mut m, 0, 100).unwrap(), h.alloc(&mut m, 0, 40_000).unwrap());
        let large = h.alloc(&mut m, 0, LARGE + 5).unwrap();
        let u = h.usage(&m).unwrap();
        let of_its_own = (LARGE + 5 + HEADER).next_multiple_of(HEADER) + LARGE_HEADER;
        assert_eq!(u.allocated, 100 + 40_000 + LARGE + 5);
        assert_eq!(u.committed, COMMIT_STEP + of_its_own.next_multiple_of(0x1000));
        assert_eq!(u.reserved - u.committed, SEGMENT - COMMIT_STEP);
        assert!(h.free(&mut m, b) && h.free(&mut m, large));
        let u = h.usage(&m).unwrap();
        assert_eq!((u.allocated, u.committed), (100, COMMIT_STEP));
        assert_eq!(u.largest_free, class_of(40_000 + HEADER).1 - HEADER);
        // A second segment, and no heap or a broken one.
        for _ in 0..2 * SEGMENT / LARGE {
            h.alloc(&mut m, 0, LARGE - HEADER).unwrap();
        }
        let u = h.usage(&m).unwrap();
        assert!(u.reserved > SEGMENT && u.committed <= u.reserved && u.allocated <= u.committed);
        let mut covered = 0;
        h.ranges(&m, |_, bytes| covered += bytes);
        assert_eq!(covered, u.committed);
        m.write_u64(Heap::tag_word(a - HEADER), 0);
        assert_eq!(h.usage(&m), Err(BadEntry));
        assert_eq!(Heap(0).usage(&m), Err(BadEntry));
    }

    #[test]
    fn free_blocks_are_zeroed_and_still_free() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let p: [u64; 3] = core::array::from_fn(|_| h.alloc(&mut m, 0, 64).unwrap());
        let words = |p: u64| (p..p + 64).step_by(8);
        for at in p.into_iter().flat_map(words) {
            m.write_u64(at, 0x5555);
        }
        assert!(h.free(&mut m, p[0]) && h.free(&mut m, p[2]));
        assert_eq!(h.zero_free(&mut m), Ok(()));
        // Past the link.
        let any = |p| words(p).skip(1).fold(0, |any, at| any | m.read_u64(at));
        assert_eq!([any(p[0]), any(p[1]), any(p[2])], [0, 0x5555, 0]);
        assert!(h.validate(&m, 0));
        assert_eq!([h.alloc(&mut m, 0, 64), h.alloc(&mut m, 0, 64)], [Some(p[2]), Some(p[0])]);
        assert_eq!(Heap(0).zero_free(&mut m), Err(BadEntry));
    }

    #[test]
    fn fixed_heaps_do_not_grow() {
        let mut m = Mock::default();
        let h = create(&mut m, 0, 0x1_0000).unwrap();
        assert_eq!(h.alloc(&mut m, 0, 0x2_0000), None, "more than the heap");
        assert_eq!(h.alloc(&mut m, 0, LARGE), None, "no large blocks");
        // Run r1's 64-bit half a megabyte and a bit.
        let h2 = create(&mut m, 0, 1 << 20).unwrap();
        assert_eq!(h2.alloc(&mut m, 0, 1 << 20), None);
        let block = h2.alloc(&mut m, 0, LARGE).unwrap();
        assert!(h2.free(&mut m, block));
        assert_eq!(h2.alloc(&mut m, 0, LARGE + 0x100), Some(block));
        let mut n = 0;
        while h.alloc(&mut m, 0, 1000).is_some() {
            n += 1;
        }
        assert!((50..64).contains(&n), "{n} blocks of 1000 bytes in 64 KiB");
        let g = create(&mut m, HEAP_GROWABLE, 0x1_0000).unwrap();
        assert!(g.alloc(&mut m, 0, 0x2_0000).is_some(), "growable heaps take the reserve as a hint");
    }

    #[test]
    fn executable_heaps_commit_all_their_memory_executable() {
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_CREATE_ENABLE_EXECUTE | HEAP_GROWABLE, 0).unwrap();
        assert!(h.alloc(&mut m, 0, 0x2_0000).is_some(), "grows the first segment");
        assert!(h.alloc(&mut m, 0, LARGE + 1).is_some(), "a large block");
        for _ in 0..12 {
            assert!(h.alloc(&mut m, 0, LARGE - 0x100).is_some(), "fills segments, starting new ones");
        }
        assert!(m.commits.len() > 3 && m.commits.iter().all(|c| c.2), "{:?}", m.commits);
        let n = m.commits.len();
        let plain = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        assert!(plain.alloc(&mut m, 0, LARGE + 1).is_some());
        assert!(m.commits[n..].iter().all(|c| !c.2), "ordinary heaps stay non-executable");
    }

    #[test]
    fn bad_heaps_and_requests_fail() {
        let mut m = Mock::default();
        let h = create(&mut m, 0, 0).unwrap();
        assert!(!Heap(0).valid(&m));
        assert!(!Heap(h.0 + 0x10).valid(&m));
        assert_eq!(h.alloc(&mut m, 0, MAX_REQUEST + 1), None);
        let a = h.alloc(&mut m, 0, 8).unwrap();
        m.write_u64(h.0, 0);
        assert_eq!(h.alloc(&mut m, 0, 8), None, "a corrupt header");
        assert!(!h.free(&mut m, a));
    }

    #[test]
    fn foreign_pointers_are_refused_without_reading_them() {
        // The mock panics on any access outside committed memory, so these
        // pass only if the heap never looks behind such pointers.
        let mut m = Mock::default();
        let h = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let other = create(&mut m, HEAP_GROWABLE, 0).unwrap();
        let theirs = other.alloc(&mut m, 0, 32).unwrap();
        let small = h.alloc(&mut m, 0, 32).unwrap();
        let large = h.alloc(&mut m, 0, LARGE * 2).unwrap();
        for p in [0x10, 0x20_0000_0000, theirs, h.0 + SEGMENT - 0x100, large + 0x1000] {
            assert!(!h.free(&mut m, p), "{p:#x}");
            assert_eq!(h.size(&m, p), None, "{p:#x}");
            assert!(!h.validate(&m, p), "{p:#x}");
            assert_eq!(h.realloc(&mut m, 0, p, 64), None, "{p:#x}");
        }
        // Fill the first segment so a second one starts; blocks of both stay
        // known.
        let mut last = 0;
        for _ in 0..(SEGMENT / (64 << 10)) + 2 {
            last = h.alloc(&mut m, 0, 60 << 10).unwrap();
        }
        assert_ne!(h.get(&m, H_SEGMENTS), 0, "a second segment");
        assert_eq!(h.size(&m, small), Some(32));
        assert_eq!(h.size(&m, last), Some(60 << 10));
        assert!(h.free(&mut m, large));
        assert_eq!(h.size(&m, large), None, "a released large block");
        assert!(h.free(&mut m, small) && h.free(&mut m, last));
    }

    #[test]
    fn the_flags_say_whether_a_heap_grows() {
        let mut m = Mock::default();
        let mut of = |flags, reserve| create(&mut m, flags, reserve).unwrap().flags(&m);
        assert_eq!(of(HEAP_GROWABLE | HEAP_NO_SERIALIZE, 0), HEAP_GROWABLE | HEAP_NO_SERIALIZE);
        assert_eq!(of(HEAP_GENERATE_EXCEPTIONS, 0x10000), HEAP_GENERATE_EXCEPTIONS);
        assert_eq!(of(0, 0), HEAP_GROWABLE);
    }
}
