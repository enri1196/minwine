//! File I/O constants: access rights, create dispositions and options,
//! the `IO_STATUS_BLOCK.Information` values of `NtCreateFile`, and
//! information classes. Values are from `winnt.h`/`ntifs.h`.

/// Access rights (`ACCESS_MASK`).
pub mod access {
    pub const FILE_READ_DATA: u32 = 0x0001;
    pub const FILE_LIST_DIRECTORY: u32 = 0x0001;
    pub const FILE_WRITE_DATA: u32 = 0x0002;
    pub const FILE_ADD_FILE: u32 = 0x0002;
    pub const FILE_APPEND_DATA: u32 = 0x0004;
    pub const FILE_ADD_SUBDIRECTORY: u32 = 0x0004;
    pub const FILE_READ_EA: u32 = 0x0008;
    pub const FILE_WRITE_EA: u32 = 0x0010;
    pub const FILE_EXECUTE: u32 = 0x0020;
    pub const FILE_TRAVERSE: u32 = 0x0020;
    pub const FILE_DELETE_CHILD: u32 = 0x0040;
    pub const FILE_READ_ATTRIBUTES: u32 = 0x0080;
    pub const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
    pub const DELETE: u32 = 0x0001_0000;
    pub const READ_CONTROL: u32 = 0x0002_0000;
    pub const WRITE_DAC: u32 = 0x0004_0000;
    pub const WRITE_OWNER: u32 = 0x0008_0000;
    pub const SYNCHRONIZE: u32 = 0x0010_0000;
    pub const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
    pub const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    pub const GENERIC_ALL: u32 = 0x1000_0000;
    pub const GENERIC_EXECUTE: u32 = 0x2000_0000;
    pub const GENERIC_WRITE: u32 = 0x4000_0000;
    pub const GENERIC_READ: u32 = 0x8000_0000;

    pub const STANDARD_RIGHTS_REQUIRED: u32 = 0x000F_0000;
    pub const FILE_ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0x1FF;
    pub const FILE_GENERIC_READ: u32 =
        READ_CONTROL | FILE_READ_DATA | FILE_READ_ATTRIBUTES | FILE_READ_EA | SYNCHRONIZE;
    pub const FILE_GENERIC_WRITE: u32 =
        READ_CONTROL | FILE_WRITE_DATA | FILE_WRITE_ATTRIBUTES | FILE_WRITE_EA | FILE_APPEND_DATA | SYNCHRONIZE;
    pub const FILE_GENERIC_EXECUTE: u32 = READ_CONTROL | FILE_READ_ATTRIBUTES | FILE_EXECUTE | SYNCHRONIZE;

    /// Rights that modify the file or its metadata.
    pub const MODIFYING: u32 = FILE_WRITE_DATA
        | FILE_APPEND_DATA
        | FILE_WRITE_EA
        | FILE_WRITE_ATTRIBUTES
        | FILE_DELETE_CHILD
        | DELETE
        | WRITE_DAC
        | WRITE_OWNER;

    /// Map the generic rights of `mask` to file rights, as the I/O manager
    /// does with the file object type's generic mapping.
    pub const fn map_generic(mask: u32) -> u32 {
        let mut m = mask & !(GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE | GENERIC_ALL);
        if mask & GENERIC_READ != 0 {
            m |= FILE_GENERIC_READ;
        }
        if mask & GENERIC_WRITE != 0 {
            m |= FILE_GENERIC_WRITE;
        }
        if mask & GENERIC_EXECUTE != 0 {
            m |= FILE_GENERIC_EXECUTE;
        }
        if mask & GENERIC_ALL != 0 {
            m |= FILE_ALL_ACCESS;
        }
        m
    }
}

/// `CreateDisposition` of `NtCreateFile`.
pub mod disposition {
    pub const FILE_SUPERSEDE: u32 = 0;
    pub const FILE_OPEN: u32 = 1;
    pub const FILE_CREATE: u32 = 2;
    pub const FILE_OPEN_IF: u32 = 3;
    pub const FILE_OVERWRITE: u32 = 4;
    pub const FILE_OVERWRITE_IF: u32 = 5;
}

