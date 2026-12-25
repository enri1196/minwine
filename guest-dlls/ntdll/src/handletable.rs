//! ntdll's handle tables (D1275), over [`rtl::handle_table`]. The caller
//! serializes the calls.

use nt_types::status::NtStatus;
use nt_types::{Ptr, wide};
use rtl::handle_table as table;

use crate::mem::Guest;
use crate::ptr::{write_ptr, write_u32};

/// `VOID RtlInitializeHandleTable(ULONG MaximumNumberOfHandles, ULONG SizeOfHandleTableEntry, PRTL_HANDLE_TABLE HandleTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeHandleTable(most: u32, entry_size: u32, table: Ptr) {
    table::init(&mut Guest, wide(table), most, entry_size);
}

/// `NTSTATUS RtlDestroyHandleTable(PRTL_HANDLE_TABLE HandleTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyHandleTable(table: Ptr) -> u32 {
    table::destroy(&mut Guest, wide(table));
    NtStatus::SUCCESS.0
}

/// `PRTL_HANDLE_TABLE_ENTRY RtlAllocateHandle(PRTL_HANDLE_TABLE HandleTable, PULONG HandleIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHandle(table: Ptr, index: Ptr) -> u64 {
    let Some((entry, i)) = table::allocate(&mut Guest, wide(table)) else {
        return 0;
    };
    if index != 0 {
        write_u32(wide(index), i);
    }
    entry
}

/// `BOOLEAN RtlFreeHandle(PRTL_HANDLE_TABLE HandleTable, PRTL_HANDLE_TABLE_ENTRY Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeHandle(table: Ptr, entry: Ptr) -> u8 {
    table::free(&mut Guest, wide(table), wide(entry));
    1
}

/// `BOOLEAN RtlIsValidHandle(PRTL_HANDLE_TABLE HandleTable, PRTL_HANDLE_TABLE_ENTRY Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsValidHandle(table: Ptr, entry: Ptr) -> u8 {
    table::is_valid(&Guest, wide(table), wide(entry)).into()
}

/// `BOOLEAN RtlIsValidIndexHandle(PRTL_HANDLE_TABLE HandleTable, ULONG HandleIndex, PRTL_HANDLE_TABLE_ENTRY *Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsValidIndexHandle(table: Ptr, index: u32, handle: Ptr) -> u8 {
    let entry = table::by_index(&Guest, wide(table), index);
    if let Some(entry) = entry {
        write_ptr(wide(handle), entry);
    }
    entry.is_some().into()
}
