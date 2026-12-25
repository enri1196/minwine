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
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `GUID` (`guiddef.h`). Today: combase `base.rs` `read_guid` and
    /// `write_guid` (16 bytes) and the `com` crate's byte form.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Guid {
        pub data1: u32 = 0 | 0x0,
        pub data2: u16 = 4 | 0x4,
        pub data3: u16 = 6 | 0x6,
        pub data4: [u8; 8] = 8 | 0x8,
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
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `FILETIME` (`minwinbase.h`): two `DWORD`s, so 4-byte aligned inside
    /// the structures below (a `u64` would move them).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileTime {
        pub low_date_time: u32 = 0 | 0x0,
        pub high_date_time: u32 = 4 | 0x4,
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
    #[layout(size = 16, x86 = 8, no_padding, plain)]
    /// `CLIENT_ID` (`winternl.h`): the process and thread ids, as `HANDLE`s.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClientId {
        pub unique_process: crate::SPtr = 0 | 0,
        pub unique_thread: crate::SPtr = 8 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 12, no_padding, plain)]
    /// `SECURITY_ATTRIBUTES` (`minwinbase.h`). Checked against kernelbase's
    /// `sa + 8`/`sa + 16` reads (now `base::inherit` and `registry.rs`
    /// through this struct) and ucrtbase `process.rs` `pipe` (`[24u64, 0,
    /// inherit]`, holes zero; this struct since step 7 unit E7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SecurityAttributes {
        pub length: u32 = 0 | 0,
        /// The hole before `lpSecurityDescriptor`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        pub security_descriptor: crate::Ptr = 8 | 4,
        pub inherit_handle: u32 = 16 | 8,
        /// The tail padding; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 20 | 12,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 20, no_padding, plain)]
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
        pub internal: crate::Ptr = 0 | 0,
        /// `ULONG_PTR InternalHigh`: the bytes transferred.
        pub internal_high: crate::Ptr = 8 | 4,
        pub offset: u32 = 16 | 8,
        pub offset_high: u32 = 20 | 12,
        pub event: crate::SPtr = 24 | 16,
    }
}

impl Overlapped {
    /// The 64-bit file position `Offset` and `OffsetHigh` make.
    pub const fn position(&self) -> u64 {
        (self.offset_high as u64) << 32 | self.offset as u64
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 68, no_padding, plain)]
    /// `STARTUPINFOW` (`processthreadsapi.h`). Checked against kernelbase
    /// `process.rs` `GetStartupInfoW` (104, filled with zeros first; 16, 24,
    /// 60, 64, 66, 72, 80, 88, 96) and `create.rs` (60, 66, 72, 80), and
    /// ucrtbase `process.rs` `create` (60, 66, 72, 80) and `lowio.rs`
    /// `inherit` (`[u64; 13]`: `si[8] >> 16` is 66, `si[9]` is 72), which
    /// all use this struct now (ucrtbase since step 7 unit E7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StartupInfoW {
        pub cb: u32 = 0 | 0,
        /// The hole before `lpReserved`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        pub reserved: crate::Ptr = 8 | 4,
        pub desktop: crate::Ptr = 16 | 8,
        pub title: crate::Ptr = 24 | 12,
        pub x: u32 = 32 | 16,
        pub y: u32 = 36 | 20,
        pub x_size: u32 = 40 | 24,
        pub y_size: u32 = 44 | 28,
        pub x_count_chars: u32 = 48 | 32,
        pub y_count_chars: u32 = 52 | 36,
        pub fill_attribute: u32 = 56 | 40,
        pub flags: u32 = 60 | 44,
        pub show_window: u16 = 64 | 48,
        pub cb_reserved2: u16 = 66 | 50,
        /// The hole before `lpReserved2`; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 52,
        pub reserved2: crate::Ptr = 72 | 52,
        pub std_input: crate::SPtr = 80 | 56,
        pub std_output: crate::SPtr = 88 | 60,
        pub std_error: crate::SPtr = 96 | 64,
    }
}

