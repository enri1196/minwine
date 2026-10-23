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

/// `FILE_INFORMATION_CLASS`.
pub mod info_class {
    pub const FILE_STANDARD_INFORMATION: u32 = 5;
    pub const FILE_POSITION_INFORMATION: u32 = 14;
    /// One past the last class 10.0.19045 defines
    /// (`FileMaximumInformation`).
    pub const FILE_MAXIMUM_INFORMATION: u32 = 76;
}
