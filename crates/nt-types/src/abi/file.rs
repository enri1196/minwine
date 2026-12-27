//! The NT file buffers several sides build and read (phnt `ntioapi.h`,
//! x64): what `FSCTL_PIPE_PEEK` writes and `FSCTL_PIPE_WAIT` reads, the
//! `FILE_RENAME_INFORMATION` that `NtSetInformationFile` takes, and the
//! file, directory, volume, pipe, FSCTL and change-notification classes
//! (part 2's §H unit 7).
//!
//! Each struct is the fixed part, up to the variable-length array that
//! ends the SDK's struct (`Data[1]`, `Name[1]`, `FileName[1]`): its size is
//! that array's offset, where the data or the name starts. The offsets are
//! literals from phnt, cross-checked against the constants they replace
//! (`file::pipe::PEEK_HEADER` 16 and `WAIT_HEADER` 14, and the retired
//! `layout::file_rename_information`) and the offsets the readers and
//! writers used (named at each struct). Both sides use these structs:
//! kernelbase (`PeekNamedPipe`, `WaitNamedPipeW`, `SetFileInformationByHandle`,
//! `MoveFileWithProgressW`) and nt-layer (`pipes.rs` `fs_control`, `named.rs`
//! `prepare_wait`, `files.rs` `set_information`).

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `FILE_PIPE_PEEK_BUFFER` up to `Data`, which follows at 16 (the
    /// peeked bytes); the SDK's `sizeof` is 20. Today: written by nt-layer
    /// `pipes.rs` `fs_control` (the four `ULONG`s in order, then the data);
    /// read by kernelbase `PeekNamedPipe` (`ReadDataAvailable` at 4,
    /// `MessageLength` at 12, the data at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FilePipePeekBuffer {
        pub named_pipe_state: u32 = 0 | 0x0,
        pub read_data_available: u32 = 4 | 0x4,
        pub number_of_messages: u32 = 8 | 0x8,
        pub message_length: u32 = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 14, x86 = 0xE, no_padding, plain)]
    /// `FILE_PIPE_WAIT_FOR_BUFFER` up to `Name`, which follows at 14
    /// (`NameLength` bytes, no NUL); the SDK's `sizeof` is 16. Packed to 2,
    /// `Name`'s alignment, so the struct ends where the name starts. Today:
    /// written by kernelbase `WaitNamedPipeW` (`Timeout` 0, `NameLength` 8,
    /// `TimeoutSpecified` as a `u16` at 12, so 13 was zero, the name at 14);
    /// read by nt-layer `named.rs` `prepare_wait` (0, 8, the byte at 12,
    /// the name at 14).
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FilePipeWaitForBuffer {
        /// `LARGE_INTEGER Timeout`: relative (negative), in 100 ns units.
        pub timeout: i64 = 0 | 0x0,
        /// The name's length in bytes.
        pub name_length: u32 = 8 | 0x8,
        /// `BOOLEAN TimeoutSpecified`.
        pub timeout_specified: u8 = 12 | 0xC,
        /// The byte before `Name`; zero.
        pub _pad: u8 = 13 | 0xD,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 12, no_padding, plain)]
    /// `FILE_RENAME_INFORMATION` up to `FileName`, which follows at 20
    /// (`FileNameLength` bytes, no NUL); the SDK's `sizeof` is 24. The
    /// Win32 `FILE_RENAME_INFO` (`winbase.h`) has the same layout. Packed
    /// to 2, `FileName`'s alignment, so the struct ends where the name
    /// starts (the hole at 4 is a named field). Checked against
    /// `layout::file_rename_information` (`FLAGS` 0, `ROOT_DIRECTORY` 8,
    /// `FILE_NAME_LENGTH` 16, `FILE_NAME` 20), which it replaced.
    /// Today: written by kernelbase `MoveFileWithProgressW` (20 zeroed
    /// bytes, `ReplaceIfExists` as a byte at 0, the length at 16, the name
    /// at 20) and `SetFileInformationByHandle` (the program's first 16
    /// bytes, the NT name's length at 16, the name at 20); read by nt-layer
    /// `files.rs` `set_information` (the byte at 0 or the `ULONG` at 0, 8,
    /// 16, the name at 20).
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileRenameInformation {
        /// `union { BOOLEAN ReplaceIfExists; ULONG Flags; }`:
        /// `FileRenameInformation` reads the low byte,
        /// `FileRenameInformationEx` the `ULONG` (`FILE_RENAME_*`).
        pub flags: u32 = 0 | 0,
        /// The hole before `RootDirectory`.
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 4,
        pub root_directory: crate::SPtr = 8 | 4,
        /// The name's length in bytes.
        pub file_name_length: u32 = 16 | 8,
    }
}