crate::abi_struct! {
    #[layout(size = 112, x86 = 0x48, no_padding, plain)]
    /// `STARTUPINFOEXW` (`winbase.h`): `lpAttributeList` after the
    /// 104-byte `STARTUPINFOW`. Today: kernelbase `create.rs` (its former
    /// `STARTUPINFO_SIZE` 104 and `STARTUPINFOEX_SIZE` 112: the `cb` bound
    /// and the list read at 104).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StartupInfoExW {
        pub startup_info: StartupInfoW = 0 | 0x0,
        pub attribute_list: crate::Ptr = 104 | 0x44,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `PROCESS_INFORMATION` (`processthreadsapi.h`). Today: kernelbase
    /// `create.rs` `create` (0, 8, 16, 20, all four written).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessInformation {
        pub process: crate::SPtr = 0 | 0x0,
        pub thread: crate::SPtr = 8 | 0x4,
        pub process_id: u32 = 16 | 0x8,
        pub thread_id: u32 = 20 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding, plain)]
    /// `EXCEPTION_POINTERS` (`winnt.h`). Checked against ucrtbase
    /// `primitive_exports.rs` `_fpieee_flt`'s former `info + 8`
    /// (`ContextRecord`), which reads it through this struct now (step 7
    /// unit E7).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExceptionPointers {
        pub exception_record: crate::Ptr = 0 | 0,
        pub context_record: crate::Ptr = 8 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 592, x86 = 0x250, no_padding, plain)]
    /// `WIN32_FIND_DATAW` (`minwinbase.h`), without the Mac-only tail.
    /// Today: kernelbase `find.rs` `fill` (4, 12, 20, 28, 32, 36, 40, the
    /// name at 44, the 28 bytes from 564), ucrtbase `fsops.rs` (`FIND_LEN`
    /// 592, `FIND_NAME` 44) and `startup.rs` (`FIND_DATA_SIZE` 592,
    /// `FIND_NAME` 44).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Win32FindDataW {
        pub file_attributes: u32 = 0 | 0x0,
        pub creation_time: FileTime = 4 | 0x4,
        pub last_access_time: FileTime = 12 | 0xC,
        pub last_write_time: FileTime = 20 | 0x14,
        pub file_size_high: u32 = 28 | 0x1C,
        pub file_size_low: u32 = 32 | 0x20,
        pub reserved0: u32 = 36 | 0x24,
        pub reserved1: u32 = 40 | 0x28,
        /// `MAX_PATH` units, NUL-terminated.
        pub file_name: [u16; 260] = 44 | 0x2C,
        pub alternate_file_name: [u16; 14] = 564 | 0x234,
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
    #[layout(size = 600, x86 = 0x258, no_padding, plain)]
    /// `WIN32_FIND_STREAM_DATA` (`fileapi.h`): `cStreamName` is
    /// `MAX_PATH + 36` units. Today: kernelbase `find.rs` `next_stream`
    /// (the size at 0, the name at 8, its former `STREAM_NAME_UNITS` 296),
    /// which writes it through this struct now.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Win32FindStreamData {
        /// `LARGE_INTEGER StreamSize`.
        pub stream_size: i64 = 0 | 0x0,
        /// NUL-terminated.
        pub stream_name: [u16; 296] = 8 | 0x8,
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
    #[layout(size = 36, x86 = 0x24, no_padding, plain)]
    /// `WIN32_FILE_ATTRIBUTE_DATA` (`fileapi.h`). Today: kernelbase
    /// `fileops.rs` `GetFileAttributesExW` (4, 12, 20, 28, 32), ucrtbase
    /// and msvcrt `files.rs` (`FAD_LEN` 36; 28/32 size).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Win32FileAttributeData {
        pub file_attributes: u32 = 0 | 0x0,
        pub creation_time: FileTime = 4 | 0x4,
        pub last_access_time: FileTime = 12 | 0xC,
        pub last_write_time: FileTime = 20 | 0x14,
        pub file_size_high: u32 = 28 | 0x1C,
        pub file_size_low: u32 = 32 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 52, x86 = 0x34, no_padding, plain)]
    /// `VS_FIXEDFILEINFO` (`verrsrc.h`): the root of a version resource,
    /// as `VerQueryValueW(block, "\\")` points at it. Today: msi `install.rs`
    /// `version_of` (the file version at 8 and 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VsFixedFileInfo {
        /// `dwSignature`: `0xFEEF04BD`.
        pub signature: u32 = 0 | 0x0,
        pub struc_version: u32 = 4 | 0x4,
        pub file_version_ms: u32 = 8 | 0x8,
        pub file_version_ls: u32 = 12 | 0xc,
        pub product_version_ms: u32 = 16 | 0x10,
        pub product_version_ls: u32 = 20 | 0x14,
        pub file_flags_mask: u32 = 24 | 0x18,
        pub file_flags: u32 = 28 | 0x1c,
        pub file_os: u32 = 32 | 0x20,
        pub file_type: u32 = 36 | 0x24,
        pub file_subtype: u32 = 40 | 0x28,
        pub file_date_ms: u32 = 44 | 0x2c,
        pub file_date_ls: u32 = 48 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 24, no_padding, plain)]
    /// `CREATEFILE2_EXTENDED_PARAMETERS` (`fileapi.h`). Today: kernelbase
    /// `file.rs` `CreateFile2` (4, 8, 16), which reads it through this
    /// struct now; `dwSize` is not checked.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Createfile2ExtendedParameters {
        pub size: u32 = 0 | 0,
        pub file_attributes: u32 = 4 | 4,
        pub file_flags: u32 = 8 | 8,
        pub security_qos_flags: u32 = 12 | 12,
        pub security_attributes: crate::Ptr = 16 | 16,
        pub template_file: crate::SPtr = 24 | 20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `COPYFILE2_EXTENDED_PARAMETERS` (`winbase.h`). Today: kernelbase
    /// `fileops.rs` `CopyFile2` (`dwSize` 32 checked first, then 4, 8, 16,
    /// 24), which reads it through this struct now.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2ExtendedParameters {
        pub size: u32 = 0 | 0x0,
        pub copy_flags: u32 = 4 | 0x4,
        /// `BOOL *pfCancel`.
        pub cancel: crate::Ptr = 8 | 0x8,
        /// `PCOPYFILE2_PROGRESS_ROUTINE pProgressRoutine`.
        pub progress_routine: crate::Ptr = 16 | 0xC,
        pub callback_context: crate::Ptr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x48, no_padding, plain)]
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
        pub message_type: u32 = 0 | 0x0,
        /// `DWORD dwPadding`; zero.
        pub padding: u32 = 4 | 0x4,
        /// The `Info` union.
        pub info: [u64; crate::pick(9, 8)] = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x30, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.ChunkStarted` (offsets in `Info`; add 8
    /// for the message's: 32 chunk number, 40 chunk size, 48 stream size,
    /// 56 total size in `copy.rs` today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2ChunkStarted {
        pub stream_number: u32 = 0 | 0x0,
        pub reserved: u32 = 4 | 0x4,
        pub source_file: crate::SPtr = 8 | 0x8,
        pub destination_file: crate::SPtr = 16 | 0xC,
        pub chunk_number: u64 = 24 | 0x10,
        pub chunk_size: u64 = 32 | 0x18,
        pub stream_size: u64 = 40 | 0x20,
        pub total_file_size: u64 = 48 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x40, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.ChunkFinished` (offsets in `Info`; add 8
    /// for the message's: 32 to 72 in `copy.rs` today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2ChunkFinished {
        pub stream_number: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub source_file: crate::SPtr = 8 | 0x8,
        pub destination_file: crate::SPtr = 16 | 0xC,
        pub chunk_number: u64 = 24 | 0x10,
        pub chunk_size: u64 = 32 | 0x18,
        pub stream_size: u64 = 40 | 0x20,
        pub stream_bytes_transferred: u64 = 48 | 0x28,
        pub total_file_size: u64 = 56 | 0x30,
        pub total_bytes_transferred: u64 = 64 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x20, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.StreamStarted` (offsets in `Info`; add 8
    /// for the message's: 32 stream size, 40 total size in `copy.rs`
    /// today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2StreamStarted {
        pub stream_number: u32 = 0 | 0x0,
        pub reserved: u32 = 4 | 0x4,
        pub source_file: crate::SPtr = 8 | 0x8,
        pub destination_file: crate::SPtr = 16 | 0xC,
        pub stream_size: u64 = 24 | 0x10,
        pub total_file_size: u64 = 32 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x30, no_padding, plain)]
    /// `COPYFILE2_MESSAGE`'s `Info.StreamFinished` (offsets in `Info`; add
    /// 8 for the message's: 32 to 56 in `copy.rs` today).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Copyfile2StreamFinished {
        pub stream_number: u32 = 0 | 0x0,
        pub reserved: u32 = 4 | 0x4,
        pub source_file: crate::SPtr = 8 | 0x8,
        pub destination_file: crate::SPtr = 16 | 0xC,
        pub stream_size: u64 = 24 | 0x10,
        pub stream_bytes_transferred: u64 = 32 | 0x18,
        pub total_file_size: u64 = 40 | 0x20,
        pub total_bytes_transferred: u64 = 48 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x1C, no_padding, plain)]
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
        pub exit_status: u32 = 0 | 0x0,
        /// The hole before `TebBaseAddress`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub teb_base_address: crate::Ptr = 8 | 0x4,
        pub client_id: ClientId = 16 | 0x8,
        pub affinity_mask: crate::Ptr = 32 | 0x10,
        /// `KPRIORITY Priority`.
        pub priority: i32 = 40 | 0x14,
        /// `LONG BasePriority`.
        pub base_priority: i32 = 44 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 28, no_padding, plain)]
    /// `MEMORY_BASIC_INFORMATION` (`winnt.h`, x64; x86 has no
    /// `PartitionId` and no holes, 28 bytes, D1127). It replaces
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
        pub base_address: crate::Ptr = 0 | 0,
        pub allocation_base: crate::Ptr = 8 | 4,
        pub allocation_protect: u32 = 16 | 8,
        /// `WORD PartitionId` (x64 only).
        pub partition_id: [u8; crate::pick(2, 0)] = 20 | 12,
        /// The hole before `RegionSize` (x64 only); zero.
        pub _pad0: [u8; crate::pick(2, 0)] = 22 | 12,
        pub region_size: crate::Ptr = 24 | 12,
        pub state: u32 = 32 | 16,
        pub protect: u32 = 36 | 20,
        /// `DWORD Type`.
        pub type_: u32 = 40 | 24,
        /// The hole at the end (x64 only); zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 28,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x1C, no_padding, plain)]
    /// `MEMORY_REGION_INFORMATION` (`NtQueryVirtualMemory` class 3, D997):
    /// the first 32 bytes are Learn's `WIN32_MEMORY_REGION_INFORMATION`;
    /// `PartitionId` and `NodePreference` follow (phnt, inferred). Runtime
    /// `local.rs` writes it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryRegionInformation {
        pub allocation_base: crate::Ptr = 0 | 0x0,
        pub allocation_protect: u32 = 8 | 0x4,
        /// The `REGION_*` bits (`nt_types::memory`).
        pub region_type: u32 = 12 | 0x8,
        pub region_size: crate::Ptr = 16 | 0xC,
        pub commit_size: crate::Ptr = 24 | 0x10,
        pub partition_id: crate::Ptr = 32 | 0x14,
        pub node_preference: crate::Ptr = 40 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `WIN32_MEMORY_REGION_INFORMATION` (Learn): the first fields of
    /// [`MemoryRegionInformation`], all that a buffer too short for the rest
    /// is given (D997). nt-abi narrows it for 32-bit code (D1222).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Win32MemoryRegionInformation {
        pub allocation_base: crate::Ptr = 0 | 0x0,
        pub allocation_protect: u32 = 8 | 0x4,
        pub region_type: u32 = 12 | 0x8,
        pub region_size: crate::Ptr = 16 | 0xC,
        pub commit_size: crate::Ptr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x20, no_padding, plain)]
    /// `MEMORYSTATUS` (`winbase.h`, x64: the `SIZE_T` fields are 8 bytes).
    /// Today: kernelbase `memory.rs` `GlobalMemoryStatus`, which wrote
    /// `dwLength` 56 itself, `dwMemoryLoad` at 4 and the six sizes at 8 to
    /// 48: every byte.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryStatus {
        pub length: u32 = 0 | 0x0,
        pub memory_load: u32 = 4 | 0x4,
        pub total_phys: crate::Ptr = 8 | 0x8,
        pub avail_phys: crate::Ptr = 16 | 0xC,
        pub total_page_file: crate::Ptr = 24 | 0x10,
        pub avail_page_file: crate::Ptr = 32 | 0x14,
        pub total_virtual: crate::Ptr = 40 | 0x18,
        pub avail_virtual: crate::Ptr = 48 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0xC, no_padding, plain)]
    /// `SYSTEM_POWER_STATUS` (`winbase.h`): four bytes, then the two
    /// times. Before: nt-layer `power.rs` `Status::bytes` (the bytes at 0
    /// to 3, the times at 4 and 8), which the runtime copies into
    /// kernelbase's buffer, and kernelbase `power.rs`
    /// `GetSystemPowerStatus`, which copied its 12 bytes to the program.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemPowerStatus {
        pub ac_line_status: u8 = 0 | 0x0,
        pub battery_flag: u8 = 1 | 0x1,
        pub battery_life_percent: u8 = 2 | 0x2,
        pub system_status_flag: u8 = 3 | 0x3,
        pub battery_life_time: u32 = 4 | 0x4,
        pub battery_full_life_time: u32 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x40, no_padding, plain)]
    /// `MEMORYSTATUSEX` (`sysinfoapi.h`). Today: kernelbase `memory.rs`
    /// `GlobalMemoryStatusEx`, which checks the caller's `dwLength` (64)
    /// and writes `dwMemoryLoad` at 4 and the seven sizes at 8 to 56, never
    /// `dwLength`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryStatusEx {
        pub length: u32 = 0 | 0x0,
        pub memory_load: u32 = 4 | 0x4,
        pub total_phys: u64 = 8 | 0x8,
        pub avail_phys: u64 = 16 | 0x10,
        pub total_page_file: u64 = 24 | 0x18,
        pub avail_page_file: u64 = 32 | 0x20,
        pub total_virtual: u64 = 40 | 0x28,
        pub avail_virtual: u64 = 48 | 0x30,
        pub avail_extended_virtual: u64 = 56 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding, plain)]
    /// `GROUP_AFFINITY` (`winnt.h`). Today: kernelbase `thread.rs`
    /// `SetThreadGroupAffinity` reads one and writes the previous one (D907).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GroupAffinity {
        pub mask: crate::Ptr = 0 | 0,
        pub group: u16 = 8 | 4,
        pub reserved0: u16 = 10 | 6,
        pub reserved1: u16 = 12 | 8,
        pub reserved2: u16 = 14 | 10,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `LUID` (`winnt.h`): two 32-bit halves, so 4-byte aligned inside the
    /// structures that hold one. Today: ntdll `NtAllocateLocallyUniqueId`
    /// writes it; gdi32's `D3DKMT_OPENADAPTERFROMLUID` and user32's
    /// `DISPLAYCONFIG_DEVICE_INFO_HEADER` read it (D764).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Luid {
        pub low_part: u32 = 0 | 0x0,
        pub high_part: i32 = 4 | 0x4,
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
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `PROCESSOR_NUMBER` (`winnt.h`). Today: kernelbase `thread.rs`
    /// (`SetThreadIdealProcessorEx` reads `Group` at 0 and `Number` at 2;
    /// `processor_number` writes 0, 2 and 3).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessorNumber {
        pub group: u16 = 0 | 0x0,
        pub number: u8 = 2 | 0x2,
        pub reserved: u8 = 3 | 0x3,
    }
}

crate::abi_struct! {
    #[layout(size = 156, x86 = 0x9C, no_padding, plain)]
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
        pub os_version_info_size: u32 = 0 | 0x0,
        pub major_version: u32 = 4 | 0x4,
        pub minor_version: u32 = 8 | 0x8,
        pub build_number: u32 = 12 | 0xC,
        pub platform_id: u32 = 16 | 0x10,
        /// `CHAR szCSDVersion[128]`.
        pub csd_version: [u8; 128] = 20 | 0x14,
        pub service_pack_major: u16 = 148 | 0x94,
        pub service_pack_minor: u16 = 150 | 0x96,
        pub suite_mask: u16 = 152 | 0x98,
        pub product_type: u8 = 154 | 0x9A,
        pub reserved: u8 = 155 | 0x9B,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x24, no_padding, plain)]
    /// `SYSTEM_INFO` (`sysinfoapi.h`, x64), with the
    /// `wProcessorArchitecture`/`wReserved` arm of its first union. Today:
    /// kernelbase `version.rs` `GetSystemInfo`, which zeroed the 48 bytes
    /// and wrote every field but `wReserved` at 0, 4, 8, 16, 24, 32, 36,
    /// 40, 44 and 46.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemInfo {
        pub processor_architecture: u16 = 0 | 0x0,
        /// `wReserved`; zero.
        pub reserved: u16 = 2 | 0x2,
        pub page_size: u32 = 4 | 0x4,
        pub minimum_application_address: crate::Ptr = 8 | 0x8,
        pub maximum_application_address: crate::Ptr = 16 | 0xC,
        /// `DWORD_PTR dwActiveProcessorMask`.
        pub active_processor_mask: crate::Ptr = 24 | 0x10,
        pub number_of_processors: u32 = 32 | 0x14,
        pub processor_type: u32 = 36 | 0x18,
        pub allocation_granularity: u32 = 40 | 0x1C,
        pub processor_level: u16 = 44 | 0x20,
        pub processor_revision: u16 = 46 | 0x22,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0xC, no_padding, plain)]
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
        pub processor_architecture: u16 = 0 | 0x0,
        pub processor_level: u16 = 2 | 0x2,
        pub processor_revision: u16 = 4 | 0x4,
        pub maximum_processors: u16 = 6 | 0x6,
        pub processor_feature_bits: u32 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x2C, no_padding, plain)]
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
        pub reserved: u32 = 0 | 0x0,
        /// `ULONG TimerResolution`, in 100 ns units.
        pub timer_resolution: u32 = 4 | 0x4,
        pub page_size: u32 = 8 | 0x8,
        pub number_of_physical_pages: u32 = 12 | 0xC,
        pub lowest_physical_page_number: u32 = 16 | 0x10,
        pub highest_physical_page_number: u32 = 20 | 0x14,
        pub allocation_granularity: u32 = 24 | 0x18,
        /// The hole before `MinimumUserModeAddress`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x1C,
        pub minimum_user_mode_address: crate::Ptr = 32 | 0x1C,
        pub maximum_user_mode_address: crate::Ptr = 40 | 0x20,
        pub active_processors_affinity_mask: crate::Ptr = 48 | 0x24,
        /// `CCHAR NumberOfProcessors`.
        pub number_of_processors: u8 = 56 | 0x28,
        /// The tail padding; zero.
        pub _pad1: [u8; crate::pick(7, 3)] = 57 | 0x29,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `SYSTEMTIME` (`minwinbase.h`): eight `WORD`s, the day of the week
    /// third. Today: kernelbase `time.rs` `read_systemtime` and
    /// `write_systemtime` (unit `i` at `st + 2 * i`, all eight) and
    /// `nls.rs` `system_time`. `TIME_FIELDS` has the same members in
    /// another order ([`TimeFields`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemTime {
        pub year: u16 = 0 | 0x0,
        pub month: u16 = 2 | 0x2,
        /// 0 is Sunday.
        pub day_of_week: u16 = 4 | 0x4,
        pub day: u16 = 6 | 0x6,
        pub hour: u16 = 8 | 0x8,
        pub minute: u16 = 10 | 0xA,
        pub second: u16 = 12 | 0xC,
        pub milliseconds: u16 = 14 | 0xE,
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
    #[layout(size = 172, x86 = 0xAC, no_padding, plain)]
    /// `TIME_ZONE_INFORMATION` (`timezoneapi.h`). Today: kernelbase
    /// `time.rs` `fill_tz` (172 bytes zeroed, the names at 4 and 88) and
    /// `bias` (`Bias` at 0, `StandardBias` at 84); crt `calendar.rs`
    /// `zone_from_tzi`, for ucrtbase's and msvcrt's `_tzset` (before: from
    /// bytes, `TZI_LEN` 172, `TZI_NAMES` 4 and 88, the biases at 0, 84 and
    /// 168, `DaylightDate` at 152).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimeZoneInformation {
        pub bias: i32 = 0 | 0x0,
        /// `WCHAR StandardName[32]`.
        pub standard_name: [u16; 32] = 4 | 0x4,
        pub standard_date: SystemTime = 68 | 0x44,
        pub standard_bias: i32 = 84 | 0x54,
        /// `WCHAR DaylightName[32]`.
        pub daylight_name: [u16; 32] = 88 | 0x58,
        pub daylight_date: SystemTime = 152 | 0x98,
        pub daylight_bias: i32 = 168 | 0xA8,
    }
}

crate::abi_struct! {
    #[layout(size = 44, x86 = 0x2C, no_padding, plain)]
    /// `REG_TZI_FORMAT`: a time zone's `TZI` value in the registry (Learn,
    /// `TIME_ZONE_INFORMATION`). kernelbase `timezones.rs` reads it (D1281).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RegTziFormat {
        pub bias: i32 = 0 | 0x0,
        pub standard_bias: i32 = 4 | 0x4,
        pub daylight_bias: i32 = 8 | 0x8,
        pub standard_date: SystemTime = 12 | 0xC,
        pub daylight_date: SystemTime = 28 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 432, x86 = 0x1B0, no_padding, plain)]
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
        pub time_zone: TimeZoneInformation = 0 | 0x0,
        /// `WCHAR TimeZoneKeyName[128]`.
        pub time_zone_key_name: [u16; 128] = 172 | 0xAC,
        /// `BOOLEAN DynamicDaylightTimeDisabled`.
        pub dynamic_daylight_time_disabled: u8 = 428 | 0x1AC,
        /// The hole at the end; zero.
        pub _pad0: [u8; 3] = 429 | 0x1AD,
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
    #[layout(size = 544, x86 = 0x220, no_padding, plain)]
    /// `CPINFOEXW` (`winnls.h`): `CPINFO`'s members, then
    /// `UnicodeDefaultChar` in its hole, the code page and its name.
    /// Today: kernelbase `string.rs` `GetCPInfoExW` (`fill_cpinfo` over 0
    /// to 20, 18, 20, then 520 bytes zeroed from 24 and the name there).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CpInfoExW {
        pub max_char_size: u32 = 0 | 0x0,
        pub default_char: [u8; 2] = 4 | 0x4,
        pub lead_byte: [u8; 12] = 6 | 0x6,
        pub unicode_default_char: u16 = 18 | 0x12,
        pub code_page: u32 = 20 | 0x14,
        /// `WCHAR CodePageName[MAX_PATH]`.
        pub code_page_name: [u16; 260] = 24 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 284, x86 = 0x11C, no_padding, plain)]
    /// `CPINFOEXA` (`winnls.h`): [`CpInfoExW`] with a `CHAR` name. Today:
    /// kernelbase `string.rs` `GetCPInfoExA` (as the W form, 260 bytes
    /// zeroed from 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CpInfoExA {
        pub max_char_size: u32 = 0 | 0x0,
        pub default_char: [u8; 2] = 4 | 0x4,
        pub lead_byte: [u8; 12] = 6 | 0x6,
        pub unicode_default_char: u16 = 18 | 0x12,
        pub code_page: u32 = 20 | 0x14,
        /// `CHAR CodePageName[MAX_PATH]`.
        pub code_page_name: [u8; 260] = 24 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x18, no_padding, plain)]
    /// `NUMBERFMTW` (`winnls.h`). Today: kernelbase `nls.rs`
    /// `caller_format` (D838) reads it whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NumberFmtW {
        pub num_digits: u32 = 0 | 0x0,
        pub leading_zero: u32 = 4 | 0x4,
        pub grouping: u32 = 8 | 0x8,
        /// The hole before `lpDecimalSep`.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        /// `LPWSTR lpDecimalSep`.
        pub decimal_sep: crate::Ptr = 16 | 0xC,
        /// `LPWSTR lpThousandSep`.
        pub thousand_sep: crate::Ptr = 24 | 0x10,
        pub negative_order: u32 = 32 | 0x14,
        /// The hole at the end.
        pub _pad1: [u8; crate::pick(4, 0)] = 36 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, no_padding, plain)]
    /// `CURRENCYFMTW` (`winnls.h`): [`NumberFmtW`]'s members, then
    /// `PositiveOrder` in its end hole and `lpCurrencySymbol`. Today:
    /// kernelbase `nls.rs` `currency_format` (D838) reads it whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CurrencyFmtW {
        pub num_digits: u32 = 0 | 0x0,
        pub leading_zero: u32 = 4 | 0x4,
        pub grouping: u32 = 8 | 0x8,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        pub decimal_sep: crate::Ptr = 16 | 0xC,
        pub thousand_sep: crate::Ptr = 24 | 0x10,
        pub negative_order: u32 = 32 | 0x14,
        pub positive_order: u32 = 36 | 0x18,
        /// `LPWSTR lpCurrencySymbol`.
        pub currency_symbol: crate::Ptr = 40 | 0x1C,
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
    #[layout(size = 80, x86 = 0x50, no_padding)]
    /// `FILEMUIINFO` (`winnls.h`): the fixed part, then `abBuffer`, where
    /// the variable data starts (the program's buffer goes on past 80).
    /// Today: rtl `mui.rs`'s former `INFO_SIZE` 80, `INFO_BUFFER` 72 and
    /// `info` offsets (`dwFileType` 8 to `dwTypeNameMUIOffset` 68).
    /// `GetFileMUIInfo` writes only the fields its flags ask for, each on
    /// its own (D688 rule 10's partial writes): never written whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileMuiInfo {
        pub size: u32 = 0 | 0x0,
        pub version: u32 = 4 | 0x4,
        pub file_type: u32 = 8 | 0x8,
        pub checksum: [u8; 16] = 12 | 0xC,
        pub service_checksum: [u8; 16] = 28 | 0x1C,
        pub language_name_offset: u32 = 44 | 0x2C,
        pub type_id_main_size: u32 = 48 | 0x30,
        pub type_id_main_offset: u32 = 52 | 0x34,
        pub type_name_main_offset: u32 = 56 | 0x38,
        pub type_id_mui_size: u32 = 60 | 0x3C,
        pub type_id_mui_offset: u32 = 64 | 0x40,
        pub type_name_mui_offset: u32 = 68 | 0x44,
        /// `abBuffer[8]`.
        pub buffer: [u8; 8] = 72 | 0x48,
    }
}

const _: () = {
    use core::mem::size_of;

    // `COPYFILE2_MESSAGE.Info`: every arm fits, `ChunkFinished` exactly.
    assert!(size_of::<Copyfile2ChunkFinished>() == size_of::<[u64; crate::pick(9, 8)]>());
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
    #[layout(size = 1080, x86 = 0x428, plain)]
    /// `MODULEENTRY32W` (`tlhelp32.h`): one module of a Toolhelp snapshot
    /// (M9 Task 46 step 2, D738 item 8). kernel32 `toolhelp.rs` writes
    /// each into the snapshot's section and copies it out whole to the
    /// caller's.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ModuleEntry32W {
        /// `dwSize`.
        pub size: u32 = 0 | 0x0,
        /// `th32ModuleID`: always 1 (Learn).
        pub module_id: u32 = 4 | 0x4,
        /// `th32ProcessID`.
        pub process_id: u32 = 8 | 0x8,
        /// `GlblcntUsage`.
        pub glblcnt_usage: u32 = 12 | 0xC,
        /// `ProccntUsage`.
        pub proccnt_usage: u32 = 16 | 0x10,
        /// `modBaseAddr`.
        pub mod_base_addr: crate::Ptr = 24 | 0x14,
        /// `modBaseSize`.
        pub mod_base_size: u32 = 32 | 0x18,
        /// `hModule`.
        pub h_module: crate::Ptr = 40 | 0x1C,
        /// `szModule`: `MAX_MODULE_NAME32 + 1` units, NUL-terminated.
        pub module: [u16; 256] = 48 | 0x20,
        /// `szExePath`: `MAX_PATH` units, NUL-terminated.
        pub exe_path: [u16; 260] = 560 | 0x220,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 12, plain)]
    /// `MODULEINFO` (`psapi.h`): `K32GetModuleInformation`'s answer (D771).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ModuleInfo {
        /// `lpBaseOfDll`.
        pub base_of_dll: crate::Ptr = 0 | 0,
        /// `SizeOfImage`.
        pub size_of_image: u32 = 8 | 4,
        /// The hole before `EntryPoint`.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 8,
        /// `EntryPoint`.
        pub entry_point: crate::Ptr = 16 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 44, plain)]
    /// `PROCESS_MEMORY_COUNTERS_EX` (`psapi.h`): `K32GetProcessMemoryInfo`'s
    /// answer (D771); its first 72 bytes are `PROCESS_MEMORY_COUNTERS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessMemoryCountersEx {
        /// `cb`.
        pub cb: u32 = 0 | 0,
        /// `PageFaultCount`.
        pub page_fault_count: u32 = 4 | 4,
        /// `PeakWorkingSetSize`.
        pub peak_working_set_size: crate::Ptr = 8 | 8,
        /// `WorkingSetSize`.
        pub working_set_size: crate::Ptr = 16 | 12,
        /// `QuotaPeakPagedPoolUsage`.
        pub quota_peak_paged_pool_usage: crate::Ptr = 24 | 16,
        /// `QuotaPagedPoolUsage`.
        pub quota_paged_pool_usage: crate::Ptr = 32 | 20,
        /// `QuotaPeakNonPagedPoolUsage`.
        pub quota_peak_non_paged_pool_usage: crate::Ptr = 40 | 24,
        /// `QuotaNonPagedPoolUsage`.
        pub quota_non_paged_pool_usage: crate::Ptr = 48 | 28,
        /// `PagefileUsage`.
        pub pagefile_usage: crate::Ptr = 56 | 32,
        /// `PeakPagefileUsage`.
        pub peak_pagefile_usage: crate::Ptr = 64 | 36,
        /// `PrivateUsage` (the `_EX` field).
        pub private_usage: crate::Ptr = 72 | 40,
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 56, no_padding, plain)]
    /// `PERFORMANCE_INFORMATION` (`psapi.h`): `K32GetPerformanceInfo`'s
    /// answer (D832). Sizes are in pages.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PerformanceInformation {
        /// `cb`.
        pub cb: u32 = 0 | 0,
        /// The hole before `CommitTotal`.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        pub commit_total: crate::Ptr = 8 | 4,
        pub commit_limit: crate::Ptr = 16 | 8,
        pub commit_peak: crate::Ptr = 24 | 12,
        pub physical_total: crate::Ptr = 32 | 16,
        pub physical_available: crate::Ptr = 40 | 20,
        pub system_cache: crate::Ptr = 48 | 24,
        pub kernel_total: crate::Ptr = 56 | 28,
        pub kernel_paged: crate::Ptr = 64 | 32,
        pub kernel_nonpaged: crate::Ptr = 72 | 36,
        /// `PageSize`, in bytes.
        pub page_size: crate::Ptr = 80 | 40,
        pub handle_count: u32 = 88 | 44,
        pub process_count: u32 = 92 | 48,
        pub thread_count: u32 = 96 | 52,
        /// The tail padding.
        pub _pad1: [u8; crate::pick(4, 0)] = 100 | 56,
    }
}

