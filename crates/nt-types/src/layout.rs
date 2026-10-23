//! Guest memory layout: fixed addresses, structure sizes and field offsets
//! (x64). Offsets are taken from the `phnt` headers; re-verify before
//! relying on a new one (plan §7).

/// The guest address range, `[GUEST_START, GUEST_END)`. Every guest
/// mapping lies inside it and is made with `MAP_FIXED_NOREPLACE`; nothing
/// is reserved up front. The runtime checks at startup that no host
/// mapping intersects it (D26).
pub const GUEST_START: u64 = 0x1_0000;
/// 64 TiB. Linux places host mappings (the executable, shared libraries,
/// thread stacks) well above this on a 47-bit address space.
pub const GUEST_END: u64 = 0x4000_0000_0000;

/// Read-only `KUSER_SHARED_DATA` page.
pub const KUSER_SHARED_DATA: u64 = 0x7FFE_0000;

/// The gate page. Its first 8 bytes hold the address of the gate entry
/// (`sys::gate_entry`); ntdll stubs call through it (plan §4.2). Until the
/// gate exists (M3) the slot holds 0, so a call through it faults (D32).
/// 64 KiB aligned, just below `KUSER_SHARED_DATA`.
pub const GATE_PAGE: u64 = 0x7FFD_0000;

/// Windows allocation granularity, used by the VA manager.
pub const ALLOCATION_GRANULARITY: u64 = 0x1_0000;
pub const PAGE_SIZE: u64 = 0x1000;

/// Emulated Windows version (plan §4.4).
pub const OS_MAJOR: u32 = 10;
pub const OS_MINOR: u32 = 0;
pub const OS_BUILD: u32 = 19045;

// The offsets below were checked against the phnt headers (commit 53fbbdc,
// 2026-03-25) by compiling their structure definitions with llvm-mingw and
// printing `offsetof` (D31).

/// `TEB` field offsets.
pub mod teb {
    /// Bytes reserved for a TEB: two pages (the 10.0.19045 TEB is 0x1838
    /// bytes).
    pub const ALLOC_SIZE: usize = 0x2000;
    pub const STACK_BASE: usize = 0x08;
    pub const STACK_LIMIT: usize = 0x10;
    pub const SELF: usize = 0x30;
    pub const CLIENT_ID_PROCESS: usize = 0x40;
    pub const CLIENT_ID_THREAD: usize = 0x48;
    pub const THREAD_LOCAL_STORAGE_POINTER: usize = 0x58;
    pub const PEB: usize = 0x60;
    pub const LAST_ERROR_VALUE: usize = 0x68;
    /// Checked under the oracle: `RtlSetLastWin32ErrorAndNtStatusFromNtStatus`
    /// stores here.
    pub const LAST_STATUS_VALUE: usize = 0x1250;
    pub const DEALLOCATION_STACK: usize = 0x1478;
    pub const TLS_SLOTS: usize = 0x1480;
    pub const TLS_EXPANSION_SLOTS: usize = 0x1780;
}

/// `PEB` field offsets.
pub mod peb {
    /// Bytes reserved for the PEB: one page (the 10.0.19045 PEB is 0x7C8
    /// bytes).
    pub const ALLOC_SIZE: usize = 0x1000;
    pub const BEING_DEBUGGED: usize = 0x02;
    pub const IMAGE_BASE_ADDRESS: usize = 0x10;
    pub const LDR: usize = 0x18;
    pub const PROCESS_PARAMETERS: usize = 0x20;
    pub const PROCESS_HEAP: usize = 0x30;
    pub const NUMBER_OF_PROCESSORS: usize = 0xB8;
    pub const OS_MAJOR_VERSION: usize = 0x118;
    pub const OS_MINOR_VERSION: usize = 0x11C;
    pub const OS_BUILD_NUMBER: usize = 0x120;
    pub const OS_CSD_VERSION: usize = 0x122;
    pub const OS_PLATFORM_ID: usize = 0x124;
    pub const IMAGE_SUBSYSTEM: usize = 0x128;
    pub const IMAGE_SUBSYSTEM_MAJOR_VERSION: usize = 0x12C;
    pub const IMAGE_SUBSYSTEM_MINOR_VERSION: usize = 0x130;
    /// `VER_PLATFORM_WIN32_NT`.
    pub const PLATFORM_WIN32_NT: u32 = 2;
}

/// `RTL_USER_PROCESS_PARAMETERS` field offsets.
pub mod process_parameters {
    /// The structure without the strings that follow it, as 10.0.19045
    /// lays it out (up to `DefaultThreadpoolThreadMaximum`).
    pub const SIZE: usize = 0x440;
    pub const MAXIMUM_LENGTH: usize = 0x00;
    pub const LENGTH: usize = 0x04;
    pub const FLAGS: usize = 0x08;
    pub const DEBUG_FLAGS: usize = 0x0C;
    pub const CONSOLE_HANDLE: usize = 0x10;
    pub const CONSOLE_FLAGS: usize = 0x18;
    pub const STANDARD_INPUT: usize = 0x20;
    pub const STANDARD_OUTPUT: usize = 0x28;
    pub const STANDARD_ERROR: usize = 0x30;
    /// `CURDIR { UNICODE_STRING DosPath; HANDLE Handle; }`.
    pub const CURRENT_DIRECTORY_DOS_PATH: usize = 0x38;
    pub const CURRENT_DIRECTORY_HANDLE: usize = 0x48;
    pub const DLL_PATH: usize = 0x50;
    pub const IMAGE_PATH_NAME: usize = 0x60;
    pub const COMMAND_LINE: usize = 0x70;
    pub const ENVIRONMENT: usize = 0x80;
    pub const WINDOW_TITLE: usize = 0xB0;
    pub const DESKTOP_INFO: usize = 0xC0;
    pub const SHELL_INFO: usize = 0xD0;
    pub const RUNTIME_DATA: usize = 0xE0;
    pub const CURRENT_DIRECTORIES: usize = 0xF0;
    pub const ENVIRONMENT_SIZE: usize = 0x3F0;
    pub const ENVIRONMENT_VERSION: usize = 0x3F8;
    /// `RTL_USER_PROC_PARAMS_NORMALIZED`: the string buffers hold absolute
    /// addresses, not offsets from the structure.
    pub const FLAG_NORMALIZED: u32 = 0x01;
    /// Characters in the current-directory buffer (`MAX_PATH`), so it can
    /// be changed in place.
    pub const CURRENT_DIRECTORY_CHARS: usize = 260;
}

