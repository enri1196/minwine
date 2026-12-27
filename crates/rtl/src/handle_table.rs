//! Handle tables (`RtlInitializeHandleTable`, ...): the `RTL_HANDLE_TABLE`
//! that phnt documents (D1275). A free entry's first pointer links it; the
//! owner of an allocated one sets bit 0 of its first `ULONG`.
//!
//! The entries are in pages for the most handles, of which the table takes
//! one at a time into use (Windows commits them then; here they are
//! committed from the start, and the host backs a page when it is touched),
//! or, with bit 31 of the entry size, in a heap block that
//! grows by 8 entries and may move. The most handles are where a table stops to
//! grow: the rest of the last page or of the last 8 is given out too (native
//! run 52106714478, D1416; how far a table goes past the most is inferred).

use crate::field;
use crate::mem::{At, Heap, Memory, Pages};

/// `RTL_HANDLE_TABLE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct HandleTable<P> {
    pub maximum_number_of_handles: u32,
    pub size_of_handle_table_entry: u32,
    pub heap_allocated: u32,
    pub committed_handle_count: u32,
    pub free_handles: P,
    pub committed_handles: P,
    pub uncommitted_handles: P,
    pub max_reserved_handles: P,
}

const _: () = assert!(size_of::<HandleTable<u64>>() == 48 && size_of::<HandleTable<u32>>() == 32);

type Table<M> = HandleTable<<M as Memory>::Ptr>;

/// `RTL_HANDLE_ALLOCATED`.
const ALLOCATED: u32 = 1;
const HEAP: u32 = 0x8000_0000;
/// The entries a heap block grows by.
const HEAP_STEP: u32 = 8;
const PAGE: u64 = 0x1000;

/// `RtlInitializeHandleTable`.
pub fn init<M: Memory>(m: &mut M, table: u64, most: u32, entry_size: u32) {
    m.fill(table, size_of::<Table<M>>() as u64, 0);
    m.set(field!(table, Table<M>, maximum_number_of_handles), most);
    m.set(field!(table, Table<M>, size_of_handle_table_entry), entry_size & !HEAP);
    m.set(field!(table, Table<M>, heap_allocated), entry_size >> 31);
}

fn stride<M: Memory>(m: &M, table: u64) -> u64 {
    m.get(field!(table, Table<M>, size_of_handle_table_entry)).into()
}

fn base<M: Memory>(m: &M, table: u64) -> u64 {
    m.ptr(field!(table, Table<M>, committed_handles))
}

fn end<M: Memory>(m: &M, table: u64) -> u64 {
    m.ptr(field!(table, Table<M>, uncommitted_handles))
}

/// Chain the entries `from..to` of the table at `base` into the empty free
/// list, the lowest first.
fn chain<M: Memory>(m: &mut M, table: u64, from: u64, to: u64) {
    let (base, stride) = (base(m, table), stride(m, table));
    let mut link = field!(table, Table<M>, free_handles);
    for i in from..to {
        let entry = base + i * stride;
        m.set_ptr(link, entry);
        link = At::new(entry);
    }
    m.set_ptr(link, 0);
}

/// Make more free entries. False when the table is full or without memory.
fn grow<M: Heap + Pages>(m: &mut M, table: u64) -> bool {
    let stride = stride(m, table);
    let most = u64::from(m.get(field!(table, Table<M>, maximum_number_of_handles)));
    if stride < size_of::<M::Ptr>() as u64 {
        return false;
    }
    if m.get(field!(table, Table<M>, heap_allocated)) != 0 {
        let count_at = field!(table, Table<M>, committed_handle_count);
        let count = m.get(count_at);
        if u64::from(count) >= most {
            return false;
        }
        let more = u64::from(count) + u64::from(HEAP_STEP);
        let new = m.allocate(more * stride);
        if new == 0 {
            return false;
        }
        let old = base(m, table);
        m.copy(new, old, u64::from(count) * stride);
        m.free(old);
        m.set(count_at, more as u32);
        m.set_ptr(field!(table, Table<M>, committed_handles), new);
        m.set_ptr(field!(table, Table<M>, uncommitted_handles), new + more * stride);
        m.set_ptr(field!(table, Table<M>, max_reserved_handles), new + more * stride);
        chain(m, table, count.into(), more);
        return true;
    }
    if base(m, table) == 0 {
        let size = (most * stride).next_multiple_of(PAGE);
        let at = m.map(size);
        if at == 0 {
            return false;
        }
        m.set_ptr(field!(table, Table<M>, committed_handles), at);
        m.set_ptr(field!(table, Table<M>, uncommitted_handles), at);
        m.set_ptr(field!(table, Table<M>, max_reserved_handles), at + size);
    }
    let (base, end) = (base(m, table), end(m, table));
    let limit = m.ptr(field!(table, Table<M>, max_reserved_handles));
    let have = (end - base) / stride;
    // Enough pages for one more entry.
    let new_end = base + ((have + 1) * stride).next_multiple_of(PAGE);
    if new_end > limit {
        return false;
    }
    m.set_ptr(field!(table, Table<M>, uncommitted_handles), new_end);
    chain(m, table, have, (new_end - base) / stride);
    true
}

