//! The kernel32 and COM structures several guest DLL groups share (D688
//! rule 5, the audit's unit E0): `minwinbase.h`, `processthreadsapi.h`,
//! `fileapi.h`, `winnt.h` (`MEMORY_BASIC_INFORMATION`, `PROCESSOR_NUMBER`
//! and `OSVERSIONINFOEXA` too), `winbase.h` (`MEMORYSTATUS`),
//! `sysinfoapi.h`, `timezoneapi.h`, `winnls.h`, `guiddef.h` and phnt's
//! `THREAD_BASIC_INFORMATION` and `SYSTEM_PROCESSOR_INFORMATION`, on x64.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code reads and writes today (named at each
//! struct, and asserted against `nt_types` where it has them). Those users
//! (kernelbase, ucrtbase, msvcrt, msvcp140, shell32) still spell the
//! layouts by hand: each copy goes in the commit that types its user (rule
//! 5), not here.
//!
//! Padding (rule 10): an x64 hole is a named field (`_pad*`), always zero,
//! and each struct asserts that its fields add up to its size, so a
//! whole-struct write stores no unspecified bytes. Every hole here is zero
//! in what minwine writes today (its buffers start zeroed, or the writer
//! fills the struct with zeros first), so naming it changes no byte.

use super::TimeFields;

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `GUID` (`guiddef.h`). Today: combase `base.rs` `read_guid` and
    /// `write_guid` (16 bytes) and the `com` crate's byte form.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Guid {
        pub data1: u32 = 0,
        pub data2: u16 = 4,
        pub data3: u16 = 6,
        pub data4: [u8; 8] = 8,
    }
}

impl Guid {
    /// The 16 bytes of the GUID in memory: Data1, Data2 and Data3
    /// little-endian, then Data4 ([`Plain`](crate::abi::Plain)'s bytes, as
    /// a `const fn`). The one GUID byte codec (D688 rule 5, the step 7
    /// audit's §G unit 25): com, manifest, shell and platform use it.
    pub const fn to_bytes(self) -> [u8; 16] {
        let (a, b, c, d) = (self.data1.to_le_bytes(), self.data2.to_le_bytes(), self.data3.to_le_bytes(), self.data4);
        [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
    }

    /// The GUID whose 16 bytes in memory are `b` (the `com` crate's form):
    /// Data1, Data2 and Data3 little-endian, then Data4.
    pub const fn from_bytes(b: [u8; 16]) -> Guid {
        Guid {
            data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            data2: u16::from_le_bytes([b[4], b[5]]), // byte-offset: the GUID codec, a const fn
            data3: u16::from_le_bytes([b[6], b[7]]), // byte-offset: the GUID codec, a const fn
            data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `FILETIME` (`minwinbase.h`): two `DWORD`s, so 4-byte aligned inside
    /// the structures below (a `u64` would move them).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileTime {
        pub low_date_time: u32 = 0,
        pub high_date_time: u32 = 4,
    }
}

impl FileTime {
    /// The 100 ns count since 1601 the two halves hold.
    pub const fn ticks(self) -> u64 {
        (self.high_date_time as u64) << 32 | self.low_date_time as u64
    }

    pub const fn from_ticks(ticks: u64) -> FileTime {
        FileTime { low_date_time: ticks as u32, high_date_time: (ticks >> 32) as u32 }
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `CLIENT_ID` (`winternl.h`): the process and thread ids, as `HANDLE`s.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClientId {
        pub unique_process: u64 = 0,
        pub unique_thread: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `SECURITY_ATTRIBUTES` (`minwinbase.h`). Checked against kernelbase's
    /// `sa + 8`/`sa + 16` reads (now `base::inherit` and `registry.rs`
    /// through this struct) and ucrtbase `process.rs` `pipe` (`[24u64, 0,
    /// inherit]`, holes zero; this struct since step 7 unit E7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SecurityAttributes {
        pub length: u32 = 0,
        /// The hole before `lpSecurityDescriptor`; zero.
        pub _pad0: u32 = 4,
        pub security_descriptor: u64 = 8,
        pub inherit_handle: u32 = 16,
        /// The tail padding; zero.
        pub _pad1: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `OVERLAPPED` (`minwinbase.h`). Checked against kernelbase `file.rs`'s
    /// former `ovl` constants (`INTERNAL` 0, `INTERNAL_HIGH` 8, `OFFSET` 16,
    /// `EVENT` 24) and the literal 8/16/20/24 offsets in `file.rs`,
    /// `pipe.rs` and `volume.rs`, which use this struct now.
    ///
    /// The union at 16 is modelled by its `Offset`/`OffsetHigh` arm, as
    /// minwine reads it: two `DWORD`s that make the 64-bit position, whose
    /// address kernelbase passes to `NtReadFile`/`NtWriteFile` as the
    /// `LARGE_INTEGER` byte offset. The `PVOID Pointer` arm overlays both;
    /// nothing in minwine reads it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Overlapped {
        /// `ULONG_PTR Internal`: the status.
        pub internal: u64 = 0,
        /// `ULONG_PTR InternalHigh`: the bytes transferred.
        pub internal_high: u64 = 8,
        pub offset: u32 = 16,
        pub offset_high: u32 = 20,
        pub event: u64 = 24,
    }
}

impl Overlapped {
    /// The 64-bit file position `Offset` and `OffsetHigh` make.
    pub const fn position(&self) -> u64 {
        (self.offset_high as u64) << 32 | self.offset as u64
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `STARTUPINFOW` (`processthreadsapi.h`). Checked against kernelbase
    /// `process.rs` `GetStartupInfoW` (104, filled with zeros first; 16, 24,
    /// 60, 64, 66, 72, 80, 88, 96) and `create.rs` (60, 66, 72, 80), and
    /// ucrtbase `process.rs` `create` (60, 66, 72, 80) and `lowio.rs`
    /// `inherit` (`[u64; 13]`: `si[8] >> 16` is 66, `si[9]` is 72), which
    /// all use this struct now (ucrtbase since step 7 unit E7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StartupInfoW {
        pub cb: u32 = 0,
        /// The hole before `lpReserved`; zero.
        pub _pad0: u32 = 4,
        pub reserved: u64 = 8,
        pub desktop: u64 = 16,
        pub title: u64 = 24,
        pub x: u32 = 32,
        pub y: u32 = 36,
        pub x_size: u32 = 40,
        pub y_size: u32 = 44,
        pub x_count_chars: u32 = 48,
        pub y_count_chars: u32 = 52,
        pub fill_attribute: u32 = 56,
        pub flags: u32 = 60,
        pub show_window: u16 = 64,
        pub cb_reserved2: u16 = 66,
        /// The hole before `lpReserved2`; zero.
        pub _pad1: u32 = 68,
        pub reserved2: u64 = 72,
        pub std_input: u64 = 80,
        pub std_output: u64 = 88,
        pub std_error: u64 = 96,
    }
}

crate::abi_struct! {
    #[layout(size = 112, no_padding, plain)]
    /// `STARTUPINFOEXW` (`winbase.h`): `lpAttributeList` after the
    /// 104-byte `STARTUPINFOW`. Today: kernelbase `create.rs` (its former
    /// `STARTUPINFO_SIZE` 104 and `STARTUPINFOEX_SIZE` 112: the `cb` bound
    /// and the list read at 104).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StartupInfoExW {
        pub startup_info: StartupInfoW = 0,
        pub attribute_list: u64 = 104,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `PROCESS_INFORMATION` (`processthreadsapi.h`). Today: kernelbase
    /// `create.rs` `create` (0, 8, 16, 20, all four written).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessInformation {
        pub process: u64 = 0,
        pub thread: u64 = 8,
        pub process_id: u32 = 16,
        pub thread_id: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `EXCEPTION_POINTERS` (`winnt.h`). Checked against ucrtbase
    /// `primitive_exports.rs` `_fpieee_flt`'s former `info + 8`
    /// (`ContextRecord`), which reads it through this struct now (step 7
    /// unit E7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExceptionPointers {
        pub exception_record: u64 = 0,
        pub context_record: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 592, no_padding, plain)]
    /// `WIN32_FIND_DATAW` (`minwinbase.h`), without the Mac-only tail.
    /// Today: kernelbase `find.rs` `fill` (4, 12, 20, 28, 32, 36, 40, the
    /// name at 44, the 28 bytes from 564), ucrtbase `fsops.rs` (`FIND_LEN`
    /// 592, `FIND_NAME` 44) and `startup.rs` (`FIND_DATA_SIZE` 592,
    /// `FIND_NAME` 44).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Win32FindDataW {
        pub file_attributes: u32 = 0,
        pub creation_time: FileTime = 4,
        pub last_access_time: FileTime = 12,
        pub last_write_time: FileTime = 20,
        pub file_size_high: u32 = 28,
        pub file_size_low: u32 = 32,
        pub reserved0: u32 = 36,
        pub reserved1: u32 = 40,
        /// `MAX_PATH` units, NUL-terminated.
        pub file_name: [u16; 260] = 44,
        pub alternate_file_name: [u16; 14] = 564,
    }
}