/// `CreateOptions` of `NtCreateFile`/`NtOpenFile`.
pub mod options {
    pub const FILE_DIRECTORY_FILE: u32 = 0x0000_0001;
    pub const FILE_WRITE_THROUGH: u32 = 0x0000_0002;
    pub const FILE_SEQUENTIAL_ONLY: u32 = 0x0000_0004;
    pub const FILE_NO_INTERMEDIATE_BUFFERING: u32 = 0x0000_0008;
    pub const FILE_SYNCHRONOUS_IO_ALERT: u32 = 0x0000_0010;
    pub const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x0000_0020;
    pub const FILE_NON_DIRECTORY_FILE: u32 = 0x0000_0040;
    pub const FILE_CREATE_TREE_CONNECTION: u32 = 0x0000_0080;
    pub const FILE_COMPLETE_IF_OPLOCKED: u32 = 0x0000_0100;
    pub const FILE_NO_EA_KNOWLEDGE: u32 = 0x0000_0200;
    pub const FILE_OPEN_REMOTE_INSTANCE: u32 = 0x0000_0400;
    pub const FILE_RANDOM_ACCESS: u32 = 0x0000_0800;
    pub const FILE_DELETE_ON_CLOSE: u32 = 0x0000_1000;
    pub const FILE_OPEN_BY_FILE_ID: u32 = 0x0000_2000;
    pub const FILE_OPEN_FOR_BACKUP_INTENT: u32 = 0x0000_4000;
    pub const FILE_NO_COMPRESSION: u32 = 0x0000_8000;
    pub const FILE_OPEN_REQUIRING_OPLOCK: u32 = 0x0001_0000;
    pub const FILE_RESERVE_OPFILTER: u32 = 0x0010_0000;
    pub const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    pub const FILE_OPEN_NO_RECALL: u32 = 0x0040_0000;
    pub const FILE_OPEN_FOR_FREE_SPACE_QUERY: u32 = 0x0080_0000;
    /// Every option bit `NtCreateFile` accepts (`FILE_VALID_OPTION_FLAGS`).
    pub const VALID: u32 = 0x00FF_FFFF;
}

/// `FILE_SHARE_*`.
pub mod share {
    pub const READ: u32 = 1;
    pub const WRITE: u32 = 2;
    pub const DELETE: u32 = 4;
    pub const VALID: u32 = READ | WRITE | DELETE;
}

/// `FILE_ATTRIBUTE_VALID_FLAGS`: the attributes `NtCreateFile` accepts.
pub const FILE_ATTRIBUTE_VALID_FLAGS: u32 = 0x0000_7FB7;

/// `OBJECT_ATTRIBUTES.Attributes` bits `NtCreateFile` accepts
/// (`OBJ_VALID_ATTRIBUTES`).
pub const OBJ_VALID_ATTRIBUTES: u32 = 0x0000_1FF2;
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;
/// `OBJ_DONT_REPARSE`: the open fails with
/// `STATUS_REPARSE_POINT_ENCOUNTERED` rather than follow a reparse point
/// (D1120).
pub const OBJ_DONT_REPARSE: u32 = 0x1000;

/// `IO_STATUS_BLOCK.Information` after `NtCreateFile`.
pub mod created {
    pub const FILE_SUPERSEDED: u64 = 0;
    pub const FILE_OPENED: u64 = 1;
    pub const FILE_CREATED: u64 = 2;
    pub const FILE_OVERWRITTEN: u64 = 3;
    pub const FILE_EXISTS: u64 = 4;
    pub const FILE_DOES_NOT_EXIST: u64 = 5;
}

/// `NtReadFile`/`NtWriteFile` `ByteOffset` special values
/// (`HighPart == -1`).
pub const FILE_WRITE_TO_END_OF_FILE: i64 = -1;
pub const FILE_USE_FILE_POINTER_POSITION: i64 = -2;

