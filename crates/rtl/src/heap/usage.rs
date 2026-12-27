//! What a heap holds, for ntdll's `RtlUsageHeap`, `RtlCompactHeap`,
//! `RtlZeroHeap` and `RtlProtectHeap` (D1277). All of it runs under the
//! heap's lock.

use super::*;

/// The bytes of a heap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Requested by the busy blocks.
    pub allocated: u64,
    pub committed: u64,
    pub reserved: u64,
    /// The largest free block that is committed, without its header.
    pub largest_free: u64,
}

impl Heap {
    /// The segments, the first one first, the others by age.
    fn segments<M: Memory>(self, m: &M) -> impl Iterator<Item = Segment> {
        core::iter::once(self.first_segment(m))
            .chain(self.later_segments(m).map(move |(b, _)| self.later_segment(m, b)))
    }

    /// The base and the reservation, all committed, of each large block.
    fn larges<M: Memory>(self, m: &M) -> impl Iterator<Item = (u64, u64)> {
        let mut large = self.get(m, H_LARGE);
        core::iter::from_fn(move || {
            let base = (large != 0).then_some(large)?;
            large = m.read_u64(base + offset_of!(LargeHeader, next) as u64);
            Some((base, m.read_u64(base + offset_of!(LargeHeader, reservation) as u64)))
        })
    }

    /// Call `f` with each block of segment `s` that was carved: its header's
    /// address, whether it is busy, and its bytes with the header.
    fn blocks<M: Memory>(self, m: &M, s: Segment, mut f: impl FnMut(u64, bool, u64)) -> Result<(), BadEntry> {
        let mut block = s.first;
        while block < s.carved {
            let (busy, class) = small_tag(m.read_u64(Heap::tag_word(block))).ok_or(BadEntry)?;
            f(block, busy, class_size(class));
            block += class_size(class);
        }
        Ok(())
    }

    /// `RtlUsageHeap`, `RtlCompactHeap`: `BadEntry` if this is no heap or a
    /// block's header is overwritten.
    pub fn usage<M: Memory>(self, m: &M) -> Result<Usage, BadEntry> {
        if !self.valid(m) {
            return Err(BadEntry);
        }
        let mut u = Usage::default();
        for s in self.segments(m) {
            u.committed += s.committed - s.base;
            u.reserved += s.end - s.base;
            u.largest_free = u.largest_free.max((s.committed - s.carved).saturating_sub(HEADER));
            self.blocks(m, s, |block, busy, bytes| {
                if busy {
                    u.allocated += m.read_u64(Heap::size_word(block));
                } else {
                    u.largest_free = u.largest_free.max(bytes - HEADER);
                }
            })?;
        }
        for (base, bytes) in self.larges(m) {
            u.allocated += m.read_u64(Heap::size_word(base + LARGE_HEADER));
            u.committed += bytes;
            u.reserved += bytes;
        }
        Ok(u)
    }

    /// `RtlZeroHeap`: zero the memory of the free blocks, but for the link of
    /// the free list in it. A block in a thread's cache stays as it is, for
    /// that thread may take it at any moment (D393).
    pub fn zero_free<M: Memory>(self, m: &mut M) -> Result<(), BadEntry> {
        if !self.valid(m) {
            return Err(BadEntry);
        }
        for class in 2..CLASSES {
            let mut b = self.get(m, free_list(class));
            while b != 0 {
                if m.read_u64(Heap::tag_word(b)) != tag(FREE, class) {
                    return Err(BadEntry);
                }
                let after_link = HEADER + size_of::<u64>() as u64;
                m.zero(b + after_link, class_size(class) - after_link);
                b = m.read_u64(Heap::link_word(b));
            }
        }
        Ok(())
    }

    /// The heap's flags, as `RtlCreateHeap` takes them.
    pub fn flags<M: Memory>(self, m: &M) -> u32 {
        self.get(m, H_FLAGS) as u32 & !HEAP_GROWABLE | if self.fixed(m) { 0 } else { HEAP_GROWABLE }
    }

    /// Is the heap's memory executable?
    pub fn is_executable<M: Memory>(self, m: &M) -> bool {
        self.executable(m)
    }

    /// `RtlProtectHeap`: call `f` with the start and size of each segment's
    /// committed memory, the one with the heap's header first. The large blocks
    /// are not told: Windows leaves theirs as it is (native run 52106714478,
    /// D1416). Nothing is read of a range once `f` has had it.
    pub fn ranges<M: Memory>(self, m: &M, mut f: impl FnMut(u64, u64)) {
        if !self.valid(m) {
            return;
        }
        for s in self.segments(m) {
            f(s.base, s.committed - s.base);
        }
    }
}