impl Default for Win32FindDataW {
    /// All zero (`Default` is not derived for a 260-unit array): the local
    /// a caller passes to `FindFirstFileW` or `FindNextFileW`.
    fn default() -> Self {
        Win32FindDataW {
            file_attributes: 0,
            creation_time: FileTime::default(),
            last_access_time: FileTime::default(),
            last_write_time: FileTime::default(),
            file_size_high: 0,
            file_size_low: 0,
            reserved0: 0,
            reserved1: 0,
            file_name: [0; 260],
            alternate_file_name: [0; 14],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 600, no_padding, plain)]
    /// `WIN32_FIND_STREAM_DATA` (`fileapi.h`): `cStreamName` is
    /// `MAX_PATH + 36` units. Today: kernelbase `find.rs` `next_stream`
    /// (the size at 0, the name at 8, its former `STREAM_NAME_UNITS` 296),
    /// which writes it through this struct now.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Win32FindStreamData {
        /// `LARGE_INTEGER StreamSize`.
        pub stream_size: i64 = 0,
        /// NUL-terminated.
        pub stream_name: [u16; 296] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 52, no_padding, plain)]
    /// `BY_HANDLE_FILE_INFORMATION` (`fileapi.h`). Today: kernelbase
    /// `file.rs` `GetFileInformationByHandle` (4, 12, 20, 28, 32, 36, 40,
    /// 44, 48), ucrtbase `files.rs` and msvcrt `lowio.rs` (`BHFI_LEN` 52;
    /// 32/36 size, 40 links).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ByHandleFileInformation {
        pub file_attributes: u32 = 0,
        pub creation_time: FileTime = 4,
        pub last_access_time: FileTime = 12,
        pub last_write_time: FileTime = 20,
        pub volume_serial_number: u32 = 28,
        pub file_size_high: u32 = 32,
        pub file_size_low: u32 = 36,
        pub number_of_links: u32 = 40,
        pub file_index_high: u32 = 44,
        pub file_index_low: u32 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 36, no_padding, plain)]
    /// `WIN32_FILE_ATTRIBUTE_DATA` (`fileapi.h`). Today: kernelbase
    /// `fileops.rs` `GetFileAttributesExW` (4, 12, 20, 28, 32), ucrtbase
    /// and msvcrt `files.rs` (`FAD_LEN` 36; 28/32 size).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Win32FileAttributeData {
        pub file_attributes: u32 = 0,
        pub creation_time: FileTime = 4,
        pub last_access_time: FileTime = 12,
        pub last_write_time: FileTime = 20,
        pub file_size_high: u32 = 28,
        pub file_size_low: u32 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 52, no_padding, plain)]
    /// `VS_FIXEDFILEINFO` (`verrsrc.h`): the root of a version resource,
    /// as `VerQueryValueW(block, "\\")` points at it. Today: msi `install.rs`
    /// `version_of` (the file version at 8 and 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VsFixedFileInfo {
        /// `dwSignature`: `0xFEEF04BD`.
        pub signature: u32 = 0,
        pub struc_version: u32 = 4,
        pub file_version_ms: u32 = 8,
        pub file_version_ls: u32 = 12,
        pub product_version_ms: u32 = 16,
        pub product_version_ls: u32 = 20,
        pub file_flags_mask: u32 = 24,
        pub file_flags: u32 = 28,
        pub file_os: u32 = 32,
        pub file_type: u32 = 36,
        pub file_subtype: u32 = 40,
        pub file_date_ms: u32 = 44,
        pub file_date_ls: u32 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `CREATEFILE2_EXTENDED_PARAMETERS` (`fileapi.h`). Today: kernelbase
    /// `file.rs` `CreateFile2` (4, 8, 16), which reads it through this
    /// struct now; `dwSize` is not checked.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Createfile2ExtendedParameters {
        pub size: u32 = 0,
        pub file_attributes: u32 = 4,
        pub file_flags: u32 = 8,
        pub security_qos_flags: u32 = 12,
        pub security_attributes: u64 = 16,
        pub template_file: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `COPYFILE2_EXTENDED_PARAMETERS` (`winbase.h`). Today: kernelbase
    /// `fileops.rs` `CopyFile2` (`dwSize` 32 checked first, then 4, 8, 16,
    /// 24), which reads it through this struct now.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2ExtendedParameters {
        pub size: u32 = 0,
        pub copy_flags: u32 = 4,
        /// `BOOL *pfCancel`.
        pub cancel: u64 = 8,
        /// `PCOPYFILE2_PROGRESS_ROUTINE pProgressRoutine`.
        pub progress_routine: u64 = 16,
        pub callback_context: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// `COPYFILE2_MESSAGE` (`winbase.h`): the type, `dwPadding`, then the
    /// `Info` union at 8, 72 bytes (its largest arm, `ChunkFinished`). The
    /// union is `info`'s bytes; an arm is one of the `Copyfile2*` structs
    /// below, written at `info`'s address. Today: kernelbase `copy.rs`
    /// (`C2_MESSAGE` 80, filled with zeros before each message; the type
    /// at 0, the arms' fields at 8 to 72), which writes it through these
    /// structs now; the program's progress routine reads it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2Message {
        /// `COPYFILE2_MESSAGE_TYPE Type`.
        pub message_type: u32 = 0,
        /// `DWORD dwPadding`; zero.
        pub padding: u32 = 4,
        /// The `Info` union.
        pub info: [u64; 9] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.ChunkStarted` (offsets in `Info`; add 8
    /// for the message's: 32 chunk number, 40 chunk size, 48 stream size,
    /// 56 total size in `copy.rs` today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2ChunkStarted {
        pub stream_number: u32 = 0,
        pub reserved: u32 = 4,
        pub source_file: u64 = 8,
        pub destination_file: u64 = 16,
        pub chunk_number: u64 = 24,
        pub chunk_size: u64 = 32,
        pub stream_size: u64 = 40,
        pub total_file_size: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 72, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.ChunkFinished` (offsets in `Info`; add 8
    /// for the message's: 32 to 72 in `copy.rs` today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2ChunkFinished {
        pub stream_number: u32 = 0,
        pub flags: u32 = 4,
        pub source_file: u64 = 8,
        pub destination_file: u64 = 16,
        pub chunk_number: u64 = 24,
        pub chunk_size: u64 = 32,
        pub stream_size: u64 = 40,
        pub stream_bytes_transferred: u64 = 48,
        pub total_file_size: u64 = 56,
        pub total_bytes_transferred: u64 = 64,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.StreamStarted` (offsets in `Info`; add 8
    /// for the message's: 32 stream size, 40 total size in `copy.rs`
    /// today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2StreamStarted {
        pub stream_number: u32 = 0,
        pub reserved: u32 = 4,
        pub source_file: u64 = 8,
        pub destination_file: u64 = 16,
        pub stream_size: u64 = 24,
        pub total_file_size: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.StreamFinished` (offsets in `Info`; add
    /// 8 for the message's: 32 to 56 in `copy.rs` today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2StreamFinished {
        pub stream_number: u32 = 0,
        pub reserved: u32 = 4,
        pub source_file: u64 = 8,
        pub destination_file: u64 = 16,
        pub stream_size: u64 = 24,
        pub stream_bytes_transferred: u64 = 32,
        pub total_file_size: u64 = 40,
        pub total_bytes_transferred: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `THREAD_BASIC_INFORMATION` (phnt `ntpsapi.h`). It replaced
    /// `sync::thread::basic_information` (`EXIT_STATUS` 0,
    /// `TEB_BASE_ADDRESS` 8, `CLIENT_ID` 16, `AFFINITY_MASK` 32, `PRIORITY`
    /// 40, `BASE_PRIORITY` 44, size 48), asserted against it until part 2's
    /// §H unit 8 moved its last users. Written whole by nt-layer
    /// `threads.rs` `query` and `process.rs` `query_thread`; read by
    /// kernelbase `thread.rs` `basic`, ntdll `except.rs` `is_current_thread`
    /// and msvcp140 `_Thrd_join`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ThreadBasicInformation {
        /// `NTSTATUS ExitStatus`.
        pub exit_status: u32 = 0,
        /// The hole before `TebBaseAddress`; zero.
        pub _pad0: u32 = 4,
        pub teb_base_address: u64 = 8,
        pub client_id: ClientId = 16,
        pub affinity_mask: u64 = 32,
        /// `KPRIORITY Priority`.
        pub priority: i32 = 40,
        /// `LONG BasePriority`.
        pub base_priority: i32 = 44,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `MEMORY_BASIC_INFORMATION` (`winnt.h`, x64). It replaces
    /// `layout::memory_basic_information` (`BASE_ADDRESS` 0,
    /// `ALLOCATION_BASE` 8, `ALLOCATION_PROTECT` 16, `REGION_SIZE` 24,
    /// `STATE` 32, `PROTECT` 36, `TYPE` 40, size 48); this struct was
    /// asserted against it before it went. Runtime `local.rs` writes it
    /// whole as the answer to `NtQueryVirtualMemory`; ntdll `delayload.rs`
    /// reads `Protect`, and kernelbase `memory.rs` (the `IsBad*Ptr` region
    /// walk) reads `BaseAddress`, `RegionSize`, `State` and `Protect`.
    /// `PartitionId` (20) is never written: minwine has one partition, 0.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryBasicInformation {
        pub base_address: u64 = 0,
        pub allocation_base: u64 = 8,
        pub allocation_protect: u32 = 16,
        /// `WORD PartitionId`.
        pub partition_id: u16 = 20,
        /// The hole before `RegionSize`; zero.
        pub _pad0: u16 = 22,
        pub region_size: u64 = 24,
        pub state: u32 = 32,
        pub protect: u32 = 36,
        /// `DWORD Type`.
        pub type_: u32 = 40,
        /// The hole at the end; zero.
        pub _pad1: u32 = 44,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `MEMORY_REGION_INFORMATION` (`NtQueryVirtualMemory` class 3, D997):
    /// the first 32 bytes are Learn's `WIN32_MEMORY_REGION_INFORMATION`;
    /// `PartitionId` and `NodePreference` follow (phnt, inferred). Runtime
    /// `local.rs` writes it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryRegionInformation {
        pub allocation_base: u64 = 0,
        pub allocation_protect: u32 = 8,
        /// The `REGION_*` bits (`nt_types::memory`).
        pub region_type: u32 = 12,
        pub region_size: u64 = 16,
        pub commit_size: u64 = 24,
        pub partition_id: u64 = 32,
        pub node_preference: u64 = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `MEMORYSTATUS` (`winbase.h`, x64: the `SIZE_T` fields are 8 bytes).
    /// Today: kernelbase `memory.rs` `GlobalMemoryStatus`, which wrote
    /// `dwLength` 56 itself, `dwMemoryLoad` at 4 and the six sizes at 8 to
    /// 48: every byte.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryStatus {
        pub length: u32 = 0,
        pub memory_load: u32 = 4,
        pub total_phys: u64 = 8,
        pub avail_phys: u64 = 16,
        pub total_page_file: u64 = 24,
        pub avail_page_file: u64 = 32,
        pub total_virtual: u64 = 40,
        pub avail_virtual: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `SYSTEM_POWER_STATUS` (`winbase.h`): four bytes, then the two
    /// times. Before: nt-layer `power.rs` `Status::bytes` (the bytes at 0
    /// to 3, the times at 4 and 8), which the runtime copies into
    /// kernelbase's buffer, and kernelbase `power.rs`
    /// `GetSystemPowerStatus`, which copied its 12 bytes to the program.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemPowerStatus {
        pub ac_line_status: u8 = 0,
        pub battery_flag: u8 = 1,
        pub battery_life_percent: u8 = 2,
        pub system_status_flag: u8 = 3,
        pub battery_life_time: u32 = 4,
        pub battery_full_life_time: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `MEMORYSTATUSEX` (`sysinfoapi.h`). Today: kernelbase `memory.rs`
    /// `GlobalMemoryStatusEx`, which checks the caller's `dwLength` (64)
    /// and writes `dwMemoryLoad` at 4 and the seven sizes at 8 to 56, never
    /// `dwLength`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryStatusEx {
        pub length: u32 = 0,
        pub memory_load: u32 = 4,
        pub total_phys: u64 = 8,
        pub avail_phys: u64 = 16,
        pub total_page_file: u64 = 24,
        pub avail_page_file: u64 = 32,
        pub total_virtual: u64 = 40,
        pub avail_virtual: u64 = 48,
        pub avail_extended_virtual: u64 = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `GROUP_AFFINITY` (`winnt.h`). Today: kernelbase `thread.rs`
    /// `SetThreadGroupAffinity` reads one and writes the previous one (D907).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GroupAffinity {
        pub mask: u64 = 0,
        pub group: u16 = 8,
        pub reserved0: u16 = 10,
        pub reserved1: u16 = 12,
        pub reserved2: u16 = 14,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `LUID` (`winnt.h`): two 32-bit halves, so 4-byte aligned inside the
    /// structures that hold one. Today: ntdll `NtAllocateLocallyUniqueId`
    /// writes it; gdi32's `D3DKMT_OPENADAPTERFROMLUID` and user32's
    /// `DISPLAYCONFIG_DEVICE_INFO_HEADER` read it (D764).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Luid {
        pub low_part: u32 = 0,
        pub high_part: i32 = 4,
    }
}

