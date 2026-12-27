//! Generic tables on AVL trees (`RtlInsertElementGenericTableAvl`, ...):
//! the `RTL_AVL_TABLE` of `ntddk.h`. The table's `BalancedRoot` is the
//! tree root's parent, its right child the root (D1275).

use crate::balanced::{Tree, avl_inserted, avl_remove};
use crate::field;
use crate::generic_table::{Order, Routines, Search};
use crate::mem::{At, Memory};

/// `RTL_BALANCED_LINKS`, in front of the caller's data in each node.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct BalancedLinks<P> {
    pub parent: P,
    pub left_child: P,
    pub right_child: P,
    /// -1 when the left side is higher, 1 when the right one is.
    pub balance: u8,
    pub reserved: [u8; 3],
}

/// `RTL_AVL_TABLE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct AvlTable<P> {
    pub balanced_root: BalancedLinks<P>,
    pub ordered_pointer: P,
    pub which_ordered_element: u32,
    pub number_generic_table_elements: u32,
    pub depth_of_tree: u32,
    pub restart_key: P,
    pub delete_count: u32,
    pub compare_routine: P,
    pub allocate_routine: P,
    pub free_routine: P,
    pub table_context: P,
}

const _: () = assert!(size_of::<BalancedLinks<u64>>() == 32 && size_of::<BalancedLinks<u32>>() == 16);
const _: () = assert!(size_of::<AvlTable<u64>>() == 104 && size_of::<AvlTable<u32>>() == 56);

type Links<M> = BalancedLinks<<M as Memory>::Ptr>;
type Table<M> = AvlTable<<M as Memory>::Ptr>;

const fn header<M: Memory>() -> u64 {
    size_of::<Links<M>>() as u64
}

/// The caller's data in `node`.
pub fn data<M: Memory>(node: u64) -> u64 {
    if node == 0 { 0 } else { node + header::<M>() }
}

/// The tree of the table at `table`, where its `BalancedRoot` is too.
struct Avl<'a, M> {
    m: &'a mut M,
    table: u64,
}

fn child_at<M: Memory>(n: u64, right: bool) -> At<M::Ptr> {
    if right { field!(n, Links<M>, right_child) } else { field!(n, Links<M>, left_child) }
}

impl<M: Memory> Tree for Avl<'_, M> {
    fn child(&self, n: u64, right: bool) -> u64 {
        self.m.ptr(child_at::<M>(n, right))
    }
    fn parent(&self, n: u64) -> u64 {
        match self.m.ptr(field!(n, Links<M>, parent)) {
            p if p == self.table => 0,
            p => p,
        }
    }
    fn mark(&self, n: u64) -> i8 {
        self.m.get(field!(n, Links<M>, balance)) as i8
    }
    fn set_mark(&mut self, n: u64, mark: i8) {
        self.m.set(field!(n, Links<M>, balance), mark as u8);
    }
    fn attach(&mut self, parent: u64, right: bool, n: u64) {
        let (parent, right) = if parent == 0 { (self.table, true) } else { (parent, right) };
        self.m.set_ptr(child_at::<M>(parent, right), n);
        if n != 0 {
            self.m.set_ptr(field!(n, Links<M>, parent), parent);
        }
    }
}

fn root<M: Memory>(m: &M, table: u64) -> u64 {
    m.ptr(child_at::<M>(table, true))
}

/// `RtlInitializeGenericTableAvl`.
pub fn init<M: Memory>(m: &mut M, table: u64, compare: u64, allocate: u64, free: u64, context: u64) {
    m.fill(table, size_of::<Table<M>>() as u64, 0);
    m.set_ptr(field!(table, Links<M>, parent), table);
    m.set_ptr(field!(table, Table<M>, compare_routine), compare);
    m.set_ptr(field!(table, Table<M>, allocate_routine), allocate);
    m.set_ptr(field!(table, Table<M>, free_routine), free);
    m.set_ptr(field!(table, Table<M>, table_context), context);
}

/// `RtlNumberGenericTableElementsAvl`.
pub fn count<M: Memory>(m: &M, table: u64) -> u32 {
    m.get(field!(table, Table<M>, number_generic_table_elements))
}