crate::abi_struct! {
    #[layout(size = 256, x86 = 0xB8, no_padding, plain)]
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
        pub next_entry_offset: u32 = 0 | 0x0,
        pub number_of_threads: u32 = 4 | 0x4,
        pub working_set_private_size: u64 = 8 | 0x8,
        pub hard_fault_count: u32 = 16 | 0x10,
        pub number_of_threads_high_watermark: u32 = 20 | 0x14,
        pub cycle_time: u64 = 24 | 0x18,
        pub create_time: u64 = 32 | 0x20,
        pub user_time: u64 = 40 | 0x28,
        pub kernel_time: u64 = 48 | 0x30,
        /// The image's base name; empty for the idle process.
        pub image_name: super::UnicodeString = 56 | 0x38,
        /// `KPRIORITY BasePriority`.
        pub base_priority: i32 = 72 | 0x40,
        /// The hole before `UniqueProcessId`.
        pub _pad0: [u8; crate::pick(4, 0)] = 76 | 0x44,
        pub unique_process_id: crate::SPtr = 80 | 0x44,
        pub inherited_from_unique_process_id: crate::SPtr = 88 | 0x48,
        pub handle_count: u32 = 96 | 0x4C,
        pub session_id: u32 = 100 | 0x50,
        pub unique_process_key: crate::Ptr = 104 | 0x54,
        pub peak_virtual_size: crate::Ptr = 112 | 0x58,
        pub virtual_size: crate::Ptr = 120 | 0x5C,
        pub page_fault_count: u32 = 128 | 0x60,
        /// The hole before `PeakWorkingSetSize`.
        pub _pad1: [u8; crate::pick(4, 0)] = 132 | 0x64,
        pub peak_working_set_size: crate::Ptr = 136 | 0x64,
        pub working_set_size: crate::Ptr = 144 | 0x68,
        pub quota_peak_paged_pool_usage: crate::Ptr = 152 | 0x6C,
        pub quota_paged_pool_usage: crate::Ptr = 160 | 0x70,
        pub quota_peak_non_paged_pool_usage: crate::Ptr = 168 | 0x74,
        pub quota_non_paged_pool_usage: crate::Ptr = 176 | 0x78,
        pub pagefile_usage: crate::Ptr = 184 | 0x7C,
        pub peak_pagefile_usage: crate::Ptr = 192 | 0x80,
        pub private_page_count: crate::Ptr = 200 | 0x84,
        /// `ReadOperationCount` to `OtherTransferCount`.
        pub io_counters: [u64; 6] = 208 | 0x88,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x40, no_padding, plain)]
    /// `SYSTEM_THREAD_INFORMATION` (`winternl.h`/phnt `ntexapi.h`, x64,
    /// inferred): one thread of a [`SystemProcessInformation`] entry (D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemThreadInformation {
        pub kernel_time: u64 = 0 | 0x0,
        pub user_time: u64 = 8 | 0x8,
        pub create_time: u64 = 16 | 0x10,
        pub wait_time: u32 = 24 | 0x18,
        /// The hole before `StartAddress`.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x1C,
        pub start_address: crate::Ptr = 32 | 0x1C,
        pub client_id: ClientId = 40 | 0x20,
        /// `KPRIORITY Priority`: the dynamic priority.
        pub priority: i32 = 56 | 0x28,
        /// `KPRIORITY BasePriority`.
        pub base_priority: i32 = 60 | 0x2C,
        pub context_switches: u32 = 64 | 0x30,
        /// `KTHREAD_STATE`.
        pub thread_state: u32 = 68 | 0x34,
        /// `KWAIT_REASON`.
        pub wait_reason: u32 = 72 | 0x38,
        /// The tail padding.
        pub _pad1: u32 = 76 | 0x3C,
    }
}