// The information classes of `NtQueryInformationFile`,
// `NtSetInformationFile`, `NtQueryDirectoryFile` and
// `NtQueryVolumeInformationFile` (part 2's §H unit 7). nt-layer `files.rs`
// and `pipes.rs` build them (each class zeroed, then its fields: what a
// whole-struct write gives, holes zero); kernelbase `find.rs` and runtime
// `client.rs` read the ones named at each struct. Times are FILETIME
// ticks (`LARGE_INTEGER`).

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `FILE_BASIC_INFORMATION`. It replaces `layout::file_basic_information`
    /// (`CREATION_TIME` 0, `LAST_ACCESS_TIME` 8, `LAST_WRITE_TIME` 16,
    /// `CHANGE_TIME` 24, `FILE_ATTRIBUTES` 32, size 40); asserted against it
    /// before it went. Written by nt-layer `files.rs` `basic` and `pipes.rs`
    /// `query_end`; read by nt-layer `files.rs` `set_information`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileBasicInformation {
        pub creation_time: i64 = 0,
        pub last_access_time: i64 = 8,
        pub last_write_time: i64 = 16,
        pub change_time: i64 = 24,
        pub file_attributes: u32 = 32,
        /// The tail padding; zero.
        pub _pad: u32 = 36,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `FILE_STANDARD_INFORMATION`. It replaces
    /// `layout::file_standard_information` (`ALLOCATION_SIZE` 0,
    /// `END_OF_FILE` 8, `NUMBER_OF_LINKS` 16, `DELETE_PENDING` 20,
    /// `DIRECTORY` 21, size 24); asserted against it before it went.
    /// Written by nt-layer `files.rs` `standard`, `device_query` and
    /// `pipes.rs` `query_end`; read by runtime `client.rs` (`EndOfFile`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileStandardInformation {
        pub allocation_size: i64 = 0,
        pub end_of_file: i64 = 8,
        pub number_of_links: u32 = 16,
        /// `BOOLEAN DeletePending`.
        pub delete_pending: u8 = 20,
        /// `BOOLEAN Directory`.
        pub directory: u8 = 21,
        /// The tail padding; zero.
        pub _pad: [u8; 2] = 22,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `FILE_NETWORK_OPEN_INFORMATION`. It replaces
    /// `layout::file_network_open_information` (the four times 0 to 24,
    /// `ALLOCATION_SIZE` 32, `END_OF_FILE` 40, `FILE_ATTRIBUTES` 48, size
    /// 56); asserted against it before it went. Written by nt-layer
    /// `files.rs` `network_open`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileNetworkOpenInformation {
        pub creation_time: i64 = 0,
        pub last_access_time: i64 = 8,
        pub last_write_time: i64 = 16,
        pub change_time: i64 = 24,
        pub allocation_size: i64 = 32,
        pub end_of_file: i64 = 40,
        pub file_attributes: u32 = 48,
        /// The tail padding; zero.
        pub _pad: u32 = 52,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `FILE_NAME_INFORMATION` up to `FileName`, which follows at 4
    /// (`FileNameLength` bytes, no NUL); the SDK's `sizeof` is 8. Also
    /// `FileNormalizedNameInformation`'s, and the tail of
    /// [`FileAllInformation`]. Written by nt-layer `files.rs`
    /// `query_information` (`with_name`, the length at 0, the name at 4)
    /// and `pipes.rs` `query_end` (an anonymous pipe: length 0).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileNameInformation {
        /// The name's length in bytes.
        pub file_name_length: u32 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 100, no_padding, plain)]
    /// `FILE_ALL_INFORMATION` up to `NameInformation.FileName`, which
    /// follows at 100; the SDK's `sizeof` is 104. Packed to 4, the name's
    /// `ULONG` alignment, so the struct ends where the name starts. It
    /// replaces `layout::file_all_information` (`BASIC` 0, `STANDARD` 40,
    /// `INTERNAL` 64, `EA` 72, `ACCESS` 76, `POSITION` 80, `MODE` 88,
    /// `ALIGNMENT` 92, `NAME` 96, `FIXED_SIZE` 100); asserted against it
    /// before it went. Written by nt-layer `files.rs` `query_information`
    /// (the name after it through `with_name`). The SDK's members are
    /// structs of one field each; the scalar ones are that field here.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileAllInformation {
        pub basic_information: FileBasicInformation = 0,
        pub standard_information: FileStandardInformation = 40,
        /// `FILE_INTERNAL_INFORMATION.IndexNumber`.
        pub internal_information: u64 = 64,
        /// `FILE_EA_INFORMATION.EaSize`.
        pub ea_information: u32 = 72,
        /// `FILE_ACCESS_INFORMATION.AccessFlags`.
        pub access_information: u32 = 76,
        /// `FILE_POSITION_INFORMATION.CurrentByteOffset`.
        pub position_information: i64 = 80,
        /// `FILE_MODE_INFORMATION.Mode`.
        pub mode_information: u32 = 88,
        /// `FILE_ALIGNMENT_INFORMATION.AlignmentRequirement`.
        pub alignment_information: u32 = 92,
        pub name_information: FileNameInformation = 96,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `FILE_ATTRIBUTE_TAG_INFORMATION`. Written by nt-layer `files.rs`
    /// (`query_information`, `std_query`: the attributes, tag 0).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileAttributeTagInformation {
        pub file_attributes: u32 = 0,
        pub reparse_tag: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `FILE_ID_INFORMATION`. Written by nt-layer `files.rs`
    /// `query_information` (the serial at 0 as a `u64`, the 64-bit id in the
    /// low half of `FileId` at 8, the rest zero).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileIdInformation {
        pub volume_serial_number: u64 = 0,
        /// `FILE_ID_128 FileId`: 16 bytes, little-endian.
        pub file_id: [u8; 16] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `FILE_COMPLETION_INFORMATION` (`NtSetInformationFile`). It replaces
    /// `sync::io_completion::FILE_COMPLETION_INFORMATION_SIZE` (16). Written
    /// by kernelbase `iocp.rs` `CreateIoCompletionPort`; read by nt-layer
    /// `files.rs` `set_information` (the port at 0, the key at 8).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileCompletionInformation {
        /// `HANDLE Port`.
        pub port: crate::SPtr = 0 | 0x0,
        /// `PVOID Key`.
        pub key: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding, plain)]
    /// `FILE_STREAM_INFORMATION` up to `StreamName`, which follows at 24
    /// (`StreamNameLength` bytes); entries are 8-byte aligned and chained by
    /// `NextEntryOffset`. The SDK's `sizeof`, the smallest buffer the class
    /// takes, is 32. It replaces `layout::file_stream_information`
    /// (`NEXT_ENTRY_OFFSET` 0, `STREAM_NAME_LENGTH` 4, `STREAM_SIZE` 8,
    /// `STREAM_ALLOCATION_SIZE` 16, `STREAM_NAME` 24, `SIZE` 32); asserted
    /// against it before it went. Written by nt-layer `files.rs` `streams`;
    /// read by kernelbase `find.rs` `next_stream`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileStreamInformation {
        pub next_entry_offset: u32 = 0 | 0x0,
        pub stream_name_length: u32 = 4 | 0x4,
        pub stream_size: i64 = 8 | 0x8,
        pub stream_allocation_size: i64 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x40, no_padding, plain)]
    /// `FILE_DIRECTORY_INFORMATION` up to `FileName`, which follows at 64;
    /// the other directory classes start with these fields. Entries are
    /// 8-byte aligned and chained by `NextEntryOffset`. With the classes
    /// below it replaces `layout::file_directory_information`
    /// (`NEXT_ENTRY_OFFSET` 0, `FILE_INDEX` 4, the four times 8 to 32,
    /// `END_OF_FILE` 40, `ALLOCATION_SIZE` 48, `FILE_ATTRIBUTES` 56,
    /// `FILE_NAME_LENGTH` 60, `NAME_DIRECTORY` 64); asserted against it
    /// before it went. Written by nt-layer `files.rs` `dir_entry`; read by
    /// kernelbase `find.rs` `fill` and `next` (the full and both classes,
    /// through this head).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileDirectoryInformation {
        pub next_entry_offset: u32 = 0 | 0x0,
        pub file_index: u32 = 4 | 0x4,
        pub creation_time: i64 = 8 | 0x8,
        pub last_access_time: i64 = 16 | 0x10,
        pub last_write_time: i64 = 24 | 0x18,
        pub change_time: i64 = 32 | 0x20,
        pub end_of_file: i64 = 40 | 0x28,
        pub allocation_size: i64 = 48 | 0x30,
        pub file_attributes: u32 = 56 | 0x38,
        /// The name's length in bytes.
        pub file_name_length: u32 = 60 | 0x3C,
    }
}

