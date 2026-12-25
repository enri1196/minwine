//! Generic tables on splay trees (`RtlInsertElementGenericTable`, ...): the
//! `RTL_GENERIC_TABLE` of `ntddk.h`. A node is splay links, a link in the
//! insertion order, and the caller's data on an 8-byte boundary (D1275).

use crate::field;
use crate::mem::{ListEntry, Memory, list};
use crate::splay::{self, SplayLinks};

/// `RTL_GENERIC_COMPARE_RESULTS`: the first item against the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Less = 0,
    Greater = 1,
    Equal = 2,
}

impl Order {
    /// What a compare routine returned; anything unknown counts as equal.
    pub fn of(result: u32) -> Order {
        match result {
            0 => Order::Less,
            1 => Order::Greater,
            _ => Order::Equal,
        }
    }
}

/// A table's own routines, for the two kinds of tables alike.
pub trait Routines<M> {
    fn compare(&self, m: &mut M, table: u64, first: u64, second: u64) -> Order;
    /// 0 when there is no memory.
    fn allocate(&self, m: &mut M, table: u64, bytes: u32) -> u64;
    fn free(&self, m: &mut M, table: u64, node: u64);
}

/// `TABLE_SEARCH_RESULT`, with the node or the parent it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    Empty,
    Found(u64),
    Left(u64),
    Right(u64),
}

impl Search {
    /// The value and `NodeOrParent`, which an empty table does not set.
    pub fn parts(self) -> (u32, Option<u64>) {
        match self {
            Search::Empty => (0, None),
            Search::Found(n) => (1, Some(n)),
            Search::Left(n) => (2, Some(n)),
            Search::Right(n) => (3, Some(n)),
        }
    }

    pub fn from_parts(result: u32, node: u64) -> Search {
        match result {
            1 => Search::Found(node),
            2 => Search::Left(node),
            3 => Search::Right(node),
            _ => Search::Empty,
        }
    }
}

/// `RTL_GENERIC_TABLE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct GenericTable<P> {
    pub table_root: P,
    pub insert_order_list: ListEntry<P>,
    pub ordered_pointer: P,
    pub which_ordered_element: u32,
    pub number_generic_table_elements: u32,
    pub compare_routine: P,
    pub allocate_routine: P,
    pub free_routine: P,
    pub table_context: P,
}

/// What comes before the caller's data in a node.
#[derive(Clone, Copy, Debug)]
#[repr(C, align(8))]
pub struct Header<P> {
    pub links: SplayLinks<P>,
    pub list: ListEntry<P>,
}

const _: () = assert!(size_of::<GenericTable<u64>>() == 72 && size_of::<GenericTable<u32>>() == 40);
const _: () = assert!(size_of::<Header<u64>>() == 40 && size_of::<Header<u32>>() == 24);

type Table<M> = GenericTable<<M as Memory>::Ptr>;
type Head<M> = Header<<M as Memory>::Ptr>;

const fn header<M: Memory>() -> u64 {
    size_of::<Head<M>>() as u64
}

/// The caller's data in `node`.
pub fn data<M: Memory>(node: u64) -> u64 {
    if node == 0 { 0 } else { node + header::<M>() }
}

fn order_list<M: Memory>(table: u64) -> u64 {
    field!(table, Table<M>, insert_order_list).addr()
}

fn links_of<M: Memory>(node: u64) -> u64 {
    field!(node, Head<M>, list).addr()
}

/// The node whose link in the insertion order is at `entry`.
fn node_of<M: Memory>(entry: u64) -> u64 {
    entry - core::mem::offset_of!(Head<M>, list) as u64
}

fn root<M: Memory>(m: &M, table: u64) -> u64 {
    m.ptr(field!(table, Table<M>, table_root))
}

fn set_root<M: Memory>(m: &mut M, table: u64, node: u64) {
    m.set_ptr(field!(table, Table<M>, table_root), node);
}

