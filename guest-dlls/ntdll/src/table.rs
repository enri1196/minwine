//! ntdll's generic tables (D1275): `RTL_GENERIC_TABLE` on a splay tree and
//! `RTL_AVL_TABLE`, over [`rtl::generic_table`] and [`rtl::avl_table`]. The
//! program's own compare, allocate and free routines are called here, and the
//! program serializes the calls.
//!
//! Links that go in a circle, and broken links of the insertion list, end the process (native
//! run A46, D1430). An element's data is read before the program is asked for its
//! node: after a fault there is neither, where Windows has linked a node without data.

use core::ffi::c_void;
use core::mem::offset_of;

use nt_types::{NtStatus, Ptr};
use rtl::avl_table::{self, AvlTable, Cursor, Match};
use rtl::field;
use rtl::generic_table::{self, GenericTable, Header, Order, Routines, Search};
use rtl::mem::Memory;

use crate::copies;
use crate::mem::{CORRUPT_TREE, Guest, Links, check_entry, check_last};
use crate::ptr::{FnPtr, GuestFn, GuestPtr, GuestSlice};

/// `PRTL_GENERIC_TABLE`.
type SplayedPtr = GuestPtr<GenericTable<Ptr>>; // raw-address: this width's layout
/// `PRTL_AVL_TABLE`.
type AvlPtr = GuestPtr<AvlTable<Ptr>>; // raw-address: this width's layout
/// An element's data, or a key: the program knows what is there.
type Data = GuestPtr<c_void>;
/// A node of a table, as the full functions name it.
type Node = GuestPtr<c_void>;

type Compare<T> = extern "system" fn(table: GuestPtr<T>, first: Data, second: Data) -> u32;
type Allocate<T> = extern "system" fn(table: GuestPtr<T>, bytes: u32) -> Node;
type Free<T> = extern "system" fn(table: GuestPtr<T>, node: Node);
/// `PRTL_AVL_MATCH_FUNCTION`
type MatchFunction = extern "system" fn(table: AvlPtr, data: Data, match_data: GuestPtr<c_void>) -> NtStatus;

/// A splay tree takes about 30 reads for each level, and one of 70 million levels, as
/// ordered insertions make it, has 4 GB of nodes. A circle takes some seconds.
fn links() -> Links {
    Links::new(CORRUPT_TREE, 1 << 31)
}

/// The data to insert.
fn bytes(data: Data, len: u32) -> GuestSlice<u8> {
    GuestSlice::new(data.cast(), len as usize)
}

fn compare<T>(routine: u64, table: u64, first: u64, second: u64) -> Order {
    Order::of(GuestFn::<Compare<T>>::new(routine).call((GuestPtr::new(table), Data::new(first), Data::new(second)))) // raw-address: `rtl`'s tables have numbers
}

fn allocate<T>(routine: u64, table: u64, bytes: u32) -> u64 {
    GuestFn::<Allocate<T>>::new(routine).call((GuestPtr::new(table), bytes)).addr() // raw-address: `rtl`'s tables have numbers
}

fn free<T>(routine: u64, table: u64, node: u64) {
    GuestFn::<Free<T>>::new(routine).call((GuestPtr::new(table), Node::new(node))); // raw-address: `rtl`'s tables have numbers
}

/// What a match function answers besides success (ntstatus.h).
const NO_MATCH: NtStatus = NtStatus(0xC000_0272);
const NO_MORE_MATCHES: NtStatus = NtStatus(0xC000_0273);

/// The routines in an `RTL_GENERIC_TABLE`, and what the call does with an element.
enum Splayed {
    Look,
    Insert(GuestSlice<u8>),
    Delete,
}

impl Routines<Links> for Splayed {
    fn compare(&self, m: &mut Links, table: u64, first: u64, second: u64) -> Order {
        let routine = m.ptr(field!(table, GenericTable<Ptr>, compare_routine)); // raw-address: `rtl`'s tables have numbers
        let order = compare::<GenericTable<Ptr>>(routine, table, first, second); // raw-address: `rtl`'s tables have numbers
        if matches!((self, order), (Splayed::Delete, Order::Equal)) {
            // Its place in the insertion list, before anything is changed.
            let node = second - size_of::<Header<Ptr>>() as u64; // raw-address: `rtl`'s tables have numbers
            check_entry(m, node + offset_of!(Header<Ptr>, list) as u64); // raw-address: `rtl`'s tables have numbers
        }
        order
    }
    fn allocate(&self, m: &mut Links, table: u64, bytes: u32) -> u64 {
        if let Splayed::Insert(data) = self {
            copies::touch(*data);
        }
        check_last(m, field!(table, GenericTable<Ptr>, insert_order_list).addr()); // raw-address: `rtl`'s tables have numbers
        allocate::<GenericTable<Ptr>>(m.ptr(field!(table, GenericTable<Ptr>, allocate_routine)), table, bytes) // raw-address: `rtl`'s tables have numbers
    }
    fn free(&self, m: &mut Links, table: u64, node: u64) {
        free::<GenericTable<Ptr>>(m.ptr(field!(table, GenericTable<Ptr>, free_routine)), table, node); // raw-address: `rtl`'s tables have numbers
    }
}

