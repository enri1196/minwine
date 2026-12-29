//! Dynamic hash tables (`RtlCreateHashTable`, ...): the
//! `RTL_DYNAMIC_HASH_TABLE` of `ntddk.h` (D1275).
//!
//! The program embeds the entries and gives each a signature, its hash. A
//! table grows one bucket at a time by linear hashing: the buckets below
//! `Pivot` are split already and use one more bit of the signature than
//! `DivisorMask` has. The directory is ours: 16 pointers to blocks of 128,
//! 256, 512, ... bucket heads, which is where the 8,388,480 of the
//! documented limit comes from.
//!
//! A chain is sorted by signature, so equal ones are neighbours. An
//! enumerator is itself an entry with the reserved signature 0, linked
//! behind the entry last returned.

use crate::field;
use crate::mem::{At, Heap, ListEntry, Memory, Word, list};

/// `RTL_DYNAMIC_HASH_TABLE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct HashTable<P> {
    pub flags: u32,
    pub shift: u32,
    pub table_size: u32,
    pub pivot: u32,
    pub divisor_mask: u32,
    pub num_entries: u32,
    pub non_empty_buckets: u32,
    pub num_enumerators: u32,
    pub directory: P,
}

/// `RTL_DYNAMIC_HASH_TABLE_ENTRY`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Entry<P> {
    pub linkage: ListEntry<P>,
    pub signature: P,
}

/// `RTL_DYNAMIC_HASH_TABLE_CONTEXT`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Context<P> {
    pub chain_head: P,
    pub prev_linkage: P,
    pub signature: P,
}

/// `RTL_DYNAMIC_HASH_TABLE_ENUMERATOR`; a strong one uses the first
/// pointer as `CurEntry`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Enumerator<P> {
    pub hash_entry: Entry<P>,
    pub chain_head: P,
    pub bucket_index: u32,
}

const _: () = assert!(size_of::<HashTable<u64>>() == 40 && size_of::<HashTable<u32>>() == 36);
const _: () = assert!(size_of::<Entry<u64>>() == 24 && size_of::<Entry<u32>>() == 12);
const _: () = assert!(size_of::<Enumerator<u64>>() == 40 && size_of::<Enumerator<u32>>() == 20);

type Table<M> = HashTable<<M as Memory>::Ptr>;
type Enum<M> = Enumerator<<M as Memory>::Ptr>;

/// `RTL_HASH_ALLOCATED_HEADER`: the table's structure is ours to free.
const ALLOCATED_HEADER: u32 = 1;
/// The buckets a table starts with, and the fewest it has.
pub const MIN_BUCKETS: u32 = 128;
/// The most buckets: 128 * (2^16 - 1).
pub const MAX_BUCKETS: u32 = 8_388_480;
const LEVELS: u32 = 16;

/// The signature an entry gets for `signature`: 0 is reserved for the
/// enumerators.
fn usable(signature: u64) -> u64 {
    signature.max(1)
}

/// Block and place in it of bucket `i`: block `n` holds `128 << n`.
fn place(i: u32) -> (u32, u32) {
    let v = i + MIN_BUCKETS;
    let level = v.ilog2() - MIN_BUCKETS.ilog2();
    (level, v - (MIN_BUCKETS << level))
}

fn slot<M: Memory>(m: &M, table: u64, level: u32) -> At<M::Ptr> {
    At::new(m.ptr(field!(table, Table<M>, directory))).add(level.into())
}

/// The list head of bucket `i`.
fn head<M: Memory>(m: &M, table: u64, i: u32) -> u64 {
    let (level, at) = place(i);
    At::<ListEntry<M::Ptr>>::new(m.ptr(slot(m, table, level))).add(at.into()).addr()
}

/// The bucket of `signature`.
fn bucket<M: Memory>(m: &M, table: u64, signature: u64) -> u32 {
    let hash = signature.checked_shr(m.get(field!(table, Table<M>, shift))).unwrap_or(0) as u32;
    let mask = m.get(field!(table, Table<M>, divisor_mask));
    let i = hash & mask;
    if i < m.get(field!(table, Table<M>, pivot)) { hash & (2 * mask + 1) } else { i }
}