/// `KUSER_SHARED_DATA` field offsets (the static fields we fill in).
pub mod kuser_shared_data {
    pub const IMAGE_NUMBER_LOW: usize = 0x02C;
    pub const IMAGE_NUMBER_HIGH: usize = 0x02E;
    /// `WCHAR NtSystemRoot[260]`.
    pub const NT_SYSTEM_ROOT: usize = 0x030;
    pub const NT_SYSTEM_ROOT_CHARS: usize = 260;
    pub const NT_BUILD_NUMBER: usize = 0x260;
    pub const NT_PRODUCT_TYPE: usize = 0x264;
    pub const PRODUCT_TYPE_IS_VALID: usize = 0x268;
    pub const NATIVE_PROCESSOR_ARCHITECTURE: usize = 0x26A;
    pub const NT_MAJOR_VERSION: usize = 0x26C;
    pub const NT_MINOR_VERSION: usize = 0x270;
    /// `IMAGE_FILE_MACHINE_AMD64`.
    pub const MACHINE_AMD64: u16 = 0x8664;
    /// `NtProductWinNt` (a workstation).
    pub const PRODUCT_WIN_NT: u32 = 1;
    /// `PROCESSOR_ARCHITECTURE_AMD64`.
    pub const PROCESSOR_ARCHITECTURE_AMD64: u16 = 9;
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

/// `ANSI_STRING`/`STRING`: the same layout as `UNICODE_STRING` with a
/// byte buffer.
pub mod ansi_string {
    pub use super::unicode_string::{BUFFER, LENGTH, MAXIMUM_LENGTH, SIZE};
}

/// `FILE_STANDARD_INFORMATION`.
pub mod file_standard_information {
    pub const SIZE: usize = 24;
    pub const ALLOCATION_SIZE: usize = 0;
    pub const END_OF_FILE: usize = 8;
    pub const NUMBER_OF_LINKS: usize = 16;
    pub const DELETE_PENDING: usize = 20;
    pub const DIRECTORY: usize = 21;
}

/// `FILE_POSITION_INFORMATION`: one `LARGE_INTEGER CurrentByteOffset`.
pub mod file_position_information {
    pub const SIZE: usize = 8;
}

/// `PROCESS_BASIC_INFORMATION`.
pub mod process_basic_information {
    pub const SIZE: usize = 48;
    pub const EXIT_STATUS: usize = 0;
    pub const PEB_BASE_ADDRESS: usize = 8;
    pub const AFFINITY_MASK: usize = 16;
    pub const BASE_PRIORITY: usize = 24;
    pub const UNIQUE_PROCESS_ID: usize = 32;
    pub const INHERITED_FROM_UNIQUE_PROCESS_ID: usize = 40;
}

/// `SYSTEM_BASIC_INFORMATION`.
pub mod system_basic_information {
    pub const SIZE: usize = 64;
    pub const TIMER_RESOLUTION: usize = 4;
    pub const PAGE_SIZE: usize = 8;
    pub const NUMBER_OF_PHYSICAL_PAGES: usize = 12;
    pub const LOWEST_PHYSICAL_PAGE_NUMBER: usize = 16;
    pub const HIGHEST_PHYSICAL_PAGE_NUMBER: usize = 20;
    pub const ALLOCATION_GRANULARITY: usize = 24;
    pub const MINIMUM_USER_MODE_ADDRESS: usize = 32;
    pub const MAXIMUM_USER_MODE_ADDRESS: usize = 40;
    pub const ACTIVE_PROCESSORS_AFFINITY_MASK: usize = 48;
    pub const NUMBER_OF_PROCESSORS: usize = 56;
}

/// `MEMORY_BASIC_INFORMATION` (x64).
pub mod memory_basic_information {
    pub const SIZE: usize = 48;
    pub const BASE_ADDRESS: usize = 0;
    pub const ALLOCATION_BASE: usize = 8;
    pub const ALLOCATION_PROTECT: usize = 16;
    pub const REGION_SIZE: usize = 24;
    pub const STATE: usize = 32;
    pub const PROTECT: usize = 36;
    pub const TYPE: usize = 40;
}

/// `RTL_CRITICAL_SECTION` (x64).
pub mod critical_section {
    pub const SIZE: usize = 40;
    pub const DEBUG_INFO: usize = 0;
    pub const LOCK_COUNT: usize = 8;
    pub const RECURSION_COUNT: usize = 12;
    pub const OWNING_THREAD: usize = 16;
    pub const LOCK_SEMAPHORE: usize = 24;
    pub const SPIN_COUNT: usize = 32;
}