impl Luid {
    /// The LUID whose `LowPart` is `v`'s low half and `HighPart` its high
    /// half.
    pub const fn from_u64(v: u64) -> Luid {
        Luid { low_part: v as u32, high_part: (v >> 32) as i32 }
    }

    /// The two halves as one value, `HighPart` above.
    pub const fn to_u64(self) -> u64 {
        self.low_part as u64 | (self.high_part as u32 as u64) << 32
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `PROCESSOR_NUMBER` (`winnt.h`). Today: kernelbase `thread.rs`
    /// (`SetThreadIdealProcessorEx` reads `Group` at 0 and `Number` at 2;
    /// `processor_number` writes 0, 2 and 3).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessorNumber {
        pub group: u16 = 0,
        pub number: u8 = 2,
        pub reserved: u8 = 3,
    }
}

crate::abi_struct! {
    #[layout(size = 156, no_padding, plain)]
    /// `OSVERSIONINFOEXA` (`winnt.h`): [`OsVersionInfoExW`](crate::abi::OsVersionInfoExW)
    /// with a `CHAR` string, so everything after it moves 128 bytes down;
    /// `OSVERSIONINFOA` (148 bytes) is the same up to `szCSDVersion`, so its
    /// size is `offset_of!(OsVersionInfoExA, service_pack_major)`. Today:
    /// kernelbase `version.rs` (`GetVersionExA`, `VerifyVersionInfoA`: 4 to
    /// 16, the string at 20 for 128 bytes, 148 to 155).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct OsVersionInfoExA {
        /// `dwOSVersionInfoSize`: 148 or 156, the caller's.
        pub os_version_info_size: u32 = 0,
        pub major_version: u32 = 4,
        pub minor_version: u32 = 8,
        pub build_number: u32 = 12,
        pub platform_id: u32 = 16,
        /// `CHAR szCSDVersion[128]`.
        pub csd_version: [u8; 128] = 20,
        pub service_pack_major: u16 = 148,
        pub service_pack_minor: u16 = 150,
        pub suite_mask: u16 = 152,
        pub product_type: u8 = 154,
        pub reserved: u8 = 155,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `SYSTEM_INFO` (`sysinfoapi.h`, x64), with the
    /// `wProcessorArchitecture`/`wReserved` arm of its first union. Today:
    /// kernelbase `version.rs` `GetSystemInfo`, which zeroed the 48 bytes
    /// and wrote every field but `wReserved` at 0, 4, 8, 16, 24, 32, 36,
    /// 40, 44 and 46.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemInfo {
        pub processor_architecture: u16 = 0,
        /// `wReserved`; zero.
        pub reserved: u16 = 2,
        pub page_size: u32 = 4,
        pub minimum_application_address: u64 = 8,
        pub maximum_application_address: u64 = 16,
        /// `DWORD_PTR dwActiveProcessorMask`.
        pub active_processor_mask: u64 = 24,
        pub number_of_processors: u32 = 32,
        pub processor_type: u32 = 36,
        pub allocation_granularity: u32 = 40,
        pub processor_level: u16 = 44,
        pub processor_revision: u16 = 46,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `SYSTEM_PROCESSOR_INFORMATION` (phnt `ntexapi.h`), the answer to
    /// `NtQuerySystemInformation(SystemProcessorInformation)`. It replaces
    /// `layout::system_processor_information` (`PROCESSOR_ARCHITECTURE` 0,
    /// `PROCESSOR_LEVEL` 2, `PROCESSOR_REVISION` 4, `MAXIMUM_PROCESSORS` 6,
    /// `PROCESSOR_FEATURE_BITS` 8, size 12); this struct was asserted
    /// against it before it went. Written by nt-layer `info.rs`
    /// `query_system` (architecture, level and maximum processors, the
    /// rest zero); read by kernelbase `version.rs` `GetSystemInfo` (0, 2
    /// and 4 of a 12-byte local).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemProcessorInformation {
        pub processor_architecture: u16 = 0,
        pub processor_level: u16 = 2,
        pub processor_revision: u16 = 4,
        pub maximum_processors: u16 = 6,
        pub processor_feature_bits: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `SYSTEM_BASIC_INFORMATION` (phnt `ntexapi.h`), the answer to
    /// `NtQuerySystemInformation(SystemBasicInformation)`. It replaces
    /// `layout::system_basic_information` (`TIMER_RESOLUTION` 4,
    /// `PAGE_SIZE` 8, `NUMBER_OF_PHYSICAL_PAGES` 12,
    /// `LOWEST_PHYSICAL_PAGE_NUMBER` 16, `HIGHEST_PHYSICAL_PAGE_NUMBER` 20,
    /// `ALLOCATION_GRANULARITY` 24, `MINIMUM_USER_MODE_ADDRESS` 32,
    /// `MAXIMUM_USER_MODE_ADDRESS` 40, `ACTIVE_PROCESSORS_AFFINITY_MASK` 48,
    /// `NUMBER_OF_PROCESSORS` 56, size 64); this struct was asserted
    /// against it before it went. Written whole by nt-layer `info.rs`
    /// `query_system` (the holes zero); read by kernelbase `memory.rs`
    /// `memory` and `version.rs` `GetSystemInfo` and
    /// `GetActiveProcessorCount` (from a 64-byte local).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemBasicInformation {
        /// `ULONG Reserved`.
        pub reserved: u32 = 0,
        /// `ULONG TimerResolution`, in 100 ns units.
        pub timer_resolution: u32 = 4,
        pub page_size: u32 = 8,
        pub number_of_physical_pages: u32 = 12,
        pub lowest_physical_page_number: u32 = 16,
        pub highest_physical_page_number: u32 = 20,
        pub allocation_granularity: u32 = 24,
        /// The hole before `MinimumUserModeAddress`; zero.
        pub _pad0: u32 = 28,
        pub minimum_user_mode_address: u64 = 32,
        pub maximum_user_mode_address: u64 = 40,
        pub active_processors_affinity_mask: u64 = 48,
        /// `CCHAR NumberOfProcessors`.
        pub number_of_processors: u8 = 56,
        /// The tail padding; zero.
        pub _pad1: [u8; 7] = 57,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `SYSTEMTIME` (`minwinbase.h`): eight `WORD`s, the day of the week
    /// third. Today: kernelbase `time.rs` `read_systemtime` and
    /// `write_systemtime` (unit `i` at `st + 2 * i`, all eight) and
    /// `nls.rs` `system_time`. `TIME_FIELDS` has the same members in
    /// another order ([`TimeFields`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemTime {
        pub year: u16 = 0,
        pub month: u16 = 2,
        /// 0 is Sunday.
        pub day_of_week: u16 = 4,
        pub day: u16 = 6,
        pub hour: u16 = 8,
        pub minute: u16 = 10,
        pub second: u16 = 12,
        pub milliseconds: u16 = 14,
    }
}

