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
    /// `TLS_MINIMUM_AVAILABLE` slots in the TEB itself.
    pub const TLS_SLOT_COUNT: usize = 64;
    pub const TLS_EXPANSION_SLOTS: usize = 0x1780;
    /// `TLS_EXPANSION_SLOTS`: slots behind `TlsExpansionSlots`.
    pub const TLS_EXPANSION_SLOT_COUNT: usize = 1024;
    /// `FlsData`: kernelbase's per-thread fiber-local storage (M4).
    pub const FLS_DATA: usize = 0x17C8;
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
    /// `PRTL_CRITICAL_SECTION FastPebLock`.
    pub const FAST_PEB_LOCK: usize = 0x38;
    /// `PRTL_BITMAP TlsBitmap` and its `ULONG TlsBitmapBits[2]` (checked
    /// under the oracle, M4).
    pub const TLS_BITMAP: usize = 0x78;
    pub const TLS_BITMAP_BITS: usize = 0x80;
    pub const NUMBER_OF_PROCESSORS: usize = 0xB8;
    pub const NT_GLOBAL_FLAG: usize = 0xBC;
    pub const LOADER_LOCK: usize = 0x110;
    pub const OS_MAJOR_VERSION: usize = 0x118;
    pub const OS_MINOR_VERSION: usize = 0x11C;
    pub const OS_BUILD_NUMBER: usize = 0x120;
    pub const OS_CSD_VERSION: usize = 0x122;
    pub const OS_PLATFORM_ID: usize = 0x124;
    pub const IMAGE_SUBSYSTEM: usize = 0x128;
    pub const IMAGE_SUBSYSTEM_MAJOR_VERSION: usize = 0x12C;
    pub const IMAGE_SUBSYSTEM_MINOR_VERSION: usize = 0x130;
    /// `PRTL_BITMAP TlsExpansionBitmap` and `ULONG TlsExpansionBitmapBits[32]`.
    pub const TLS_EXPANSION_BITMAP: usize = 0x238;
    pub const TLS_EXPANSION_BITMAP_BITS: usize = 0x240;
    pub const SESSION_ID: usize = 0x2C0;
    /// `VER_PLATFORM_WIN32_NT`.
    pub const PLATFORM_WIN32_NT: u32 = 2;
}

/// `PEB_LDR_DATA` (checked under the oracle, M4).
pub mod peb_ldr_data {
    pub const SIZE: usize = 0x58;
    pub const LENGTH: usize = 0x00;
    pub const INITIALIZED: usize = 0x04;
    pub const IN_LOAD_ORDER_MODULE_LIST: usize = 0x10;
    pub const IN_MEMORY_ORDER_MODULE_LIST: usize = 0x20;
    pub const IN_INITIALIZATION_ORDER_MODULE_LIST: usize = 0x30;
    pub const ENTRY_IN_PROGRESS: usize = 0x40;
    pub const SHUTDOWN_IN_PROGRESS: usize = 0x48;
    pub const SHUTDOWN_THREAD_ID: usize = 0x50;
}

