//! ntdll's dynamic hash tables (D1275), over [`rtl::hash_table`]. The caller
//! serializes the calls.
//!
//! An entry whose neighbours do not know it, and a chain that goes in a circle, end the
//! process (native run A46, D1430).

use nt_types::Ptr;
use rtl::hash_table::{self as table, Context, Entry, Enumerator, HashTable};

use crate::mem::{CORRUPT_LIST, Guest, Links, check_entry, check_next, making};
use crate::ptr::GuestPtr;

/// `PRTL_DYNAMIC_HASH_TABLE`.
type TablePtr = GuestPtr<HashTable<Ptr>>; // raw-address: this width's layout
/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY`.
type EntryPtr = GuestPtr<Entry<Ptr>>; // raw-address: this width's layout
/// `PRTL_DYNAMIC_HASH_TABLE_CONTEXT`.
type ContextPtr = GuestPtr<Context<Ptr>>; // raw-address: this width's layout
/// `PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR`.
type EnumeratorPtr = GuestPtr<Enumerator<Ptr>>; // raw-address: this width's layout

/// Two reads for each entry of a chain: a circle takes some seconds.
fn links() -> Links {
    Links::new(CORRUPT_LIST, 1 << 31)
}

/// `BOOLEAN RtlCreateHashTable(PRTL_DYNAMIC_HASH_TABLE *HashTable, ULONG Shift, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateHashTable(table: GuestPtr<TablePtr>, shift: u32, flags: u32) -> u8 {
    RtlCreateHashTableEx(table, table::MIN_BUCKETS, shift, flags)
}

/// `BOOLEAN RtlCreateHashTableEx(PRTL_DYNAMIC_HASH_TABLE *HashTable, ULONG InitialSize, ULONG Shift, ULONG Flags)`:
/// in the caller's structure, or in a new one for NULL. The flags are
/// reserved.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateHashTableEx(table: GuestPtr<TablePtr>, size: u32, shift: u32, _flags: u32) -> u8 {
    let given = table.read_once().addr(); // raw-address: `rtl`'s hash tables have numbers
    let made = making(|m| match table::create(m, given, size, shift) {
        0 => Err(()),
        at => {
            table.write(TablePtr::new(at)); // raw-address: `rtl`'s hash tables have numbers
            Ok(())
        }
    });
    made.is_ok().into()
}

/// `LOGICAL RtlDeleteHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteHashTable(table: TablePtr) -> u32 {
    table::delete(&mut Guest, table.addr()); // raw-address: `rtl`'s hash tables have numbers
    1
}

/// `BOOLEAN RtlInsertEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENTRY Entry, ULONG_PTR Signature, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertEntryHashTable(
    table: TablePtr,
    entry: EntryPtr,
    signature: usize,
    context: ContextPtr,
) -> u8 {
    // With the check of `InsertHeadList`.
    table::insert_checked(&mut links(), table.addr(), entry.addr(), signature as u64, context.addr(), check_next); // raw-address: `rtl`'s hash tables have numbers
    1
}

/// `BOOLEAN RtlRemoveEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENTRY Entry, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveEntryHashTable(table: TablePtr, entry: EntryPtr, context: ContextPtr) -> u8 {
    let mut m = links();
    check_entry(&m, entry.addr()); // raw-address: `rtl`'s hash tables have numbers
    table::remove(&mut m, table.addr(), entry.addr(), context.addr()); // raw-address: `rtl`'s hash tables have numbers
    1
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlLookupEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, ULONG_PTR Signature, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupEntryHashTable(table: TablePtr, signature: usize, context: ContextPtr) -> EntryPtr {
    EntryPtr::new(table::lookup(&mut links(), table.addr(), signature as u64, context.addr())) // raw-address: `rtl`'s hash tables have numbers
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlGetNextEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNextEntryHashTable(_table: TablePtr, context: ContextPtr) -> EntryPtr {
    EntryPtr::new(table::next(&mut links(), context.addr())) // raw-address: `rtl`'s hash tables have numbers
}

/// `BOOLEAN RtlInitEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitEnumerationHashTable(table: TablePtr, enumerator: EnumeratorPtr) -> u8 {
    table::enumerate_begin(&mut links(), table.addr(), enumerator.addr()); // raw-address: `rtl`'s hash tables have numbers
    1
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlEnumerateEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateEntryHashTable(table: TablePtr, enumerator: EnumeratorPtr) -> EntryPtr {
    let mut m = links();
    check_entry(&m, enumerator.addr()); // raw-address: `rtl`'s hash tables have numbers
    EntryPtr::new(table::enumerate(&mut m, table.addr(), enumerator.addr())) // raw-address: `rtl`'s hash tables have numbers
}

/// `VOID RtlEndEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEndEnumerationHashTable(table: TablePtr, enumerator: EnumeratorPtr) {
    let mut m = links();
    check_entry(&m, enumerator.addr()); // raw-address: `rtl`'s hash tables have numbers
    table::enumerate_end(&mut m, table.addr(), enumerator.addr()); // raw-address: `rtl`'s hash tables have numbers
}

/// `BOOLEAN RtlInitWeakEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitWeakEnumerationHashTable(table: TablePtr, enumerator: EnumeratorPtr) -> u8 {
    RtlInitEnumerationHashTable(table, enumerator)
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlWeaklyEnumerateEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWeaklyEnumerateEntryHashTable(table: TablePtr, enumerator: EnumeratorPtr) -> EntryPtr {
    RtlEnumerateEntryHashTable(table, enumerator)
}

/// `VOID RtlEndWeakEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEndWeakEnumerationHashTable(table: TablePtr, enumerator: EnumeratorPtr) {
    RtlEndEnumerationHashTable(table, enumerator);
}

/// `BOOLEAN RtlInitStrongEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitStrongEnumerationHashTable(table: TablePtr, enumerator: EnumeratorPtr) -> u8 {
    table::strong_begin(&mut links(), table.addr(), enumerator.addr()); // raw-address: `rtl`'s hash tables have numbers
    1
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlStronglyEnumerateEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlStronglyEnumerateEntryHashTable(table: TablePtr, enumerator: EnumeratorPtr) -> EntryPtr {
    EntryPtr::new(table::strong_next(&mut links(), table.addr(), enumerator.addr())) // raw-address: `rtl`'s hash tables have numbers
}

/// `VOID RtlEndStrongEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`:
/// the table holds nothing of a strong enumeration.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEndStrongEnumerationHashTable(_table: TablePtr, _enumerator: EnumeratorPtr) {}

/// `BOOLEAN RtlExpandHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlExpandHashTable(table: TablePtr) -> u8 {
    table::expand(&mut links(), table.addr()).into() // raw-address: `rtl`'s hash tables have numbers
}

/// `BOOLEAN RtlContractHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlContractHashTable(table: TablePtr) -> u8 {
    table::contract(&mut links(), table.addr()).into() // raw-address: `rtl`'s hash tables have numbers
}
