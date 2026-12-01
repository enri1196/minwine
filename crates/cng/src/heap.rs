//! The logic of bcrypt.dll's Rust allocator (D623): blocks of the process
//! heap, each wiped before it is freed.
//!
//! `guest-dlls/bcrypt` implements Rust's `GlobalAlloc` and `Allocator` for
//! its `ptr::Heap` over these two functions; the process heap is reached
//! through [`RawHeap`], which bcrypt.dll backs with ntdll's
//! `RtlAllocateHeap`/`RtlFreeHeap` (flags 0) and volatile writes.
//!
//! - A layout aligned to at most [`HEAP_ALIGN`] is one heap block of its
//!   size (1 byte for a zero size, so every allocation is a real block that
//!   [`deallocate`] frees): the x64 heap returns blocks aligned to
//!   `MEMORY_ALLOCATION_ALIGNMENT`, 16 bytes.
//! - A layout aligned to more is a block of `size + align` bytes. The
//!   returned address is the first multiple of `align` at least 8 bytes into
//!   the block; the 8 bytes before it hold the block's address.
//! - [`deallocate`] wipes the layout's bytes (for an over-aligned layout the
//!   whole block, its saved address included) before the block goes back to
//!   the heap, so no private-key integer survives in freed memory. A
//!   reallocation is an allocation, a copy and a [`deallocate`]: nothing
//!   moves a block without wiping it (`RtlReAllocateHeap` is never used).
//! - Failure is 0: the heap's, an overflowing size, or a block the heap
//!   returned misaligned (freed again). The caller answers it (Rust's
//!   `GlobalAlloc` contract: a null pointer).

/// The alignment of every process-heap block on x64
/// (`MEMORY_ALLOCATION_ALIGNMENT`, `winnt.h`).
pub const HEAP_ALIGN: u64 = 16;

/// The process-heap operations the allocator uses, on guest addresses.
pub trait RawHeap {
    /// `RtlAllocateHeap(ProcessHeap, 0, size)`: a block of at least `size`
    /// bytes, or 0.
    fn alloc(&self, size: u64) -> u64;
    /// `RtlFreeHeap(ProcessHeap, 0, block)`.
    fn free(&self, block: u64);
    /// Zero `len` bytes at `addr` with writes the compiler cannot drop.
    fn wipe(&self, addr: u64, len: u64);
    fn read_u64(&self, addr: u64) -> u64;
    fn write_u64(&self, addr: u64, v: u64);
}

/// The size of the bytes after an over-aligned allocation's saved address.
const SAVED: u64 = 8;

/// The heap block a layout of `size` bytes aligned to `align` (a power of
/// two) takes, or `None` if it overflows.
pub fn block_size(size: u64, align: u64) -> Option<u64> {
    if align <= HEAP_ALIGN { Some(size.max(1)) } else { size.checked_add(align) }
}

/// The address an over-aligned allocation returns from the block at `raw`:
/// the first multiple of `align` at least [`SAVED`] bytes into it. With
/// `raw` a multiple of [`HEAP_ALIGN`] it lies at most `align` bytes in.
pub fn place(raw: u64, align: u64) -> u64 {
    (raw + SAVED).next_multiple_of(align)
}

/// A block for `size` bytes aligned to `align` (a power of two, as Rust's
/// `Layout` guarantees): its address, or 0.
pub fn allocate<H: RawHeap>(heap: &H, size: u64, align: u64) -> u64 {
    let Some(request) = block_size(size, align) else { return 0 };
    let raw = heap.alloc(request);
    if raw == 0 {
        return 0;
    }
    if !raw.is_multiple_of(align.min(HEAP_ALIGN)) {
        heap.free(raw);
        return 0;
    }
    if align <= HEAP_ALIGN {
        return raw;
    }
    let user = place(raw, align);
    heap.write_u64(user - SAVED, raw);
    user
}