/// `RtlIsGenericTableEmptyAvl`.
pub fn is_empty<M: Memory>(m: &M, table: u64) -> bool {
    count(m, table) == 0
}

/// `RtlLookupElementGenericTableFullAvl`.
pub fn search<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64) -> Search {
    let mut n = root(m, table);
    if n == 0 {
        return Search::Empty;
    }
    loop {
        let right = match r.compare(m, table, key, data::<M>(n)) {
            Order::Equal => return Search::Found(n),
            order => order == Order::Greater,
        };
        match m.ptr(child_at::<M>(n, right)) {
            0 => return if right { Search::Right(n) } else { Search::Left(n) },
            c => n = c,
        }
    }
}

/// `RtlLookupFirstMatchingElementGenericTableAvl`: the first node in order
/// that is equal to `key`, 0 without one.
pub fn first_match<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64) -> u64 {
    let Search::Found(mut first) = search(m, r, table, key) else {
        return 0;
    };
    let mut n = m.ptr(child_at::<M>(first, false));
    while n != 0 {
        let equal = r.compare(m, table, key, data::<M>(n)) == Order::Equal;
        if equal {
            first = n;
        }
        n = m.ptr(child_at::<M>(n, !equal));
    }
    first
}

/// `RtlInsertElementGenericTableAvl`: as [`crate::generic_table::insert`].
pub fn insert<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64, len: u32) -> (u64, bool) {
    let place = search(m, r, table, key);
    insert_at(m, r, table, key, len, place)
}

/// `RtlInsertElementGenericTableFullAvl`: [`insert`] where a lookup said.
pub fn insert_at<M: Memory>(
    m: &mut M,
    r: &impl Routines<M>,
    table: u64,
    key: u64,
    len: u32,
    place: Search,
) -> (u64, bool) {
    let (parent, right) = match place {
        Search::Found(n) => return (data::<M>(n), false),
        Search::Empty => (0, true),
        Search::Left(p) => (p, false),
        Search::Right(p) => (p, true),
    };
    let n = match (header::<M>() as u32).checked_add(len) {
        Some(bytes) => r.allocate(m, table, bytes),
        None => 0,
    };
    if n == 0 {
        return (0, false);
    }
    m.fill(n, header::<M>(), 0);
    m.copy(data::<M>(n), key, u64::from(len));
    m.set(field!(table, Table<M>, number_generic_table_elements), count(m, table) + 1);
    forget_order(m, table);
    let mut t = Avl { m, table };
    t.attach(parent, right, n);
    let higher = avl_inserted(&mut t, n);
    deepen(m, table, u32::from(higher));
    (data::<M>(n), true)
}

fn deepen<M: Memory>(m: &mut M, table: u64, by: u32) {
    let depth = field!(table, Table<M>, depth_of_tree);
    m.set(depth, m.get(depth).wrapping_add(by));
}

/// Drop what [`element`] remembers: the sorted positions have moved.
fn forget_order<M: Memory>(m: &mut M, table: u64) {
    m.set(field!(table, Table<M>, which_ordered_element), 0);
    m.set_ptr(field!(table, Table<M>, ordered_pointer), 0);
}

/// `RtlDeleteElementGenericTableAvl`: was an element equal to `key` there?
/// An enumeration that stood on it stands on the one before.
pub fn delete<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64) -> bool {
    let Search::Found(n) = search(m, r, table, key) else {
        return false;
    };
    delete_node(m, r, table, n);
    true
}

/// `RtlDeleteElementGenericTableAvlEx`: [`delete`] of the node a lookup gave.
pub fn delete_node<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, n: u64) {
    let restart = field!(table, Table<M>, restart_key);
    if m.ptr(restart) == n {
        let before = neighbour(m, table, n, false);
        m.set_ptr(restart, before);
    }
    let lower = avl_remove(&mut Avl { m, table }, n);
    deepen(m, table, 0u32.wrapping_sub(u32::from(lower)));
    m.set(field!(table, Table<M>, number_generic_table_elements), count(m, table).wrapping_sub(1));
    let deleted = field!(table, Table<M>, delete_count);
    m.set(deleted, m.get(deleted).wrapping_add(1));
    forget_order(m, table);
    r.free(m, table, n);
}

