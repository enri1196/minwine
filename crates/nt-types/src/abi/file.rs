//! The NT file buffers several sides build and read (phnt `ntioapi.h`,
//! x64): what `FSCTL_PIPE_PEEK` writes and `FSCTL_PIPE_WAIT` reads, and the
//! `FILE_RENAME_INFORMATION` that `NtSetInformationFile` takes.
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
    #[layout(size = 16, no_padding, plain)]
    /// `FILE_PIPE_PEEK_BUFFER` up to `Data`, which follows at 16 (the
    /// peeked bytes); the SDK's `sizeof` is 20. Today: written by nt-layer
    /// `pipes.rs` `fs_control` (the four `ULONG`s in order, then the data);
    /// read by kernelbase `PeekNamedPipe` (`ReadDataAvailable` at 4,
    /// `MessageLength` at 12, the data at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FilePipePeekBuffer {
        pub named_pipe_state: u32 = 0,
        pub read_data_available: u32 = 4,
        pub number_of_messages: u32 = 8,
        pub message_length: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 14, no_padding, plain)]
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
        pub timeout: i64 = 0,
        /// The name's length in bytes.
        pub name_length: u32 = 8,
        /// `BOOLEAN TimeoutSpecified`.
        pub timeout_specified: u8 = 12,
        /// The byte before `Name`; zero.
        pub _pad: u8 = 13,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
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
        pub flags: u32 = 0,
        /// The hole before `RootDirectory`.
        pub _pad: u32 = 4,
        pub root_directory: u64 = 8,
        /// The name's length in bytes.
        pub file_name_length: u32 = 16,
    }
}
