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

/// Emulated Windows version (plan §4.4): Windows 11 24H2, 10.0.26100
/// (D587; native run r1 of `m9_version_probe`, `peb-version`,
/// `rtl-get-version-w`, `kusd-nt-build-number`, D595).
pub const OS_MAJOR: u32 = 10;
pub const OS_MINOR: u32 = 0;
pub const OS_BUILD: u32 = 26100;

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
    /// `ExceptionCode`: what `KiRaiseUserExceptionDispatcher` raises (M7).
    pub const EXCEPTION_CODE: usize = 0x2C0;
    /// Checked under the oracle: `RtlSetLastWin32ErrorAndNtStatusFromNtStatus`
    /// stores here.
    pub const LAST_STATUS_VALUE: usize = 0x1250;
    pub const DEALLOCATION_STACK: usize = 0x1478;
    /// `PACTIVATION_CONTEXT_STACK ActivationContextStackPointer` (D315).
    pub const ACTIVATION_CONTEXT_STACK_POINTER: usize = 0x2C8;
    pub const TLS_SLOTS: usize = 0x1480;
    /// `TLS_MINIMUM_AVAILABLE` slots in the TEB itself.
    pub const TLS_SLOT_COUNT: usize = 64;
    /// `ULONG HardErrorMode`: the thread's error mode, which
    /// `RtlGetThreadErrorMode` and `RtlSetThreadErrorMode` keep. phnt's
    /// `ntpebteb.h`: after `TlsSlots` (to 0x1680) come `TlsLinks` (16),
    /// `Vdm`, `ReservedForNtRpc` and `DbgSsReserved[2]` (D683).
    pub const HARD_ERROR_MODE: usize = 0x16B0;
    pub const TLS_EXPANSION_SLOTS: usize = 0x1780;
    /// `TLS_EXPANSION_SLOTS`: slots behind `TlsExpansionSlots`.
    pub const TLS_EXPANSION_SLOT_COUNT: usize = 1024;
    /// `ActiveFrame`: the `RtlPushFrame` list (M7).
    pub const ACTIVE_FRAME: usize = 0x17C0;
    /// `FlsData`: kernelbase's per-thread fiber-local storage (M4).
    pub const FLS_DATA: usize = 0x17C8;
    /// The thread's UI-language fields (M9 Task 41, D667 item 2; native run
    /// r1 of `m9_uilang_probe`, `teb`): `PreferredLanguages` (the thread
    /// preferred list, a block of the default process heap),
    /// `UserPrefLanguages` and `MergedPrefLanguages` (the user and merged
    /// lists, filled by the first merged query) and `MuiImpersonation` (a
    /// ULONG flag the merged query sets). Checked as D31 says: phnt's
    /// `ntpebteb.h` (master of 2026-12-02) compiled with llvm-mingw, with
    /// `static_assert`s on `offsetof` beside DeallocationStack, TlsSlots,
    /// ActiveFrame and FlsData above.
    pub const PREFERRED_LANGUAGES: usize = 0x17D0;
    pub const USER_PREF_LANGUAGES: usize = 0x17D8;
    pub const MERGED_PREF_LANGUAGES: usize = 0x17E0;
    pub const MUI_IMPERSONATION: usize = 0x17E8;
    /// minwine's own: the thread's process-heap cache (D393), past the end
    /// of Windows' TEB (0x1838), where no program looks.
    pub const HEAP_CACHE: usize = 0x1900;
}