/// The node after (`next`) or before `n`, 0 at the end.
fn neighbour<M: Memory>(m: &M, table: u64, mut n: u64, next: bool) -> u64 {
    match m.ptr(child_at::<M>(n, next)) {
        0 => loop {
            let p = m.ptr(field!(n, Links<M>, parent));
            if p == table {
                return 0;
            }
            if m.ptr(child_at::<M>(p, !next)) == n {
                return p;
            }
            n = p;
        },
        c => edge(m, c, !next),
    }
}

/// The last node down `n`'s `right` children, 0 for no node.
fn edge<M: Memory>(m: &M, mut n: u64, right: bool) -> u64 {
    let mut last = 0;
    while n != 0 {
        last = n;
        n = m.ptr(child_at::<M>(n, right));
    }
    last
}

/// `RtlEnumerateGenericTableWithoutSplayingAvl`: the node after `last` (0
/// for the first), or 0.
pub fn after<M: Memory>(m: &M, table: u64, last: u64) -> u64 {
    match (root(m, table), last) {
        (0, _) => 0,
        (top, 0) => edge(m, top, false),
        _ => neighbour(m, table, last, true),
    }
}

/// `RtlEnumerateGenericTableAvl`: the first data or the one after the last
/// answer's, which the table's restart key remembers.
pub fn enumerate<M: Memory>(m: &mut M, table: u64, restart: bool) -> u64 {
    let key = field!(table, Table<M>, restart_key);
    let last = if restart { 0 } else { m.ptr(key) };
    let n = after(m, table, last);
    if restart || n != 0 {
        m.set_ptr(key, n);
    }
    data::<M>(n)
}

/// `RtlGetElementGenericTableAvl`: the data at position `index` in the
/// sorted order, 0 past the end. As in
/// [`crate::generic_table::element`] the walk starts from the last answer
/// or an end.
pub fn element<M: Memory>(m: &mut M, table: u64, index: u32) -> u64 {
    let n = count(m, table);
    if index >= n {
        return 0;
    }
    let (want, last) = (u64::from(index) + 1, u64::from(n));
    let known = u64::from(m.get(field!(table, Table<M>, which_ordered_element)));
    let from_end = last - want < want - 1;
    let ends = (last - want).min(want - 1);
    let (mut node, steps, forward) = if known != 0 && known.abs_diff(want) < ends {
        (m.ptr(field!(table, Table<M>, ordered_pointer)), known.abs_diff(want), want > known)
    } else {
        (edge(m, root(m, table), from_end), ends, !from_end)
    };
    for _ in 0..steps {
        node = neighbour(m, table, node, forward);
    }
    m.set(field!(table, Table<M>, which_ordered_element), want as u32);
    m.set_ptr(field!(table, Table<M>, ordered_pointer), node);
    data::<M>(node)
}

/// What an `RTL_AVL_MATCH_FUNCTION` said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    Yes,
    No,
    /// No later element matches either.
    NoMore,
}

/// Where an enumeration like a directory stands: the node last returned
/// (0 for none) and the table's delete count then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub node: u64,
    pub deletes: u32,
}