crate::abi_struct! {
    #[layout(size = 568, x86 = 0x22C, no_padding, plain)]
    /// `PROCESSENTRY32W` (`tlhelp32.h`): one process of a Toolhelp snapshot
    /// (D832). kernel32 `toolhelp.rs` copies it out to the caller's.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ProcessEntry32W {
        /// `dwSize`.
        pub size: u32 = 0 | 0x0,
        /// `cntUsage`: 0 (Learn: no longer used).
        pub cnt_usage: u32 = 4 | 0x4,
        pub process_id: u32 = 8 | 0x8,
        /// The hole before `th32DefaultHeapID`.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        /// `th32DefaultHeapID`: 0.
        pub default_heap_id: crate::Ptr = 16 | 0xC,
        /// `th32ModuleID`: 0.
        pub module_id: u32 = 24 | 0x10,
        pub cnt_threads: u32 = 28 | 0x14,
        pub parent_process_id: u32 = 32 | 0x18,
        /// `LONG pcPriClassBase`.
        pub pri_class_base: i32 = 36 | 0x1C,
        /// `dwFlags`: 0.
        pub flags: u32 = 40 | 0x20,
        /// `szExeFile`: `MAX_PATH` units, the base name, NUL-terminated.
        pub exe_file: [u16; 260] = 44 | 0x24,
        /// The tail padding.
        pub _pad1: [u8; crate::pick(4, 0)] = 564 | 0x22C,
    }
}