/// Free what [`allocate`] returned for the same `size` and `align`, wiping
/// it first.
pub fn deallocate<H: RawHeap>(heap: &H, addr: u64, size: u64, align: u64) {
    if align <= HEAP_ALIGN {
        heap.wipe(addr, size);
        heap.free(addr);
        return;
    }
    let raw = heap.read_u64(addr - SAVED);
    // `allocate` computed this sum without overflow.
    heap.wipe(raw, size + align);
    heap.free(raw);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use std::collections::BTreeMap;
    use std::vec::Vec;

    const BASE: u64 = 0x10_0000;

    /// A heap over a byte arena: blocks are handed out at multiples of
    /// `grain` (16 as on x64, or a misaligned `grain` to test the check),
    /// filled with 0xA5; frees and wipes are recorded.
    struct Arena {
        mem: RefCell<Vec<u8>>,
        next: RefCell<u64>,
        live: RefCell<BTreeMap<u64, u64>>,
        log: RefCell<Vec<(&'static str, u64, u64)>>,
        offset: u64,
        fail: bool,
    }

    impl Arena {
        fn new() -> Arena {
            Arena {
                mem: RefCell::new(std::vec![0; 1 << 20]),
                next: RefCell::new(BASE),
                live: RefCell::new(BTreeMap::new()),
                log: RefCell::new(Vec::new()),
                offset: 0,
                fail: false,
            }
        }
        fn byte(&self, addr: u64) -> u8 {
            self.mem.borrow()[(addr - BASE) as usize]
        }
        fn fill(&self, addr: u64, len: u64, b: u8) {
            let at = (addr - BASE) as usize;
            self.mem.borrow_mut()[at..at + len as usize].fill(b);
        }
        fn live(&self) -> usize {
            self.live.borrow().len()
        }
    }

    impl RawHeap for Arena {
        fn alloc(&self, size: u64) -> u64 {
            if self.fail {
                return 0;
            }
            let at = *self.next.borrow() + self.offset;
            *self.next.borrow_mut() = (at + size).next_multiple_of(HEAP_ALIGN) + HEAP_ALIGN;
            self.fill(at, size, 0xA5);
            self.live.borrow_mut().insert(at, size);
            self.log.borrow_mut().push(("alloc", at, size));
            at
        }
        fn free(&self, block: u64) {
            assert!(self.live.borrow_mut().remove(&block).is_some(), "free of a block not live: {block:#x}");
            self.log.borrow_mut().push(("free", block, 0));
        }
        fn wipe(&self, addr: u64, len: u64) {
            self.fill(addr, len, 0);
            self.log.borrow_mut().push(("wipe", addr, len));
        }
        fn read_u64(&self, addr: u64) -> u64 {
            let at = (addr - BASE) as usize;
            u64::from_le_bytes(self.mem.borrow()[at..at + 8].try_into().unwrap())
        }
        fn write_u64(&self, addr: u64, v: u64) {
            let at = (addr - BASE) as usize;
            self.mem.borrow_mut()[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
    }

    const ALIGNS: [u64; 9] = [1, 2, 4, 8, 16, 32, 64, 4096, 1 << 16];
    const SIZES: [u64; 8] = [0, 1, 7, 8, 15, 16, 17, 4100];

    /// Every layout lands aligned, inside its block, and its block is the
    /// one the heap gave; freeing it wipes every byte of it first.
    #[test]
    fn every_layout_is_aligned_inside_its_block_and_wiped_before_it_is_freed() {
        for align in ALIGNS {
            for size in SIZES {
                let h = Arena::new();
                let p = allocate(&h, size, align);
                assert_ne!(p, 0);
                assert!(p.is_multiple_of(align), "size {size} align {align}: {p:#x}");
                let (raw, len) = h.live.borrow().iter().next().map(|(&r, &l)| (r, l)).unwrap();
                assert_eq!(Some(len), block_size(size, align));
                assert!(p >= raw && p + size <= raw + len, "size {size} align {align}");
                if align > HEAP_ALIGN {
                    assert!(p - raw >= SAVED && p - raw <= align);
                    assert_eq!(h.read_u64(p - SAVED), raw);
                }
                h.fill(p, size, 0x5A);
                deallocate(&h, p, size, align);
                assert_eq!(h.live(), 0);
                let log = h.log.borrow();
                let (wipe, free) = (log[log.len() - 2], log[log.len() - 1]);
                assert_eq!(wipe.0, "wipe");
                assert_eq!(free, ("free", raw, 0));
                let wiped = if align > HEAP_ALIGN { (raw, len) } else { (p, size) };
                assert_eq!((wipe.1, wipe.2), wiped);
                assert!((p..p + size).all(|a| h.byte(a) == 0), "size {size} align {align}");
                if align > HEAP_ALIGN {
                    assert!((raw..raw + len).all(|a| h.byte(a) == 0));
                }
            }
        }
    }

    /// The heap's failure, an overflowing size and a misaligned block are
    /// 0; the misaligned block goes back to the heap.
    #[test]
    fn failures_are_zero_and_leak_nothing() {
        let mut h = Arena::new();
        h.fail = true;
        assert_eq!(allocate(&h, 64, 8), 0);
        assert_eq!(allocate(&h, 64, 64), 0);
        h.fail = false;
        assert_eq!(block_size(u64::MAX - 10, 32), None);
        assert_eq!(allocate(&h, u64::MAX - 10, 32), 0);
        assert!(h.log.borrow().is_empty(), "nothing asked of the heap");
        h.offset = 8;
        assert_eq!(allocate(&h, 64, 16), 0);
        assert_eq!(h.live(), 0, "freed again");
        assert_ne!(allocate(&h, 64, 8), 0, "8 bytes suffice for align 8");
    }

    /// Two allocations never overlap, and each keeps its bytes until it is
    /// freed: freeing one wipes nothing of the other.
    #[test]
    fn allocations_are_independent() {
        let h = Arena::new();
        let a = allocate(&h, 40, 64);
        let b = allocate(&h, 40, 8);
        h.fill(a, 40, 1);
        h.fill(b, 40, 2);
        deallocate(&h, a, 40, 64);
        assert!((b..b + 40).all(|x| h.byte(x) == 2));
        deallocate(&h, b, 40, 8);
        assert_eq!(h.live(), 0);
    }

    /// The placement rule's bounds for a 16-aligned block.
    #[test]
    fn placement_stays_within_the_padding() {
        for align in [32u64, 64, 128, 4096] {
            for raw in (0..2 * align).step_by(HEAP_ALIGN as usize).map(|r| r + 0x1000) {
                let p = place(raw, align);
                assert!(p.is_multiple_of(align) && p - raw >= SAVED && p - raw <= align, "{raw:#x} {align}");
            }
        }
    }
}