impl SystemTime {
    /// The same members, from `TIME_FIELDS`' order.
    pub const fn from_fields(f: &TimeFields) -> SystemTime {
        SystemTime {
            year: f.year,
            month: f.month,
            day_of_week: f.weekday,
            day: f.day,
            hour: f.hour,
            minute: f.minute,
            second: f.second,
            milliseconds: f.milliseconds,
        }
    }

    /// The same members, in `TIME_FIELDS`' order.
    pub const fn fields(&self) -> TimeFields {
        TimeFields {
            year: self.year,
            month: self.month,
            day: self.day,
            hour: self.hour,
            minute: self.minute,
            second: self.second,
            milliseconds: self.milliseconds,
            weekday: self.day_of_week,
        }
    }
}

crate::abi_struct! {
    #[layout(size = 172, no_padding, plain)]
    /// `TIME_ZONE_INFORMATION` (`timezoneapi.h`). Today: kernelbase
    /// `time.rs` `fill_tz` (172 bytes zeroed, the names at 4 and 88) and
    /// `bias` (`Bias` at 0, `StandardBias` at 84); crt `calendar.rs`
    /// `zone_from_tzi`, for ucrtbase's and msvcrt's `_tzset` (before: from
    /// bytes, `TZI_LEN` 172, `TZI_NAMES` 4 and 88, the biases at 0, 84 and
    /// 168, `DaylightDate` at 152).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimeZoneInformation {
        pub bias: i32 = 0,
        /// `WCHAR StandardName[32]`.
        pub standard_name: [u16; 32] = 4,
        pub standard_date: SystemTime = 68,
        pub standard_bias: i32 = 84,
        /// `WCHAR DaylightName[32]`.
        pub daylight_name: [u16; 32] = 88,
        pub daylight_date: SystemTime = 152,
        pub daylight_bias: i32 = 168,
    }
}

crate::abi_struct! {
    #[layout(size = 432, no_padding, plain)]
    /// `DYNAMIC_TIME_ZONE_INFORMATION` (`timezoneapi.h`): the members of
    /// `TIME_ZONE_INFORMATION` (here as one, the same 172 bytes), then the
    /// key name and the flag. Today: kernelbase `time.rs`
    /// `GetDynamicTimeZoneInformation` (`fill_tz` over 0 to 172, then 260
    /// bytes zeroed from 172: the key name, the flag and the hole after
    /// it).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DynamicTimeZoneInformation {
        /// `Bias` to `DaylightBias`.
        pub time_zone: TimeZoneInformation = 0,
        /// `WCHAR TimeZoneKeyName[128]`.
        pub time_zone_key_name: [u16; 128] = 172,
        /// `BOOLEAN DynamicDaylightTimeDisabled`.
        pub dynamic_daylight_time_disabled: u8 = 428,
        /// The hole at the end; zero.
        pub _pad0: [u8; 3] = 429,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `CPINFO` (`winnls.h`). Today: kernelbase `string.rs` `fill_cpinfo`
    /// (20 bytes zeroed, `MaxCharSize` at 0, `DefaultChar[0]` at 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CpInfo {
        pub max_char_size: u32 = 0,
        /// `BYTE DefaultChar[MAX_DEFAULTCHAR]`.
        pub default_char: [u8; 2] = 4,
        /// `BYTE LeadByte[MAX_LEADBYTES]`.
        pub lead_byte: [u8; 12] = 6,
        /// The hole at the end (`UnicodeDefaultChar` in the EX forms);
        /// zero.
        pub _pad0: u16 = 18,
    }
}