/// `RtlAllocateHandle`: a zeroed entry and its index; `None` when the table
/// is full or without memory.
pub fn allocate<M: Heap + Pages>(m: &mut M, table: u64) -> Option<(u64, u32)> {
    let free = field!(table, Table<M>, free_handles);
    if m.ptr(free) == 0 && !grow(m, table) {
        return None;
    }
    let entry = m.ptr(free);
    let next = m.ptr(At::new(entry));
    m.set_ptr(free, next);
    m.set_ptr(At::new(entry), 0);
    Some((entry, ((entry - base(m, table)) / stride(m, table)) as u32))
}

/// `RtlFreeHandle`: clear the entry and put it first in the free list.
pub fn free<M: Memory>(m: &mut M, table: u64, entry: u64) {
    m.fill(entry, stride(m, table), 0);
    let free = field!(table, Table<M>, free_handles);
    let next = m.ptr(free);
    m.set_ptr(At::new(entry), next);
    m.set_ptr(free, entry);
}

/// `RtlIsValidHandle`: an entry of the table that its owner has marked.
pub fn is_valid<M: Memory>(m: &M, table: u64, entry: u64) -> bool {
    let (base, stride) = (base(m, table), stride(m, table));
    entry != 0
        && stride != 0
        && entry >= base
        && end(m, table).checked_sub(entry).is_some_and(|room| room >= stride)
        && (entry - base).is_multiple_of(stride)
        && m.get(At::<u32>::new(entry)) & ALLOCATED != 0
}

/// `RtlIsValidIndexHandle`: the entry with `index`, if [`is_valid`].
pub fn by_index<M: Memory>(m: &M, table: u64, index: u32) -> Option<u64> {
    let entry = base(m, table) + u64::from(index) * stride(m, table);
    is_valid(m, table, entry).then_some(entry)
}

/// `RtlDestroyHandleTable`: free the entries. The structure stays as it is.
pub fn destroy<M: Heap + Pages>(m: &mut M, table: u64) {
    match (base(m, table), m.get(field!(table, Table<M>, heap_allocated))) {
        (0, _) => {}
        (at, 0) => m.unmap(at),
        (at, _) => m.free(at),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::mem::Word;
    use crate::mem::testing::Fake;

    fn setup<P: Word>(most: u32, size: u32) -> (Fake<P>, u64) {
        let mut m = Fake::<P>::default();
        let table = m.alloc(size_of::<HandleTable<P>>() as u64);
        init(&mut m, table, most, size);
        (m, table)
    }

    fn run<P: Word>(most: u32, size: u32) {
        let (mut m, table) = setup::<P>(most, size);
        assert!(!is_valid(&m, table, 0) && by_index(&m, table, 0).is_none());
        let mut got = Vec::new();
        while let Some((entry, i)) = allocate(&mut m, table) {
            assert_eq!(i as usize, got.len());
            assert!(m.at(entry, P::BYTES).iter().all(|&b| b == 0));
            assert!(!is_valid(&m, table, entry), "the owner marks it");
            m.set(At::new(entry), ALLOCATED);
            got.push(i);
        }
        let stride = size & !HEAP;
        let all =
            if size & HEAP != 0 { most.next_multiple_of(8) } else { (most * stride).next_multiple_of(0x1000) / stride };
        assert_eq!(got.len(), all as usize);
        let entry = by_index(&m, table, 3).unwrap();
        assert!(!is_valid(&m, table, entry + 1));
        assert!(by_index(&m, table, all).is_none() && by_index(&m, table, u32::MAX).is_none());
        free(&mut m, table, entry);
        assert!(by_index(&m, table, 3).is_none());
        let first = by_index(&m, table, 0).unwrap();
        free(&mut m, table, first);
        assert_eq!(allocate(&mut m, table), Some((first, 0)));
        assert_eq!(allocate(&mut m, table).map(|h| h.1), Some(3));
        assert_eq!(allocate(&mut m, table), None);
        destroy(&mut m, table);
        assert!(m.blocks.is_empty());
    }

    #[test]
    fn tables_fill_up_and_reuse_entries() {
        for heap in [0, HEAP] {
            run::<u64>(700, 16 | heap);
            run::<u32>(1500, 4 | heap);
            run::<u64>(300, 40 | heap);
            run::<u64>(9, 0x1800 | heap);
            // The two of the run.
            run::<u64>(20, 24 | heap);
            run::<u32>(5, 1024 | heap);
        }
    }

    #[test]
    fn without_memory() {
        for heap in [0, HEAP] {
            let (mut m, table) = setup::<u64>(8, 8 | heap);
            m.fail_after = Some(0);
            assert_eq!(allocate(&mut m, table), None);
            destroy(&mut m, table);
            m.fail_after = None;
            assert!(allocate(&mut m, table).is_some());
        }
        let (mut m, table) = setup::<u64>(8, 4);
        assert_eq!(allocate(&mut m, table), None, "an entry holds a pointer");
    }
}
