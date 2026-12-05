//! File sections and views (D170): access rights, `SEC_*` attributes,
//! `FILE_MAP_*` view access and the inherit dispositions. Values are the
//! SDK's `winnt.h` and `wdm.h` interface constants (10.0.19045).

use crate::file::access::{READ_CONTROL, STANDARD_RIGHTS_REQUIRED, SYNCHRONIZE};
use crate::sync::Mapping;

pub const QUERY: u32 = 0x0001;
pub const MAP_WRITE: u32 = 0x0002;
pub const MAP_READ: u32 = 0x0004;
pub const MAP_EXECUTE: u32 = 0x0008;
pub const EXTEND_SIZE: u32 = 0x0010;
pub const MAP_EXECUTE_EXPLICIT: u32 = 0x0020;
/// `SECTION_ALL_ACCESS` does not include `SYNCHRONIZE` (D173).
pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | QUERY | MAP_WRITE | MAP_READ | MAP_EXECUTE | EXTEND_SIZE;
/// Server 2025's valid section rights (D173). Explicit execute is a
/// Win32 flag, not a granted native section right.
pub const VALID_ACCESS: u32 = ALL_ACCESS | SYNCHRONIZE;

/// Base protections allowed by a section or a view's map-time maximum.
/// Modifiers are validated separately; NOACCESS is valid only for views.
pub fn view_compatible(section: u32, view: u32) -> bool {
    use crate::memory::*;
    if view == PAGE_NOACCESS {
        return matches!(
            section,
            PAGE_NOACCESS
                | PAGE_READONLY
                | PAGE_READWRITE
                | PAGE_WRITECOPY
                | PAGE_EXECUTE
                | PAGE_EXECUTE_READ
                | PAGE_EXECUTE_READWRITE
                | PAGE_EXECUTE_WRITECOPY
        );
    }
    match section {
        PAGE_READONLY | PAGE_WRITECOPY => matches!(view, PAGE_READONLY | PAGE_WRITECOPY),
        PAGE_READWRITE => matches!(view, PAGE_READONLY | PAGE_WRITECOPY | PAGE_READWRITE),
        PAGE_EXECUTE => view == PAGE_EXECUTE,
        PAGE_EXECUTE_READ | PAGE_EXECUTE_WRITECOPY => {
            matches!(view, PAGE_READONLY | PAGE_WRITECOPY | PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_WRITECOPY)
        }
        PAGE_EXECUTE_READWRITE => matches!(
            view,
            PAGE_READONLY
                | PAGE_READWRITE
                | PAGE_WRITECOPY
                | PAGE_EXECUTE
                | PAGE_EXECUTE_READ
                | PAGE_EXECUTE_READWRITE
                | PAGE_EXECUTE_WRITECOPY
        ),
        _ => false,
    }
}

/// The section generic mapping (File Mapping Security and Access Rights).
pub const MAPPING: Mapping = Mapping {
    read: READ_CONTROL | QUERY | MAP_READ,
    write: READ_CONTROL | MAP_WRITE,
    execute: READ_CONTROL | MAP_EXECUTE,
    all: ALL_ACCESS,
};

/// `FILE_MAP_*` (the Win32 view access).
pub mod file_map {
    pub const COPY: u32 = 0x0001;
    pub const WRITE: u32 = 0x0002;
    pub const READ: u32 = 0x0004;
    pub const EXECUTE: u32 = 0x0020;
    pub const ALL_ACCESS: u32 = super::ALL_ACCESS;
    pub const LARGE_PAGES: u32 = 0x2000_0000;
    pub const TARGETS_INVALID: u32 = 0x4000_0000;
}

/// `SEC_*` allocation attributes of `NtCreateSection`.
pub mod sec {
    pub const IMAGE: u32 = 0x0100_0000;
    pub const RESERVE: u32 = 0x0400_0000;
    pub const COMMIT: u32 = 0x0800_0000;
    pub const NOCACHE: u32 = 0x1000_0000;
    pub const WRITECOMBINE: u32 = 0x4000_0000;
    pub const LARGE_PAGES: u32 = 0x8000_0000;
    pub const IMAGE_NO_EXECUTE: u32 = 0x1100_0000;
    /// `SEC_FILE`: reported by `NtQuerySection` for a section of a file
    /// (D445); not an attribute a caller passes.
    pub const FILE: u32 = 0x0080_0000;
    /// The attributes D170 knows; any other bit is `STATUS_INVALID_PARAMETER_6`.
    pub const KNOWN: u32 = IMAGE | RESERVE | COMMIT | NOCACHE | WRITECOMBINE | LARGE_PAGES | IMAGE_NO_EXECUTE;
}

/// `SECTION_INFORMATION_CLASS` (D445).
pub mod class {
    pub const BASIC: u32 = 0;
    pub const IMAGE: u32 = 1;
    pub const RELOCATION: u32 = 2;
    pub const ORIGINAL_BASE: u32 = 3;
    pub const INTERNAL_IMAGE: u32 = 4;
}

/// `SECTION_IMAGE_INFORMATION.ImageFlags` bits (the struct is
/// `abi::SectionImageInformation`, as `abi::SectionBasicInformation` is
/// `SECTION_BASIC_INFORMATION`'s).
pub mod image_flags {
    pub const COM_PLUS_IL_ONLY: u8 = 0x02;
    pub const IMAGE_MAPPED_FLAT: u8 = 0x08;
    pub const COM_PLUS_PREFER_32BIT: u8 = 0x20;
}

/// `SECTION_INHERIT`.
pub const VIEW_SHARE: u32 = 1;
pub const VIEW_UNMAP: u32 = 2;

/// `MEM_REPLACE_PLACEHOLDER`.
pub const MEM_REPLACE_PLACEHOLDER: u32 = 0x4000;

/// The largest pagefile section: the guest range (D170).
pub const MAX_PAGEFILE_SIZE: u64 = 0x4000_0000_0000;