crate::abi_struct! {
    #[layout(size = 544, no_padding, plain)]
    /// `CPINFOEXW` (`winnls.h`): `CPINFO`'s members, then
    /// `UnicodeDefaultChar` in its hole, the code page and its name.
    /// Today: kernelbase `string.rs` `GetCPInfoExW` (`fill_cpinfo` over 0
    /// to 20, 18, 20, then 520 bytes zeroed from 24 and the name there).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CpInfoExW {
        pub max_char_size: u32 = 0,
        pub default_char: [u8; 2] = 4,
        pub lead_byte: [u8; 12] = 6,
        pub unicode_default_char: u16 = 18,
        pub code_page: u32 = 20,
        /// `WCHAR CodePageName[MAX_PATH]`.
        pub code_page_name: [u16; 260] = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 284, no_padding, plain)]
    /// `CPINFOEXA` (`winnls.h`): [`CpInfoExW`] with a `CHAR` name. Today:
    /// kernelbase `string.rs` `GetCPInfoExA` (as the W form, 260 bytes
    /// zeroed from 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CpInfoExA {
        pub max_char_size: u32 = 0,
        pub default_char: [u8; 2] = 4,
        pub lead_byte: [u8; 12] = 6,
        pub unicode_default_char: u16 = 18,
        pub code_page: u32 = 20,
        /// `CHAR CodePageName[MAX_PATH]`.
        pub code_page_name: [u8; 260] = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `NUMBERFMTW` (`winnls.h`). Today: kernelbase `nls.rs`
    /// `caller_format` (D838) reads it whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NumberFmtW {
        pub num_digits: u32 = 0,
        pub leading_zero: u32 = 4,
        pub grouping: u32 = 8,
        /// The hole before `lpDecimalSep`.
        pub _pad0: u32 = 12,
        /// `LPWSTR lpDecimalSep`.
        pub decimal_sep: u64 = 16,
        /// `LPWSTR lpThousandSep`.
        pub thousand_sep: u64 = 24,
        pub negative_order: u32 = 32,
        /// The hole at the end.
        pub _pad1: u32 = 36,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `CURRENCYFMTW` (`winnls.h`): [`NumberFmtW`]'s members, then
    /// `PositiveOrder` in its end hole and `lpCurrencySymbol`. Today:
    /// kernelbase `nls.rs` `currency_format` (D838) reads it whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CurrencyFmtW {
        pub num_digits: u32 = 0,
        pub leading_zero: u32 = 4,
        pub grouping: u32 = 8,
        pub _pad0: u32 = 12,
        pub decimal_sep: u64 = 16,
        pub thousand_sep: u64 = 24,
        pub negative_order: u32 = 32,
        pub positive_order: u32 = 36,
        /// `LPWSTR lpCurrencySymbol`.
        pub currency_symbol: u64 = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `MEM_EXTENDED_PARAMETER` (`winnt.h`): `Type` in the low 8 bits of
    /// the first `DWORD64`, 56 reserved bits above it, then the value's
    /// union (a `DWORD64`, a pointer, a handle or a `ULONG`). Today: nt-abi
    /// `local.rs` `extended_allocation` (D838) reads the array.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemExtendedParameter {
        pub type_and_reserved: u64 = 0,
        pub value: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `MEM_ADDRESS_REQUIREMENTS` (`winnt.h`). Today: nt-abi `local.rs`
    /// `extended_allocation` (D838).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemAddressRequirements {
        pub lowest_starting_address: u64 = 0,
        pub highest_ending_address: u64 = 8,
        pub alignment: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding)]
    /// `FILEMUIINFO` (`winnls.h`): the fixed part, then `abBuffer`, where
    /// the variable data starts (the program's buffer goes on past 80).
    /// Today: rtl `mui.rs`'s former `INFO_SIZE` 80, `INFO_BUFFER` 72 and
    /// `info` offsets (`dwFileType` 8 to `dwTypeNameMUIOffset` 68).
    /// `GetFileMUIInfo` writes only the fields its flags ask for, each on
    /// its own (D688 rule 10's partial writes): never written whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileMuiInfo {
        pub size: u32 = 0,
        pub version: u32 = 4,
        pub file_type: u32 = 8,
        pub checksum: [u8; 16] = 12,
        pub service_checksum: [u8; 16] = 28,
        pub language_name_offset: u32 = 44,
        pub type_id_main_size: u32 = 48,
        pub type_id_main_offset: u32 = 52,
        pub type_name_main_offset: u32 = 56,
        pub type_id_mui_size: u32 = 60,
        pub type_id_mui_offset: u32 = 64,
        pub type_name_mui_offset: u32 = 68,
        /// `abBuffer[8]`.
        pub buffer: [u8; 8] = 72,
    }
}

const _: () = {
    use core::mem::size_of;

    // `COPYFILE2_MESSAGE.Info`: every arm fits, `ChunkFinished` exactly.
    assert!(size_of::<Copyfile2ChunkFinished>() == size_of::<[u64; 9]>());
    assert!(size_of::<Copyfile2ChunkStarted>() <= size_of::<[u64; 9]>());
    assert!(size_of::<Copyfile2StreamStarted>() <= size_of::<[u64; 9]>());
    assert!(size_of::<Copyfile2StreamFinished>() <= size_of::<[u64; 9]>());
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn a_guid_has_one_byte_form() {
        // Every field distinct, so a field out of place shows.
        let g = Guid { data1: 0x1122_3344, data2: 0x5566, data3: 0x7788, data4: [0x99, 0xAA, 0xBB, 0xCC, 1, 2, 3, 4] };
        let b = g.to_bytes();
        assert_eq!(b, [0x44, 0x33, 0x22, 0x11, 0x66, 0x55, 0x88, 0x77, 0x99, 0xAA, 0xBB, 0xCC, 1, 2, 3, 4]);
        let mut p = [0u8; 16];
        g.write_to(&mut p);
        assert_eq!(p, b, "the same bytes as Plain");
        assert_eq!(Guid::from_bytes(b), g);
        assert_eq!(Guid::read_from(&b), Some(g));
    }

    #[test]
    fn startup_info_puts_the_runtime_data_where_ucrtbase_reads_it() {
        // ucrtbase `lowio::inherit`'s former reading: cbReserved2 is
        // `si[8] >> 16`, lpReserved2 is `si[9]`.
        let si = StartupInfoW { cb: 104, flags: 0x100, cb_reserved2: 0x1234, reserved2: 0x5000, ..Default::default() };
        let mut b = [0xAAu8; 104];
        si.write_to(&mut b);
        let word = |i: usize| u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap());
        assert_eq!((word(8) >> 16) as u16, 0x1234);
        assert_eq!(word(9), 0x5000);
        assert_eq!(word(0), 104, "the hole after cb is zero");
        assert_eq!(StartupInfoW::read_from(&b), Some(si));
    }

    #[test]
    fn file_times_sit_unaligned_at_4() {
        let fad = Win32FileAttributeData {
            file_attributes: 0x20,
            creation_time: FileTime::from_ticks(0x0102_0304_0506_0708),
            file_size_low: 9,
            ..Default::default()
        };
        let mut b = [0u8; 36];
        fad.write_to(&mut b);
        assert_eq!(&b[4..12], &0x0102_0304_0506_0708u64.to_le_bytes());
        assert_eq!(&b[32..36], &[9, 0, 0, 0]);
        assert_eq!(fad.creation_time.ticks(), 0x0102_0304_0506_0708);
    }

    #[test]
    fn copyfile2_chunk_finished_lands_where_copy_rs_wrote_it() {
        // kernelbase `copy.rs`: the chunk number at 32, the total
        // transferred at 72, in the 80-byte message.
        let arm = Copyfile2ChunkFinished { chunk_number: 3, total_bytes_transferred: 9, ..Default::default() };
        let mut b = [0u8; 80];
        Copyfile2Message { message_type: 2, ..Default::default() }.write_to(&mut b);
        arm.write_to(&mut b[8..]);
        assert_eq!(&b[0..4], &[2, 0, 0, 0]);
        assert_eq!(&b[32..40], &3u64.to_le_bytes());
        assert_eq!(&b[72..80], &9u64.to_le_bytes());
    }

    #[test]
    fn system_time_puts_the_day_of_week_third() {
        // kernelbase `time.rs` wrote year, month, weekday, day, hour,
        // minute, second, milliseconds at 0 to 14.
        let f =
            TimeFields { year: 2024, month: 7, day: 14, hour: 10, minute: 30, second: 5, milliseconds: 9, weekday: 0 };
        let st = SystemTime::from_fields(&f);
        let mut b = [0xAAu8; 16];
        st.write_to(&mut b);
        let unit = |i: usize| u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
        assert_eq!(
            [unit(0), unit(1), unit(2), unit(3), unit(4), unit(5), unit(6), unit(7)],
            [2024, 7, 0, 14, 10, 30, 5, 9]
        );
        assert_eq!(st.fields(), f);
    }

    #[test]
    fn overlapped_position_is_offset_then_offset_high() {
        let ov = Overlapped { offset: 0x89AB_CDEF, offset_high: 0x0123_4567, ..Default::default() };
        assert_eq!(ov.position(), 0x0123_4567_89AB_CDEF);
        let mut b = [0u8; 32];
        ov.write_to(&mut b);
        assert_eq!(&b[16..24], &0x0123_4567_89AB_CDEFu64.to_le_bytes());
    }
}