/// The routines in an `RTL_AVL_TABLE`, and the data that is inserted.
#[derive(Default)]
struct Avl(Option<GuestSlice<u8>>);

impl Routines<Links> for Avl {
    fn compare(&self, m: &mut Links, table: u64, first: u64, second: u64) -> Order {
        compare::<AvlTable<Ptr>>(m.ptr(field!(table, AvlTable<Ptr>, compare_routine)), table, first, second) // raw-address: `rtl`'s tables have numbers
    }
    fn allocate(&self, m: &mut Links, table: u64, bytes: u32) -> u64 {
        if let Some(data) = self.0 {
            copies::touch(data);
        }
        allocate::<AvlTable<Ptr>>(m.ptr(field!(table, AvlTable<Ptr>, allocate_routine)), table, bytes) // raw-address: `rtl`'s tables have numbers
    }
    fn free(&self, m: &mut Links, table: u64, node: u64) {
        free::<AvlTable<Ptr>>(m.ptr(field!(table, AvlTable<Ptr>, free_routine)), table, node); // raw-address: `rtl`'s tables have numbers
    }
}

/// An insertion's answer, with the optional `*NewElement`.
fn inserted((data, is_new): (u64, bool), new_element: GuestPtr<u8>) -> Data {
    if !new_element.is_null() {
        new_element.write(is_new.into());
    }
    Data::new(data)
}

/// A full lookup's `*NodeOrParent` (not for an empty table) and
/// `*SearchResult`.
fn searched(found: Search, node_or_parent: GuestPtr<Node>, result: GuestPtr<u32>) {
    let (value, node) = found.parts();
    if let Some(node) = node {
        node_or_parent.write(Node::new(node));
    }
    result.write(value);
}

/// `VOID RtlInitializeGenericTable(PRTL_GENERIC_TABLE Table, PRTL_GENERIC_COMPARE_ROUTINE CompareRoutine, PRTL_GENERIC_ALLOCATE_ROUTINE AllocateRoutine, PRTL_GENERIC_FREE_ROUTINE FreeRoutine, PVOID TableContext)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeGenericTable(
    table: SplayedPtr,
    compare: FnPtr<Compare<GenericTable<Ptr>>>, // raw-address: this width's layout
    allocate: FnPtr<Allocate<GenericTable<Ptr>>>, // raw-address: this width's layout
    free: FnPtr<Free<GenericTable<Ptr>>>,       // raw-address: this width's layout
    context: GuestPtr<c_void>,
) {
    generic_table::init(&mut links(), table.addr(), compare.addr(), allocate.addr(), free.addr(), context.addr()); // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlInsertElementGenericTable(PRTL_GENERIC_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTable(
    table: SplayedPtr,
    buffer: Data,
    size: u32,
    new: GuestPtr<u8>,
) -> Data {
    inserted(
        generic_table::insert(&mut links(), &Splayed::Insert(bytes(buffer, size)), table.addr(), buffer.addr(), size), // raw-address: `rtl`'s tables have numbers
        new,
    )
}

/// `PVOID RtlInsertElementGenericTableFull(PRTL_GENERIC_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement, PVOID NodeOrParent, TABLE_SEARCH_RESULT SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTableFull(
    table: SplayedPtr,
    buffer: Data,
    size: u32,
    new: GuestPtr<u8>,
    node: Node,
    result: u32,
) -> Data {
    let place = Search::from_parts(result, node.addr()); // raw-address: `rtl`'s tables have numbers
    inserted(
        generic_table::insert_at(
            &mut links(),
            &Splayed::Insert(bytes(buffer, size)),
            table.addr(),  // raw-address: `rtl`'s tables have numbers
            buffer.addr(), // raw-address: `rtl`'s tables have numbers
            size,
            place,
        ),
        new,
    )
}

