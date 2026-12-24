//! Memory zones and block lookasides (`RtlCreateMemoryZone`,
//! `RtlCreateMemoryBlockLookaside`, ...): the `RTL_MEMORY_ZONE` that phnt
//! documents, and lists of blocks by power-of-two size over one (D1165).
//! The caller holds the zone's or the lookaside's SRW lock.

use nt_types::status::NtStatus;

use crate::field;
use crate::mem::{At, Heap, Memory, Pages, Word};

/// `RTL_MEMORY_ZONE_SEGMENT`, in front of the memory it describes.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Segment<P> {
    pub next_segment: P,
    pub size: P,
    pub next: P,
    pub limit: P,
}

/// `RTL_MEMORY_ZONE`: its first segment, whose memory it is in.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Zone<P> {
    pub segment: Segment<P>,
    pub lock: P,
    pub lock_count: u32,
    /// The segment added last.
    pub first_segment: P,
}

const _: () = assert!(size_of::<Zone<u64>>() == 56 && size_of::<Zone<u32>>() == 28);

type Seg<M> = Segment<<M as Memory>::Ptr>;
type Z<M> = Zone<<M as Memory>::Ptr>;

const PAGE: u64 = 0x1000;

/// `MEMORY_ALLOCATION_ALIGNMENT`.
const fn align<M: Memory>() -> u64 {
    2 * M::Ptr::BYTES
}

/// The bytes of a segment's or a zone's own structure, aligned.
const fn head<M: Memory>(size: usize) -> u64 {
    (size as u64).next_multiple_of(2 * M::Ptr::BYTES)
}

/// Pages for `len` bytes behind a structure of `head` bytes, with the
/// segment filled in; 0 without memory.
fn segment<M: Pages>(m: &mut M, head: u64, len: u64) -> u64 {
    let Some(size) = len.checked_add(head).and_then(|n| n.checked_next_multiple_of(PAGE)) else {
        return 0;
    };
    let at = m.map(size);
    if at != 0 {
        m.set_ptr(field!(at, Seg<M>, size), size);
        m.set_ptr(field!(at, Seg<M>, next), at + head);
        m.set_ptr(field!(at, Seg<M>, limit), at + size);
    }
    at
}

/// `RtlCreateMemoryZone`: a zone with at least `size` free bytes.
pub fn create<M: Pages>(m: &mut M, size: u64) -> Result<u64, NtStatus> {
    if size == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    match segment(m, head::<M>(size_of::<Z<M>>()), size) {
        0 => Err(NtStatus::NO_MEMORY),
        zone => {
            m.set_ptr(field!(zone, Z<M>, first_segment), zone);
            Ok(zone)
        }
    }
}

/// The SRW lock of `zone`.
pub fn lock<M: Memory>(zone: u64) -> u64 {
    field!(zone, Z<M>, lock).addr()
}

fn first<M: Memory>(m: &M, zone: u64) -> u64 {
    m.ptr(field!(zone, Z<M>, first_segment))
}

/// `RtlExtendMemoryZone`: another segment, locked in memory if the zone is.
pub fn extend<M: Pages>(m: &mut M, zone: u64, size: u64) -> NtStatus {
    if size == 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    let at = segment(m, head::<M>(size_of::<Seg<M>>()), size);
    if at == 0 {
        return NtStatus::NO_MEMORY;
    }
    if m.get(field!(zone, Z<M>, lock_count)) != 0 {
        let size = m.ptr(field!(at, Seg<M>, size));
        let status = m.pin(at, size, true);
        if !status.is_success() {
            m.unmap(at);
            return status;
        }
    }
    let next = first(m, zone);
    m.set_ptr(field!(at, Seg<M>, next_segment), next);
    m.set_ptr(field!(zone, Z<M>, first_segment), at);
    NtStatus::SUCCESS
}

/// `RtlAllocateMemoryZone`: `len` aligned bytes of a segment with room.
pub fn allocate<M: Memory>(m: &mut M, zone: u64, len: u64) -> Result<u64, NtStatus> {
    if len == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut at = first(m, zone);
    while at != 0 {
        let next_at = field!(at, Seg<M>, next);
        let next = m.ptr(next_at);
        let room = m.ptr(field!(at, Seg<M>, limit)) - next;
        if let Some(len) = len.checked_next_multiple_of(align::<M>()).filter(|&len| len <= room) {
            m.set_ptr(next_at, next + len);
            return Ok(next);
        }
        at = m.ptr(field!(at, Seg<M>, next_segment));
    }
    Err(NtStatus::INSUFFICIENT_RESOURCES)
}