/// `RtlInitializeGenericTable`.
pub fn init<M: Memory>(m: &mut M, table: u64, compare: u64, allocate: u64, free: u64, context: u64) {
    set_root(m, table, 0);
    list::init(m, order_list::<M>(table));
    forget_order(m, table);
    m.set(field!(table, Table<M>, number_generic_table_elements), 0);
    m.set_ptr(field!(table, Table<M>, compare_routine), compare);
    m.set_ptr(field!(table, Table<M>, allocate_routine), allocate);
    m.set_ptr(field!(table, Table<M>, free_routine), free);
    m.set_ptr(field!(table, Table<M>, table_context), context);
}

/// Drop what [`element`] remembers.
fn forget_order<M: Memory>(m: &mut M, table: u64) {
    m.set(field!(table, Table<M>, which_ordered_element), 0);
    m.set_ptr(field!(table, Table<M>, ordered_pointer), order_list::<M>(table));
}

/// `RtlNumberGenericTableElements`.
pub fn count<M: Memory>(m: &M, table: u64) -> u32 {
    m.get(field!(table, Table<M>, number_generic_table_elements))
}

/// `RtlIsGenericTableEmpty`.
pub fn is_empty<M: Memory>(m: &M, table: u64) -> bool {
    root(m, table) == 0
}

/// Look `key` up without changing the tree.
fn search<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64) -> Search {
    let mut n = root(m, table);
    if n == 0 {
        return Search::Empty;
    }
    loop {
        let right = match r.compare(m, table, key, data::<M>(n)) {
            Order::Equal => return Search::Found(n),
            order => order == Order::Greater,
        };
        match splay::child(m, n, right) {
            0 => return if right { Search::Right(n) } else { Search::Left(n) },
            c => n = c,
        }
    }
}

/// `RtlLookupElementGenericTableFull`: the data equal to `key` (0 without
/// one), whose node becomes the root.
pub fn lookup<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64) -> (u64, Search) {
    let found = search(m, r, table, key);
    let Search::Found(n) = found else {
        return (0, found);
    };
    let top = splay::splay(m, n);
    set_root(m, table, top);
    (data::<M>(n), found)
}

/// `RtlInsertElementGenericTable`: copy the `len` bytes at `key` into a
/// new node unless an equal one is there. The data in the table (0 when
/// the allocation fails), and whether it is new.
pub fn insert<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64, len: u32) -> (u64, bool) {
    let place = search(m, r, table, key);
    insert_at(m, r, table, key, len, place)
}

/// `RtlInsertElementGenericTableFull`: [`insert`] where a lookup said.
pub fn insert_at<M: Memory>(
    m: &mut M,
    r: &impl Routines<M>,
    table: u64,
    key: u64,
    len: u32,
    place: Search,
) -> (u64, bool) {
    let (n, new) = match place {
        Search::Found(n) => (n, false),
        _ => {
            let n = match (header::<M>() as u32).checked_add(len) {
                Some(bytes) => r.allocate(m, table, bytes),
                None => 0,
            };
            if n == 0 {
                return (0, false);
            }
            splay::init(m, n);
            list::push_back(m, order_list::<M>(table), links_of::<M>(n));
            m.set(field!(table, Table<M>, number_generic_table_elements), count(m, table) + 1);
            match place {
                Search::Left(p) => splay::attach(m, p, false, n),
                Search::Right(p) => splay::attach(m, p, true, n),
                _ => {}
            }
            m.copy(data::<M>(n), key, u64::from(len));
            (n, true)
        }
    };
    let top = splay::splay(m, n);
    set_root(m, table, top);
    (data::<M>(n), new)
}

/// `RtlDeleteElementGenericTable`: was an element equal to `key` there?
pub fn delete<M: Memory>(m: &mut M, r: &impl Routines<M>, table: u64, key: u64) -> bool {
    let Search::Found(n) = search(m, r, table, key) else {
        return false;
    };
    let top = splay::delete(m, n);
    set_root(m, table, top);
    list::remove(m, links_of::<M>(n));
    m.set(field!(table, Table<M>, number_generic_table_elements), count(m, table).wrapping_sub(1));
    forget_order(m, table);
    r.free(m, table, n);
    true
}

