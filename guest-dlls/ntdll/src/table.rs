//! ntdll's generic tables (D1275): `RTL_GENERIC_TABLE` on a splay tree and
//! `RTL_AVL_TABLE`, over [`rtl::generic_table`] and [`rtl::avl_table`]. The
//! program's own compare, allocate and free routines are called here.

use nt_types::{Ptr, narrow, wide};
use rtl::avl_table::{self, AvlTable, Cursor, Match};
use rtl::field;
use rtl::generic_table::{self, GenericTable, Order, Routines, Search};
use rtl::mem::Memory;

use crate::mem::Guest;
use crate::ptr::{GuestFn, read_ptr, read_u32, write_ptr, write_u8, write_u32};

type Compare = extern "system" fn(Ptr, Ptr, Ptr) -> u32;
type Allocate = extern "system" fn(Ptr, u32) -> Ptr;
type Free = extern "system" fn(Ptr, Ptr);

fn compare(routine: u64, table: u64, first: u64, second: u64) -> Order {
    Order::of(GuestFn::<Compare>::new(routine).call((narrow(table), narrow(first), narrow(second))))
}

fn allocate(routine: u64, table: u64, bytes: u32) -> u64 {
    wide(GuestFn::<Allocate>::new(routine).call((narrow(table), bytes)))
}

fn free(routine: u64, table: u64, node: u64) {
    GuestFn::<Free>::new(routine).call((narrow(table), narrow(node)));
}

/// What a match function answers besides success (ntstatus.h).
const STATUS_NO_MATCH: u32 = 0xC000_0272;
const STATUS_NO_MORE_MATCHES: u32 = 0xC000_0273;

/// The routines in an `RTL_GENERIC_TABLE`.
struct Splayed;

impl Routines<Guest> for Splayed {
    fn compare(&self, m: &mut Guest, table: u64, first: u64, second: u64) -> Order {
        compare(m.ptr(field!(table, GenericTable<Ptr>, compare_routine)), table, first, second)
    }
    fn allocate(&self, m: &mut Guest, table: u64, bytes: u32) -> u64 {
        allocate(m.ptr(field!(table, GenericTable<Ptr>, allocate_routine)), table, bytes)
    }
    fn free(&self, m: &mut Guest, table: u64, node: u64) {
        free(m.ptr(field!(table, GenericTable<Ptr>, free_routine)), table, node);
    }
}

/// The routines in an `RTL_AVL_TABLE`.
struct Avl;

impl Routines<Guest> for Avl {
    fn compare(&self, m: &mut Guest, table: u64, first: u64, second: u64) -> Order {
        compare(m.ptr(field!(table, AvlTable<Ptr>, compare_routine)), table, first, second)
    }
    fn allocate(&self, m: &mut Guest, table: u64, bytes: u32) -> u64 {
        allocate(m.ptr(field!(table, AvlTable<Ptr>, allocate_routine)), table, bytes)
    }
    fn free(&self, m: &mut Guest, table: u64, node: u64) {
        free(m.ptr(field!(table, AvlTable<Ptr>, free_routine)), table, node);
    }
}

/// An insertion's answer, with the optional `*NewElement`.
fn inserted((data, new): (u64, bool), new_element: Ptr) -> u64 {
    if wide(new_element) != 0 {
        write_u8(wide(new_element), new as u8);
    }
    data
}

/// A full lookup's `*NodeOrParent` (not for an empty table) and
/// `*SearchResult`.
fn searched(found: Search, node_or_parent: Ptr, result: Ptr) {
    let (value, node) = found.parts();
    if let Some(node) = node {
        write_ptr(wide(node_or_parent), node);
    }
    write_u32(wide(result), value);
}

/// `VOID RtlInitializeGenericTable(PRTL_GENERIC_TABLE Table, PRTL_GENERIC_COMPARE_ROUTINE CompareRoutine, PRTL_GENERIC_ALLOCATE_ROUTINE AllocateRoutine, PRTL_GENERIC_FREE_ROUTINE FreeRoutine, PVOID TableContext)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeGenericTable(table: Ptr, compare: Ptr, allocate: Ptr, free: Ptr, context: Ptr) {
    generic_table::init(&mut Guest, wide(table), wide(compare), wide(allocate), wide(free), wide(context));
}

/// `PVOID RtlInsertElementGenericTable(PRTL_GENERIC_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTable(table: Ptr, buffer: Ptr, size: u32, new: Ptr) -> u64 {
    inserted(generic_table::insert(&mut Guest, &Splayed, wide(table), wide(buffer), size), new)
}