/// `RtlResetMemoryZone`: every block is free again; the segments stay.
pub fn reset<M: Memory>(m: &mut M, zone: u64) {
    let mut at = first(m, zone);
    while at != 0 {
        let own = if at == zone { size_of::<Z<M>>() } else { size_of::<Seg<M>>() };
        m.set_ptr(field!(at, Seg<M>, next), at + head::<M>(own));
        at = m.ptr(field!(at, Seg<M>, next_segment));
    }
}

/// `RtlLockMemoryZone` (`on`) and `RtlUnlockMemoryZone`: the first lock
/// and the last unlock act on the segments' pages.
pub fn pin<M: Pages>(m: &mut M, zone: u64, on: bool) -> NtStatus {
    let count_at = field!(zone, Z<M>, lock_count);
    let count = m.get(count_at);
    if !on && count == 0 {
        return NtStatus::NOT_LOCKED;
    }
    if count == u32::from(!on) {
        let status = pin_all(m, zone, on, 0);
        if !status.0.is_success() {
            if on {
                // Undo the segments in front of the one that failed.
                pin_all(m, zone, false, status.1);
            }
            return status.0;
        }
    }
    m.set(count_at, if on { count + 1 } else { count - 1 });
    NtStatus::SUCCESS
}

/// Lock or unlock the segments up to `stop`; a failure and where.
fn pin_all<M: Pages>(m: &mut M, zone: u64, on: bool, stop: u64) -> (NtStatus, u64) {
    let mut at = first(m, zone);
    while at != stop {
        let size = m.ptr(field!(at, Seg<M>, size));
        let status = m.pin(at, size, on);
        if !status.is_success() {
            return (status, at);
        }
        at = m.ptr(field!(at, Seg<M>, next_segment));
    }
    (NtStatus::SUCCESS, 0)
}

/// `RtlDestroyMemoryZone`: free every segment, the zone's own last.
pub fn destroy<M: Pages>(m: &mut M, zone: u64) {
    let mut at = first(m, zone);
    while at != 0 {
        let next = m.ptr(field!(at, Seg<M>, next_segment));
        m.unmap(at);
        at = next;
    }
}

/// A block lookaside, whose layout is ours; the heads of its free lists,
/// one for each block size, follow.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Lookaside<P> {
    signature: u32,
    /// The smallest block is `1 << shift` bytes.
    shift: u32,
    classes: u32,
    lock: P,
    zone: P,
    largest: P,
}

/// What is in front of each of its blocks.
#[derive(Clone, Copy, Debug)]
#[repr(C, align(16))]
struct Block<P> {
    signature: u32,
    class: u32,
    /// The next free block; the block's own address while it is in use.
    next: P,
}

const LOOKASIDE: u32 = u32::from_le_bytes(*b"Look");
const BLOCK: u32 = u32::from_le_bytes(*b"LkBl");
const BLOCK_HEAD: u64 = 16;
const _: () = assert!(size_of::<Block<u64>>() == 16 && size_of::<Block<u32>>() == 16);

type Look<M> = Lookaside<<M as Memory>::Ptr>;
type Blk<M> = Block<<M as Memory>::Ptr>;

/// `RtlCreateMemoryBlockLookaside`: blocks of `min` to `max` bytes, both
/// rounded up to powers of two, over a zone of `size` bytes.
pub fn lookaside_create<M: Heap + Pages>(m: &mut M, size: u64, min: u64, max: u64) -> Result<u64, NtStatus> {
    let powers = min.checked_next_power_of_two().zip(max.checked_next_power_of_two());
    let Some((min, top)) = powers.filter(|_| size != 0 && min != 0 && max >= min) else {
        return Err(NtStatus::INVALID_PARAMETER);
    };
    let (shift, classes) = (min.ilog2(), top.ilog2() - min.ilog2() + 1);
    let zone = create(m, size)?;
    let at = m.allocate(size_of::<Look<M>>() as u64 + u64::from(classes) * M::Ptr::BYTES);
    if at == 0 {
        destroy(m, zone);
        return Err(NtStatus::NO_MEMORY);
    }
    m.set(field!(at, Look<M>, signature), LOOKASIDE);
    m.set(field!(at, Look<M>, shift), shift);
    m.set(field!(at, Look<M>, classes), classes);
    m.set_ptr(field!(at, Look<M>, zone), zone);
    m.set_ptr(field!(at, Look<M>, largest), top);
    Ok(at)
}

