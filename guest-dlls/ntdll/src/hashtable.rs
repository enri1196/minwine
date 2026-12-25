//! ntdll's dynamic hash tables (D1275), over [`rtl::hash_table`]. The caller
//! serializes the calls.

use nt_types::{Ptr, wide};
use rtl::hash_table as table;

use crate::mem::Guest;
use crate::ptr::{read_ptr, write_ptr};

/// `BOOLEAN RtlCreateHashTable(PRTL_DYNAMIC_HASH_TABLE *HashTable, ULONG Shift, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateHashTable(table: Ptr, shift: u32, flags: u32) -> u8 {
    RtlCreateHashTableEx(table, table::MIN_BUCKETS, shift, flags)
}

/// `BOOLEAN RtlCreateHashTableEx(PRTL_DYNAMIC_HASH_TABLE *HashTable, ULONG InitialSize, ULONG Shift, ULONG Flags)`:
/// in the caller's structure, or in a new one for NULL. The flags are
/// reserved.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateHashTableEx(table: Ptr, size: u32, shift: u32, _flags: u32) -> u8 {
    let table = wide(table);
    let at = table::create(&mut Guest, read_ptr(table), size, shift);
    if at != 0 {
        write_ptr(table, at);
    }
    (at != 0).into()
}

/// `LOGICAL RtlDeleteHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteHashTable(table: Ptr) -> u32 {
    table::delete(&mut Guest, wide(table));
    1
}

/// `BOOLEAN RtlInsertEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENTRY Entry, ULONG_PTR Signature, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInsertEntryHashTable(table: Ptr, entry: Ptr, signature: Ptr, context: Ptr) -> u8 {
    table::insert(&mut Guest, wide(table), wide(entry), wide(signature), wide(context));
    1
}

/// `BOOLEAN RtlRemoveEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENTRY Entry, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveEntryHashTable(table: Ptr, entry: Ptr, context: Ptr) -> u8 {
    table::remove(&mut Guest, wide(table), wide(entry), wide(context));
    1
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlLookupEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, ULONG_PTR Signature, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupEntryHashTable(table: Ptr, signature: Ptr, context: Ptr) -> u64 {
    table::lookup(&mut Guest, wide(table), wide(signature), wide(context))
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlGetNextEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_CONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNextEntryHashTable(_table: Ptr, context: Ptr) -> u64 {
    table::next(&mut Guest, wide(context))
}

/// `BOOLEAN RtlInitEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitEnumerationHashTable(table: Ptr, enumerator: Ptr) -> u8 {
    table::enumerate_begin(&mut Guest, wide(table), wide(enumerator));
    1
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlEnumerateEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnumerateEntryHashTable(table: Ptr, enumerator: Ptr) -> u64 {
    table::enumerate(&mut Guest, wide(table), wide(enumerator))
}

/// `VOID RtlEndEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEndEnumerationHashTable(table: Ptr, enumerator: Ptr) {
    table::enumerate_end(&mut Guest, wide(table), wide(enumerator));
}

/// `BOOLEAN RtlInitWeakEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitWeakEnumerationHashTable(table: Ptr, enumerator: Ptr) -> u8 {
    RtlInitEnumerationHashTable(table, enumerator)
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlWeaklyEnumerateEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWeaklyEnumerateEntryHashTable(table: Ptr, enumerator: Ptr) -> u64 {
    RtlEnumerateEntryHashTable(table, enumerator)
}

/// `VOID RtlEndWeakEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEndWeakEnumerationHashTable(table: Ptr, enumerator: Ptr) {
    RtlEndEnumerationHashTable(table, enumerator);
}

/// `BOOLEAN RtlInitStrongEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitStrongEnumerationHashTable(table: Ptr, enumerator: Ptr) -> u8 {
    table::strong_begin(&mut Guest, wide(table), wide(enumerator));
    1
}

/// `PRTL_DYNAMIC_HASH_TABLE_ENTRY RtlStronglyEnumerateEntryHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlStronglyEnumerateEntryHashTable(table: Ptr, enumerator: Ptr) -> u64 {
    table::strong_next(&mut Guest, wide(table), wide(enumerator))
}

/// `VOID RtlEndStrongEnumerationHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable, PRTL_DYNAMIC_HASH_TABLE_ENUMERATOR Enumerator)`:
/// the table holds nothing of a strong enumeration.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEndStrongEnumerationHashTable(_table: Ptr, _enumerator: Ptr) {}

/// `BOOLEAN RtlExpandHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlExpandHashTable(table: Ptr) -> u8 {
    table::expand(&mut Guest, wide(table)).into()
}

/// `BOOLEAN RtlContractHashTable(PRTL_DYNAMIC_HASH_TABLE HashTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlContractHashTable(table: Ptr) -> u8 {
    table::contract(&mut Guest, wide(table)).into()
}
