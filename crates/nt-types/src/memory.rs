//! Virtual-memory constants (`winnt.h`): page protections, allocation
//! types and states.

pub const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READONLY: u32 = 0x02;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_WRITECOPY: u32 = 0x08;
pub const PAGE_EXECUTE: u32 = 0x10;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
pub const PAGE_GUARD: u32 = 0x100;
pub const PAGE_NOCACHE: u32 = 0x200;
pub const PAGE_WRITECOMBINE: u32 = 0x400;

pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_DECOMMIT: u32 = 0x4000;
pub const MEM_RELEASE: u32 = 0x8000;
pub const MEM_FREE: u32 = 0x1_0000;
pub const MEM_PRIVATE: u32 = 0x2_0000;
pub const MEM_MAPPED: u32 = 0x4_0000;
pub const MEM_RESET: u32 = 0x8_0000;
pub const MEM_TOP_DOWN: u32 = 0x10_0000;
pub const MEM_WRITE_WATCH: u32 = 0x20_0000;
pub const MEM_PHYSICAL: u32 = 0x40_0000;
/// `NtMapViewOfSection`'s `MEM_DIFFERENT_IMAGE_BASE_OK` (`winnt.h`), which
/// minwine accepts and ignores (D974).
pub const MEM_DIFFERENT_IMAGE_BASE_OK: u32 = 0x80_0000;
pub const MEM_IMAGE: u32 = 0x100_0000;
pub const MEM_RESET_UNDO: u32 = 0x100_0000;
pub const MEM_LARGE_PAGES: u32 = 0x2000_0000;
/// The placeholder allocation types (`VirtualAlloc2`, D838).
pub const MEM_REPLACE_PLACEHOLDER: u32 = 0x4000;
pub const MEM_RESERVE_PLACEHOLDER: u32 = 0x4_0000;

/// `MEM_EXTENDED_PARAMETER_TYPE` (`winnt.h`): an extended parameter's
/// `Type`, its low 8 bits; the other 56 are reserved, 0 (D838).
pub const MEM_EXTENDED_PARAMETER_ADDRESS_REQUIREMENTS: u8 = 1;
pub const MEM_EXTENDED_PARAMETER_NUMA_NODE: u8 = 2;
pub const MEM_EXTENDED_PARAMETER_PARTITION_HANDLE: u8 = 3;
pub const MEM_EXTENDED_PARAMETER_USER_PHYSICAL_HANDLE: u8 = 4;
pub const MEM_EXTENDED_PARAMETER_ATTRIBUTE_FLAGS: u8 = 5;
pub const MEM_EXTENDED_PARAMETER_IMAGE_MACHINE: u8 = 6;
/// `MemExtendedParameterMax`: the first value that is not a type.
pub const MEM_EXTENDED_PARAMETER_MAX: u8 = 7;
/// `sizeof(MEM_EXTENDED_PARAMETER)`: the type word and a 64-bit value.
pub const MEM_EXTENDED_PARAMETER_SIZE: u64 = 16;
/// `sizeof(MEM_ADDRESS_REQUIREMENTS)`: LowestStartingAddress,
/// HighestEndingAddress, Alignment.
pub const MEM_ADDRESS_REQUIREMENTS_SIZE: u64 = 24;

/// `GetWriteWatch`'s and `NtGetWriteWatch`'s one flag: reset the pages
/// returned (D730).
pub const WRITE_WATCH_FLAG_RESET: u32 = 0x01;

/// `MEMORY_INFORMATION_CLASS`.
pub const MEMORY_BASIC_INFORMATION: u32 = 0;
/// `MemoryWorkingSetInformation` (phnt's number, not observed): what
/// `QueryWorkingSet` returns, a count and a `PSAPI_WORKING_SET_BLOCK` per
/// page (D1118).
pub const MEMORY_WORKING_SET_INFORMATION: u32 = 1;
/// `MemoryMappedFilenameInformation` (phnt's number, not observed): the
/// mapped file's NT path as a `UNICODE_STRING` (D1118).
pub const MEMORY_MAPPED_FILENAME_INFORMATION: u32 = 2;
/// `MemoryRegionInformation` (phnt's number, not observed): a
/// `MEMORY_REGION_INFORMATION` of the whole allocation (D997).
pub const MEMORY_REGION_INFORMATION: u32 = 3;
/// `MemoryWorkingSetExInformation` (phnt's number, not observed): an array
/// of `PSAPI_WORKING_SET_EX_INFORMATION`, the addresses in and the
/// attributes out (D1118).
pub const MEMORY_WORKING_SET_EX_INFORMATION: u32 = 4;
/// Set by the 32-bit thunks (minwine's own, no Windows class) in the two
/// working-set classes: the buffer holds 4-byte blocks and addresses, and
/// pages past 4 GiB are left out (D1154).
pub const MEMORY_WORKING_SET_X86: u32 = 0x8000_0000;
/// `MEMORY_REGION_INFORMATION`'s region type bits (Learn's
/// `WIN32_MEMORY_REGION_INFORMATION`, D997).
pub const REGION_PRIVATE: u32 = 0x1;
pub const REGION_MAPPED_DATA_FILE: u32 = 0x2;
pub const REGION_MAPPED_IMAGE: u32 = 0x4;
pub const REGION_MAPPED_PAGE_FILE: u32 = 0x8;