crate::abi_struct! {
    #[layout(size = 1080, plain)]
    /// `MODULEENTRY32W` (`tlhelp32.h`): one module of a Toolhelp snapshot
    /// (M9 Task 46 step 2, D738 item 8). kernel32 `toolhelp.rs` writes
    /// each into the snapshot's section and copies it out whole to the
    /// caller's.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ModuleEntry32W {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `th32ModuleID`: always 1 (Learn).
        pub module_id: u32 = 4,
        /// `th32ProcessID`.
        pub process_id: u32 = 8,
        /// `GlblcntUsage`.
        pub glblcnt_usage: u32 = 12,
        /// `ProccntUsage`.
        pub proccnt_usage: u32 = 16,
        /// `modBaseAddr`.
        pub mod_base_addr: u64 = 24,
        /// `modBaseSize`.
        pub mod_base_size: u32 = 32,
        /// `hModule`.
        pub h_module: u64 = 40,
        /// `szModule`: `MAX_MODULE_NAME32 + 1` units, NUL-terminated.
        pub module: [u16; 256] = 48,
        /// `szExePath`: `MAX_PATH` units, NUL-terminated.
        pub exe_path: [u16; 260] = 560,
    }
}

crate::abi_struct! {
    #[layout(size = 24, plain)]
    /// `MODULEINFO` (`psapi.h`): `K32GetModuleInformation`'s answer (D771).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ModuleInfo {
        /// `lpBaseOfDll`.
        pub base_of_dll: u64 = 0,
        /// `SizeOfImage`.
        pub size_of_image: u32 = 8,
        /// The hole before `EntryPoint`.
        pub _pad0: u32 = 12,
        /// `EntryPoint`.
        pub entry_point: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 80, plain)]
    /// `PROCESS_MEMORY_COUNTERS_EX` (`psapi.h`): `K32GetProcessMemoryInfo`'s
    /// answer (D771); its first 72 bytes are `PROCESS_MEMORY_COUNTERS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessMemoryCountersEx {
        /// `cb`.
        pub cb: u32 = 0,
        /// `PageFaultCount`.
        pub page_fault_count: u32 = 4,
        /// `PeakWorkingSetSize`.
        pub peak_working_set_size: u64 = 8,
        /// `WorkingSetSize`.
        pub working_set_size: u64 = 16,
        /// `QuotaPeakPagedPoolUsage`.
        pub quota_peak_paged_pool_usage: u64 = 24,
        /// `QuotaPagedPoolUsage`.
        pub quota_paged_pool_usage: u64 = 32,
        /// `QuotaPeakNonPagedPoolUsage`.
        pub quota_peak_non_paged_pool_usage: u64 = 40,
        /// `QuotaNonPagedPoolUsage`.
        pub quota_non_paged_pool_usage: u64 = 48,
        /// `PagefileUsage`.
        pub pagefile_usage: u64 = 56,
        /// `PeakPagefileUsage`.
        pub peak_pagefile_usage: u64 = 64,
        /// `PrivateUsage` (the `_EX` field).
        pub private_usage: u64 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `PERFORMANCE_INFORMATION` (`psapi.h`): `K32GetPerformanceInfo`'s
    /// answer (D832). Sizes are in pages.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PerformanceInformation {
        /// `cb`.
        pub cb: u32 = 0,
        /// The hole before `CommitTotal`.
        pub _pad0: u32 = 4,
        pub commit_total: u64 = 8,
        pub commit_limit: u64 = 16,
        pub commit_peak: u64 = 24,
        pub physical_total: u64 = 32,
        pub physical_available: u64 = 40,
        pub system_cache: u64 = 48,
        pub kernel_total: u64 = 56,
        pub kernel_paged: u64 = 64,
        pub kernel_nonpaged: u64 = 72,
        /// `PageSize`, in bytes.
        pub page_size: u64 = 80,
        pub handle_count: u32 = 88,
        pub process_count: u32 = 92,
        pub thread_count: u32 = 96,
        /// The tail padding.
        pub _pad1: u32 = 100,
    }
}

crate::abi_struct! {
    #[layout(size = 256, no_padding, plain)]
    /// `SYSTEM_PROCESS_INFORMATION` (`winternl.h` names a few fields; the
    /// rest are phnt `ntexapi.h`'s, x64, inferred), the fixed part of one
    /// process's entry of `NtQuerySystemInformation(SystemProcessInformation)`
    /// (D832). Its `SYSTEM_THREAD_INFORMATION`s follow it, then the image
    /// name its `ImageName` points to. Written by nt-layer `info.rs`; read
    /// by kernel32 `toolhelp.rs` and kernelbase `psapi.rs`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemProcessInformation {
        /// Bytes to the next entry; 0 in the last.
        pub next_entry_offset: u32 = 0,
        pub number_of_threads: u32 = 4,
        pub working_set_private_size: u64 = 8,
        pub hard_fault_count: u32 = 16,
        pub number_of_threads_high_watermark: u32 = 20,
        pub cycle_time: u64 = 24,
        pub create_time: u64 = 32,
        pub user_time: u64 = 40,
        pub kernel_time: u64 = 48,
        /// The image's base name; empty for the idle process.
        pub image_name: super::UnicodeString = 56,
        /// `KPRIORITY BasePriority`.
        pub base_priority: i32 = 72,
        /// The hole before `UniqueProcessId`.
        pub _pad0: u32 = 76,
        pub unique_process_id: u64 = 80,
        pub inherited_from_unique_process_id: u64 = 88,
        pub handle_count: u32 = 96,
        pub session_id: u32 = 100,
        pub unique_process_key: u64 = 104,
        pub peak_virtual_size: u64 = 112,
        pub virtual_size: u64 = 120,
        pub page_fault_count: u32 = 128,
        /// The hole before `PeakWorkingSetSize`.
        pub _pad1: u32 = 132,
        pub peak_working_set_size: u64 = 136,
        pub working_set_size: u64 = 144,
        pub quota_peak_paged_pool_usage: u64 = 152,
        pub quota_paged_pool_usage: u64 = 160,
        pub quota_peak_non_paged_pool_usage: u64 = 168,
        pub quota_non_paged_pool_usage: u64 = 176,
        pub pagefile_usage: u64 = 184,
        pub peak_pagefile_usage: u64 = 192,
        pub private_page_count: u64 = 200,
        /// `ReadOperationCount` to `OtherTransferCount`.
        pub io_counters: [u64; 6] = 208,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// `SYSTEM_THREAD_INFORMATION` (`winternl.h`/phnt `ntexapi.h`, x64,
    /// inferred): one thread of a [`SystemProcessInformation`] entry (D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemThreadInformation {
        pub kernel_time: u64 = 0,
        pub user_time: u64 = 8,
        pub create_time: u64 = 16,
        pub wait_time: u32 = 24,
        /// The hole before `StartAddress`.
        pub _pad0: u32 = 28,
        pub start_address: u64 = 32,
        pub client_id: ClientId = 40,
        /// `KPRIORITY Priority`: the dynamic priority.
        pub priority: i32 = 56,
        /// `KPRIORITY BasePriority`.
        pub base_priority: i32 = 60,
        pub context_switches: u32 = 64,
        /// `KTHREAD_STATE`.
        pub thread_state: u32 = 68,
        /// `KWAIT_REASON`.
        pub wait_reason: u32 = 72,
        /// The tail padding.
        pub _pad1: u32 = 76,
    }
}