fn signature<M: Memory>(m: &M, entry: u64) -> u64 {
    m.ptr(field!(entry, Entry<M::Ptr>, signature))
}

fn adjust<M: Memory>(m: &mut M, at: At<u32>, by: i32) {
    m.set(at, m.get(at).wrapping_add_signed(by));
}

/// Make bucket `i`, and its block when it is the block's first. False
/// without memory.
fn make_bucket<M: Heap>(m: &mut M, table: u64, i: u32) -> bool {
    let (level, at) = place(i);
    if at == 0 {
        let entry = size_of::<ListEntry<M::Ptr>>() as u64;
        let block = m.allocate((u64::from(MIN_BUCKETS) << level) * entry);
        if block == 0 {
            return false;
        }
        let slot = slot(m, table, level);
        m.set_ptr(slot, block);
    }
    let head = head(m, table, i);
    list::init(m, head);
    true
}

/// `RtlCreateHashTableEx`: a table of `size` buckets in the structure at
/// `table`, or in a new one for 0. Its address, or 0 for a bad size or
/// without memory.
pub fn create<M: Heap>(m: &mut M, table: u64, size: u32, shift: u32) -> u64 {
    if !size.is_power_of_two() || !(MIN_BUCKETS..=MAX_BUCKETS).contains(&size) {
        return 0;
    }
    let (at, flags) = match table {
        0 => (m.allocate(size_of::<Table<M>>() as u64), ALLOCATED_HEADER),
        at => (at, 0),
    };
    if at == 0 {
        return 0;
    }
    let directory = m.allocate(u64::from(LEVELS) * M::Ptr::BYTES);
    m.fill(at, size_of::<Table<M>>() as u64, 0);
    m.set(field!(at, Table<M>, flags), flags);
    m.set(field!(at, Table<M>, shift), shift);
    m.set(field!(at, Table<M>, table_size), size);
    m.set(field!(at, Table<M>, divisor_mask), size - 1);
    m.set_ptr(field!(at, Table<M>, directory), directory);
    if directory == 0 || !(0..size).all(|i| make_bucket(m, at, i)) {
        delete(m, at);
        return 0;
    }
    at
}

/// `RtlDeleteHashTable`: free the buckets, and the structure if it is ours.
pub fn delete<M: Heap>(m: &mut M, table: u64) {
    let directory = m.ptr(field!(table, Table<M>, directory));
    if directory != 0 {
        for level in 0..LEVELS {
            let block = m.ptr(slot(m, table, level));
            m.free(block);
        }
        m.free(directory);
        m.set_ptr(field!(table, Table<M>, directory), 0);
    }
    if m.get(field!(table, Table<M>, flags)) & ALLOCATED_HEADER != 0 {
        m.free(table);
    }
}

/// Fill the program's context, if there is one.
fn set_context<M: Memory>(m: &mut M, context: u64, head: u64, prev: u64, signature: u64) {
    if context != 0 {
        type C<M> = Context<<M as Memory>::Ptr>;
        m.set_ptr(field!(context, C<M>, chain_head), head);
        m.set_ptr(field!(context, C<M>, prev_linkage), prev);
        m.set_ptr(field!(context, C<M>, signature), signature);
    }
}

/// Link `entry` behind `prev` in the chain of `head`.
fn link<M: Memory>(m: &mut M, table: u64, head: u64, prev: u64, entry: u64) {
    if list::is_empty(m, head) {
        adjust(m, field!(table, Table<M>, non_empty_buckets), 1);
    }
    list::insert_after(m, prev, entry);
}

/// Take `entry` out of its chain.
fn unlink<M: Memory>(m: &mut M, table: u64, entry: u64) {
    if list::next(m, entry) == list::prev(m, entry) {
        adjust(m, field!(table, Table<M>, non_empty_buckets), -1);
    }
    list::remove(m, entry);
}