/// The SRW lock of `lookaside`.
pub fn lookaside_lock<M: Memory>(lookaside: u64) -> u64 {
    field!(lookaside, Look<M>, lock).addr()
}

/// The zone of `lookaside`, which is extended and locked for it.
pub fn lookaside_zone<M: Memory>(m: &M, lookaside: u64) -> u64 {
    m.ptr(field!(lookaside, Look<M>, zone))
}

fn list<M: Memory>(lookaside: u64, class: u32) -> At<M::Ptr> {
    At::new(lookaside + size_of::<Look<M>>() as u64).add(class.into())
}

/// `RtlAllocateMemoryBlockLookaside`: a freed block of the size, or a new
/// one of the zone.
pub fn lookaside_allocate<M: Memory>(m: &mut M, lookaside: u64, len: u64) -> Result<u64, NtStatus> {
    if len == 0 || len > m.ptr(field!(lookaside, Look<M>, largest)) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let shift = m.get(field!(lookaside, Look<M>, shift));
    let class = len.next_power_of_two().ilog2().saturating_sub(shift);
    let head = list::<M>(lookaside, class);
    let block = match m.ptr(head) {
        0 => {
            let zone = lookaside_zone(m, lookaside);
            let block = allocate(m, zone, BLOCK_HEAD + (1u64 << (shift + class)))?;
            m.set(field!(block, Blk<M>, signature), BLOCK);
            m.set(field!(block, Blk<M>, class), class);
            block
        }
        block => {
            let next = m.ptr(field!(block, Blk<M>, next));
            m.set_ptr(head, next);
            block
        }
    };
    m.set_ptr(field!(block, Blk<M>, next), block);
    Ok(block + BLOCK_HEAD)
}

/// `RtlFreeMemoryBlockLookaside`: put the block in the list of its size.
pub fn lookaside_free<M: Memory>(m: &mut M, lookaside: u64, data: u64) -> NtStatus {
    let Some(block) = data.checked_sub(BLOCK_HEAD).filter(|_| data != 0) else {
        return NtStatus::INVALID_PARAMETER;
    };
    let class = m.get(field!(block, Blk<M>, class));
    let next = field!(block, Blk<M>, next);
    if m.get(field!(block, Blk<M>, signature)) != BLOCK
        || class >= m.get(field!(lookaside, Look<M>, classes))
        || m.ptr(next) != block
    {
        return NtStatus::INVALID_PARAMETER;
    }
    let head = list::<M>(lookaside, class);
    let first = m.ptr(head);
    m.set_ptr(next, first);
    m.set_ptr(head, block);
    NtStatus::SUCCESS
}

/// `RtlResetMemoryBlockLookaside`: every block is free again.
pub fn lookaside_reset<M: Memory>(m: &mut M, lookaside: u64) {
    for class in 0..m.get(field!(lookaside, Look<M>, classes)) {
        m.set_ptr(list::<M>(lookaside, class), 0);
    }
    let zone = lookaside_zone(m, lookaside);
    reset(m, zone);
}