crate::abi_struct! {
    #[layout(size = 68, x86 = 0x44, no_padding, plain)]
    /// `FILE_FULL_DIR_INFORMATION` up to `FileName`, which follows at 68
    /// (`NAME_FULL`, `EA_SIZE` 64); packed to 4 so the struct ends there.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileFullDirInformation {
        pub dir: FileDirectoryInformation = 0 | 0x0,
        pub ea_size: u32 = 64 | 0x40,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0x14, no_padding, plain)]
    /// `REPARSE_DATA_BUFFER` of `IO_REPARSE_TAG_SYMLINK` up to `PathBuffer`,
    /// which follows at 20 (D833). Offsets and lengths are in bytes, the
    /// offsets from `PathBuffer`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SymlinkReparseHeader {
        pub tag: u32 = 0 | 0x0,
        pub data_length: u16 = 4 | 0x4,
        pub reserved: u16 = 6 | 0x6,
        pub substitute_name_offset: u16 = 8 | 0x8,
        pub substitute_name_length: u16 = 10 | 0xA,
        pub print_name_offset: u16 = 12 | 0xC,
        pub print_name_length: u16 = 14 | 0xE,
        pub flags: u32 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// `FILE_ID_FULL_DIR_INFORMATION` up to `FileName`, which follows at 80
    /// (`NAME_ID_FULL`, `FILE_ID_FULL` 72).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileIdFullDirInformation {
        pub dir: FileDirectoryInformation = 0,
        pub ea_size: u32 = 64,
        /// The hole before `FileId`; zero.
        pub _pad: u32 = 68,
        /// `LARGE_INTEGER FileId`.
        pub file_id: i64 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 94, x86 = 0x5E, no_padding, plain)]
    /// `FILE_BOTH_DIR_INFORMATION` up to `FileName`, which follows at 94
    /// (`NAME_BOTH`, `SHORT_NAME_LENGTH` 68, `SHORT_NAME` 70); packed to 2
    /// so the struct ends there.
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileBothDirInformation {
        pub dir: FileDirectoryInformation = 0 | 0x0,
        pub ea_size: u32 = 64 | 0x40,
        /// `CCHAR ShortNameLength`, in bytes.
        pub short_name_length: u8 = 68 | 0x44,
        /// The byte before `ShortName`; zero.
        pub _pad: u8 = 69 | 0x45,
        pub short_name: [u16; 12] = 70 | 0x46,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `FILE_ID_BOTH_DIR_INFORMATION` up to `FileName`, which follows at
    /// 104 (`NAME_ID_BOTH`, `FILE_ID_BOTH` 96).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileIdBothDirInformation {
        pub dir: FileDirectoryInformation = 0,
        pub ea_size: u32 = 64,
        pub short_name_length: u8 = 68,
        /// The byte before `ShortName`; zero.
        pub _pad0: u8 = 69,
        pub short_name: [u16; 12] = 70,
        /// The hole before `FileId`; zero.
        pub _pad1: u16 = 94,
        /// `LARGE_INTEGER FileId`.
        pub file_id: i64 = 96,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `FILE_NAMES_INFORMATION` up to `FileName`, which follows at 12
    /// (`NAMES_FILE_NAME_LENGTH` 8, `NAME_NAMES` 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileNamesInformation {
        pub next_entry_offset: u32 = 0,
        pub file_index: u32 = 4,
        /// The name's length in bytes.
        pub file_name_length: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 18, no_padding, plain)]
    /// `FILE_FS_VOLUME_INFORMATION` up to `VolumeLabel`, which follows at
    /// 18; the SDK's `sizeof` is 24. Packed to 2 so the struct ends there.
    /// It replaces `layout::file_fs_volume_information`
    /// (`VOLUME_CREATION_TIME` 0, `VOLUME_SERIAL_NUMBER` 8,
    /// `VOLUME_LABEL_LENGTH` 12, `SUPPORTS_OBJECTS` 16, `VOLUME_LABEL` 18);
    /// asserted against it before it went. Written by nt-layer `files.rs`
    /// `query_volume`, with the label after it (D1304).
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileFsVolumeInformation {
        pub volume_creation_time: i64 = 0,
        pub volume_serial_number: u32 = 8,
        pub volume_label_length: u32 = 12,
        /// `BOOLEAN SupportsObjects`.
        pub supports_objects: u8 = 16,
        /// The byte before `VolumeLabel`; zero.
        pub _pad: u8 = 17,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `FILE_FS_SIZE_INFORMATION`. It replaces
    /// `layout::file_fs_size_information` (0, 8, 16, 20, size 24); asserted
    /// against it before it went. Written by nt-layer `files.rs`
    /// `query_volume`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileFsSizeInformation {
        pub total_allocation_units: i64 = 0,
        pub available_allocation_units: i64 = 8,
        pub sectors_per_allocation_unit: u32 = 16,
        pub bytes_per_sector: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `FILE_FS_FULL_SIZE_INFORMATION`. It replaces
    /// `layout::file_fs_full_size_information` (0, 8, 16, 24, 28, size 32);
    /// asserted against it before it went. Written by nt-layer `files.rs`
    /// `query_volume`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileFsFullSizeInformation {
        pub total_allocation_units: i64 = 0,
        pub caller_available_allocation_units: i64 = 8,
        pub actual_available_allocation_units: i64 = 16,
        pub sectors_per_allocation_unit: u32 = 24,
        pub bytes_per_sector: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `FILE_FS_DEVICE_INFORMATION`. It replaces
    /// `layout::file_fs_device_information` (`DEVICE_TYPE` 0,
    /// `CHARACTERISTICS` 4, size 8); asserted against it before it went.
    /// Written by nt-layer `files.rs` `query_volume`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileFsDeviceInformation {
        /// `DEVICE_TYPE DeviceType` (`FILE_DEVICE_*`).
        pub device_type: u32 = 0,
        pub characteristics: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `FILE_FS_ATTRIBUTE_INFORMATION` up to `FileSystemName`, which
    /// follows at 12; the SDK's `sizeof` is 16. It replaces
    /// `layout::file_fs_attribute_information` (`FILE_SYSTEM_ATTRIBUTES` 0,
    /// `MAXIMUM_COMPONENT_NAME_LENGTH` 4, `FILE_SYSTEM_NAME_LENGTH` 8,
    /// `FILE_SYSTEM_NAME` 12); asserted against it before it went. Written
    /// by nt-layer `files.rs` `query_volume` (the name after it through
    /// `with_name`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileFsAttributeInformation {
        pub file_system_attributes: u32 = 0,
        /// `LONG MaximumComponentNameLength`.
        pub maximum_component_name_length: i32 = 4,
        /// The name's length in bytes.
        pub file_system_name_length: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `FILE_PIPE_INFORMATION`. Written by nt-layer `pipes.rs`
    /// `query_class`; read by nt-layer `pipes.rs` `set_information` (0, 4)
    /// and kernelbase `pipe.rs` `TransactNamedPipe`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FilePipeInformation {
        /// `FILE_PIPE_BYTE_STREAM_MODE` or `_MESSAGE_MODE`.
        pub read_mode: u32 = 0 | 0x0,
        /// `FILE_PIPE_QUEUE_OPERATION` or `_COMPLETE_OPERATION`.
        pub completion_mode: u32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x28, no_padding, plain)]
    /// `FILE_PIPE_LOCAL_INFORMATION`: ten `ULONG`s. It replaces
    /// `file::pipe::LOCAL_INFORMATION_SIZE` (40). Written by nt-layer
    /// `pipes.rs` `local_information` (the ten words in this order); read
    /// by kernelbase `pipe.rs` `GetNamedPipeInfo` and `local_info` (once a
    /// `[u32; 10]`: type 0, maximum 2, inbound quota 4, outbound quota 6,
    /// end 9).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FilePipeLocalInformation {
        pub named_pipe_type: u32 = 0 | 0x0,
        pub named_pipe_configuration: u32 = 4 | 0x4,
        pub maximum_instances: u32 = 8 | 0x8,
        pub current_instances: u32 = 12 | 0xC,
        pub inbound_quota: u32 = 16 | 0x10,
        pub read_data_available: u32 = 20 | 0x14,
        pub outbound_quota: u32 = 24 | 0x18,
        pub write_quota_available: u32 = 28 | 0x1C,
        pub named_pipe_state: u32 = 32 | 0x20,
        pub named_pipe_end: u32 = 36 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding, plain)]
    /// `FILE_MAILSLOT_QUERY_INFORMATION` (phnt; D1301). Written by nt-layer
    /// `base/mailslot.rs` `query`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileMailslotQueryInformation {
        pub maximum_message_size: u32 = 0 | 0x0,
        pub mailslot_quota: u32 = 4 | 0x4,
        pub next_message_size: u32 = 8 | 0x8,
        pub messages_available: u32 = 12 | 0xC,
        pub read_timeout: i64 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `FILE_ZERO_DATA_INFORMATION` (`FSCTL_SET_ZERO_DATA`'s input). With
    /// [`FileAllocatedRangeBuffer`] it replaces `file::fsctl::RANGE_SIZE`
    /// (16). Read by nt-layer `fsctl.rs` `check` and `execute` (0, 8).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileZeroDataInformation {
        pub file_offset: i64 = 0,
        pub beyond_final_zero: i64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `FILE_ALLOCATED_RANGE_BUFFER`: `FSCTL_QUERY_ALLOCATED_RANGES`' input,
    /// and each range of its output. Read by nt-layer `fsctl.rs` `check` and
    /// `execute` (0, 8); written by `allocated_ranges` (one per range, in
    /// order).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileAllocatedRangeBuffer {
        pub file_offset: i64 = 0,
        pub length: i64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `DUPLICATE_EXTENTS_DATA` (`winioctl.h`), the layout of minwine's
    /// private `FSCTL_MINWINE_COPY_RANGE` input (D302, `docs/abi.md`): the
    /// source handle, the source offset, the destination offset and the
    /// length. It replaces `file::fsctl::COPY_RANGE_INPUT` (32). Written by
    /// kernelbase `copy.rs` `chunk` (once `[src, off, off, n]`); read by
    /// nt-layer `fsctl.rs` `check` and `execute` (0, 8, 16, 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DuplicateExtentsData {
        /// `HANDLE FileHandle`: the source.
        pub file_handle: crate::SPtr = 0 | 0x0,
        /// The hole before `SourceFileOffset` on x86.
        pub _pad0: [u8; crate::pick(0, 4)] = 8 | 0x4,
        pub source_file_offset: i64 = 8 | 0x8,
        pub target_file_offset: i64 = 16 | 0x10,
        pub byte_count: i64 = 24 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `FILE_NOTIFY_INFORMATION` up to `FileName`, which follows at 12
    /// (`FileNameLength` bytes); records start at a multiple of 4 and are
    /// chained by `NextEntryOffset` (D297); the SDK's `sizeof` is 16. It
    /// replaces
    /// `file::notify`'s `NEXT_ENTRY_OFFSET` 0, `ACTION` 4,
    /// `FILE_NAME_LENGTH` 8 and `FILE_NAME` 12; asserted against them
    /// before they went. Written by nt-layer `dirnotify.rs` `emit`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileNotifyInformation {
        pub next_entry_offset: u32 = 0,
        /// `FILE_ACTION_*`.
        pub action: u32 = 4,
        /// The name's length in bytes.
        pub file_name_length: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 84, no_padding, plain)]
    /// `FILE_NOTIFY_EXTENDED_INFORMATION` up to `FileName`, which follows at
    /// 84; records start at a multiple of 8 (D300). Packed to 4 so the
    /// struct ends where the name starts (the SDK's `sizeof` is 88). It
    /// replaces `file::notify::ext` (`NEXT_ENTRY_OFFSET` 0, `ACTION` 4,
    /// `CREATION_TIME` 8, `LAST_MODIFICATION_TIME` 16, `LAST_CHANGE_TIME`
    /// 24, `LAST_ACCESS_TIME` 32, `ALLOCATED_LENGTH` 40, `FILE_SIZE` 48,
    /// `FILE_ATTRIBUTES` 56, `REPARSE_POINT_TAG` 60, `FILE_ID` 64,
    /// `PARENT_FILE_ID` 72, `FILE_NAME_LENGTH` 80, `FILE_NAME` 84); asserted
    /// against it before it went. Written by nt-layer `dirnotify.rs`
    /// `extended_record`.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileNotifyExtendedInformation {
        pub next_entry_offset: u32 = 0,
        /// `FILE_ACTION_*`.
        pub action: u32 = 4,
        pub creation_time: i64 = 8,
        pub last_modification_time: i64 = 16,
        pub last_change_time: i64 = 24,
        pub last_access_time: i64 = 32,
        pub allocated_length: i64 = 40,
        pub file_size: i64 = 48,
        pub file_attributes: u32 = 56,
        /// `union { ULONG ReparsePointTag; ULONG EaSize; }`.
        pub reparse_point_tag: u32 = 60,
        /// `LARGE_INTEGER FileId`.
        pub file_id: i64 = 64,
        /// `LARGE_INTEGER ParentFileId`.
        pub parent_file_id: i64 = 72,
        /// The name's length in bytes.
        pub file_name_length: u32 = 80,
    }
}