/// The chain of `signature`, what comes before the first entry that has it
/// (or a higher one, or the end), and that entry if it has.
fn find<M: Memory>(m: &M, table: u64, wanted: u64) -> (u64, u64, Option<u64>) {
    let head = head(m, table, bucket(m, table, wanted));
    let mut prev = head;
    loop {
        let at = list::next(m, prev);
        if at == head {
            return (head, prev, None);
        }
        // An enumerator's 0 is lower than every entry's signature.
        match signature(m, at) {
            s if s < wanted => prev = at,
            s => return (head, prev, (s == wanted).then_some(at)),
        }
    }
}

/// `RtlInsertEntryHashTable`: in front of the entries that have the same
/// signature. The context, if any, is set to the place.
pub fn insert<M: Memory>(m: &mut M, table: u64, entry: u64, signature: u64, context: u64) {
    insert_checked(m, table, entry, signature, context, |_, _| ());
}

/// [`insert`] that calls `check` with the entry which the new one goes behind, before
/// anything is written.
pub fn insert_checked<M: Memory>(
    m: &mut M,
    table: u64,
    entry: u64,
    signature: u64,
    context: u64,
    check: impl FnOnce(&M, u64),
) {
    let signature = usable(signature);
    let (head, prev, _) = find(m, table, signature);
    check(m, prev);
    m.set_ptr(field!(entry, Entry<M::Ptr>, signature), signature);
    link(m, table, head, prev, entry);
    adjust(m, field!(table, Table<M>, num_entries), 1);
    set_context(m, context, head, prev, signature);
}

/// `RtlRemoveEntryHashTable`.
pub fn remove<M: Memory>(m: &mut M, table: u64, entry: u64, context: u64) {
    let signature = signature(m, entry);
    let prev = list::prev(m, entry);
    unlink(m, table, entry);
    adjust(m, field!(table, Table<M>, num_entries), -1);
    let head = head(m, table, bucket(m, table, signature));
    set_context(m, context, head, prev, signature);
}

/// `RtlLookupEntryHashTable`: the first entry with `signature`, or 0.
pub fn lookup<M: Memory>(m: &mut M, table: u64, signature: u64, context: u64) -> u64 {
    let signature = usable(signature);
    let (head, prev, found) = find(m, table, signature);
    set_context(m, context, head, prev, signature);
    found.unwrap_or(0)
}

/// `RtlGetNextEntryHashTable`: the entry behind the context's with the
/// same signature, or 0.
pub fn next<M: Memory>(m: &mut M, context: u64) -> u64 {
    type C<M> = Context<<M as Memory>::Ptr>;
    let head = m.ptr(field!(context, C<M>, chain_head));
    let prev_at = field!(context, C<M>, prev_linkage);
    let current = list::next(m, m.ptr(prev_at));
    if current == head {
        return 0;
    }
    let mut prev = current;
    loop {
        let at = list::next(m, prev);
        if at == head {
            return 0;
        }
        match signature(m, at) {
            0 => prev = at,
            s if s == m.ptr(field!(context, C<M>, signature)) => {
                m.set_ptr(prev_at, prev);
                return at;
            }
            _ => return 0,
        }
    }
}

/// The first entry behind `at` in the chain of `head`, bucket `i`, or in a
/// later one: the entry (0 for none), its chain and bucket.
fn following<M: Memory>(m: &M, table: u64, mut at: u64, mut chain: u64, mut i: u32) -> (u64, u64, u32) {
    loop {
        at = list::next(m, at);
        while at == chain {
            if i + 1 >= m.get(field!(table, Table<M>, table_size)) {
                return (0, chain, i);
            }
            i += 1;
            chain = head(m, table, i);
            at = list::next(m, chain);
        }
        if signature(m, at) != 0 {
            return (at, chain, i);
        }
    }
}

/// `RtlInitEnumerationHashTable`, `RtlInitWeakEnumerationHashTable`: link
/// the enumerator in front of everything.
pub fn enumerate_begin<M: Memory>(m: &mut M, table: u64, e: u64) {
    let chain = head(m, table, 0);
    m.set_ptr(field!(e, Entry<M::Ptr>, signature), 0);
    m.set_ptr(field!(e, Enum<M>, chain_head), chain);
    m.set(field!(e, Enum<M>, bucket_index), 0);
    link(m, table, chain, chain, e);
    adjust(m, field!(table, Table<M>, num_enumerators), 1);
}