/// `PEB` field offsets.
pub mod peb {
    /// Bytes reserved for the PEB: one page (the 10.0.19045 PEB is 0x7C8
    /// bytes; on 10.0.26100 the last nonzero byte of its page is at 0x7BD,
    /// run r1 of `m9_version_probe`, `peb-page-last-nonzero`).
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
    /// The process default and system default compiled contexts (D314).
    pub const ACTIVATION_CONTEXT_DATA: usize = 0x2F8;
    pub const SYSTEM_DEFAULT_ACTIVATION_CONTEXT_DATA: usize = 0x308;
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
    /// `ConsoleFlags`: bit 0 ([`CONSOLE_IGNORE_CTRL_C`]) is
    /// `SetConsoleCtrlHandler(NULL, TRUE)`'s (D654 item 2).
    pub const CONSOLE_FLAGS: usize = 0x18;
    pub const CONSOLE_IGNORE_CTRL_C: u32 = 0x1;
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
    /// The `STARTUPINFO` fields a creator passes on, as phnt's
    /// `RTL_USER_PROCESS_PARAMETERS` lays them out: ten ULONGs after
    /// `Environment`, then 4 bytes of padding before `WindowTitle` (D683).
    pub const STARTING_X: usize = 0x88;
    pub const STARTING_Y: usize = 0x8C;
    pub const COUNT_X: usize = 0x90;
    pub const COUNT_Y: usize = 0x94;
    pub const COUNT_CHARS_X: usize = 0x98;
    pub const COUNT_CHARS_Y: usize = 0x9C;
    pub const FILL_ATTRIBUTE: usize = 0xA0;
    /// `STARTUPINFO.dwFlags`.
    pub const WINDOW_FLAGS: usize = 0xA4;
    /// `STARTUPINFO.wShowWindow`, held in a ULONG.
    pub const SHOW_WINDOW_FLAGS: usize = 0xA8;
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
    /// `ULONG SuiteMask`: the client's 0x110, VER_SUITE_TERMINAL |
    /// VER_SUITE_SINGLEUSERTS (client run `kusd-suite-mask 0x110`, which
    /// `RtlGetSuiteMask` also answers; D604). `RtlGetVersion`'s `wSuiteMask`
    /// is 0x100 on the same machine (`rtl-get-version-exw ... suite=0x100`).
    pub const SUITE_MASK: usize = 0x2D0;
    pub const SUITE_MASK_VALUE: u32 = 0x110;
    pub const KD_DEBUGGER_ENABLED: usize = 0x2D4;
    /// `UCHAR MitigationPolicies`: `NXSupportPolicy:2`,
    /// `SEHValidationPolicy:2`, `CurDirDevicesSkippedForDlls:2`. The client's
    /// 0x0A, NX opt-in and SEH validation policy 2 (client run
    /// `kusd-mitigation-policies 0xa`; Server 2025's is 3, NX opt-out). Both
    /// policies govern 32-bit processes; a 64-bit process always has DEP
    /// (D604).
    pub const MITIGATION_POLICIES: usize = 0x2D5;
    pub const MITIGATION_POLICIES_VALUE: u8 = 0x0A;
    pub const NUMBER_OF_PHYSICAL_PAGES: usize = 0x2E8;
    /// `ULONG SharedDataFlags`: bit 8 `DbgMultiSessionSku`, the edition's
    /// (client run `kusd-shared-data-flags 0x10c`/`0x10d`). Bit 0
    /// `DbgErrorPortPresent` (the error port is up: the state of a service,
    /// which changed between the client's runs) and the UAC bits 1 to 3
    /// (elevation, file and registry virtualization, installer detection),
    /// which minwine does not implement, stay clear (D604).
    pub const SHARED_DATA_FLAGS: usize = 0x2F0;
    pub const SHARED_DATA_FLAGS_VALUE: u32 = 0x100;
    /// `ULONGLONG TestRetInstruction`: a `ret` (0xC3), r1
    /// `kusd-test-ret-instruction 0xc3` (D595).
    pub const TEST_RET_INSTRUCTION: usize = 0x2F8;
    pub const TEST_RET_INSTRUCTION_VALUE: u64 = 0xC3;
    pub const QPC_FREQUENCY: usize = 0x300;
    /// `KSYSTEM_TIME TickCount` / `ULONG64 TickCountQuad`.
    pub const TICK_COUNT: usize = 0x320;
    pub const COOKIE: usize = 0x330;
    pub const ACTIVE_PROCESSOR_COUNT: usize = 0x3C0;
    /// `UCHAR ActiveGroupCount`: minwine has one processor group (r1
    /// `kusd-active-group-count 0x1`, D595).
    pub const ACTIVE_GROUP_COUNT: usize = 0x3C4;
    /// 15.625 ms in 2^-24 ms units: `GetTickCount` is
    /// `TickCountQuad * TickCountMultiplier >> 24`.
    pub const TICK_COUNT_MULTIPLIER_VALUE: u32 = 0x0FA0_0000;
    /// The clock tick, in 100 ns units (`KeQueryTimeIncrement`).
    pub const TIME_INCREMENT: u64 = 156_250;
    /// `QueryPerformanceFrequency`: 10 MHz, as Windows 10 reports and
    /// 10.0.26100 still does (r1 `kusd-qpc-frequency 0x989680`).
    pub const QPC_FREQUENCY_VALUE: u64 = 10_000_000;
    /// minwine's performance counter mapping (D109), past the end of
    /// Windows' structure (0x720 bytes in 10.0.19041; 10.0.26100 has a
    /// nonzero byte at 0x720, r1 `kusd-page-last-nonzero`): `ULONG Sequence;
    /// ULONG Reserved; ULONG64 Scale; LONG64 Offset;`, laid out and read
    /// like Hyper-V's reference TSC page. Sequence 0 means no mapping (use
    /// `NtQueryPerformanceCounter`); otherwise the counter is
    /// [`qpc_from_tsc`]`(rdtsc, Scale, Offset)`, read again if Sequence
    /// changed meanwhile.
    pub const MINWINE_QPC: usize = 0xF00;
    pub const MINWINE_QPC_SEQUENCE: usize = 0;
    pub const MINWINE_QPC_SCALE: usize = 8;
    pub const MINWINE_QPC_OFFSET: usize = 16;