crate::abi_struct! {
    #[layout(size = 568, no_padding, plain)]
    /// `PROCESSENTRY32W` (`tlhelp32.h`): one process of a Toolhelp snapshot
    /// (D832). kernel32 `toolhelp.rs` copies it out to the caller's.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ProcessEntry32W {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `cntUsage`: 0 (Learn: no longer used).
        pub cnt_usage: u32 = 4,
        pub process_id: u32 = 8,
        /// The hole before `th32DefaultHeapID`.
        pub _pad0: u32 = 12,
        /// `th32DefaultHeapID`: 0.
        pub default_heap_id: u64 = 16,
        /// `th32ModuleID`: 0.
        pub module_id: u32 = 24,
        pub cnt_threads: u32 = 28,
        pub parent_process_id: u32 = 32,
        /// `LONG pcPriClassBase`.
        pub pri_class_base: i32 = 36,
        /// `dwFlags`: 0.
        pub flags: u32 = 40,
        /// `szExeFile`: `MAX_PATH` units, the base name, NUL-terminated.
        pub exe_file: [u16; 260] = 44,
        /// The tail padding.
        pub _pad1: u32 = 564,
    }
}

crate::abi_struct! {
    #[layout(size = 304, no_padding, plain)]
    /// `PROCESSENTRY32` (`tlhelp32.h`): [`ProcessEntry32W`] with a `CHAR`
    /// name (D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ProcessEntry32A {
        pub size: u32 = 0,
        pub cnt_usage: u32 = 4,
        pub process_id: u32 = 8,
        pub _pad0: u32 = 12,
        pub default_heap_id: u64 = 16,
        pub module_id: u32 = 24,
        pub cnt_threads: u32 = 28,
        pub parent_process_id: u32 = 32,
        pub pri_class_base: i32 = 36,
        pub flags: u32 = 40,
        /// `szExeFile`: `MAX_PATH` bytes in the ANSI code page.
        pub exe_file: [u8; 260] = 44,
    }
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// `THREADENTRY32` (`tlhelp32.h`): one thread of a Toolhelp snapshot
    /// (D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ThreadEntry32 {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `cntUsage`: 0.
        pub cnt_usage: u32 = 4,
        pub thread_id: u32 = 8,
        pub owner_process_id: u32 = 12,
        /// `LONG tpBasePri`.
        pub base_pri: i32 = 16,
        /// `LONG tpDeltaPri`: 0 (Learn: no longer used).
        pub delta_pri: i32 = 20,
        /// `dwFlags`: 0.
        pub flags: u32 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` (`winnt.h`, x64):
    /// `GetLogicalProcessorInformation`'s record (D832), its union as the
    /// `ULONGLONG Reserved[2]` member. The other members are the
    /// `LogicalProcessor*Information` records below.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemLogicalProcessorInformation {
        pub processor_mask: u64 = 0,
        pub relationship: u32 = 8,
        /// The hole before the union.
        pub _pad0: u32 = 12,
        pub reserved: [u64; 2] = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` with its `ProcessorCore`
    /// member (`RelationProcessorCore`, `RelationProcessorPackage`, D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogicalProcessorCoreInformation {
        pub processor_mask: u64 = 0,
        pub relationship: u32 = 8,
        pub _pad0: u32 = 12,
        /// `ProcessorCore.Flags`.
        pub flags: u8 = 16,
        pub _rest: [u8; 15] = 17,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` with its `NumaNode` member
    /// (`RelationNumaNode`, D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogicalProcessorNumaInformation {
        pub processor_mask: u64 = 0,
        pub relationship: u32 = 8,
        pub _pad0: u32 = 12,
        /// `NumaNode.NodeNumber`.
        pub node_number: u32 = 16,
        pub _rest: [u32; 3] = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` with its `CACHE_DESCRIPTOR`
    /// member (`RelationCache`, D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogicalProcessorCacheInformation {
        pub processor_mask: u64 = 0,
        pub relationship: u32 = 8,
        pub _pad0: u32 = 12,
        pub level: u8 = 16,
        pub associativity: u8 = 17,
        pub line_size: u16 = 18,
        pub cache_size: u32 = 20,
        /// `PROCESSOR_CACHE_TYPE`.
        pub cache_type: u32 = 24,
        pub _rest: u32 = 28,
    }
}