/// `RtlEnumerateGenericTableLikeADirectory`: the first match from `at` on.
/// While nothing was deleted since, `at.node` is the position; otherwise
/// the place of `key` is. `next` skips the element at the position.
pub fn like_a_directory<M: Memory>(
    m: &mut M,
    r: &impl Routines<M>,
    table: u64,
    at: Cursor,
    key: u64,
    mut next: bool,
    mut matches: impl FnMut(&mut M, u64) -> Match,
) -> (u64, Cursor) {
    let deletes = m.get(field!(table, Table<M>, delete_count));
    let mut n = if at.node != 0 && at.deletes == deletes {
        at.node
    } else {
        match search(m, r, table, key) {
            Search::Empty => return (0, Cursor { node: 0, deletes }),
            Search::Found(n) => n,
            // The key is gone: the element after its place is the next.
            Search::Left(n) => {
                next = false;
                n
            }
            Search::Right(n) => {
                next = true;
                n
            }
        }
    };
    loop {
        if next {
            n = neighbour(m, table, n, true);
        }
        next = true;
        if n == 0 {
            return (0, Cursor { node: 0, deletes });
        }
        match matches(m, data::<M>(n)) {
            Match::Yes => return (data::<M>(n), Cursor { node: n, deletes }),
            Match::No => {}
            Match::NoMore => return (0, Cursor { node: 0, deletes }),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::generic_table::tests::Numbers;
    use crate::mem::Word;
    use crate::mem::testing::{Fake, Lcg};

    fn setup<P: Word>() -> (Fake<P>, Numbers, u64, u64) {
        let mut m = Fake::<P>::default();
        let table = m.alloc(size_of::<AvlTable<P>>() as u64);
        let key = m.alloc(4);
        init(&mut m, table, 1, 2, 3, 4);
        (m, Numbers::default(), table, key)
    }

    fn number<P: Word>(m: &Fake<P>, at: u64) -> Option<u32> {
        (at != 0).then(|| m.get(At::new(at)))
    }

    /// The subtree's height, with every link and balance checked.
    fn verify<P: Word>(t: &Avl<'_, Fake<P>>, n: u64, up: u64) -> i32 {
        if n == 0 {
            return 0;
        }
        assert_eq!(t.m.ptr(field!(n, BalancedLinks<P>, parent)), up);
        let (l, r) = (verify(t, t.child(n, false), n), verify(t, t.child(n, true), n));
        assert_eq!(i32::from(t.mark(n)), r - l);
        l.max(r) + 1
    }

    fn run<P: Word>() {
        let (mut m, r, table, key) = setup::<P>();
        let mut rng = Lcg(3);
        let mut sorted: Vec<u32> = Vec::new();
        for _ in 0..800 {
            let v = rng.below(60);
            m.set(At::new(key), v);
            let place = sorted.binary_search(&v);
            match rng.below(6) {
                0..=2 => {
                    let (at, new) = insert(&mut m, &r, table, key, 4);
                    assert_eq!((number(&m, at), new), (Some(v), place.is_err()));
                    if let Err(i) = place {
                        sorted.insert(i, v);
                    }
                }
                3 => {
                    match search(&mut m, &r, table, key) {
                        Search::Found(n) if v.is_multiple_of(2) => delete_node(&mut m, &r, table, n),
                        found => {
                            let there = matches!(found, Search::Found(_));
                            assert_eq!((there, delete(&mut m, &r, table, key)), (place.is_ok(), place.is_ok()));
                        }
                    }
                    sorted.retain(|&i| i != v);
                }
                4 => {
                    let found = search(&mut m, &r, table, key);
                    assert_eq!(matches!(found, Search::Found(_)), place.is_ok());
                    let want = place.map_or_else(|i| sorted.get(i), |i| sorted.get(i + 1)).copied();
                    let none = Cursor { node: 0, deletes: 0 };
                    let (at, _) = like_a_directory(&mut m, &r, table, none, key, true, |_, _| Match::Yes);
                    assert_eq!(number(&m, at), want);
                }
                _ => {
                    let at = element(&mut m, table, v);
                    assert_eq!(number(&m, at), sorted.get(v as usize).copied());
                }
            }
            assert_eq!(count(&m, table) as usize, sorted.len());
            assert_eq!(is_empty(&m, table), sorted.is_empty());
            assert_eq!(r.live.borrow().len(), sorted.len());
            let top = root(&m, table);
            let depth = verify(&Avl { m: &mut m, table }, top, table);
            assert_eq!(m.get(field!(table, AvlTable<P>, depth_of_tree)), depth as u32);
        }
        assert!(sorted.len() > 10);
        let mut at = enumerate(&mut m, table, true);
        for v in sorted {
            assert_eq!(number(&m, at), Some(v));
            at = enumerate(&mut m, table, false);
        }
        assert_eq!((at, enumerate(&mut m, table, false)), (0, 0));
    }

    #[test]
    fn random_operations_agree_with_a_sorted_vector() {
        run::<u32>();
        run::<u64>();
    }

    fn filled(values: impl Iterator<Item = u32>) -> (Fake<u64>, Numbers, u64, u64) {
        let (mut m, r, table, key) = setup::<u64>();
        for v in values {
            m.set(At::new(key), v);
            assert!(insert(&mut m, &r, table, key, 4).1);
        }
        (m, r, table, key)
    }

    #[test]
    fn deleting_where_an_enumeration_stands_steps_it_back() {
        let (mut m, r, table, key) = filled(1..=5);
        enumerate(&mut m, table, true);
        let at = enumerate(&mut m, table, false);
        assert_eq!(number(&m, at), Some(2));
        m.set(At::new(key), 2u32);
        assert!(delete(&mut m, &r, table, key));
        let at = enumerate(&mut m, table, false);
        assert_eq!(number(&m, at), Some(3));
        // On the first element it starts over.
        enumerate(&mut m, table, true);
        m.set(At::new(key), 1u32);
        assert!(delete(&mut m, &r, table, key));
        let at = enumerate(&mut m, table, false);
        assert_eq!(number(&m, at), Some(3));
    }

    #[test]
    fn the_first_of_several_matches() {
        let (mut m, r, table, key) = filled(0..40);
        r.ignore.set(3);
        for v in [0, 9, 21, 39] {
            m.set(At::new(key), v);
            let n = first_match(&mut m, &r, table, key);
            assert_eq!(number(&m, data::<Fake<u64>>(n)), Some(v & !7));
        }
        m.set(At::new(key), 40u32);
        assert_eq!(first_match(&mut m, &r, table, key), 0);
    }

    #[test]
    fn a_directory_enumeration_survives_deletions() {
        let (mut m, r, table, key) = filled((0..10).map(|v| v * 10));
        let even = |m: &mut Fake<u64>, at| match m.get(At::<u32>::new(at)) {
            v if v >= 80 => Match::NoMore,
            v if v % 20 == 0 => Match::Yes,
            _ => Match::No,
        };
        m.set(At::new(key), 15u32);
        let start = Cursor { node: 0, deletes: 0 };
        let (at, c) = like_a_directory(&mut m, &r, table, start, key, false, even);
        assert_eq!(number(&m, at), Some(20));
        // The same place again, then on.
        let (at, c) = like_a_directory(&mut m, &r, table, c, key, false, even);
        assert_eq!(number(&m, at), Some(20));
        // Its element goes: the key says where to resume.
        m.set(At::new(key), 20u32);
        assert!(delete(&mut m, &r, table, key));
        let (at, c) = like_a_directory(&mut m, &r, table, c, key, true, even);
        assert_eq!(number(&m, at), Some(40));
        let (at, c) = like_a_directory(&mut m, &r, table, c, key, true, even);
        assert_eq!(number(&m, at), Some(60));
        assert_eq!(like_a_directory(&mut m, &r, table, c, key, true, even), (0, Cursor { node: 0, deletes: 1 }));
        // Past the last element, and in an empty table.
        m.set(At::new(key), 95u32);
        let (at, _) = like_a_directory(&mut m, &r, table, start, key, false, |_, _| Match::Yes);
        assert_eq!(at, 0);
        let (mut m, r, table, key) = setup::<u32>();
        assert_eq!(like_a_directory(&mut m, &r, table, start, key, false, |_, _| Match::Yes), (0, start));
    }

    #[test]
    fn a_failed_allocation_changes_nothing() {
        let (mut m, r, table, key) = setup::<u32>();
        assert_eq!(insert(&mut m, &r, table, key, u32::MAX - 8), (0, false));
        r.fail.set(true);
        assert_eq!(insert(&mut m, &r, table, key, 4), (0, false));
        assert!(is_empty(&m, table) && root(&m, table) == 0);
        r.fail.set(false);
        assert!(insert(&mut m, &r, table, key, 4).1);
        assert_eq!(*r.sizes.borrow(), [20]);
    }
}