/// `RtlEnumerateEntryHashTable`: the next entry, or 0. The enumerator
/// moves behind it, so the program may remove it.
pub fn enumerate<M: Memory>(m: &mut M, table: u64, e: u64) -> u64 {
    let (chain, i) = (m.ptr(field!(e, Enum<M>, chain_head)), m.get(field!(e, Enum<M>, bucket_index)));
    let (found, chain, i) = following(m, table, e, chain, i);
    unlink(m, table, e);
    let behind = if found == 0 { list::prev(m, chain) } else { found };
    link(m, table, chain, behind, e);
    m.set_ptr(field!(e, Enum<M>, chain_head), chain);
    m.set(field!(e, Enum<M>, bucket_index), i);
    found
}

/// `RtlEndEnumerationHashTable`.
pub fn enumerate_end<M: Memory>(m: &mut M, table: u64, e: u64) {
    unlink(m, table, e);
    adjust(m, field!(table, Table<M>, num_enumerators), -1);
    m.set_ptr(field!(e, Enum<M>, chain_head), 0);
}

/// `CurEntry` of a strong enumerator.
fn current<M: Memory>(e: u64) -> At<M::Ptr> {
    At::new(e)
}

/// `RtlInitStrongEnumerationHashTable`: only a position, which the table
/// does not know about.
pub fn strong_begin<M: Memory>(m: &mut M, table: u64, e: u64) {
    let chain = head(m, table, 0);
    m.set_ptr(current::<M>(e), chain);
    m.set_ptr(field!(e, Enum<M>, chain_head), chain);
    m.set(field!(e, Enum<M>, bucket_index), 0);
}

/// `RtlStronglyEnumerateEntryHashTable`: the next entry, or 0.
pub fn strong_next<M: Memory>(m: &mut M, table: u64, e: u64) -> u64 {
    let (chain, i) = (m.ptr(field!(e, Enum<M>, chain_head)), m.get(field!(e, Enum<M>, bucket_index)));
    let (found, chain, i) = following(m, table, m.ptr(current::<M>(e)), chain, i);
    if found != 0 {
        m.set_ptr(current::<M>(e), found);
        m.set_ptr(field!(e, Enum<M>, chain_head), chain);
        m.set(field!(e, Enum<M>, bucket_index), i);
    }
    found
}

/// `RtlExpandHashTable`: split one bucket. False while something
/// enumerates, at the most buckets, and without memory.
pub fn expand<M: Heap>(m: &mut M, table: u64) -> bool {
    let size = m.get(field!(table, Table<M>, table_size));
    if m.get(field!(table, Table<M>, num_enumerators)) != 0 || size >= MAX_BUCKETS || !make_bucket(m, table, size) {
        return false;
    }
    let (pivot_at, mask_at) = (field!(table, Table<M>, pivot), field!(table, Table<M>, divisor_mask));
    let (pivot, mask) = (m.get(pivot_at), m.get(mask_at));
    m.set(field!(table, Table<M>, table_size), size + 1);
    let (from, to) = (head(m, table, pivot), head(m, table, size));
    m.set(pivot_at, pivot + 1);
    let mut at = list::next(m, from);
    while at != from {
        let next = list::next(m, at);
        if bucket(m, table, signature(m, at)) == size {
            unlink(m, table, at);
            let last = list::prev(m, to);
            link(m, table, to, last, at);
        }
        at = next;
    }
    if pivot == mask {
        m.set(mask_at, 2 * mask + 1);
        m.set(pivot_at, 0);
    }
    true
}