/// `FILE_ATTRIBUTE_*`.
pub mod attribute {
    pub const READONLY: u32 = 0x0001;
    pub const HIDDEN: u32 = 0x0002;
    pub const SYSTEM: u32 = 0x0004;
    pub const DIRECTORY: u32 = 0x0010;
    pub const ARCHIVE: u32 = 0x0020;
    pub const DEVICE: u32 = 0x0040;
    pub const NORMAL: u32 = 0x0080;
    pub const TEMPORARY: u32 = 0x0100;
    /// The sparse flag (D302): a minwine-named xattr on the host file.
    pub const SPARSE_FILE: u32 = 0x0200;
    pub const REPARSE_POINT: u32 = 0x0400;
}

/// `FILE_DEVICE_*` (`FILE_FS_DEVICE_INFORMATION.DeviceType`).
pub mod device {
    pub const DISK: u32 = 0x07;
    /// `FILE_DEVICE_MAILSLOT` (D1301).
    pub const MAILSLOT: u32 = 0x0C;
    pub const NAMED_PIPE: u32 = 0x11;
    pub const NULL: u32 = 0x15;
    /// `FILE_DEVICE_SERIAL_PORT` (D1305).
    pub const SERIAL_PORT: u32 = 0x1B;
    pub const UNKNOWN: u32 = 0x22;
    pub const CONSOLE: u32 = 0x50;
    /// `FILE_DEVICE_CRYPT_PROVIDER`: `\Device\CNG`'s type (D575).
    pub const CRYPT_PROVIDER: u32 = 0x3F;
    /// `FILE_DEVICE_IS_MOUNTED` (`Characteristics`).
    pub const IS_MOUNTED: u32 = 0x20;
    /// `FILE_DEVICE_SECURE_OPEN` (`Characteristics`; `\Device\CNG`'s, D575).
    pub const SECURE_OPEN: u32 = 0x100;
    /// `FILE_DEVICE_ALLOW_APPCONTAINER_TRAVERSAL` (`Characteristics`; the
    /// console driver's, D651).
    pub const ALLOW_APPCONTAINER_TRAVERSAL: u32 = 0x2_0000;
}

/// `FILE_DISPOSITION_INFORMATION_EX` flags.
pub mod disposition_ex {
    pub const DELETE: u32 = 0x01;
    pub const POSIX_SEMANTICS: u32 = 0x02;
    pub const FORCE_IMAGE_SECTION_CHECK: u32 = 0x04;
    pub const ON_CLOSE: u32 = 0x08;
    pub const IGNORE_READONLY_ATTRIBUTE: u32 = 0x10;
}

/// `FILE_RENAME_INFORMATION_EX` flags.
pub mod rename_ex {
    pub const REPLACE_IF_EXISTS: u32 = 0x01;
    pub const POSIX_SEMANTICS: u32 = 0x02;
    pub const IGNORE_READONLY_ATTRIBUTE: u32 = 0x40;
}

/// `NtQueryDirectoryFileEx` `QueryFlags`.
pub mod query_flags {
    pub const RESTART_SCAN: u32 = 0x01;
    pub const RETURN_SINGLE_ENTRY: u32 = 0x02;
    pub const INDEX_SPECIFIED: u32 = 0x04;
    pub const RETURN_ON_DISK_ENTRIES_ONLY: u32 = 0x08;
}

/// `NtDuplicateObject` `Options`.
pub mod duplicate {
    pub const CLOSE_SOURCE: u32 = 0x1;
    pub const SAME_ACCESS: u32 = 0x2;
    pub const SAME_ATTRIBUTES: u32 = 0x4;
}

/// `OBJ_INHERIT` (`HandleAttributes`).
pub const OBJ_INHERIT: u32 = 0x02;
/// `OBJ_PROTECT_CLOSE`.
pub const OBJ_PROTECT_CLOSE: u32 = 0x01;

