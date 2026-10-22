//! Guest memory layout: fixed addresses, structure sizes and field offsets
//! (x64). Offsets are taken from the `phnt` headers; re-verify before
//! relying on a new one (plan §7).

/// Read-only `KUSER_SHARED_DATA` page.
pub const KUSER_SHARED_DATA: u64 = 0x7FFE_0000;

/// The gate page. Its first 8 bytes hold the address of the gate entry
/// (`sys::gate_entry`); ntdll stubs call through it (plan §4.2).
/// 64 KiB aligned, just below `KUSER_SHARED_DATA`.
pub const GATE_PAGE: u64 = 0x7FFD_0000;

/// Windows allocation granularity, used by the VA manager.
pub const ALLOCATION_GRANULARITY: u64 = 0x1_0000;
pub const PAGE_SIZE: u64 = 0x1000;

/// Emulated Windows version (plan §4.4).
pub const OS_MAJOR: u32 = 10;
pub const OS_MINOR: u32 = 0;
pub const OS_BUILD: u32 = 19045;

/// `TEB` field offsets.
pub mod teb {
    pub const STACK_BASE: usize = 0x08;
    pub const STACK_LIMIT: usize = 0x10;
    pub const SELF: usize = 0x30;
    pub const CLIENT_ID_PROCESS: usize = 0x40;
    pub const CLIENT_ID_THREAD: usize = 0x48;
    pub const THREAD_LOCAL_STORAGE_POINTER: usize = 0x58;
    pub const PEB: usize = 0x60;
    pub const LAST_ERROR_VALUE: usize = 0x68;
    pub const DEALLOCATION_STACK: usize = 0x1478;
    pub const TLS_SLOTS: usize = 0x1480;
    pub const TLS_EXPANSION_SLOTS: usize = 0x1780;
}

/// `PEB` field offsets.
pub mod peb {
    pub const IMAGE_BASE_ADDRESS: usize = 0x10;
    pub const LDR: usize = 0x18;
    pub const PROCESS_PARAMETERS: usize = 0x20;
    pub const PROCESS_HEAP: usize = 0x30;
    pub const NUMBER_OF_PROCESSORS: usize = 0xB8;
    pub const OS_MAJOR_VERSION: usize = 0x118;
    pub const OS_MINOR_VERSION: usize = 0x11C;
    pub const OS_BUILD_NUMBER: usize = 0x120;
}

/// `UNICODE_STRING`: `{ u16 Length; u16 MaximumLength; u32 pad; u64 Buffer }`.
pub mod unicode_string {
    pub const SIZE: usize = 16;
    pub const LENGTH: usize = 0;
    pub const MAXIMUM_LENGTH: usize = 2;
    pub const BUFFER: usize = 8;
}

/// `IO_STATUS_BLOCK`: `{ union { NTSTATUS Status; PVOID Pointer }; ULONG_PTR Information }`.
pub mod io_status_block {
    pub const SIZE: usize = 16;
    pub const STATUS: usize = 0;
    pub const INFORMATION: usize = 8;
}

/// `OBJECT_ATTRIBUTES` (x64).
pub mod object_attributes {
    pub const SIZE: usize = 48;
    pub const LENGTH: usize = 0;
    pub const ROOT_DIRECTORY: usize = 8;
    pub const OBJECT_NAME: usize = 16;
    pub const ATTRIBUTES: usize = 24;
    pub const SECURITY_DESCRIPTOR: usize = 32;
    pub const SECURITY_QUALITY_OF_SERVICE: usize = 40;
}
