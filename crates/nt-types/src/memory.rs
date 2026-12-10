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
pub const MEM_IMAGE: u32 = 0x100_0000;
pub const MEM_RESET_UNDO: u32 = 0x100_0000;
pub const MEM_LARGE_PAGES: u32 = 0x2000_0000;

/// `GetWriteWatch`'s and `NtGetWriteWatch`'s one flag: reset the pages
/// returned (D730).
pub const WRITE_WATCH_FLAG_RESET: u32 = 0x01;

/// `MEMORY_INFORMATION_CLASS`.
pub const MEMORY_BASIC_INFORMATION: u32 = 0;

/// `PROCESSINFOCLASS`.
pub const PROCESS_BASIC_INFORMATION: u32 = 0;
/// `ProcessTimes`: a `KERNEL_USER_TIMES` (D278).
pub const PROCESS_TIMES: u32 = 4;
pub const PROCESS_COOKIE: u32 = 36;
/// `ProcessImageFileNameWin32` (D543): the image path as a UNICODE_STRING.
pub const PROCESS_IMAGE_FILE_NAME_WIN32: u32 = 43;

/// `SYSTEM_INFORMATION_CLASS`.
pub const SYSTEM_BASIC_INFORMATION: u32 = 0;
pub const SYSTEM_PROCESSOR_INFORMATION: u32 = 1;
/// `SystemLogicalProcessorAndGroupInformation` (phnt's number, not
/// observed): `NtQuerySystemInformationEx`'s processor records, the input a
/// `LOGICAL_PROCESSOR_RELATIONSHIP` (D777).
pub const SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION: u32 = 107;
/// `SystemCpuSetInformation` (phnt's number, not observed): the CPU sets,
/// the input an optional process handle (D777).
pub const SYSTEM_CPU_SET_INFORMATION: u32 = 175;

/// `PROCESSOR_ARCHITECTURE_AMD64`.
pub const PROCESSOR_ARCHITECTURE_AMD64: u16 = 9;