/// `RtlContractHashTable`: undo one [`expand`], the last bucket's entries
/// going back to the one it was split from. False while something
/// enumerates and at the fewest buckets.
pub fn contract<M: Heap>(m: &mut M, table: u64) -> bool {
    let size = m.get(field!(table, Table<M>, table_size));
    if m.get(field!(table, Table<M>, num_enumerators)) != 0 || size <= MIN_BUCKETS {
        return false;
    }
    let (pivot_at, mask_at) = (field!(table, Table<M>, pivot), field!(table, Table<M>, divisor_mask));
    if m.get(pivot_at) == 0 {
        // The last expansion doubled the table.
        let mask = m.get(mask_at) / 2;
        m.set(mask_at, mask);
        m.set(pivot_at, mask + 1);
    }
    adjust(m, pivot_at, -1);
    adjust(m, field!(table, Table<M>, table_size), -1);
    let last = size - 1;
    let (from, to) = (head(m, table, last), head(m, table, m.get(pivot_at)));
    // Both chains are sorted, so the places are found in one pass.
    let mut prev = to;
    loop {
        let at = list::next(m, from);
        if at == from {
            break;
        }
        loop {
            let next = list::next(m, prev);
            if next == to || signature(m, next) >= signature(m, at) {
                break;
            }
            prev = next;
        }
        unlink(m, table, at);
        link(m, table, to, prev, at);
        prev = at;
    }
    let (level, first) = place(last);
    if first == 0 {
        let slot = slot(m, table, level);
        let block = m.ptr(slot);
        m.free(block);
        m.set_ptr(slot, 0);
    }
    true
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::{Fake, Lcg};

    fn entry<P: Word>(m: &mut Fake<P>) -> u64 {
        m.alloc(size_of::<Entry<P>>() as u64)
    }

    fn matches<P: Word>(m: &mut Fake<P>, table: u64, signature: u64) -> Vec<u64> {
        let context = m.alloc(size_of::<Context<P>>() as u64);
        let mut all = Vec::new();
        let mut at = lookup(m, table, signature, context);
        while at != 0 {
            all.push(at);
            at = next(m, context);
        }
        all.sort_unstable();
        all
    }

    fn all<P: Word>(m: &mut Fake<P>, table: u64, strong: bool) -> Vec<u64> {
        let e = m.alloc(size_of::<Enumerator<P>>() as u64);
        let mut found = Vec::new();
        if strong {
            strong_begin(m, table, e)
        } else {
            enumerate_begin(m, table, e)
        }
        loop {
            match if strong { strong_next(m, table, e) } else { enumerate(m, table, e) } {
                0 => break,
                at => found.push(at),
            }
        }
        if !strong {
            assert_eq!(enumerate(m, table, e), 0);
            enumerate_end(m, table, e);
        }
        found.sort_unstable();
        found
    }

    fn check<P: Word>(m: &mut Fake<P>, table: u64, live: &[(u64, u64)]) {
        type T<P> = HashTable<P>;
        assert_eq!(m.get(field!(table, T<P>, num_entries)) as usize, live.len());
        let size = m.get(field!(table, T<P>, table_size));
        assert_eq!(size, m.get(field!(table, T<P>, divisor_mask)) + 1 + m.get(field!(table, T<P>, pivot)));
        let used = (0..size).filter(|&i| !list::is_empty(m, head(m, table, i))).count();
        assert_eq!(m.get(field!(table, T<P>, non_empty_buckets)) as usize, used);
        let mut want: Vec<u64> = live.iter().map(|l| l.1).collect();
        want.sort_unstable();
        assert_eq!(all(m, table, false), want);
        assert_eq!(all(m, table, true), want);
        assert_eq!(m.get(field!(table, T<P>, non_empty_buckets)) as usize, used);
    }

    fn run<P: Word>(shift: u32) {
        let mut m = Fake::<P>::default();
        let mut r = Lcg(21);
        let table = create(&mut m, 0, 128, shift);
        let mut live: Vec<(u64, u64)> = Vec::new();
        for step in 0..1500 {
            let s = u64::from(r.below(400)) << shift | 1;
            if r.below(3) != 0 {
                let e = entry(&mut m);
                insert(&mut m, table, e, s, 0);
                live.push((s, e));
            } else if !live.is_empty() {
                let (_, e) = live.swap_remove(r.below(live.len() as u32) as usize);
                remove(&mut m, table, e, 0);
            }
            if step % 2 == 0 {
                assert!(expand(&mut m, table));
            }
            let mut want: Vec<u64> = live.iter().filter(|l| l.0 == s).map(|l| l.1).collect();
            want.sort_unstable();
            assert_eq!(matches(&mut m, table, s), want);
            if step % 100 == 0 {
                check(&mut m, table, &live);
            }
        }
        check(&mut m, table, &live);
        assert_eq!(m.get(field!(table, HashTable<P>, table_size)), 128 + 750);
        // Back to the start, with the table in use.
        for step in 0..750 {
            assert!(contract(&mut m, table));
            if step % 5 == 0 {
                let e = entry(&mut m);
                let s = u64::from(r.below(400)) << shift | 1;
                insert(&mut m, table, e, s, 0);
                live.push((s, e));
            }
            if step % 50 == 0 || step == 749 {
                check(&mut m, table, &live);
                for s in live.iter().map(|l| l.0).step_by(7).collect::<Vec<_>>() {
                    let mut want: Vec<u64> = live.iter().filter(|l| l.0 == s).map(|l| l.1).collect();
                    want.sort_unstable();
                    assert_eq!(matches(&mut m, table, s), want);
                }
            }
        }
        assert!(!contract(&mut m, table));
        assert_eq!(m.blocks.len(), 3, "structure, directory and the first block");
        assert!(expand(&mut m, table));
        check(&mut m, table, &live);
        delete(&mut m, table);
        assert!(m.blocks.is_empty());
    }

    #[test]
    fn random_operations_agree_with_a_list() {
        run::<u32>(0);
        run::<u64>(5);
    }

    #[test]
    fn enumerators_survive_removals() {
        let mut m = Fake::<u64>::default();
        let table = create(&mut m, 0, 128, 0);
        assert!(expand(&mut m, table));
        for s in 0..300 {
            let e = entry(&mut m);
            insert(&mut m, table, e, s, 0);
        }
        let (a, b) = (m.alloc(40), m.alloc(40));
        enumerate_begin(&mut m, table, a);
        enumerate_begin(&mut m, table, b);
        assert!(!expand(&mut m, table) && !contract(&mut m, table));
        let mut n = 0;
        loop {
            let e = enumerate(&mut m, table, a);
            assert_eq!(enumerate(&mut m, table, b), e);
            if e == 0 {
                break;
            }
            remove(&mut m, table, e, 0);
            n += 1;
        }
        enumerate_end(&mut m, table, a);
        enumerate_end(&mut m, table, b);
        assert_eq!(n, 300);
        check(&mut m, table, &[]);
    }

    #[test]
    fn a_signature_of_zero_is_usable() {
        let mut m = Fake::<u32>::default();
        let own = m.alloc(36);
        assert_eq!(create(&mut m, own, 256, 0), own);
        let (e, context) = (entry(&mut m), m.alloc(12));
        insert(&mut m, own, e, 0, context);
        assert_eq!(matches(&mut m, own, 0), [e]);
        assert_eq!(m.ptr(field!(context, Context<u32>, signature)), 1);
        remove(&mut m, own, e, context);
        assert_eq!(matches(&mut m, own, 0), []);
        delete(&mut m, own);
        assert!(m.blocks.is_empty());
    }

    #[test]
    fn bad_sizes_and_no_memory() {
        let mut m = Fake::<u64>::default();
        for size in [0, 1, 64, 129, 8_388_480, 1 << 23] {
            assert_eq!(create(&mut m, 0, size, 0), 0, "{size}");
        }
        // Every allocation in turn fails.
        for n in 0..4 {
            m.fail_after = Some(n);
            assert_eq!(create(&mut m, 0, 256, 0), 0);
            assert!(m.blocks.is_empty());
        }
        m.fail_after = None;
        let table = create(&mut m, 0, 128, 0);
        m.fail_after = Some(0);
        assert!(!expand(&mut m, table));
        check(&mut m, table, &[]);
    }

    #[test]
    fn buckets_fill_the_blocks() {
        assert_eq!(
            (place(0), place(127), place(128), place(383), place(384)),
            ((0, 0), (0, 127), (1, 0), (1, 255), (2, 0))
        );
        assert_eq!(place(MAX_BUCKETS - 1), (LEVELS - 1, (128 << 15) - 1));
    }
}