    /// The performance counter at TSC value `tsc`: `(tsc * scale >> 64) +
    /// offset`, the one formula of the runtime and the guest (D109).
    pub const fn qpc_from_tsc(tsc: u64, scale: u64, offset: i64) -> u64 {
        (((tsc as u128 * scale as u128) >> 64) as u64).wrapping_add(offset as u64)
    }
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

/// `FILE_STREAM_INFORMATION`: one entry per stream, 8-byte aligned and
/// chained by `NextEntryOffset`.
pub mod file_stream_information {
    /// `sizeof(FILE_STREAM_INFORMATION)` (with `StreamName[1]` and padding):
    /// the smallest buffer the class takes.
    pub const SIZE: usize = 32;
    pub const NEXT_ENTRY_OFFSET: usize = 0;
    pub const STREAM_NAME_LENGTH: usize = 4;
    pub const STREAM_SIZE: usize = 8;
    pub const STREAM_ALLOCATION_SIZE: usize = 16;
    pub const STREAM_NAME: usize = 24;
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

/// `KERNEL_USER_TIMES` (`ProcessTimes`, D278): four `LARGE_INTEGER`s.
pub mod kernel_user_times {
    pub const SIZE: usize = 32;
    pub const CREATE_TIME: usize = 0;
    pub const EXIT_TIME: usize = 8;
    pub const KERNEL_TIME: usize = 16;
    pub const USER_TIME: usize = 24;
}

/// The request block of the private `MinwineCreateProcess(Request)` (D278,
/// `docs/abi.md` "M9 CreateProcess"). 8-byte aligned, little-endian; the
/// strings are counted UTF-16 units (no terminator needed; the environment
/// block's count includes its double NUL). The outputs are written back into
/// the block on success.
pub mod create_process {
    /// 144 since D674 item 7 (128 before: no runtime data).
    pub const SIZE: usize = 144;
    /// The resolved image: a full DOS path.
    pub const IMAGE: usize = 0;
    pub const IMAGE_LEN: usize = 8;
    pub const CREATION_FLAGS: usize = 12;
    pub const COMMAND_LINE: usize = 16;
    pub const COMMAND_LINE_LEN: usize = 24;
    /// `STARTUPINFO.dwFlags`.
    pub const STARTUP_FLAGS: usize = 28;
    pub const ENVIRONMENT: usize = 32;
    pub const ENVIRONMENT_LEN: usize = 40;
    /// `FLAG_*` below.
    pub const FLAGS: usize = 44;
    /// The child's current directory: a full DOS path.
    pub const CURRENT_DIRECTORY: usize = 48;
    pub const CURRENT_DIRECTORY_LEN: usize = 56;
    pub const HANDLE_COUNT: usize = 60;
    /// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`'s handles (`HANDLE_COUNT` of them).
    pub const HANDLE_LIST: usize = 64;
    /// `STARTUPINFO.hStdInput`, `hStdOutput`, `hStdError`.
    pub const STD_HANDLES: usize = 72;
    /// Outputs: the process and thread handles and ids.
    pub const PROCESS_HANDLE: usize = 96;
    pub const THREAD_HANDLE: usize = 104;
    pub const PROCESS_ID: usize = 112;
    pub const THREAD_ID: usize = 116;
    /// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`'s `HPCON` (with
    /// [`FLAG_PSEUDOCONSOLE`]; M9 Task 40 slice 6, D655 item 4).
    pub const PSEUDOCONSOLE: usize = 120;
    /// `STARTUPINFO.lpReserved2` and `cbReserved2`, the C runtime's data
    /// (with [`FLAG_RUNTIME_DATA`]; M9 Task 42, D674 item 7): its address,
    /// its length in bytes (at most [`MAX_RUNTIME_DATA`]) and a reserved
    /// `u32` that is always 0.
    pub const RUNTIME_DATA: usize = 128;
    pub const RUNTIME_DATA_LEN: usize = 136;
    pub const RESERVED: usize = 140;