crate::abi_struct! {
    #[layout(size = 304, x86 = 0x128, no_padding, plain)]
    /// `PROCESSENTRY32` (`tlhelp32.h`): [`ProcessEntry32W`] with a `CHAR`
    /// name (D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ProcessEntry32A {
        pub size: u32 = 0 | 0x0,
        pub cnt_usage: u32 = 4 | 0x4,
        pub process_id: u32 = 8 | 0x8,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        pub default_heap_id: crate::Ptr = 16 | 0xC,
        pub module_id: u32 = 24 | 0x10,
        pub cnt_threads: u32 = 28 | 0x14,
        pub parent_process_id: u32 = 32 | 0x18,
        pub pri_class_base: i32 = 36 | 0x1C,
        pub flags: u32 = 40 | 0x20,
        /// `szExeFile`: `MAX_PATH` bytes in the ANSI code page.
        pub exe_file: [u8; 260] = 44 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 28, x86 = 0x1C, no_padding, plain)]
    /// `THREADENTRY32` (`tlhelp32.h`): one thread of a Toolhelp snapshot
    /// (D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ThreadEntry32 {
        /// `dwSize`.
        pub size: u32 = 0 | 0x0,
        /// `cntUsage`: 0.
        pub cnt_usage: u32 = 4 | 0x4,
        pub thread_id: u32 = 8 | 0x8,
        pub owner_process_id: u32 = 12 | 0xC,
        /// `LONG tpBasePri`.
        pub base_pri: i32 = 16 | 0x10,
        /// `LONG tpDeltaPri`: 0 (Learn: no longer used).
        pub delta_pri: i32 = 20 | 0x14,
        /// `dwFlags`: 0.
        pub flags: u32 = 24 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 24, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` (`winnt.h`, x64):
    /// `GetLogicalProcessorInformation`'s record (D832), its union as the
    /// `ULONGLONG Reserved[2]` member. The other members are the
    /// `LogicalProcessor*Information` records below.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemLogicalProcessorInformation {
        pub processor_mask: crate::Ptr = 0 | 0,
        pub relationship: u32 = 8 | 4,
        /// The hole before the union.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 8,
        pub reserved: [u64; 2] = 16 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` with its `ProcessorCore`
    /// member (`RelationProcessorCore`, `RelationProcessorPackage`, D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogicalProcessorCoreInformation {
        pub processor_mask: crate::Ptr = 0 | 0x0,
        pub relationship: u32 = 8 | 0x4,
        pub _pad0: u32 = 12 | 0x8,
        /// `ProcessorCore.Flags`.
        pub flags: u8 = 16 | 0xC,
        pub _rest: [u8; crate::pick(15, 11)] = 17 | 0xD,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 24, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` with its `NumaNode` member
    /// (`RelationNumaNode`, D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogicalProcessorNumaInformation {
        pub processor_mask: crate::Ptr = 0 | 0,
        pub relationship: u32 = 8 | 4,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 8,
        /// `NumaNode.NodeNumber`.
        pub node_number: u32 = 16 | 8,
        pub _rest: [u32; 3] = 20 | 12,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` with its `CACHE_DESCRIPTOR`
    /// member (`RelationCache`, D832).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogicalProcessorCacheInformation {
        pub processor_mask: crate::Ptr = 0 | 0x0,
        pub relationship: u32 = 8 | 0x4,
        pub _pad0: u32 = 12 | 0x8,
        pub level: u8 = 16 | 0xC,
        pub associativity: u8 = 17 | 0xD,
        pub line_size: u16 = 18 | 0xE,
        pub cache_size: u32 = 20 | 0x10,
        /// `PROCESSOR_CACHE_TYPE`.
        pub cache_type: u32 = 24 | 0x14,
        pub _rest: [u8; crate::pick(4, 0)] = 28 | 0x18,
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
    #[layout(size = 48, x86 = 44, no_padding, plain)]
    /// A `RelationProcessorCore`, `RelationProcessorPackage`,
    /// `RelationProcessorDie` or `RelationProcessorModule` record:
    /// `PROCESSOR_RELATIONSHIP` with one `GROUP_AFFINITY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessorRelationship {
        /// `Relationship`.
        pub relationship: u32 = 0 | 0,
        /// `Size`: 48.
        pub size: u32 = 4 | 4,
        /// `Flags`: `LTP_PC_SMT` (1) for a core with more than one logical
        /// processor; 0 otherwise and for a package.
        pub flags: u8 = 8 | 8,
        /// `EfficiencyClass`: a core's; 0 for a package (Learn).
        pub efficiency_class: u8 = 9 | 9,
        pub reserved: [u8; 20] = 10 | 10,
        /// `GroupCount`: 1.
        pub group_count: u16 = 30 | 30,
        pub mask: crate::Ptr = 32 | 32,
        pub group: u16 = 40 | 36,
        pub mask_reserved: [u16; 3] = 42 | 38,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 44, no_padding, plain)]
    /// A `RelationNumaNode` or `RelationNumaNodeEx` record:
    /// `NUMA_NODE_RELATIONSHIP` with one `GROUP_AFFINITY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NumaNodeRelationship {
        pub relationship: u32 = 0 | 0,
        /// `Size`: 48.
        pub size: u32 = 4 | 4,
        pub node_number: u32 = 8 | 8,
        pub reserved: [u8; 18] = 12 | 12,
        /// `GroupCount`: 1 (inferred for `RelationNumaNode`).
        pub group_count: u16 = 30 | 30,
        pub mask: crate::Ptr = 32 | 32,
        pub group: u16 = 40 | 36,
        pub mask_reserved: [u16; 3] = 42 | 38,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 52, no_padding, plain)]
    /// A `RelationCache` record: `CACHE_RELATIONSHIP` with one
    /// `GROUP_AFFINITY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CacheRelationship {
        pub relationship: u32 = 0 | 0,
        /// `Size`: 56.
        pub size: u32 = 4 | 4,
        pub level: u8 = 8 | 8,
        /// `Associativity`: `CACHE_FULLY_ASSOCIATIVE` is 0xFF.
        pub associativity: u8 = 9 | 9,
        pub line_size: u16 = 10 | 10,
        pub cache_size: u32 = 12 | 12,
        /// `Type`: `PROCESSOR_CACHE_TYPE` (unified 0, instruction 1, data
        /// 2, trace 3).
        pub cache_type: u32 = 16 | 16,
        pub reserved: [u8; 18] = 20 | 20,
        /// `GroupCount`: 1.
        pub group_count: u16 = 38 | 38,
        pub mask: crate::Ptr = 40 | 40,
        pub group: u16 = 48 | 44,
        pub mask_reserved: [u16; 3] = 50 | 46,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 76, no_padding, plain)]
    /// A `RelationGroup` record: `GROUP_RELATIONSHIP` with one
    /// `PROCESSOR_GROUP_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GroupRelationship {
        pub relationship: u32 = 0 | 0,
        /// `Size`: 80 (76).
        pub size: u32 = 4 | 4,
        pub maximum_group_count: u16 = 8 | 8,
        pub active_group_count: u16 = 10 | 10,
        pub reserved: [u8; 20] = 12 | 12,
        /// `GroupInfo[0].MaximumProcessorCount`.
        pub maximum_processor_count: u8 = 32 | 32,
        /// `GroupInfo[0].ActiveProcessorCount`.
        pub active_processor_count: u8 = 33 | 33,
        pub info_reserved: [u8; 32] = 34 | 34,
        pub info_reserved2: [u8; 6] = 66 | 66,
        /// `GroupInfo[0].ActiveProcessorMask`.
        pub active_processor_mask: crate::Ptr = 72 | 72,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `SYSTEM_CPU_SET_INFORMATION` (`winnt.h`, Learn) of type
    /// `CpuSetInformation`: one per logical processor. Written by nt-layer
    /// `topology.rs`; read by kernelbase `cpuset.rs` (the ids).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemCpuSetInformation {
        /// `Size`: 32.
        pub size: u32 = 0 | 0x0,
        /// `Type`: `CpuSetInformation` (0).
        pub kind: u32 = 4 | 0x4,
        pub id: u32 = 8 | 0x8,
        pub group: u16 = 12 | 0xC,
        pub logical_processor_index: u8 = 14 | 0xE,
        pub core_index: u8 = 15 | 0xF,
        pub last_level_cache_index: u8 = 16 | 0x10,
        pub numa_node_index: u8 = 17 | 0x11,
        pub efficiency_class: u8 = 18 | 0x12,
        /// `AllFlags`: parked, allocated, allocated to the target process,
        /// real time.
        pub all_flags: u8 = 19 | 0x13,
        /// `Reserved` / `SchedulingClass`.
        pub reserved: u32 = 20 | 0x14,
        pub allocation_tag: u64 = 24 | 0x18,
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
    #[layout(size = 256, x86 = 0x80, no_padding, plain)]
    /// `SecurityFunctionTableW` / `SecurityFunctionTableA` (Learn,
    /// `SECURITY_FUNCTION_TABLE_W`, `sspi.h`), version 5: `dwVersion` and
    /// the dispatch table's 31 pointers, the same layout for both
    /// character sets. The `reserved` slots are not functions. Filled by
    /// minwine's secur32.dll.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SecurityFunctionTable {
        pub version: u32 = 0 | 0x0,
        pub version_pad: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub enumerate_security_packages: crate::Ptr = 8 | 0x4,
        pub query_credentials_attributes: crate::Ptr = 16 | 0x8,
        pub acquire_credentials_handle: crate::Ptr = 24 | 0xc,
        pub free_credentials_handle: crate::Ptr = 32 | 0x10,
        pub reserved2: crate::Ptr = 40 | 0x14,
        pub initialize_security_context: crate::Ptr = 48 | 0x18,
        pub accept_security_context: crate::Ptr = 56 | 0x1c,
        pub complete_auth_token: crate::Ptr = 64 | 0x20,
        pub delete_security_context: crate::Ptr = 72 | 0x24,
        pub apply_control_token: crate::Ptr = 80 | 0x28,
        pub query_context_attributes: crate::Ptr = 88 | 0x2c,
        pub impersonate_security_context: crate::Ptr = 96 | 0x30,
        pub revert_security_context: crate::Ptr = 104 | 0x34,
        pub make_signature: crate::Ptr = 112 | 0x38,
        pub verify_signature: crate::Ptr = 120 | 0x3c,
        pub free_context_buffer: crate::Ptr = 128 | 0x40,
        pub query_security_package_info: crate::Ptr = 136 | 0x44,
        pub reserved3: crate::Ptr = 144 | 0x48,
        pub reserved4: crate::Ptr = 152 | 0x4c,
        pub export_security_context: crate::Ptr = 160 | 0x50,
        pub import_security_context: crate::Ptr = 168 | 0x54,
        pub add_credentials: crate::Ptr = 176 | 0x58,
        pub reserved8: crate::Ptr = 184 | 0x5c,
        pub query_security_context_token: crate::Ptr = 192 | 0x60,
        pub encrypt_message: crate::Ptr = 200 | 0x64,
        pub decrypt_message: crate::Ptr = 208 | 0x68,
        /// Version 2 and later.
        pub set_context_attributes: crate::Ptr = 216 | 0x6c,
        /// Version 3 and later.
        pub set_credentials_attributes: crate::Ptr = 224 | 0x70,
        /// Version 4 and later.
        pub change_account_password: crate::Ptr = 232 | 0x74,
        /// Version 5 and later.
        pub query_context_attributes_ex: crate::Ptr = 240 | 0x78,
        pub query_credentials_attributes_ex: crate::Ptr = 248 | 0x7c,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `PROCESS_HEAP_ENTRY` (`minwinbase.h`), what `HeapWalk` fills in: the
    /// `Region` arm of its union, whose fields an entry with
    /// `PROCESS_HEAP_REGION` has. The `Block` arm is `HANDLE hMem` over the
    /// first two and three reserved `DWORD`s.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessHeapEntry {
        /// `PVOID lpData`.
        pub data: crate::Ptr = 0 | 0,
        /// `DWORD cbData`.
        pub cb_data: u32 = 8 | 4,
        /// `BYTE cbOverhead`.
        pub cb_overhead: u8 = 12 | 8,
        /// `BYTE iRegionIndex`.
        pub region_index: u8 = 13 | 9,
        /// `WORD wFlags`: the constants below.
        pub flags: u16 = 14 | 0xA,
        /// `Region.dwCommittedSize`.
        pub committed_size: u32 = 16 | 0xC,
        /// `Region.dwUnCommittedSize`.
        pub uncommitted_size: u32 = 20 | 0x10,
        /// `Region.lpFirstBlock`.
        pub first_block: crate::Ptr = 24 | 0x14,
        /// `Region.lpLastBlock`: the end of the region's blocks.
        pub last_block: crate::Ptr = 32 | 0x18,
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
    #[layout(size = 568, x86 = 548, plain)]
    /// `MODULEENTRY32` (`tlhelp32.h`), the ANSI form of [`ModuleEntry32W`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ModuleEntry32A {
        pub size: u32 = 0 | 0,
        pub module_id: u32 = 4 | 4,
        pub process_id: u32 = 8 | 8,
        pub glblcnt_usage: u32 = 12 | 12,
        pub proccnt_usage: u32 = 16 | 16,
        pub mod_base_addr: crate::Ptr = 24 | 20,
        pub mod_base_size: u32 = 32 | 24,
        pub h_module: crate::Ptr = 40 | 28,
        pub module: [u8; 256] = 48 | 32,
        pub exe_path: [u8; 260] = 304 | 288,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 16, plain)]
    /// `HEAPLIST32` (`tlhelp32.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HeapList32 {
        pub size: crate::Ptr = 0 | 0,
        pub process_id: u32 = 8 | 4,
        pub heap_id: crate::Ptr = 16 | 8,
        pub flags: u32 = 24 | 12,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 36, no_padding, plain)]
    /// `HEAPENTRY32` (`tlhelp32.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HeapEntry32 {
        pub size: crate::Ptr = 0 | 0,
        pub handle: crate::Ptr = 8 | 4,
        pub address: crate::Ptr = 16 | 8,
        pub block_size: crate::Ptr = 24 | 12,
        pub flags: u32 = 32 | 16,
        pub lock_count: u32 = 36 | 20,
        /// "Reserved; do not use or alter": here the block's index in its
        /// heap.
        pub reserved: u32 = 40 | 24,
        pub process_id: u32 = 44 | 28,
        pub heap_id: crate::Ptr = 48 | 32,
    }
}