/// `BOOLEAN RtlDeleteElementGenericTable(PRTL_GENERIC_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteElementGenericTable(table: SplayedPtr, buffer: Data) -> u8 {
    generic_table::delete(&mut links(), &Splayed::Delete, table.addr(), buffer.addr()) as u8 // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlLookupElementGenericTable(PRTL_GENERIC_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTable(table: SplayedPtr, buffer: Data) -> Data {
    Data::new(generic_table::lookup(&mut links(), &Splayed::Look, table.addr(), buffer.addr()).0) // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlLookupElementGenericTableFull(PRTL_GENERIC_TABLE Table, PVOID Buffer, PVOID *NodeOrParent, TABLE_SEARCH_RESULT *SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTableFull(
    table: SplayedPtr,
    buffer: Data,
    node: GuestPtr<Node>,
    result: GuestPtr<u32>,
) -> Data {
    let (data, found) = generic_table::lookup(&mut links(), &Splayed::Look, table.addr(), buffer.addr()); // raw-address: `rtl`'s tables have numbers
    searched(found, node, result);
    Data::new(data)
}

/// `PVOID RtlEnumerateGenericTable(PRTL_GENERIC_TABLE Table, BOOLEAN Restart)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTable(table: SplayedPtr, restart: u8) -> Data {
    Data::new(generic_table::enumerate(&mut links(), table.addr(), restart != 0)) // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlEnumerateGenericTableWithoutSplaying(PRTL_GENERIC_TABLE Table, PVOID *RestartKey)`:
/// the key is the node last returned.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableWithoutSplaying(table: SplayedPtr, key: GuestPtr<Node>) -> Data {
    let node = generic_table::after(&links(), table.addr(), key.read_once().addr()); // raw-address: `rtl`'s tables have numbers
    if node != 0 {
        key.write(Node::new(node));
    }
    Data::new(generic_table::data::<Guest>(node))
}

/// `PVOID RtlGetElementGenericTable(PRTL_GENERIC_TABLE Table, ULONG I)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetElementGenericTable(table: SplayedPtr, index: u32) -> Data {
    Data::new(generic_table::element(&mut links(), table.addr(), index)) // raw-address: `rtl`'s tables have numbers
}

/// `ULONG RtlNumberGenericTableElements(PRTL_GENERIC_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberGenericTableElements(table: SplayedPtr) -> u32 {
    generic_table::count(&links(), table.addr()) // raw-address: `rtl`'s tables have numbers
}

/// `BOOLEAN RtlIsGenericTableEmpty(PRTL_GENERIC_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsGenericTableEmpty(table: SplayedPtr) -> u8 {
    generic_table::is_empty(&links(), table.addr()) as u8 // raw-address: `rtl`'s tables have numbers
}

/// `VOID RtlInitializeGenericTableAvl(PRTL_AVL_TABLE Table, PRTL_AVL_COMPARE_ROUTINE CompareRoutine, PRTL_AVL_ALLOCATE_ROUTINE AllocateRoutine, PRTL_AVL_FREE_ROUTINE FreeRoutine, PVOID TableContext)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeGenericTableAvl(
    table: AvlPtr,
    compare: FnPtr<Compare<AvlTable<Ptr>>>,   // raw-address: this width's layout
    allocate: FnPtr<Allocate<AvlTable<Ptr>>>, // raw-address: this width's layout
    free: FnPtr<Free<AvlTable<Ptr>>>,         // raw-address: this width's layout
    context: GuestPtr<c_void>,
) {
    avl_table::init(&mut links(), table.addr(), compare.addr(), allocate.addr(), free.addr(), context.addr()); // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlInsertElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTableAvl(
    table: AvlPtr,
    buffer: Data,
    size: u32,
    new: GuestPtr<u8>,
) -> Data {
    inserted(avl_table::insert(&mut links(), &Avl(Some(bytes(buffer, size))), table.addr(), buffer.addr(), size), new) // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlInsertElementGenericTableFullAvl(PRTL_AVL_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement, PVOID NodeOrParent, TABLE_SEARCH_RESULT SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTableFullAvl(
    table: AvlPtr,
    buffer: Data,
    size: u32,
    new: GuestPtr<u8>,
    node: Node,
    result: u32,
) -> Data {
    let place = Search::from_parts(result, node.addr()); // raw-address: `rtl`'s tables have numbers
    inserted(
        avl_table::insert_at(&mut links(), &Avl(Some(bytes(buffer, size))), table.addr(), buffer.addr(), size, place), // raw-address: `rtl`'s tables have numbers
        new,
    )
}

/// `BOOLEAN RtlDeleteElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteElementGenericTableAvl(table: AvlPtr, buffer: Data) -> u8 {
    avl_table::delete(&mut links(), &Avl::default(), table.addr(), buffer.addr()) as u8 // raw-address: `rtl`'s tables have numbers
}

/// `VOID RtlDeleteElementGenericTableAvlEx(PRTL_AVL_TABLE Table, PVOID
/// NodeOrParent)`: the node a lookup gave, which goes back to the free routine
/// (run r1, D1400: Windows faults on an element or a key).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteElementGenericTableAvlEx(table: AvlPtr, node: Node) {
    avl_table::delete_node(&mut links(), &Avl::default(), table.addr(), node.addr()); // raw-address: `rtl`'s tables have numbers
}