    /// `bInheritHandles`.
    pub const FLAG_INHERIT_HANDLES: u32 = 1;
    /// `lpProcessAttributes->bInheritHandle`.
    pub const FLAG_INHERIT_PROCESS_HANDLE: u32 = 2;
    /// `lpThreadAttributes->bInheritHandle`.
    pub const FLAG_INHERIT_THREAD_HANDLE: u32 = 4;
    /// A handle list attribute is present (it may be empty).
    pub const FLAG_HANDLE_LIST: u32 = 8;
    /// A pseudoconsole attribute is present: the child attaches to it
    /// (D655 item 4).
    pub const FLAG_PSEUDOCONSOLE: u32 = 16;
    /// Runtime data is present: [`RUNTIME_DATA`] and [`RUNTIME_DATA_LEN`]
    /// (D674 item 7).
    pub const FLAG_RUNTIME_DATA: u32 = 32;
    pub const FLAGS_VALID: u32 = 63;

    /// Bounds: a path or the command line (32,767 units, Windows' limit),
    /// the environment block, the handle list.
    pub const MAX_STRING: u32 = 32_767;
    pub const MAX_ENVIRONMENT: u32 = 4 << 20;
    pub const MAX_HANDLES: u32 = 4096;
    /// The runtime data's bound: `cbReserved2` is a WORD.
    pub const MAX_RUNTIME_DATA: u32 = 65_535;

    /// `STARTF_USESTDHANDLES`.
    pub const STARTF_USESTDHANDLES: u32 = 0x100;

    /// `dwCreationFlags` (D278's table).
    pub const DEBUG_PROCESS: u32 = 0x1;
    pub const DEBUG_ONLY_THIS_PROCESS: u32 = 0x2;
    pub const CREATE_SUSPENDED: u32 = 0x4;
    pub const DETACHED_PROCESS: u32 = 0x8;
    pub const CREATE_NEW_CONSOLE: u32 = 0x10;
    /// The child leads a new console process group and starts with
    /// `CTRL_C_EVENT` ignored (D654 item 2).
    pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    pub const CREATE_UNICODE_ENVIRONMENT: u32 = 0x400;
    pub const CREATE_PROTECTED_PROCESS: u32 = 0x4_0000;
    pub const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x8_0000;
    pub const CREATE_SECURE_PROCESS: u32 = 0x40_0000;
    pub const CREATE_NO_WINDOW: u32 = 0x800_0000;
    /// Refused with `STATUS_NOT_SUPPORTED`.
    pub const UNSUPPORTED: u32 =
        DEBUG_PROCESS | DEBUG_ONLY_THIS_PROCESS | CREATE_PROTECTED_PROCESS | CREATE_SECURE_PROCESS;
    /// Accepted: the supported flags and those with no effect here
    /// (`CREATE_SEPARATE_WOW_VDM` 0x800,
    /// `CREATE_SHARED_WOW_VDM` 0x1000, `INHERIT_PARENT_AFFINITY` 0x10000,
    /// `CREATE_BREAKAWAY_FROM_JOB` 0x100_0000,
    /// `CREATE_PRESERVE_CODE_AUTHZ_LEVEL` 0x200_0000,
    /// `CREATE_DEFAULT_ERROR_MODE` 0x400_0000, the priority classes 0x20,
    /// 0x40, 0x80, 0x100, 0x4000, 0x8000, and `PROFILE_USER`,
    /// `PROFILE_KERNEL`, `PROFILE_SERVER`, `CREATE_IGNORE_SYSTEM_DEFAULT`
    /// 0x1000_0000 to 0x8000_0000).
    pub const ACCEPTED: u32 = CREATE_SUSPENDED
        | DETACHED_PROCESS
        | CREATE_NEW_CONSOLE
        | 0x20
        | 0x40
        | 0x80
        | 0x100
        | CREATE_NEW_PROCESS_GROUP
        | CREATE_UNICODE_ENVIRONMENT
        | 0x800
        | 0x1000
        | 0x4000
        | 0x8000
        | 0x1_0000
        | EXTENDED_STARTUPINFO_PRESENT
        | 0x100_0000
        | 0x200_0000
        | 0x400_0000
        | CREATE_NO_WINDOW
        | 0xF000_0000;

