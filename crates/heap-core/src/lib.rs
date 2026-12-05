//! The layout logic of guest-common's allocators (D682 item 2): blocks of
//! the process heap for Rust layouts. It was bcrypt.dll's `cng::heap`
//! (D623); its rules are unchanged, and `SecretHeap` keeps them all.
//!
//! guest-common's `heap` module implements Rust's `Allocator` for
//! `ProcessHeap` and `SecretHeap`, and bcrypt.dll's `GlobalAlloc`, over
//! these functions; the process heap is reached through [`RawHeap`], which
//! each DLL backs with ntdll's `RtlAllocateHeap`/`RtlFreeHeap` and plain or
//! volatile guest-memory writes.
//!
//! - A layout aligned to at most [`HEAP_ALIGN`] is one heap block of its
//!   size (1 byte for a zero size, so every allocation is a real block that
//!   [`deallocate`] frees): the x64 heap returns blocks aligned to
//!   `MEMORY_ALLOCATION_ALIGNMENT`, 16 bytes.
//! - A layout aligned to more is a block of `size + align` bytes. The
//!   returned address is the first multiple of `align` at least 8 bytes into
//!   the block; the 8 bytes before it hold the block's address.
//! - A zeroed allocation asks the heap for a zeroed block
//!   (`HEAP_ZERO_MEMORY`), so its bytes are zero whatever the alignment.
//! - [`deallocate`] with [`Free::Wiped`] wipes the layout's bytes (for an
//!   over-aligned layout the whole block, its saved address included)
//!   before the block goes back to the heap, so no secret survives in freed
//!   memory. A [`reallocate`] is an allocation, a copy and a [`deallocate`]
//!   of the old block in the same mode: nothing moves a secret block without
//!   wiping it (`RtlReAllocateHeap` is never used).
//! - Failure is 0: the heap's, an overflowing size, or a block the heap
//!   returned misaligned (freed again). The caller answers it (Rust's
//!   `Allocator` contract: an `AllocError`).

#![no_std]

/// The alignment of every process-heap block on x64
/// (`MEMORY_ALLOCATION_ALIGNMENT`, `winnt.h`).
pub const HEAP_ALIGN: u64 = 16;

/// The process-heap operations the allocators use, on guest addresses.
pub trait RawHeap {
    /// `RtlAllocateHeap(ProcessHeap, zeroed ? HEAP_ZERO_MEMORY : 0, size)`:
    /// a block of at least `size` bytes, or 0.
    fn alloc(&self, size: u64, zeroed: bool) -> u64;
    /// `RtlFreeHeap(ProcessHeap, 0, block)`.
    fn free(&self, block: u64);
    /// Zero `len` bytes at `addr` with writes the compiler cannot drop.
    fn wipe(&self, addr: u64, len: u64);
    /// Copy `len` bytes from `src` to `dst` (the ranges do not overlap).
    fn copy(&self, dst: u64, src: u64, len: u64);
    fn read_u64(&self, addr: u64) -> u64;
    fn write_u64(&self, addr: u64, v: u64);
}

/// How a block goes back to the heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Free {
    /// `ProcessHeap`: as it is.
    Plain,
    /// `SecretHeap`: wiped first.
    Wiped,
}

/// The header just before an over-aligned allocation (the 8 bytes the
/// module docs describe): the address of the heap block it lies in.
#[repr(C)]
struct Header {
    raw: u64,
}

const _: () = assert!(size_of::<Header>() == 8 && core::mem::offset_of!(Header, raw) == 0);

/// The header's size: an over-aligned allocation starts at least this far
/// into its block.
const SAVED: u64 = size_of::<Header>() as u64;

/// The address of the header's `raw` for the over-aligned allocation at
/// `user`.
fn saved_raw(user: u64) -> u64 {
    user - SAVED + core::mem::offset_of!(Header, raw) as u64
}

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
/// `Layout` guarantees), zeroed if asked: its address, or 0.
pub fn allocate<H: RawHeap>(heap: &H, size: u64, align: u64, zeroed: bool) -> u64 {
    let Some(request) = block_size(size, align) else { return 0 };
    let raw = heap.alloc(request, zeroed);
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
    heap.write_u64(saved_raw(user), raw);
    user
}