/// `PVOID RtlInsertElementGenericTableFull(PRTL_GENERIC_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement, PVOID NodeOrParent, TABLE_SEARCH_RESULT SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTableFull(
    table: Ptr,
    buffer: Ptr,
    size: u32,
    new: Ptr,
    node: Ptr,
    result: u32,
) -> u64 {
    let place = Search::from_parts(result, wide(node));
    inserted(generic_table::insert_at(&mut Guest, &Splayed, wide(table), wide(buffer), size, place), new)
}

/// `BOOLEAN RtlDeleteElementGenericTable(PRTL_GENERIC_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteElementGenericTable(table: Ptr, buffer: Ptr) -> u8 {
    generic_table::delete(&mut Guest, &Splayed, wide(table), wide(buffer)) as u8
}

/// `PVOID RtlLookupElementGenericTable(PRTL_GENERIC_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTable(table: Ptr, buffer: Ptr) -> u64 {
    generic_table::lookup(&mut Guest, &Splayed, wide(table), wide(buffer)).0
}

/// `PVOID RtlLookupElementGenericTableFull(PRTL_GENERIC_TABLE Table, PVOID Buffer, PVOID *NodeOrParent, TABLE_SEARCH_RESULT *SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTableFull(table: Ptr, buffer: Ptr, node: Ptr, result: Ptr) -> u64 {
    let (data, found) = generic_table::lookup(&mut Guest, &Splayed, wide(table), wide(buffer));
    searched(found, node, result);
    data
}

/// `PVOID RtlEnumerateGenericTable(PRTL_GENERIC_TABLE Table, BOOLEAN Restart)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTable(table: Ptr, restart: u8) -> u64 {
    generic_table::enumerate(&mut Guest, wide(table), restart != 0)
}

/// `PVOID RtlEnumerateGenericTableWithoutSplaying(PRTL_GENERIC_TABLE Table, PVOID *RestartKey)`:
/// the key is the node last returned.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableWithoutSplaying(table: Ptr, key: Ptr) -> u64 {
    let node = generic_table::after(&Guest, wide(table), read_ptr(wide(key)));
    if node != 0 {
        write_ptr(wide(key), node);
    }
    generic_table::data::<Guest>(node)
}

/// `PVOID RtlGetElementGenericTable(PRTL_GENERIC_TABLE Table, ULONG I)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetElementGenericTable(table: Ptr, index: u32) -> u64 {
    generic_table::element(&mut Guest, wide(table), index)
}

/// `ULONG RtlNumberGenericTableElements(PRTL_GENERIC_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberGenericTableElements(table: Ptr) -> u32 {
    generic_table::count(&Guest, wide(table))
}

/// `BOOLEAN RtlIsGenericTableEmpty(PRTL_GENERIC_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsGenericTableEmpty(table: Ptr) -> u8 {
    generic_table::is_empty(&Guest, wide(table)) as u8
}

/// `VOID RtlInitializeGenericTableAvl(PRTL_AVL_TABLE Table, PRTL_AVL_COMPARE_ROUTINE CompareRoutine, PRTL_AVL_ALLOCATE_ROUTINE AllocateRoutine, PRTL_AVL_FREE_ROUTINE FreeRoutine, PVOID TableContext)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeGenericTableAvl(table: Ptr, compare: Ptr, allocate: Ptr, free: Ptr, context: Ptr) {
    avl_table::init(&mut Guest, wide(table), wide(compare), wide(allocate), wide(free), wide(context));
}

/// `PVOID RtlInsertElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTableAvl(table: Ptr, buffer: Ptr, size: u32, new: Ptr) -> u64 {
    inserted(avl_table::insert(&mut Guest, &Avl, wide(table), wide(buffer), size), new)
}

/// `PVOID RtlInsertElementGenericTableFullAvl(PRTL_AVL_TABLE Table, PVOID Buffer, CLONG BufferSize, PBOOLEAN NewElement, PVOID NodeOrParent, TABLE_SEARCH_RESULT SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertElementGenericTableFullAvl(
    table: Ptr,
    buffer: Ptr,
    size: u32,
    new: Ptr,
    node: Ptr,
    result: u32,
) -> u64 {
    let place = Search::from_parts(result, wide(node));
    inserted(avl_table::insert_at(&mut Guest, &Avl, wide(table), wide(buffer), size, place), new)
}

/// `BOOLEAN RtlDeleteElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteElementGenericTableAvl(table: Ptr, buffer: Ptr) -> u8 {
    avl_table::delete(&mut Guest, &Avl, wide(table), wide(buffer)) as u8
}