    /// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` and `..._PARENT_PROCESS`.
    pub const ATTRIBUTE_HANDLE_LIST: u64 = 0x2_0002;
    pub const ATTRIBUTE_PARENT_PROCESS: u64 = 0x2_0000;
    /// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`: its value is the `HPCON`
    /// itself.
    pub const ATTRIBUTE_PSEUDOCONSOLE: u64 = 0x2_0016;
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

// ------------------------------------------------------------ M7: exceptions
//
// The x64 structures of structured exception handling, as `winnt.h` lays
// them out (checked against phnt and the SDK headers).

/// `CONTEXT` (x64): 16-byte aligned, `XMM_SAVE_AREA32` in `FltSave`.
pub mod context {
    pub const SIZE: usize = 0x4D0;
    pub const ALIGN: usize = 16;
    /// `P1Home` to `P6Home`: the home slots a callee may use.
    pub const P1_HOME: usize = 0x00;
    pub const CONTEXT_FLAGS: usize = 0x30;
    pub const MX_CSR: usize = 0x34;
    pub const SEG_CS: usize = 0x38;
    pub const SEG_DS: usize = 0x3A;
    pub const SEG_ES: usize = 0x3C;
    pub const SEG_FS: usize = 0x3E;
    pub const SEG_GS: usize = 0x40;
    pub const SEG_SS: usize = 0x42;
    pub const EFLAGS: usize = 0x44;
    pub const DR0: usize = 0x48;
    pub const DR7: usize = 0x70;
    /// RAX; the general registers follow in the Win64 register number
    /// order the unwind codes use (RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI,
    /// R8 to R15): register `n` is at `RAX + 8 * n`.
    pub const RAX: usize = 0x78;
    pub const RCX: usize = 0x80;
    pub const RDX: usize = 0x88;
    pub const RBX: usize = 0x90;
    pub const RSP: usize = 0x98;
    pub const RBP: usize = 0xA0;
    pub const RSI: usize = 0xA8;
    pub const RDI: usize = 0xB0;
    pub const R8: usize = 0xB8;
    pub const R12: usize = 0xD8;
    pub const R15: usize = 0xF0;
    pub const RIP: usize = 0xF8;
    /// `XMM_SAVE_AREA32` (the `FXSAVE` image).
    pub const FLT_SAVE: usize = 0x100;
    /// `Xmm0`; register `n` is at `XMM0 + 16 * n`.
    pub const XMM0: usize = 0x1A0;
    pub const VECTOR_REGISTER: usize = 0x300;
    pub const VECTOR_CONTROL: usize = 0x4A0;
    pub const DEBUG_CONTROL: usize = 0x4A8;
    pub const LAST_BRANCH_TO_RIP: usize = 0x4B0;
    pub const LAST_BRANCH_FROM_RIP: usize = 0x4B8;
    pub const LAST_EXCEPTION_TO_RIP: usize = 0x4C0;
    pub const LAST_EXCEPTION_FROM_RIP: usize = 0x4C8;