/// `LDR_DATA_TABLE_ENTRY` as 10.0.19045 lays it out (phnt; the fields
/// used were checked under the oracle, M4). Each `*_LINKS` is a
/// `LIST_ENTRY { Flink, Blink }` pointing at the same field of the
/// neighbours.
pub mod ldr_data_table_entry {
    pub const SIZE: usize = 0x120;
    pub const IN_LOAD_ORDER_LINKS: usize = 0x00;
    pub const IN_MEMORY_ORDER_LINKS: usize = 0x10;
    pub const IN_INITIALIZATION_ORDER_LINKS: usize = 0x20;
    pub const DLL_BASE: usize = 0x30;
    pub const ENTRY_POINT: usize = 0x38;
    pub const SIZE_OF_IMAGE: usize = 0x40;
    pub const FULL_DLL_NAME: usize = 0x48;
    pub const BASE_DLL_NAME: usize = 0x58;
    pub const FLAGS: usize = 0x68;
    pub const OBSOLETE_LOAD_COUNT: usize = 0x6C;
    pub const TLS_INDEX: usize = 0x6E;
    pub const HASH_LINKS: usize = 0x70;
    pub const TIME_DATE_STAMP: usize = 0x80;
    pub const ORIGINAL_BASE: usize = 0xF8;
    pub const BASE_NAME_HASH_VALUE: usize = 0x108;
    pub const LOAD_REASON: usize = 0x10C;
    pub const REFERENCE_COUNT: usize = 0x114;
    /// `Flags` bits.
    pub const IMAGE_DLL: u32 = 0x0000_0004;
    pub const LOAD_NOTIFICATIONS_SENT: u32 = 0x0000_0008;
    pub const PROCESS_STATIC_IMPORT: u32 = 0x0000_0020;
    pub const IN_LEGACY_LISTS: u32 = 0x0000_0040;
    pub const ENTRY_PROCESSED: u32 = 0x0000_4000;
    pub const DONT_CALL_FOR_THREADS: u32 = 0x0004_0000;
    pub const PROCESS_ATTACH_CALLED: u32 = 0x0008_0000;
    /// `ObsoleteLoadCount` of a module that is never unloaded.
    pub const PINNED_LOAD_COUNT: u16 = 0xFFFF;
    /// `LDR_DLL_LOAD_REASON` values.
    pub const LOAD_REASON_STATIC_DEPENDENCY: u32 = 0;
    pub const LOAD_REASON_DYNAMIC_LOAD: u32 = 4;
}