/// Free what [`allocate`] returned for the same `size` and `align`, wiping
/// it first for [`Free::Wiped`].
pub fn deallocate<H: RawHeap>(heap: &H, addr: u64, size: u64, align: u64, free: Free) {
    let (raw, len) = if align <= HEAP_ALIGN {
        (addr, size)
    } else {
        // `allocate` computed this sum without overflow.
        (heap.read_u64(saved_raw(addr)), size + align)
    };
    if free == Free::Wiped {
        heap.wipe(raw, len);
    }
    heap.free(raw);
}

/// Move what [`allocate`] returned at `addr` for `old` (size, align) into a
/// new block for `new` (size, align), zeroed past the copied bytes if
/// asked: the new address, or 0 with the old block untouched. The first
/// `min(old.0, new.0)` bytes are copied and the old block is freed in
/// `free`'s mode (Rust's `grow` and `shrink`).
pub fn reallocate<H: RawHeap>(heap: &H, addr: u64, old: (u64, u64), new: (u64, u64), zeroed: bool, free: Free) -> u64 {
    let to = allocate(heap, new.0, new.1, zeroed);
    if to == 0 {
        return 0;
    }
    heap.copy(to, addr, old.0.min(new.0));
    deallocate(heap, addr, old.0, old.1, free);
    to
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    extern crate std;
    use std::collections::BTreeMap;
    use std::vec::Vec;

    const BASE: u64 = 0x10_0000;

    /// A heap over a byte arena: blocks are handed out at multiples of
    /// `grain` (16 as on x64, or a misaligned `grain` to test the check),
    /// filled with 0xA5 unless zeroed; frees and wipes are recorded.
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
        fn wipes(&self) -> usize {
            self.log.borrow().iter().filter(|e| e.0 == "wipe").count()
        }
    }

    impl RawHeap for Arena {
        fn alloc(&self, size: u64, zeroed: bool) -> u64 {
            if self.fail {
                return 0;
            }
            let at = *self.next.borrow() + self.offset;
            *self.next.borrow_mut() = (at + size).next_multiple_of(HEAP_ALIGN) + HEAP_ALIGN;
            self.fill(at, size, if zeroed { 0 } else { 0xA5 });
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
        fn copy(&self, dst: u64, src: u64, len: u64) {
            let (d, s) = ((dst - BASE) as usize, (src - BASE) as usize);
            self.mem.borrow_mut().copy_within(s..s + len as usize, d);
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
    /// one the heap gave; freeing it wiped wipes every byte of it first.
    #[test]
    fn every_layout_is_aligned_inside_its_block_and_wiped_before_it_is_freed() {
        for align in ALIGNS {
            for size in SIZES {
                let h = Arena::new();
                let p = allocate(&h, size, align, false);
                assert_ne!(p, 0);
                assert!(p.is_multiple_of(align), "size {size} align {align}: {p:#x}");
                let (raw, len) = h.live.borrow().iter().next().map(|(&r, &l)| (r, l)).unwrap();
                assert_eq!(Some(len), block_size(size, align));
                assert!(p >= raw && p + size <= raw + len, "size {size} align {align}");
                if align > HEAP_ALIGN {
                    assert!(p - raw >= SAVED && p - raw <= align);
                    assert_eq!(h.read_u64(saved_raw(p)), raw);
                }
                h.fill(p, size, 0x5A);
                deallocate(&h, p, size, align, Free::Wiped);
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

    /// A plain free gives the same block back without touching its bytes.
    #[test]
    fn a_plain_free_frees_the_same_block_unwiped() {
        for align in ALIGNS {
            for size in SIZES {
                let h = Arena::new();
                let p = allocate(&h, size, align, false);
                let raw = *h.live.borrow().keys().next().unwrap();
                h.fill(p, size, 0x5A);
                deallocate(&h, p, size, align, Free::Plain);
                assert_eq!(h.live(), 0);
                assert_eq!(h.wipes(), 0);
                assert_eq!(h.log.borrow().last(), Some(&("free", raw, 0)));
                assert!((p..p + size).all(|a| h.byte(a) == 0x5A), "size {size} align {align}");
            }
        }
    }

    /// A zeroed allocation is zero for every layout, the saved address of
    /// an over-aligned one excepted (it lies before the returned address).
    #[test]
    fn zeroed_allocations_are_zero() {
        for align in ALIGNS {
            for size in SIZES {
                let h = Arena::new();
                let p = allocate(&h, size, align, true);
                assert!((p..p + size).all(|a| h.byte(a) == 0), "size {size} align {align}");
                assert_eq!(h.log.borrow()[0].0, "alloc");
                deallocate(&h, p, size, align, Free::Plain);
            }
        }
    }

    /// Zero-sized layouts are distinct live blocks, each freed on its own
    /// (Rust's `Allocator` contract for a zero-sized `allocate`).
    #[test]
    fn zero_sized_layouts_are_distinct_blocks() {
        let h = Arena::new();
        let ps: Vec<u64> = ALIGNS.iter().map(|&a| allocate(&h, 0, a, false)).collect();
        assert!(ps.iter().all(|&p| p != 0));
        let mut sorted = ps.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ps.len());
        for (&p, &a) in ps.iter().zip(&ALIGNS) {
            deallocate(&h, p, 0, a, Free::Plain);
        }
        assert_eq!(h.live(), 0);
    }

    /// The heap's failure, an overflowing size and a misaligned block are
    /// 0; the misaligned block goes back to the heap.
    #[test]
    fn failures_are_zero_and_leak_nothing() {
        let mut h = Arena::new();
        h.fail = true;
        assert_eq!(allocate(&h, 64, 8, false), 0);
        assert_eq!(allocate(&h, 64, 64, true), 0);
        h.fail = false;
        assert_eq!(block_size(u64::MAX - 10, 32), None);
        assert_eq!(allocate(&h, u64::MAX - 10, 32, false), 0);
        assert!(h.log.borrow().is_empty(), "nothing asked of the heap");
        h.offset = 8;
        assert_eq!(allocate(&h, 64, 16, false), 0);
        assert_eq!(h.live(), 0, "freed again");
        assert_ne!(allocate(&h, 64, 8, false), 0, "8 bytes suffice for align 8");
    }

    /// Two allocations never overlap, and each keeps its bytes until it is
    /// freed: freeing one wipes nothing of the other.
    #[test]
    fn allocations_are_independent() {
        let h = Arena::new();
        let a = allocate(&h, 40, 64, false);
        let b = allocate(&h, 40, 8, false);
        h.fill(a, 40, 1);
        h.fill(b, 40, 2);
        deallocate(&h, a, 40, 64, Free::Wiped);
        assert!((b..b + 40).all(|x| h.byte(x) == 2));
        deallocate(&h, b, 40, 8, Free::Wiped);
        assert_eq!(h.live(), 0);
    }

    /// Growing and shrinking keep the common bytes, zero the new ones when
    /// asked, change alignment if asked, and free the old block in the
    /// allocator's mode; a failed move leaves the old block as it was.
    #[test]
    fn reallocation_keeps_the_common_bytes_and_frees_the_old_block() {
        let moves = [((10, 8), (100, 8)), ((100, 8), (10, 8)), ((40, 8), (40, 64)), ((40, 64), (200, 4096))];
        for (old, new) in moves {
            for (zeroed, free) in [(false, Free::Plain), (true, Free::Wiped)] {
                let h = Arena::new();
                let p = allocate(&h, old.0, old.1, false);
                for i in 0..old.0 {
                    h.fill(p + i, 1, i as u8 + 1);
                }
                let q = reallocate(&h, p, old, new, zeroed, free);
                assert!(q != 0 && q.is_multiple_of(new.1));
                let kept = old.0.min(new.0);
                assert!((0..kept).all(|i| h.byte(q + i) == i as u8 + 1), "{old:?} -> {new:?}");
                if zeroed {
                    assert!((kept..new.0).all(|i| h.byte(q + i) == 0));
                }
                assert_eq!(h.live(), 1);
                assert_eq!(h.wipes(), usize::from(free == Free::Wiped));
                deallocate(&h, q, new.0, new.1, Free::Plain);
                assert_eq!(h.live(), 0);
            }
        }
        let mut h = Arena::new();
        let p = allocate(&h, 16, 8, false);
        h.fill(p, 16, 7);
        h.fail = true;
        assert_eq!(reallocate(&h, p, (16, 8), (64, 8), false, Free::Wiped), 0);
        assert_eq!(h.live(), 1);
        assert!((p..p + 16).all(|a| h.byte(a) == 7));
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