    /// `ContextFlags`.
    pub const AMD64: u32 = 0x0010_0000;
    pub const CONTROL: u32 = AMD64 | 0x01;
    pub const INTEGER: u32 = AMD64 | 0x02;
    pub const SEGMENTS: u32 = AMD64 | 0x04;
    pub const FLOATING_POINT: u32 = AMD64 | 0x08;
    pub const DEBUG_REGISTERS: u32 = AMD64 | 0x10;
    pub const FULL: u32 = CONTROL | INTEGER | FLOATING_POINT;
    pub const ALL: u32 = FULL | SEGMENTS | DEBUG_REGISTERS;
    pub const XSTATE: u32 = AMD64 | 0x40;
    /// `CONTEXT_UNWOUND_TO_CALL`: RIP is a return address.
    pub const UNWOUND_TO_CALL: u32 = 0x2000_0000;

    /// User-mode selectors: Linux's and Windows' are the same values.
    pub const USER_CS: u16 = 0x33;
    pub const USER_SS: u16 = 0x2B;
    /// `EFLAGS`: the trap flag, the direction flag, and bit 1 (always set).
    pub const EFLAGS_TF: u32 = 0x100;
    pub const EFLAGS_DF: u32 = 0x400;
    pub const EFLAGS_RESERVED: u32 = 0x2;
    /// The default `MXCSR` (every exception masked) and x87 control word.
    pub const DEFAULT_MXCSR: u32 = 0x1F80;
    pub const DEFAULT_FPU_CW: u16 = 0x27F;
}

/// `XMM_SAVE_AREA32`, the `FXSAVE` layout (512 bytes).
pub mod xmm_save_area {
    pub const SIZE: usize = 512;
    pub const CONTROL_WORD: usize = 0x00;
    pub const STATUS_WORD: usize = 0x02;
    pub const TAG_WORD: usize = 0x04;
    pub const MX_CSR: usize = 0x18;
    pub const MX_CSR_MASK: usize = 0x1C;
    pub const FLOAT_REGISTERS: usize = 0x20;
    pub const XMM_REGISTERS: usize = 0xA0;
}

/// `EXCEPTION_RECORD` (x64).
pub mod exception_record {
    pub const SIZE: usize = 0x98;
    pub const CODE: usize = 0x00;
    pub const FLAGS: usize = 0x04;
    pub const RECORD: usize = 0x08;
    pub const ADDRESS: usize = 0x10;
    pub const NUMBER_PARAMETERS: usize = 0x18;
    pub const INFORMATION: usize = 0x20;
    /// `EXCEPTION_MAXIMUM_PARAMETERS`.
    pub const MAXIMUM_PARAMETERS: usize = 15;