/// `FS_INFORMATION_CLASS`.
pub mod fs_class {
    pub const VOLUME: u32 = 1;
    pub const LABEL: u32 = 2;
    pub const SIZE: u32 = 3;
    pub const DEVICE: u32 = 4;
    pub const ATTRIBUTE: u32 = 5;
    pub const CONTROL: u32 = 6;
    pub const FULL_SIZE: u32 = 7;
    pub const OBJECT_ID: u32 = 8;
    pub const SECTOR_SIZE: u32 = 11;
    /// One past the last class 10.0.26100 takes (`FileFsMaximumInformation`):
    /// native run r1 of `m9_version_probe`, `classes-volume-query` (1 and 3
    /// to 15 valid, 16 and up `STATUS_INVALID_INFO_CLASS`; D597).
    pub const MAXIMUM: u32 = 16;
}

/// `OBJECT_INFORMATION_CLASS`.
pub mod object_class {
    pub const BASIC: u32 = 0;
    pub const NAME: u32 = 1;
    pub const TYPE: u32 = 2;
    pub const TYPES: u32 = 3;
    pub const HANDLE_FLAG: u32 = 4;
    pub const SESSION: u32 = 5;
    /// One past the last class `NtQueryObject` takes on 10.0.26100: r1
    /// `classes-object-query` (0 to 4 valid, 5 and up, the set-only session
    /// classes among them, `STATUS_INVALID_INFO_CLASS`; D597).
    pub const MAXIMUM: u32 = 5;
}

/// `FILE_INFORMATION_CLASS`.
pub mod info_class {
    pub const FILE_DIRECTORY_INFORMATION: u32 = 1;
    pub const FILE_FULL_DIRECTORY_INFORMATION: u32 = 2;
    pub const FILE_BOTH_DIRECTORY_INFORMATION: u32 = 3;
    pub const FILE_BASIC_INFORMATION: u32 = 4;
    pub const FILE_STANDARD_INFORMATION: u32 = 5;
    pub const FILE_INTERNAL_INFORMATION: u32 = 6;
    pub const FILE_EA_INFORMATION: u32 = 7;
    pub const FILE_ACCESS_INFORMATION: u32 = 8;
    pub const FILE_NAME_INFORMATION: u32 = 9;
    pub const FILE_RENAME_INFORMATION: u32 = 10;
    pub const FILE_LINK_INFORMATION: u32 = 11;
    pub const FILE_NAMES_INFORMATION: u32 = 12;
    pub const FILE_DISPOSITION_INFORMATION: u32 = 13;
    pub const FILE_POSITION_INFORMATION: u32 = 14;
    pub const FILE_MODE_INFORMATION: u32 = 16;
    pub const FILE_ALIGNMENT_INFORMATION: u32 = 17;
    pub const FILE_ALL_INFORMATION: u32 = 18;
    pub const FILE_ALLOCATION_INFORMATION: u32 = 19;
    pub const FILE_END_OF_FILE_INFORMATION: u32 = 20;
    pub const FILE_STREAM_INFORMATION: u32 = 22;
    /// `FILE_PIPE_INFORMATION` {ReadMode, CompletionMode} (D282).
    pub const FILE_PIPE_INFORMATION: u32 = 23;
    /// `FILE_PIPE_LOCAL_INFORMATION`, 40 bytes (D282).
    pub const FILE_PIPE_LOCAL_INFORMATION: u32 = 24;
    /// `FILE_PIPE_REMOTE_INFORMATION` (D282: invalid on a local pipe).
    pub const FILE_PIPE_REMOTE_INFORMATION: u32 = 25;
    /// `FILE_MAILSLOT_QUERY_INFORMATION` (D1301).
    pub const FILE_MAILSLOT_QUERY_INFORMATION: u32 = 26;
    /// `FILE_MAILSLOT_SET_INFORMATION` {ReadTimeout}, a pointer to the time
    /// (D1301): decoding hands the time itself on.
    pub const FILE_MAILSLOT_SET_INFORMATION: u32 = 27;
    /// `FILE_COMPLETION_INFORMATION` {Port, Key}: associate a completion
    /// port (D267).
    pub const FILE_COMPLETION_INFORMATION: u32 = 30;
    pub const FILE_NETWORK_OPEN_INFORMATION: u32 = 34;
    /// `FILE_VALID_DATA_LENGTH_INFORMATION` {ValidDataLength}
    /// (`SetFileValidData`, D302).
    pub const FILE_VALID_DATA_LENGTH_INFORMATION: u32 = 39;
    pub const FILE_ATTRIBUTE_TAG_INFORMATION: u32 = 35;
    pub const FILE_ID_BOTH_DIRECTORY_INFORMATION: u32 = 37;
    pub const FILE_ID_FULL_DIRECTORY_INFORMATION: u32 = 38;
    /// `FILE_IO_COMPLETION_NOTIFICATION_INFORMATION` {Flags}: the
    /// notification modes (D267).
    pub const FILE_IO_COMPLETION_NOTIFICATION_INFORMATION: u32 = 41;
    pub const FILE_NORMALIZED_NAME_INFORMATION: u32 = 48;
    pub const FILE_ID_INFORMATION: u32 = 59;
    pub const FILE_DISPOSITION_INFORMATION_EX: u32 = 64;
    pub const FILE_RENAME_INFORMATION_EX: u32 = 65;
    // What `NtQueryInformationByName` knows (D1301).
    pub const FILE_STAT_INFORMATION: u32 = 68;
    pub const FILE_STAT_LX_INFORMATION: u32 = 70;
    pub const FILE_CASE_SENSITIVE_INFORMATION: u32 = 71;
    pub const FILE_STAT_BASIC_INFORMATION: u32 = 77;
    /// One past the last class 10.0.26100 takes in `NtQueryInformationFile`
    /// or `NtSetInformationFile`: r1 `classes-file-query` (82 the last
    /// valid one) and `classes-file-set` (76), both
    /// `STATUS_INVALID_INFO_CLASS` from 83 (D597).
    pub const FILE_MAXIMUM_INFORMATION: u32 = 83;
}