/// `VOID RtlDeleteElementGenericTableAvlEx(PRTL_AVL_TABLE Table, PVOID
/// NodeOrParent)`: the node a lookup gave, which goes back to the free routine
/// (run r1, D1330: Windows faults on an element or a key).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteElementGenericTableAvlEx(table: Ptr, node: Ptr) {
    avl_table::delete_node(&mut Guest, &Avl, wide(table), wide(node));
}

/// The data of a lookup's node, 0 unless it was found.
fn avl_data(found: Search) -> u64 {
    match found {
        Search::Found(node) => avl_table::data::<Guest>(node),
        _ => 0,
    }
}

/// `PVOID RtlLookupElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTableAvl(table: Ptr, buffer: Ptr) -> u64 {
    avl_data(avl_table::search(&mut Guest, &Avl, wide(table), wide(buffer)))
}

/// `PVOID RtlLookupElementGenericTableFullAvl(PRTL_AVL_TABLE Table, PVOID Buffer, PVOID *NodeOrParent, TABLE_SEARCH_RESULT *SearchResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupElementGenericTableFullAvl(table: Ptr, buffer: Ptr, node: Ptr, result: Ptr) -> u64 {
    let found = avl_table::search(&mut Guest, &Avl, wide(table), wide(buffer));
    searched(found, node, result);
    avl_data(found)
}

/// `PVOID RtlLookupFirstMatchingElementGenericTableAvl(PRTL_AVL_TABLE Table, PVOID Buffer, PVOID *RestartKey)`:
/// the key is the node, NULL without a match (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupFirstMatchingElementGenericTableAvl(table: Ptr, buffer: Ptr, key: Ptr) -> u64 {
    let node = avl_table::first_match(&mut Guest, &Avl, wide(table), wide(buffer));
    write_ptr(wide(key), node);
    avl_table::data::<Guest>(node)
}

/// `PVOID RtlEnumerateGenericTableAvl(PRTL_AVL_TABLE Table, BOOLEAN Restart)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableAvl(table: Ptr, restart: u8) -> u64 {
    avl_table::enumerate(&mut Guest, wide(table), restart != 0)
}

/// `PVOID RtlEnumerateGenericTableWithoutSplayingAvl(PRTL_AVL_TABLE Table, PVOID *RestartKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableWithoutSplayingAvl(table: Ptr, key: Ptr) -> u64 {
    let node = avl_table::after(&Guest, wide(table), read_ptr(wide(key)));
    if node != 0 {
        write_ptr(wide(key), node);
    }
    avl_table::data::<Guest>(node)
}

/// `PVOID RtlEnumerateGenericTableLikeADirectory(PRTL_AVL_TABLE Table, PRTL_AVL_MATCH_FUNCTION MatchFunction, PVOID MatchData, ULONG NextFlag, PVOID *RestartKey, PULONG DeleteCount, PVOID Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateGenericTableLikeADirectory(
    table: Ptr,
    match_function: Ptr,
    match_data: Ptr,
    next: u32,
    key: Ptr,
    delete_count: Ptr,
    buffer: Ptr,
) -> u64 {
    type Matches = extern "system" fn(Ptr, Ptr, Ptr) -> u32;
    let matches = |_: &mut Guest, data| {
        if wide(match_function) == 0 {
            return Match::Yes;
        }
        match GuestFn::<Matches>::new(wide(match_function)).call((table, narrow(data), match_data)) {
            STATUS_NO_MORE_MATCHES => Match::NoMore,
            STATUS_NO_MATCH => Match::No,
            s if s as i32 >= 0 => Match::Yes,
            _ => Match::No,
        }
    };
    let at = Cursor { node: read_ptr(wide(key)), deletes: read_u32(wide(delete_count)) };
    let (data, now) = avl_table::like_a_directory(&mut Guest, &Avl, wide(table), at, wide(buffer), next != 0, matches);
    write_ptr(wide(key), now.node);
    write_u32(wide(delete_count), now.deletes);
    data
}

/// `PVOID RtlGetElementGenericTableAvl(PRTL_AVL_TABLE Table, ULONG I)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetElementGenericTableAvl(table: Ptr, index: u32) -> u64 {
    avl_table::element(&mut Guest, wide(table), index)
}

/// `ULONG RtlNumberGenericTableElementsAvl(PRTL_AVL_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberGenericTableElementsAvl(table: Ptr) -> u32 {
    avl_table::count(&Guest, wide(table))
}

/// `BOOLEAN RtlIsGenericTableEmptyAvl(PRTL_AVL_TABLE Table)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsGenericTableEmptyAvl(table: Ptr) -> u8 {
    avl_table::is_empty(&Guest, wide(table)) as u8
}