    /// `ExceptionFlags`.
    pub const NONCONTINUABLE: u32 = 0x01;
    pub const UNWINDING: u32 = 0x02;
    pub const EXIT_UNWIND: u32 = 0x04;
    pub const STACK_INVALID: u32 = 0x08;
    pub const NESTED_CALL: u32 = 0x10;
    pub const TARGET_UNWIND: u32 = 0x20;
    pub const COLLIDED_UNWIND: u32 = 0x40;
    pub const SOFTWARE: u32 = 0x80;
    /// Either unwinding flag.
    pub const UNWIND: u32 = UNWINDING | EXIT_UNWIND;
}

/// `DISPATCHER_CONTEXT` (x64).
pub mod dispatcher_context {
    pub const SIZE: usize = 0x50;
    pub const CONTROL_PC: usize = 0x00;
    pub const IMAGE_BASE: usize = 0x08;
    pub const FUNCTION_ENTRY: usize = 0x10;
    pub const ESTABLISHER_FRAME: usize = 0x18;
    pub const TARGET_IP: usize = 0x20;
    pub const CONTEXT_RECORD: usize = 0x28;
    pub const LANGUAGE_HANDLER: usize = 0x30;
    pub const HANDLER_DATA: usize = 0x38;
    pub const HISTORY_TABLE: usize = 0x40;
    pub const SCOPE_INDEX: usize = 0x48;
    pub const FILL0: usize = 0x4C;
}

/// `EXCEPTION_DISPOSITION`, and the filter results of `__except`.
pub mod disposition {
    pub const CONTINUE_EXECUTION: u32 = 0;
    pub const CONTINUE_SEARCH: u32 = 1;
    pub const NESTED_EXCEPTION: u32 = 2;
    pub const COLLIDED_UNWIND: u32 = 3;
    /// `EXCEPTION_EXECUTE_HANDLER`, `EXCEPTION_CONTINUE_SEARCH` and
    /// `EXCEPTION_CONTINUE_EXECUTION`, as a filter returns them (`LONG`).
    pub const FILTER_EXECUTE_HANDLER: i32 = 1;
    pub const FILTER_CONTINUE_SEARCH: i32 = 0;
    pub const FILTER_CONTINUE_EXECUTION: i32 = -1;
}

/// What the runtime writes on the guest stack for `KiUserExceptionDispatcher`
/// (D76, `docs/abi.md`): the `CONTEXT` at the new RSP, room for a
/// `CONTEXT_EX`, the `EXCEPTION_RECORD`, then the machine frame its unwind
/// information pushes (`UWOP_PUSH_MACHFRAME`).
pub mod exception_frame {
    pub const CONTEXT: usize = 0x000;
    pub const RECORD: usize = 0x4F0;
    pub const MACHINE_FRAME: usize = 0x590;
    /// The whole frame, a multiple of 16.
    pub const SIZE: usize = MACHINE_FRAME + super::machine_frame::SIZE + 8;
    const _: () = assert!(SIZE.is_multiple_of(16));
    const _: () = assert!(RECORD >= super::context::SIZE && MACHINE_FRAME >= RECORD + super::exception_record::SIZE);
}

/// `MACHINE_FRAME`: what an interrupt pushes, lowest address first.
pub mod machine_frame {
    pub const SIZE: usize = 0x28;
    pub const RIP: usize = 0x00;
    pub const SEG_CS: usize = 0x08;
    pub const EFLAGS: usize = 0x10;
    pub const RSP: usize = 0x18;
    pub const SEG_SS: usize = 0x20;
}

/// `_JUMP_BUFFER` (x64), what `_setjmp` fills (D80).
pub mod jump_buffer {
    pub const SIZE: usize = 0x100;
    pub const FRAME: usize = 0x00;
    pub const RBX: usize = 0x08;
    pub const RSP: usize = 0x10;
    pub const RBP: usize = 0x18;
    pub const RSI: usize = 0x20;
    pub const RDI: usize = 0x28;
    pub const R12: usize = 0x30;
    pub const R13: usize = 0x38;
    pub const R14: usize = 0x40;
    pub const R15: usize = 0x48;
    pub const RIP: usize = 0x50;
    pub const MX_CSR: usize = 0x58;
    pub const FP_CSR: usize = 0x5C;
    pub const XMM6: usize = 0x60;
}

/// `KiUserInvertedFunctionTable`, Windows 10's `INVERTED_FUNCTION_TABLE`
/// (D77): a header, then entries sorted by image base.
pub mod inverted_function_table {
    pub const CURRENT_SIZE: usize = 0x00;
    pub const MAXIMUM_SIZE: usize = 0x04;
    /// Odd while the runtime writes the table.
    pub const EPOCH: usize = 0x08;
    pub const OVERFLOW: usize = 0x0C;
    pub const ENTRIES: usize = 0x10;
    /// Entries (covers the 256-module limit, D46).
    pub const MAX_ENTRIES: usize = 512;
    pub const SIZE: usize = ENTRIES + MAX_ENTRIES * entry::SIZE;

    /// `INVERTED_FUNCTION_TABLE_ENTRY`.
    pub mod entry {
        pub const SIZE: usize = 0x18;
        pub const FUNCTION_TABLE: usize = 0x00;
        pub const IMAGE_BASE: usize = 0x08;
        pub const SIZE_OF_IMAGE: usize = 0x10;
        /// In bytes.
        pub const SIZE_OF_TABLE: usize = 0x14;
    }
}