/// Mailslot values (`NtCreateMailslotFile`; D1301).
pub mod mailslot {
    /// `NextMessageSize` with nothing to read (`MAILSLOT_NO_MESSAGE`).
    pub const NO_MESSAGE: u32 = 0xFFFF_FFFF;
    /// `FILE_VALID_MAILSLOT_OPTION_FLAGS`.
    pub const VALID_OPTIONS: u32 = 0x32;
}

/// Named-pipe values (`NtCreateNamedPipeFile`, the pipe information
/// classes, `FSCTL_PIPE_PEEK`; D282).
pub mod pipe {
    /// `FILE_PIPE_BYTE_STREAM_TYPE` / `_MESSAGE_TYPE`.
    pub const BYTE_STREAM_TYPE: u32 = 0;
    pub const MESSAGE_TYPE: u32 = 1;
    /// `FILE_PIPE_BYTE_STREAM_MODE` / `_MESSAGE_MODE`.
    pub const BYTE_STREAM_MODE: u32 = 0;
    pub const MESSAGE_MODE: u32 = 1;
    /// `FILE_PIPE_QUEUE_OPERATION` (`PIPE_WAIT`) / `_COMPLETE_OPERATION`
    /// (`PIPE_NOWAIT`).
    pub const QUEUE_OPERATION: u32 = 0;
    pub const COMPLETE_OPERATION: u32 = 1;
    /// `FILE_PIPE_INBOUND`, `FILE_PIPE_OUTBOUND`, `FILE_PIPE_FULL_DUPLEX`
    /// (`NamedPipeConfiguration`, observed, D282, D284).
    pub const INBOUND: u32 = 0;
    pub const OUTBOUND: u32 = 1;
    pub const FULL_DUPLEX: u32 = 2;
    /// `NamedPipeState`.
    pub const DISCONNECTED_STATE: u32 = 1;
    pub const LISTENING_STATE: u32 = 2;
    pub const CONNECTED_STATE: u32 = 3;
    pub const CLOSING_STATE: u32 = 4;
    /// `NamedPipeEnd`.
    pub const CLIENT_END: u32 = 0;
    pub const SERVER_END: u32 = 1;
    /// `MaximumInstances` with no limit (`PIPE_UNLIMITED_INSTANCES`).
    pub const UNLIMITED_INSTANCES: u32 = 0xFFFF_FFFF;
    /// The quota `CreatePipe` uses for `nSize` 0 (observed, D282).
    pub const DEFAULT_QUOTA: u32 = 4096;
    /// `FSCTL_PIPE_PEEK`: its output is an `abi::FilePipePeekBuffer`, then
    /// the data.
    pub const FSCTL_PIPE_PEEK: u32 = 0x0011_400C;
    /// `FSCTL_PIPE_DISCONNECT`, `_LISTEN`, `_WAIT`, `_TRANSCEIVE` (D284).
    /// `_WAIT`'s input is an `abi::FilePipeWaitForBuffer`, then the name.
    pub const FSCTL_PIPE_DISCONNECT: u32 = 0x0011_0004;
    pub const FSCTL_PIPE_LISTEN: u32 = 0x0011_0008;
    pub const FSCTL_PIPE_WAIT: u32 = 0x0011_0018;
    pub const FSCTL_PIPE_TRANSCEIVE: u32 = 0x0011_C017;
    /// `FSCTL_PIPE_IMPERSONATE` (D1281): no input or output.
    pub const FSCTL_PIPE_IMPERSONATE: u32 = 0x0011_001C;
    /// The attribute requests of `ntifs.h` (D347, D1121): a GET takes an
    /// attribute name, NUL included; a SET the name and then the value.
    pub const FSCTL_PIPE_GET_PIPE_ATTRIBUTE: u32 = 0x0011_0028;
    pub const FSCTL_PIPE_SET_PIPE_ATTRIBUTE: u32 = 0x0011_002C;
    pub const FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE: u32 = 0x0011_0030;
    pub const FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE: u32 = 0x0011_0034;
    pub const FSCTL_PIPE_GET_HANDLE_ATTRIBUTE: u32 = 0x0011_0038;
    pub const FSCTL_PIPE_SET_HANDLE_ATTRIBUTE: u32 = 0x0011_003C;
    /// minwine's private request for the server end's ids (function 0x800,
    /// METHOD_BUFFERED, FILE_ANY_ACCESS; D347, `docs/abi.md`): the names
    /// `ServerProcessId` and `ServerSessionId`, as the connection
    /// attribute's.
    pub const FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE: u32 = 0x0011_2000;
    /// The default timeout a pipe created with `nDefaultTimeOut` 0 gives
    /// `WaitNamedPipe` (documented: 50 ms), in 100 ns units.
    pub const DEFAULT_WAIT_100NS: i64 = 500_000;
}