/// `RtlEnumerateGenericTable`: the first data, or the one after the root's.
/// Its node becomes the root, which is where the enumeration stands.
pub fn enumerate<M: Memory>(m: &mut M, table: u64, restart: bool) -> u64 {
    let n = match root(m, table) {
        0 => 0,
        top if restart => splay::edge(m, top, false),
        top => splay::neighbour(m, top, true),
    };
    if n != 0 {
        let top = splay::splay(m, n);
        set_root(m, table, top);
    }
    data::<M>(n)
}

/// `RtlEnumerateGenericTableWithoutSplaying`: the node after `last` (0 for
/// the first), or 0.
pub fn after<M: Memory>(m: &M, table: u64, last: u64) -> u64 {
    match (root(m, table), last) {
        (0, _) => 0,
        (top, 0) => splay::edge(m, top, false),
        _ => splay::neighbour(m, last, true),
    }
}

/// `RtlGetElementGenericTable`: the data inserted as number `index` of
/// those left, 0 past the end. The table remembers the last answer, and the
/// walk starts from it or an end of the list, whichever is nearest.
pub fn element<M: Memory>(m: &mut M, table: u64, index: u32) -> u64 {
    let n = count(m, table);
    if index >= n {
        return 0;
    }
    let head = order_list::<M>(table);
    // Positions count from 1; the list's head is 0 and `n + 1`.
    let (want, last) = (u64::from(index) + 1, u64::from(n) + 1);
    let known = u64::from(m.get(field!(table, Table<M>, which_ordered_element)));
    let mut at = (head, want, true);
    if last - want < at.1 {
        at = (head, last - want, false);
    }
    if known != 0 && known.abs_diff(want) < at.1 {
        at = (m.ptr(field!(table, Table<M>, ordered_pointer)), known.abs_diff(want), want > known);
    }
    let (mut entry, steps, forward) = at;
    for _ in 0..steps {
        entry = if forward { list::next(m, entry) } else { list::prev(m, entry) };
    }
    m.set(field!(table, Table<M>, which_ordered_element), want as u32);
    m.set_ptr(field!(table, Table<M>, ordered_pointer), entry);
    data::<M>(node_of::<M>(entry))
}

#[cfg(test)]
pub(crate) mod tests {
    extern crate std;

    use std::cell::{Cell, RefCell};
    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::{Fake, Lcg};
    use crate::mem::{At, Word};

    /// Tables of `u32`s, compared by all but their low `ignore` bits.
    #[derive(Default)]
    pub(crate) struct Numbers {
        pub ignore: Cell<u32>,
        pub fail: Cell<bool>,
        pub sizes: RefCell<Vec<u32>>,
        pub live: RefCell<Vec<u64>>,
    }

    impl<P: Word> Routines<Fake<P>> for Numbers {
        fn compare(&self, m: &mut Fake<P>, _table: u64, first: u64, second: u64) -> Order {
            let v = |at| m.get(At::<u32>::new(at)) >> self.ignore.get();
            match v(first).cmp(&v(second)) {
                core::cmp::Ordering::Less => Order::Less,
                core::cmp::Ordering::Equal => Order::Equal,
                core::cmp::Ordering::Greater => Order::Greater,
            }
        }
        fn allocate(&self, m: &mut Fake<P>, _table: u64, bytes: u32) -> u64 {
            if self.fail.get() {
                return 0;
            }
            self.sizes.borrow_mut().push(bytes);
            let at = m.alloc(u64::from(bytes));
            self.live.borrow_mut().push(at);
            at
        }
        fn free(&self, _: &mut Fake<P>, _table: u64, node: u64) {
            let mut live = self.live.borrow_mut();
            let i = live.iter().position(|&n| n == node).expect("an allocated node");
            live.swap_remove(i);
        }
    }