// ---------------------------------------------------------------- processor records (D777)
//
// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` (`winnt.h`, Learn) with one
// group: minwine reports at most 64 processors, all in group 0, so each
// record's `GroupMask`/`GroupMasks` array has one `GROUP_AFFINITY` (mask
// at its 0, group at 8, three reserved WORDs at 10), flattened here.
// Written by nt-layer `topology.rs`; `GetLogicalProcessorInformationEx`
// passes them through.

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// A `RelationProcessorCore`, `RelationProcessorPackage`,
    /// `RelationProcessorDie` or `RelationProcessorModule` record:
    /// `PROCESSOR_RELATIONSHIP` with one `GROUP_AFFINITY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessorRelationship {
        /// `Relationship`.
        pub relationship: u32 = 0,
        /// `Size`: 48.
        pub size: u32 = 4,
        /// `Flags`: `LTP_PC_SMT` (1) for a core with more than one logical
        /// processor; 0 otherwise and for a package.
        pub flags: u8 = 8,
        /// `EfficiencyClass`: a core's; 0 for a package (Learn).
        pub efficiency_class: u8 = 9,
        pub reserved: [u8; 20] = 10,
        /// `GroupCount`: 1.
        pub group_count: u16 = 30,
        pub mask: u64 = 32,
        pub group: u16 = 40,
        pub mask_reserved: [u16; 3] = 42,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// A `RelationNumaNode` or `RelationNumaNodeEx` record:
    /// `NUMA_NODE_RELATIONSHIP` with one `GROUP_AFFINITY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NumaNodeRelationship {
        pub relationship: u32 = 0,
        /// `Size`: 48.
        pub size: u32 = 4,
        pub node_number: u32 = 8,
        pub reserved: [u8; 18] = 12,
        /// `GroupCount`: 1 (inferred for `RelationNumaNode`).
        pub group_count: u16 = 30,
        pub mask: u64 = 32,
        pub group: u16 = 40,
        pub mask_reserved: [u16; 3] = 42,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// A `RelationCache` record: `CACHE_RELATIONSHIP` with one
    /// `GROUP_AFFINITY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CacheRelationship {
        pub relationship: u32 = 0,
        /// `Size`: 56.
        pub size: u32 = 4,
        pub level: u8 = 8,
        /// `Associativity`: `CACHE_FULLY_ASSOCIATIVE` is 0xFF.
        pub associativity: u8 = 9,
        pub line_size: u16 = 10,
        pub cache_size: u32 = 12,
        /// `Type`: `PROCESSOR_CACHE_TYPE` (unified 0, instruction 1, data
        /// 2, trace 3).
        pub cache_type: u32 = 16,
        pub reserved: [u8; 18] = 20,
        /// `GroupCount`: 1.
        pub group_count: u16 = 38,
        pub mask: u64 = 40,
        pub group: u16 = 48,
        pub mask_reserved: [u16; 3] = 50,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// A `RelationGroup` record: `GROUP_RELATIONSHIP` with one
    /// `PROCESSOR_GROUP_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GroupRelationship {
        pub relationship: u32 = 0,
        /// `Size`: 80.
        pub size: u32 = 4,
        pub maximum_group_count: u16 = 8,
        pub active_group_count: u16 = 10,
        pub reserved: [u8; 20] = 12,
        /// `GroupInfo[0].MaximumProcessorCount`.
        pub maximum_processor_count: u8 = 32,
        /// `GroupInfo[0].ActiveProcessorCount`.
        pub active_processor_count: u8 = 33,
        pub info_reserved: [u8; 32] = 34,
        pub info_reserved2: [u8; 6] = 66,
        /// `GroupInfo[0].ActiveProcessorMask`.
        pub active_processor_mask: u64 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `SYSTEM_CPU_SET_INFORMATION` (`winnt.h`, Learn) of type
    /// `CpuSetInformation`: one per logical processor. Written by nt-layer
    /// `topology.rs`; read by kernelbase `cpuset.rs` (the ids).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemCpuSetInformation {
        /// `Size`: 32.
        pub size: u32 = 0,
        /// `Type`: `CpuSetInformation` (0).
        pub kind: u32 = 4,
        pub id: u32 = 8,
        pub group: u16 = 12,
        pub logical_processor_index: u8 = 14,
        pub core_index: u8 = 15,
        pub last_level_cache_index: u8 = 16,
        pub numa_node_index: u8 = 17,
        pub efficiency_class: u8 = 18,
        /// `AllFlags`: parked, allocated, allocated to the target process,
        /// real time.
        pub all_flags: u8 = 19,
        /// `Reserved` / `SchedulingClass`.
        pub reserved: u32 = 20,
        pub allocation_tag: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `PROCESSOR_POWER_INFORMATION` (Learn, `CallNtPowerInformation`'s
    /// `ProcessorInformation`): one per processor, in processor order
    /// (D778). Written by nt-layer `topology.rs`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessorPowerInformation {
        /// `Number`: the processor's number.
        pub number: u32 = 0,
        pub max_mhz: u32 = 4,
        pub current_mhz: u32 = 8,
        pub mhz_limit: u32 = 12,
        pub max_idle_state: u32 = 16,
        pub current_idle_state: u32 = 20,
    }
}

// ---------------------------------------------------------------- SSPI (D779)

crate::abi_struct! {
    #[layout(size = 256, no_padding, plain)]
    /// `SecurityFunctionTableW` / `SecurityFunctionTableA` (Learn,
    /// `SECURITY_FUNCTION_TABLE_W`, `sspi.h`), version 5: `dwVersion` and
    /// the dispatch table's 31 pointers, the same layout for both
    /// character sets. The `reserved` slots are not functions. Filled by
    /// minwine's secur32.dll.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SecurityFunctionTable {
        pub version: u32 = 0,
        pub version_pad: u32 = 4,
        pub enumerate_security_packages: u64 = 8,
        pub query_credentials_attributes: u64 = 16,
        pub acquire_credentials_handle: u64 = 24,
        pub free_credentials_handle: u64 = 32,
        pub reserved2: u64 = 40,
        pub initialize_security_context: u64 = 48,
        pub accept_security_context: u64 = 56,
        pub complete_auth_token: u64 = 64,
        pub delete_security_context: u64 = 72,
        pub apply_control_token: u64 = 80,
        pub query_context_attributes: u64 = 88,
        pub impersonate_security_context: u64 = 96,
        pub revert_security_context: u64 = 104,
        pub make_signature: u64 = 112,
        pub verify_signature: u64 = 120,
        pub free_context_buffer: u64 = 128,
        pub query_security_package_info: u64 = 136,
        pub reserved3: u64 = 144,
        pub reserved4: u64 = 152,
        pub export_security_context: u64 = 160,
        pub import_security_context: u64 = 168,
        pub add_credentials: u64 = 176,
        pub reserved8: u64 = 184,
        pub query_security_context_token: u64 = 192,
        pub encrypt_message: u64 = 200,
        pub decrypt_message: u64 = 208,
        /// Version 2 and later.
        pub set_context_attributes: u64 = 216,
        /// Version 3 and later.
        pub set_credentials_attributes: u64 = 224,
        /// Version 4 and later.
        pub change_account_password: u64 = 232,
        /// Version 5 and later.
        pub query_context_attributes_ex: u64 = 240,
        pub query_credentials_attributes_ex: u64 = 248,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `PROCESS_HEAP_ENTRY` (`minwinbase.h`), what `HeapWalk` fills in: the
    /// `Region` arm of its union, whose fields an entry with
    /// `PROCESS_HEAP_REGION` has. The `Block` arm is `HANDLE hMem` over the
    /// first two and three reserved `DWORD`s.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessHeapEntry {
        /// `PVOID lpData`.
        pub data: u64 = 0,
        /// `DWORD cbData`.
        pub cb_data: u32 = 8,
        /// `BYTE cbOverhead`.
        pub cb_overhead: u8 = 12,
        /// `BYTE iRegionIndex`.
        pub region_index: u8 = 13,
        /// `WORD wFlags`: the constants below.
        pub flags: u16 = 14,
        /// `Region.dwCommittedSize`.
        pub committed_size: u32 = 16,
        /// `Region.dwUnCommittedSize`.
        pub uncommitted_size: u32 = 20,
        /// `Region.lpFirstBlock`.
        pub first_block: u64 = 24,
        /// `Region.lpLastBlock`: the end of the region's blocks.
        pub last_block: u64 = 32,
    }
}

impl ProcessHeapEntry {
    /// `PROCESS_HEAP_REGION`.
    pub const REGION: u16 = 0x1;
    /// `PROCESS_HEAP_UNCOMMITTED_RANGE`.
    pub const UNCOMMITTED_RANGE: u16 = 0x2;
    /// `PROCESS_HEAP_ENTRY_BUSY`.
    pub const BUSY: u16 = 0x4;
}

crate::abi_struct! {
    #[layout(size = 568, no_padding, plain)]
    /// `MODULEENTRY32` (`tlhelp32.h`), the ANSI form of [`ModuleEntry32W`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ModuleEntry32A {
        pub size: u32 = 0,
        pub module_id: u32 = 4,
        pub process_id: u32 = 8,
        pub glblcnt_usage: u32 = 12,
        pub proccnt_usage: u32 = 16,
        pub _pad0: u32 = 20,
        pub mod_base_addr: u64 = 24,
        pub mod_base_size: u32 = 32,
        pub _pad1: u32 = 36,
        pub h_module: u64 = 40,
        pub module: [u8; 256] = 48,
        pub exe_path: [u8; 260] = 304,
        pub _pad2: u32 = 564,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `HEAPLIST32` (`tlhelp32.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HeapList32 {
        pub size: u64 = 0,
        pub process_id: u32 = 8,
        pub _pad0: u32 = 12,
        pub heap_id: u64 = 16,
        pub flags: u32 = 24,
        pub _pad1: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `HEAPENTRY32` (`tlhelp32.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HeapEntry32 {
        pub size: u64 = 0,
        pub handle: u64 = 8,
        pub address: u64 = 16,
        pub block_size: u64 = 24,
        pub flags: u32 = 32,
        pub lock_count: u32 = 36,
        /// "Reserved; do not use or alter": here the block's index in its
        /// heap.
        pub reserved: u32 = 40,
        pub process_id: u32 = 44,
        pub heap_id: u64 = 48,
    }
}