/// The notification modes of a file object (`FILE_SKIP_*`, D267).
pub mod completion_modes {
    pub const SKIP_COMPLETION_PORT_ON_SUCCESS: u32 = 0x1;
    pub const SKIP_SET_EVENT_ON_HANDLE: u32 = 0x2;
    pub const SKIP_SET_USER_EVENT_ON_FAST_IO: u32 = 0x4;
    pub const VALID: u32 = 0x7;
}

/// File system control codes of files (`NtFsControlFile`, D302). Each is
/// `CTL_CODE(FILE_DEVICE_FILE_SYSTEM, function, method, access)`.
pub mod fsctl {
    /// `FILE_DEVICE_FILE_SYSTEM`: the device type of every code here;
    /// `DeviceIoControl` sends these to `NtFsControlFile`.
    pub const DEVICE_FILE_SYSTEM: u32 = 9;
    /// `FSCTL_SET_REPARSE_POINT` (41, METHOD_BUFFERED, FILE_SPECIAL_ACCESS):
    /// input a `REPARSE_DATA_BUFFER` (D833).
    pub const SET_REPARSE_POINT: u32 = 0x0009_00A4;
    /// `FSCTL_GET_REPARSE_POINT` (42, METHOD_BUFFERED, FILE_ANY_ACCESS).
    pub const GET_REPARSE_POINT: u32 = 0x0009_00A8;
    /// `FSCTL_DELETE_REPARSE_POINT` (43, METHOD_BUFFERED, FILE_SPECIAL_ACCESS;
    /// D1304).
    pub const DELETE_REPARSE_POINT: u32 = 0x0009_00AC;
    /// `FSCTL_SET_SPARSE` (49, METHOD_BUFFERED, FILE_SPECIAL_ACCESS).
    pub const SET_SPARSE: u32 = 0x0009_00C4;
    /// `FSCTL_SET_ZERO_DATA` (50, METHOD_BUFFERED, FILE_WRITE_DATA).
    pub const SET_ZERO_DATA: u32 = 0x0009_80C8;
    /// `FSCTL_QUERY_ALLOCATED_RANGES` (51, METHOD_NEITHER, FILE_READ_DATA).
    pub const QUERY_ALLOCATED_RANGES: u32 = 0x0009_40CF;
    /// `FSCTL_GET_COMPRESSION` (15, METHOD_BUFFERED, FILE_ANY_ACCESS).
    pub const GET_COMPRESSION: u32 = 0x0009_003C;
    /// minwine's private range copy (function 0xD00, METHOD_BUFFERED,
    /// FILE_ANY_ACCESS; D302, `docs/abi.md`): on the destination handle,
    /// input an `abi::DuplicateExtentsData` {source handle, source offset,
    /// destination offset, length}, `Information` = bytes copied.
    pub const MINWINE_COPY_RANGE: u32 = 0x0009_3400;
    /// minwine's private question whether a file stands in a directory
    /// (function 0xD01, METHOD_BUFFERED, FILE_ANY_ACCESS; D1282, D1284,
    /// `docs/abi.md`): 8 bytes in, a handle to the directory; 4 bytes out, 1
    /// when the last part of the file's name is, in the directory that is
    /// open, the file itself; 0 when it is another file or a link, a symlink
    /// the host keeps and no query shows (D97, D833) among them, or a folder
    /// kept elsewhere (System32).
    pub const MINWINE_OWN_NAME: u32 = 0x0009_3404;
    /// minwine's private list of a file's names (function 0xD02,
    /// METHOD_BUFFERED, FILE_ANY_ACCESS; D1304, `docs/abi.md`): no input;
    /// out, the names in UTF-16, each from the volume's root (`\work\f`)
    /// with a NUL, the one the file is open by first. Names it cannot find
    /// (a file of `Z:` in another directory) are left out.
    pub const MINWINE_LINK_NAMES: u32 = 0x0009_3408;
    /// The most one [`MINWINE_COPY_RANGE`] copies (the copy's chunk).
    pub const MAX_COPY_RANGE: u64 = 1 << 20;
    /// NTFS's sparse allocation unit with 4 KiB clusters (D302).
    pub const SPARSE_UNIT: u64 = 64 * 1024;
}

