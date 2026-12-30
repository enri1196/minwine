//! ntdll's handle tables (D1275), over [`rtl::handle_table`]. The caller
//! serializes the calls.

use nt_types::{NtStatus, Ptr};
use rtl::handle_table as table;

use crate::mem::Guest;
use crate::ptr::GuestPtr;

/// The program's `RTL_HANDLE_TABLE`.
type TablePtr = GuestPtr<table::HandleTable<Ptr>>; // raw-address: this width's layout

/// `RTL_HANDLE_TABLE_ENTRY`, the start of an entry: the link of a free one, or
/// a `ULONG` of flags; the rest is the program's.
#[repr(transparent)]
pub struct Entry(Ptr); // raw-address: this width's layout

type EntryPtr = GuestPtr<Entry>;

/// `VOID RtlInitializeHandleTable(ULONG MaximumNumberOfHandles, ULONG SizeOfHandleTableEntry, PRTL_HANDLE_TABLE HandleTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeHandleTable(most: u32, entry_size: u32, table: TablePtr) {
    table::init(&mut Guest, table.addr(), most, entry_size); // raw-address: `rtl`'s handle tables have numbers
}

/// `NTSTATUS RtlDestroyHandleTable(PRTL_HANDLE_TABLE HandleTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyHandleTable(table: TablePtr) -> NtStatus {
    table::destroy(&mut Guest, table.addr()); // raw-address: `rtl`'s handle tables have numbers
    NtStatus::SUCCESS
}

/// `PRTL_HANDLE_TABLE_ENTRY RtlAllocateHandle(PRTL_HANDLE_TABLE HandleTable, PULONG HandleIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHandle(table: TablePtr, index: GuestPtr<u32>) -> EntryPtr {
    if !index.is_null() {
        // A fault here takes no entry.
        index.write(index.read());
    }
    let Some((entry, i)) = table::allocate(&mut Guest, table.addr()) else { return EntryPtr::null() }; // raw-address: `rtl`'s handle tables have numbers
    if !index.is_null() {
        index.write(i);
    }
    EntryPtr::new(entry) // raw-address: `rtl`'s handle tables have numbers
}

/// `BOOLEAN RtlFreeHandle(PRTL_HANDLE_TABLE HandleTable, PRTL_HANDLE_TABLE_ENTRY Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeHandle(table: TablePtr, entry: EntryPtr) -> u8 {
    table::free(&mut Guest, table.addr(), entry.addr()); // raw-address: `rtl`'s handle tables have numbers
    1
}

/// `BOOLEAN RtlIsValidHandle(PRTL_HANDLE_TABLE HandleTable, PRTL_HANDLE_TABLE_ENTRY Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsValidHandle(table: TablePtr, entry: EntryPtr) -> u8 {
    table::is_valid(&Guest, table.addr(), entry.addr()).into() // raw-address: `rtl`'s handle tables have numbers
}

/// `BOOLEAN RtlIsValidIndexHandle(PRTL_HANDLE_TABLE HandleTable, ULONG HandleIndex, PRTL_HANDLE_TABLE_ENTRY *Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsValidIndexHandle(table: TablePtr, index: u32, handle: GuestPtr<EntryPtr>) -> u8 {
    let entry = table::by_index(&Guest, table.addr(), index); // raw-address: `rtl`'s handle tables have numbers
    if let Some(entry) = entry {
        handle.write(EntryPtr::new(entry)); // raw-address: `rtl`'s handle tables have numbers
    }
    entry.is_some().into()
}