/// `PROCESSINFOCLASS`.
pub const PROCESS_BASIC_INFORMATION: u32 = 0;
/// `ProcessTimes`: a `KERNEL_USER_TIMES` (D278).
pub const PROCESS_TIMES: u32 = 4;
/// `ProcessHandleCount` (phnt's number, not observed): a `ULONG`, or a
/// `PROCESS_HANDLE_INFORMATION` (count and high watermark) (D832).
pub const PROCESS_HANDLE_COUNT: u32 = 20;
/// `ProcessImageFileName` (Learn's `NtQueryInformationProcess`): the image
/// path as a UNICODE_STRING, in device form (D1118).
pub const PROCESS_IMAGE_FILE_NAME: u32 = 27;
pub const PROCESS_COOKIE: u32 = 36;
/// `ProcessCycleTime` (phnt's number, not observed): a
/// `PROCESS_CYCLE_TIME_INFORMATION`, the accumulated cycles and the current
/// cycle count, 16 bytes (D1107).
pub const PROCESS_CYCLE_TIME: u32 = 38;
/// `ProcessInstrumentationCallback` (native run 50495258775, D990): set
/// only, with the callback's address (8 bytes) or a
/// `PROCESS_INSTRUMENTATION_CALLBACK_INFORMATION` (Version, Reserved,
/// Callback: 16 bytes); from 32-bit code 4 and 12 bytes (D1192).
pub const PROCESS_INSTRUMENTATION_CALLBACK: u32 = 40;
/// `ProcessImageFileNameWin32` (D543): the image path as a UNICODE_STRING.
pub const PROCESS_IMAGE_FILE_NAME_WIN32: u32 = 43;
/// `ProcessWow64Information`: a `ULONG_PTR`, the PEB32 of a 32-bit process
/// and 0 for a 64-bit one.
pub const PROCESS_WOW64_INFORMATION: u32 = 26;
/// `ProcessAffinityUpdateMode` (phnt's number, not observed): a `ULONG`
/// (D1107).
pub const PROCESS_AFFINITY_UPDATE_MODE: u32 = 45;
/// `ProcessGroupInformation` (phnt's number, not observed): a `USHORT` per
/// processor group the process runs in; query only (D1107).
pub const PROCESS_GROUP_INFORMATION: u32 = 47;
/// `ProcessDefaultCpuSetsInformation` (phnt's number, not observed): the
/// default CPU sets as a `KAFFINITY` per processor group (D1107).
pub const PROCESS_DEFAULT_CPU_SETS: u32 = 66;

/// `SYSTEM_INFORMATION_CLASS`.
pub const SYSTEM_BASIC_INFORMATION: u32 = 0;
pub const SYSTEM_PROCESSOR_INFORMATION: u32 = 1;
/// `SystemProcessInformation` (`winternl.h`, Learn): a
/// `SYSTEM_PROCESS_INFORMATION` per process, each followed by its threads'
/// `SYSTEM_THREAD_INFORMATION` and its image name (D832).
pub const SYSTEM_PROCESS_INFORMATION: u32 = 5;
/// `SystemFirmwareTableInformation` (phnt's number, not observed): a
/// `SYSTEM_FIRMWARE_TABLE_INFORMATION` in and out, the table after it
/// (D797).
pub const SYSTEM_FIRMWARE_TABLE_INFORMATION: u32 = 76;
/// `SYSTEM_FIRMWARE_TABLE_ACTION` (phnt, inferred): list the provider's
/// table ids, or get one table.
pub const FIRMWARE_TABLE_ENUMERATE: u32 = 0;
pub const FIRMWARE_TABLE_GET: u32 = 1;
/// The firmware table providers Learn names, as the C multi-character
/// constants `'ACPI'`, `'FIRM'` and `'RSMB'` (the first character in the
/// high byte).
pub const FIRMWARE_PROVIDER_ACPI: u32 = u32::from_be_bytes(*b"ACPI");
pub const FIRMWARE_PROVIDER_FIRM: u32 = u32::from_be_bytes(*b"FIRM");
pub const FIRMWARE_PROVIDER_RSMB: u32 = u32::from_be_bytes(*b"RSMB");
/// `SystemProcessorIdleCycleTimeInformation` and
/// `SystemProcessorCycleTimeInformation` (phnt's numbers, not observed): a
/// `ULONG64` per processor of the group in the input's `USHORT`, its idle
/// thread's cycles, or its DPCs' and interrupts' (D1107).
pub const SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION: u32 = 83;
pub const SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION: u32 = 108;
/// `SystemLogicalProcessorAndGroupInformation` (phnt's number, not
/// observed): `NtQuerySystemInformationEx`'s processor records, the input a
/// `LOGICAL_PROCESSOR_RELATIONSHIP` (D777).
pub const SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION: u32 = 107;
/// `SystemCpuSetInformation` (phnt's number, not observed): the CPU sets,
/// the input an optional process handle (D777).
pub const SYSTEM_CPU_SET_INFORMATION: u32 = 175;

/// `PROCESSOR_ARCHITECTURE_INTEL`, `PROCESSOR_ARCHITECTURE_AMD64`.
pub const PROCESSOR_ARCHITECTURE_INTEL: u16 = 0;
pub const PROCESSOR_ARCHITECTURE_AMD64: u16 = 9;