/// `REPARSE_DATA_BUFFER` (`ntifs.h`) as `FSCTL_SET_REPARSE_POINT` takes
/// and `FSCTL_GET_REPARSE_POINT` returns it (D833): `ReparseTag` (u32),
/// `ReparseDataLength` (u16, the bytes after the 8-byte header),
/// `Reserved` (u16); for a symlink then `SubstituteNameOffset`,
/// `SubstituteNameLength`, `PrintNameOffset`, `PrintNameLength` (u16 each,
/// bytes, offsets into `PathBuffer`), `Flags` (u32) and `PathBuffer`.
pub mod reparse {
    /// `IO_REPARSE_TAG_SYMLINK`.
    pub const TAG_SYMLINK: u32 = 0xA000_000C;
    /// `IO_REPARSE_TAG_MOUNT_POINT`: a mounted folder or a junction (D1304).
    pub const TAG_MOUNT_POINT: u32 = 0xA000_0003;
    /// `SYMLINK_FLAG_RELATIVE`: the substitute name is relative to the
    /// link's directory.
    pub const SYMLINK_FLAG_RELATIVE: u32 = 1;
    /// The header before the tag's data.
    pub const HEADER: usize = 8;
    /// Where a symlink's `PathBuffer` starts.
    pub const SYMLINK_PATHS: usize = 20;
    /// Where a mount point's `PathBuffer` starts: as a symlink's, with no
    /// flags before it.
    pub const MOUNT_POINT_PATHS: usize = 16;
    /// `MAXIMUM_REPARSE_DATA_BUFFER_SIZE`.
    pub const MAX_BUFFER: usize = 16 * 1024;
}