    fn setup<P: Word>() -> (Fake<P>, Numbers, u64, u64) {
        let mut m = Fake::<P>::default();
        let table = m.alloc(size_of::<GenericTable<P>>() as u64);
        let key = m.alloc(4);
        init(&mut m, table, 1, 2, 3, 4);
        (m, Numbers::default(), table, key)
    }

    fn number<P: Word>(m: &Fake<P>, at: u64) -> Option<u32> {
        (at != 0).then(|| m.get(At::new(at)))
    }

    fn run<P: Word>() {
        let (mut m, r, table, key) = setup::<P>();
        let mut rng = Lcg(3);
        let mut inserted: Vec<u32> = Vec::new();
        for _ in 0..500 {
            let v = rng.below(60);
            m.set(At::new(key), v);
            let there = inserted.contains(&v);
            match rng.below(5) {
                0 | 1 => {
                    let (at, new) = insert(&mut m, &r, table, key, 4);
                    assert_eq!((number(&m, at), new), (Some(v), !there));
                    assert_eq!(root(&m, table) + header::<Fake<P>>(), at);
                    if new {
                        inserted.push(v);
                    }
                }
                2 => {
                    assert_eq!(delete(&mut m, &r, table, key), there);
                    inserted.retain(|&i| i != v);
                }
                3 => {
                    let (at, found) = lookup(&mut m, &r, table, key);
                    assert_eq!(number(&m, at), there.then_some(v));
                    assert_eq!(matches!(found, Search::Found(_)), there);
                }
                _ => {
                    let want = inserted.get(v as usize).copied();
                    let at = element(&mut m, table, v);
                    assert_eq!(number(&m, at), want);
                }
            }
            assert_eq!(count(&m, table) as usize, inserted.len());
            assert_eq!(is_empty(&m, table), inserted.is_empty());
            assert_eq!(r.live.borrow().len(), inserted.len());
        }
        let mut sorted = inserted.clone();
        sorted.sort_unstable();
        let mut walk = Vec::new();
        let mut n = after(&m, table, 0);
        while n != 0 {
            walk.push(number(&m, data::<Fake<P>>(n)).unwrap());
            n = after(&m, table, n);
        }
        assert_eq!(walk, sorted);
        let mut at = enumerate(&mut m, table, true);
        for v in sorted {
            assert_eq!(number(&m, at), Some(v));
            at = enumerate(&mut m, table, false);
        }
        assert_eq!(at, 0);
    }

    #[test]
    fn random_operations_agree_with_a_vector() {
        run::<u32>();
        run::<u64>();
    }

    #[test]
    fn a_failed_allocation_changes_nothing() {
        let (mut m, r, table, key) = setup::<u64>();
        m.set(At::new(key), 7u32);
        assert_eq!(insert(&mut m, &r, table, key, u32::MAX), (0, false));
        r.fail.set(true);
        assert_eq!(insert(&mut m, &r, table, key, 4), (0, false));
        assert!(is_empty(&m, table) && count(&m, table) == 0);
        r.fail.set(false);
        assert!(insert(&mut m, &r, table, key, 4).1);
        assert_eq!(*r.sizes.borrow(), [44]);
        assert_eq!(enumerate(&mut m, table, false), 0);
    }

    #[test]
    fn an_empty_table_answers_nothing() {
        let (mut m, r, table, _) = setup::<u32>();
        assert_eq!(lookup(&mut m, &r, table, 0), (0, Search::Empty));
        assert!(!delete(&mut m, &r, table, 0));
        assert_eq!((enumerate(&mut m, table, true), after(&m, table, 0), element(&mut m, table, 0)), (0, 0, 0));
        assert_eq!(Search::Empty.parts(), (0, None));
        for (s, v) in [(Search::Found(9), 1), (Search::Left(9), 2), (Search::Right(9), 3)] {
            assert_eq!(s.parts(), (v, Some(9)));
            assert_eq!(Search::from_parts(v, 9), s);
        }
    }
}