/// `RtlDestroyMemoryBlockLookaside`.
pub fn lookaside_destroy<M: Heap + Pages>(m: &mut M, lookaside: u64) {
    let zone = lookaside_zone(m, lookaside);
    destroy(m, zone);
    m.set(field!(lookaside, Look<M>, signature), 0);
    m.free(lookaside);
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::{Fake, Lcg};

    fn zones<P: Word>() {
        let mut m = Fake::<P>::default();
        assert_eq!(create(&mut m, 0), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(create(&mut m, u64::MAX), Err(NtStatus::NO_MEMORY));
        let z = create(&mut m, 0x1000).unwrap();
        assert_eq!(m.ptr(field!(z, Segment<P>, next_segment)), 0);
        assert_eq!(allocate(&mut m, z, 0), Err(NtStatus::INVALID_PARAMETER));
        let mut blocks = Vec::new();
        while let Ok(at) = allocate(&mut m, z, 100) {
            assert!(at.is_multiple_of(2 * P::BYTES));
            m.fill(at, 100, 0xAA);
            blocks.push(at);
        }
        assert!(blocks.len() >= 0x1000 / 112 && blocks.windows(2).all(|w| w[1] - w[0] >= 100));
        assert_eq!(allocate(&mut m, z, u64::MAX), Err(NtStatus::INSUFFICIENT_RESOURCES));
        assert_eq!(extend(&mut m, z, 0), NtStatus::INVALID_PARAMETER);
        assert_eq!(extend(&mut m, z, 0x3000), NtStatus::SUCCESS);
        let at = allocate(&mut m, z, 0x3000).unwrap();
        assert!(!blocks.contains(&at));
        reset(&mut m, z);
        assert_eq!(allocate(&mut m, z, 0x3000), Ok(at));
        // More than is left of the new segment.
        assert_eq!(allocate(&mut m, z, 0x1000), Ok(blocks[0]));
        m.fail_after = Some(0);
        assert_eq!(extend(&mut m, z, 1), NtStatus::NO_MEMORY);
        assert_eq!(create(&mut m, 1), Err(NtStatus::NO_MEMORY));
        destroy(&mut m, z);
        assert!(m.blocks.is_empty());
    }

    #[test]
    fn zones_hand_out_slices() {
        zones::<u32>();
        zones::<u64>();
    }

    #[test]
    fn locks_cover_every_segment() {
        let mut m = Fake::<u64>::default();
        let z = create(&mut m, 1).unwrap();
        assert_eq!(pin(&mut m, z, false), NtStatus::NOT_LOCKED);
        extend(&mut m, z, 1);
        m.pin_limit = 1;
        assert_eq!(pin(&mut m, z, true), NtStatus::WORKING_SET_QUOTA);
        assert_eq!((m.pinned, m.get(field!(z, Zone<u64>, lock_count))), (0, 0));
        m.pin_limit = 3;
        assert_eq!((pin(&mut m, z, true), pin(&mut m, z, true), m.pinned), (NtStatus::SUCCESS, NtStatus::SUCCESS, 2));
        assert_eq!((extend(&mut m, z, 1), m.pinned), (NtStatus::SUCCESS, 3));
        let blocks = m.blocks.len();
        assert_eq!((extend(&mut m, z, 1), m.blocks.len()), (NtStatus::WORKING_SET_QUOTA, blocks));
        pin(&mut m, z, false);
        assert_eq!(m.pinned, 3);
        pin(&mut m, z, false);
        assert_eq!(m.pinned, 0);
    }

    #[test]
    fn lookasides_reuse_blocks_by_size() {
        let mut m = Fake::<u32>::default();
        let mut r = Lcg(8);
        for (size, min, max) in [(0, 1, 1), (1, 0, 1), (1, 1, 0), (1, 9, 8), (1, 1, u64::MAX)] {
            assert_eq!(lookaside_create(&mut m, size, min, max), Err(NtStatus::INVALID_PARAMETER));
        }
        m.fail_after = Some(1);
        assert_eq!(lookaside_create(&mut m, 1, 1, 1), Err(NtStatus::NO_MEMORY));
        m.fail_after = None;
        assert!(m.blocks.is_empty());
        let l = lookaside_create(&mut m, 0x10000, 20, 500).unwrap();
        for len in [0, 513] {
            assert_eq!(lookaside_allocate(&mut m, l, len), Err(NtStatus::INVALID_PARAMETER));
        }
        let mut live: Vec<(u64, u32, u8)> = Vec::new();
        for i in 0..2000u32 {
            if live.len() < 40 && r.below(2) == 0 {
                let len = 1 + r.below(512);
                let at = lookaside_allocate(&mut m, l, len.into()).unwrap();
                m.fill(at, len.into(), i as u8);
                live.push((at, len, i as u8));
            } else if !live.is_empty() {
                let (at, len, byte) = live.swap_remove(r.below(live.len() as u32) as usize);
                assert!(m.at(at, len.into()).iter().all(|&b| b == byte));
                assert_eq!(lookaside_free(&mut m, l, at), NtStatus::SUCCESS);
                assert_eq!(lookaside_free(&mut m, l, at), NtStatus::INVALID_PARAMETER);
            }
        }
        assert_eq!(lookaside_free(&mut m, l, 0), NtStatus::INVALID_PARAMETER);
        lookaside_reset(&mut m, l);
        while lookaside_allocate(&mut m, l, 512).is_ok() {}
        assert_eq!(lookaside_allocate(&mut m, l, 512), Err(NtStatus::INSUFFICIENT_RESOURCES));
        lookaside_destroy(&mut m, l);
        assert!(m.blocks.is_empty());
    }
}