/// The data of a lookup's node, 0 unless it was found.
fn avl_data(found: Search) -> Data {
    match found {
        Search::Found(node) => Data::new(avl_table::data::<Guest>(node)),
        _ => Data::null(),
    }
}

/// `PVOID RtlLookupElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTableAvl(table: AvlPtr, buffer: Data) -> Data {
    avl_data(avl_table::search(&mut links(), &Avl::default(), table.addr(), buffer.addr())) // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlLookupElementGenericTableFullAvl(PRTL_AVL_TABLE Table, PVOID Buffer, PVOID *NodeOrParent, TABLE_SEARCH_RESULT *SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTableFullAvl(
    table: AvlPtr,
    buffer: Data,
    node: GuestPtr<Node>,
    result: GuestPtr<u32>,
) -> Data {
    let found = avl_table::search(&mut links(), &Avl::default(), table.addr(), buffer.addr()); // raw-address: `rtl`'s tables have numbers
    searched(found, node, result);
    avl_data(found)
}

/// `PVOID RtlLookupFirstMatchingElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer, PVOID *RestartKey)`:
/// the key is the node, NULL without a match (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupFirstMatchingElementGenericTableAvl(
    table: AvlPtr,
    buffer: Data,
    key: GuestPtr<Node>,
) -> Data {
    let node = avl_table::first_match(&mut links(), &Avl::default(), table.addr(), buffer.addr()); // raw-address: `rtl`'s tables have numbers
    key.write(Node::new(node));
    Data::new(avl_table::data::<Guest>(node))
}

/// `PVOID RtlEnumerateGenericTableAvl(PRTL_AVL_TABLE Table, BOOLEAN Restart)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableAvl(table: AvlPtr, restart: u8) -> Data {
    Data::new(avl_table::enumerate(&mut links(), table.addr(), restart != 0)) // raw-address: `rtl`'s tables have numbers
}

/// `PVOID RtlEnumerateGenericTableWithoutSplayingAvl(PRTL_AVL_TABLE Table, PVOID *RestartKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableWithoutSplayingAvl(table: AvlPtr, key: GuestPtr<Node>) -> Data {
    let node = avl_table::after(&links(), table.addr(), key.read_once().addr()); // raw-address: `rtl`'s tables have numbers
    if node != 0 {
        key.write(Node::new(node));
    }
    Data::new(avl_table::data::<Guest>(node))
}

/// `PVOID RtlEnumerateGenericTableLikeADirectory(PRTL_AVL_TABLE Table, PRTL_AVL_MATCH_FUNCTION MatchFunction, PVOID MatchData, ULONG NextFlag, PVOID *RestartKey, PULONG DeleteCount, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableLikeADirectory(
    table: AvlPtr,
    match_function: FnPtr<MatchFunction>,
    match_data: GuestPtr<c_void>,
    next: u32,
    key: GuestPtr<Node>,
    delete_count: GuestPtr<u32>,
    buffer: Data,
) -> Data {
    let matches = |_: &mut Links, data| {
        let Some(function) = match_function.get() else { return Match::Yes };
        match function.call((table, Data::new(data), match_data)) {
            NO_MORE_MATCHES => Match::NoMore,
            NO_MATCH => Match::No,
            status if status.is_success() => Match::Yes,
            _ => Match::No,
        }
    };
    let at = Cursor { node: key.read_once().addr(), deletes: delete_count.read_once() }; // raw-address: `rtl`'s tables have numbers
    let (data, now) =
        avl_table::like_a_directory(&mut links(), &Avl::default(), table.addr(), at, buffer.addr(), next != 0, matches); // raw-address: `rtl`'s tables have numbers
    key.write(Node::new(now.node));
    delete_count.write(now.deletes);
    Data::new(data)
}

/// `PVOID RtlGetElementGenericTableAvl(PRTL_AVL_TABLE Table, ULONG I)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetElementGenericTableAvl(table: AvlPtr, index: u32) -> Data {
    Data::new(avl_table::element(&mut links(), table.addr(), index)) // raw-address: `rtl`'s tables have numbers
}

/// `ULONG RtlNumberGenericTableElementsAvl(PRTL_AVL_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberGenericTableElementsAvl(table: AvlPtr) -> u32 {
    avl_table::count(&links(), table.addr()) // raw-address: `rtl`'s tables have numbers
}

/// `BOOLEAN RtlIsGenericTableEmptyAvl(PRTL_AVL_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsGenericTableEmptyAvl(table: AvlPtr) -> u8 {
    avl_table::is_empty(&links(), table.addr()) as u8 // raw-address: `rtl`'s tables have numbers
}