/// `RTL_BITMAP { ULONG SizeOfBitMap; PULONG Buffer; }`.
pub mod rtl_bitmap {
    pub const SIZE: usize = 16;
    pub const SIZE_OF_BITMAP: usize = 0;
    pub const BUFFER: usize = 8;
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

/// `KUSER_SHARED_DATA` field offsets (phnt's static asserts).
pub mod kuser_shared_data {
    pub const TICK_COUNT_LOW_DEPRECATED: usize = 0x000;
    pub const TICK_COUNT_MULTIPLIER: usize = 0x004;
    /// `KSYSTEM_TIME { ULONG LowPart; LONG High1Time; LONG High2Time; }`:
    /// the writer stores High2Time, LowPart, High1Time in that order; a
    /// reader retries until High1Time == High2Time.
    pub const INTERRUPT_TIME: usize = 0x008;
    pub const SYSTEM_TIME: usize = 0x014;
    pub const TIME_ZONE_BIAS: usize = 0x020;
    pub const KSYSTEM_TIME_LOW: usize = 0;
    pub const KSYSTEM_TIME_HIGH1: usize = 4;
    pub const KSYSTEM_TIME_HIGH2: usize = 8;
    pub const TIME_ZONE_ID: usize = 0x240;
    pub const LARGE_PAGE_MINIMUM: usize = 0x244;
    /// `BOOLEAN ProcessorFeatures[64]`, indexed by `PF_*`.
    pub const PROCESSOR_FEATURES: usize = 0x274;
    pub const PROCESSOR_FEATURES_COUNT: usize = 64;
    pub const SUITE_MASK: usize = 0x2D0;
    pub const KD_DEBUGGER_ENABLED: usize = 0x2D4;
    pub const NUMBER_OF_PHYSICAL_PAGES: usize = 0x2E8;
    pub const QPC_FREQUENCY: usize = 0x300;
    /// `KSYSTEM_TIME TickCount` / `ULONG64 TickCountQuad`.
    pub const TICK_COUNT: usize = 0x320;
    pub const COOKIE: usize = 0x330;
    pub const ACTIVE_PROCESSOR_COUNT: usize = 0x3C0;
    /// 15.625 ms in 2^-24 ms units: `GetTickCount` is
    /// `TickCountQuad * TickCountMultiplier >> 24`.
    pub const TICK_COUNT_MULTIPLIER_VALUE: u32 = 0x0FA0_0000;
    /// The clock tick, in 100 ns units (`KeQueryTimeIncrement`).
    pub const TIME_INCREMENT: u64 = 156_250;
    /// `QueryPerformanceFrequency`: 10 MHz, as Windows 10 reports.
    pub const QPC_FREQUENCY_VALUE: u64 = 10_000_000;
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

/// `FILE_BASIC_INFORMATION`.
pub mod file_basic_information {
    pub const SIZE: usize = 40;
    pub const CREATION_TIME: usize = 0;
    pub const LAST_ACCESS_TIME: usize = 8;
    pub const LAST_WRITE_TIME: usize = 16;
    pub const CHANGE_TIME: usize = 24;
    pub const FILE_ATTRIBUTES: usize = 32;
}

/// `FILE_NETWORK_OPEN_INFORMATION`.
pub mod file_network_open_information {
    pub const SIZE: usize = 56;
    pub const CREATION_TIME: usize = 0;
    pub const LAST_ACCESS_TIME: usize = 8;
    pub const LAST_WRITE_TIME: usize = 16;
    pub const CHANGE_TIME: usize = 24;
    pub const ALLOCATION_SIZE: usize = 32;
    pub const END_OF_FILE: usize = 40;
    pub const FILE_ATTRIBUTES: usize = 48;
}

/// `FILE_ALL_INFORMATION`: basic, standard, internal, EA, access,
/// position, mode, alignment and name, back to back.
pub mod file_all_information {
    /// Up to and including `NameInformation.FileNameLength`.
    pub const FIXED_SIZE: usize = 100;
    /// `sizeof(FILE_ALL_INFORMATION)` (with `FileName[1]` and padding).
    pub const SIZE: usize = 104;
    pub const BASIC: usize = 0;
    pub const STANDARD: usize = 40;
    pub const INTERNAL: usize = 64;
    pub const EA: usize = 72;
    pub const ACCESS: usize = 76;
    pub const POSITION: usize = 80;
    pub const MODE: usize = 88;
    pub const ALIGNMENT: usize = 92;
    pub const NAME: usize = 96;
}

/// `FILE_RENAME_INFORMATION` (x64): `{ union { BOOLEAN ReplaceIfExists;
/// ULONG Flags; }; HANDLE RootDirectory; ULONG FileNameLength; WCHAR
/// FileName[1]; }`.
pub mod file_rename_information {
    pub const FLAGS: usize = 0;
    pub const ROOT_DIRECTORY: usize = 8;
    pub const FILE_NAME_LENGTH: usize = 16;
    pub const FILE_NAME: usize = 20;
}

/// The directory information classes of `NtQueryDirectoryFile`. Entries
/// are 8-byte aligned and chained by `NextEntryOffset`.
pub mod file_directory_information {
    pub const NEXT_ENTRY_OFFSET: usize = 0;
    pub const FILE_INDEX: usize = 4;
    pub const CREATION_TIME: usize = 8;
    pub const LAST_ACCESS_TIME: usize = 16;
    pub const LAST_WRITE_TIME: usize = 24;
    pub const CHANGE_TIME: usize = 32;
    pub const END_OF_FILE: usize = 40;
    pub const ALLOCATION_SIZE: usize = 48;
    pub const FILE_ATTRIBUTES: usize = 56;
    pub const FILE_NAME_LENGTH: usize = 60;
    /// Where the name starts, per class.
    pub const NAME_DIRECTORY: usize = 64;
    pub const NAME_FULL: usize = 68;
    pub const NAME_ID_FULL: usize = 80;
    pub const NAME_BOTH: usize = 94;
    pub const NAME_ID_BOTH: usize = 104;
    /// `FILE_FULL_DIR_INFORMATION` and later: `ULONG EaSize`.
    pub const EA_SIZE: usize = 64;
    /// `FILE_BOTH_DIR_INFORMATION`: `CCHAR ShortNameLength; WCHAR ShortName[12]`.
    pub const SHORT_NAME_LENGTH: usize = 68;
    pub const SHORT_NAME: usize = 70;
    /// `LARGE_INTEGER FileId` of the `Id` classes.
    pub const FILE_ID_FULL: usize = 72;
    pub const FILE_ID_BOTH: usize = 96;
    /// `FILE_NAMES_INFORMATION`: `{ NextEntryOffset; FileIndex; ULONG
    /// FileNameLength; WCHAR FileName[1]; }`.
    pub const NAMES_FILE_NAME_LENGTH: usize = 8;
    pub const NAME_NAMES: usize = 12;
}

/// `FILE_FS_VOLUME_INFORMATION`.
pub mod file_fs_volume_information {
    pub const VOLUME_CREATION_TIME: usize = 0;
    pub const VOLUME_SERIAL_NUMBER: usize = 8;
    pub const VOLUME_LABEL_LENGTH: usize = 12;
    pub const SUPPORTS_OBJECTS: usize = 16;
    pub const VOLUME_LABEL: usize = 18;
    pub const SIZE: usize = 24;
}

/// `FILE_FS_SIZE_INFORMATION`.
pub mod file_fs_size_information {
    pub const SIZE: usize = 24;
    pub const TOTAL_ALLOCATION_UNITS: usize = 0;
    pub const AVAILABLE_ALLOCATION_UNITS: usize = 8;
    pub const SECTORS_PER_ALLOCATION_UNIT: usize = 16;
    pub const BYTES_PER_SECTOR: usize = 20;
}

/// `FILE_FS_FULL_SIZE_INFORMATION`.
pub mod file_fs_full_size_information {
    pub const SIZE: usize = 32;
    pub const TOTAL_ALLOCATION_UNITS: usize = 0;
    pub const CALLER_AVAILABLE_ALLOCATION_UNITS: usize = 8;
    pub const ACTUAL_AVAILABLE_ALLOCATION_UNITS: usize = 16;
    pub const SECTORS_PER_ALLOCATION_UNIT: usize = 24;
    pub const BYTES_PER_SECTOR: usize = 28;
}

/// `FILE_FS_DEVICE_INFORMATION`.
pub mod file_fs_device_information {
    pub const SIZE: usize = 8;
    pub const DEVICE_TYPE: usize = 0;
    pub const CHARACTERISTICS: usize = 4;
}

/// `FILE_FS_ATTRIBUTE_INFORMATION`.
pub mod file_fs_attribute_information {
    pub const FILE_SYSTEM_ATTRIBUTES: usize = 0;
    pub const MAXIMUM_COMPONENT_NAME_LENGTH: usize = 4;
    pub const FILE_SYSTEM_NAME_LENGTH: usize = 8;
    pub const FILE_SYSTEM_NAME: usize = 12;
    pub const SIZE: usize = 16;
}

/// `OBJECT_BASIC_INFORMATION`.
pub mod object_basic_information {
    pub const SIZE: usize = 56;
    pub const ATTRIBUTES: usize = 0;
    pub const GRANTED_ACCESS: usize = 4;
    pub const HANDLE_COUNT: usize = 8;
    pub const POINTER_COUNT: usize = 12;
}

/// `OBJECT_HANDLE_FLAG_INFORMATION { BOOLEAN Inherit; BOOLEAN ProtectFromClose; }`.
pub mod object_handle_flag_information {
    pub const SIZE: usize = 2;
    pub const INHERIT: usize = 0;
    pub const PROTECT_FROM_CLOSE: usize = 1;
}

/// `SYSTEM_PROCESSOR_INFORMATION`.
pub mod system_processor_information {
    pub const SIZE: usize = 12;
    pub const PROCESSOR_ARCHITECTURE: usize = 0;
    pub const PROCESSOR_LEVEL: usize = 2;
    pub const PROCESSOR_REVISION: usize = 4;
    pub const MAXIMUM_PROCESSORS: usize = 6;
    pub const PROCESSOR_FEATURE_BITS: usize = 8;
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