/// Device control codes (`NtDeviceIoControlFile`, D575):
/// `CTL_CODE(device, function, method, access)`.
pub mod ioctl {
    /// `FILE_DEVICE_KSEC`.
    pub const DEVICE_KSEC: u32 = 0x39;
    /// `IOCTL_KSEC_RNG` (`ntddksec.h`: function 1, METHOD_BUFFERED,
    /// FILE_ANY_ACCESS): random bytes from `\Device\CNG`.
    pub const KSEC_RNG: u32 = 0x0039_0004;
    /// `IOCTL_KSEC_RNG_REKEY` (function 2): the same answer (D575).
    pub const KSEC_RNG_REKEY: u32 = 0x0039_0008;
    /// The code's required access (bits 14 and 15).
    pub const fn access(code: u32) -> u32 {
        (code >> 14) & 3
    }
    /// `FILE_READ_ACCESS` and `FILE_WRITE_ACCESS` in [`access`].
    pub const FILE_READ_ACCESS: u32 = 1;
    pub const FILE_WRITE_ACCESS: u32 = 2;
}

/// Directory change notifications (`NtNotifyChangeDirectoryFile`, D297).
pub mod notify {
    /// `FILE_NOTIFY_CHANGE_*` (the `CompletionFilter`).
    pub const CHANGE_FILE_NAME: u32 = 0x001;
    pub const CHANGE_DIR_NAME: u32 = 0x002;
    pub const CHANGE_ATTRIBUTES: u32 = 0x004;
    pub const CHANGE_SIZE: u32 = 0x008;
    pub const CHANGE_LAST_WRITE: u32 = 0x010;
    pub const CHANGE_LAST_ACCESS: u32 = 0x020;
    pub const CHANGE_CREATION: u32 = 0x040;
    pub const CHANGE_EA: u32 = 0x080;
    pub const CHANGE_SECURITY: u32 = 0x100;
    pub const CHANGE_STREAM_NAME: u32 = 0x200;
    pub const CHANGE_STREAM_SIZE: u32 = 0x400;
    pub const CHANGE_STREAM_WRITE: u32 = 0x800;
    /// `FILE_NOTIFY_VALID_MASK`.
    pub const VALID_MASK: u32 = 0xFFF;

    /// `FILE_ACTION_*`.
    pub const ACTION_ADDED: u32 = 1;
    pub const ACTION_REMOVED: u32 = 2;
    pub const ACTION_MODIFIED: u32 = 3;
    pub const ACTION_RENAMED_OLD_NAME: u32 = 4;
    pub const ACTION_RENAMED_NEW_NAME: u32 = 5;

    /// `DIRECTORY_NOTIFY_INFORMATION_CLASS`: records are
    /// `abi::FileNotifyInformation` and `abi::FileNotifyExtendedInformation`
    /// (D300), each followed by its name.
    pub const CLASS_INFORMATION: u32 = 1;
    pub const CLASS_EXTENDED_INFORMATION: u32 = 2;
}
