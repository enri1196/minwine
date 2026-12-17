//! The shell structures (`shtypes.h`, `shlobj.h`), on x64: what shell32
//! reads from the program's ID lists and `HDROP` blocks. Both headers
//! declare them under `#pragma pack(1)` (`pshpack1.h`), so they are packed
//! (D688 rule 6) and reached only by field projection.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code read before (named at each struct).
//! The shell link file's fixed parts at the end are [MS-SHLLINK]'s, not an
//! SDK header's: `shell::lnk` writes them (D748).

use super::user::Point;
use super::win32::{FileTime, Guid};

crate::abi_struct! {
    #[layout(size = 3, x86 = 0x3, no_padding)]
    /// `SHITEMID` (`shtypes.h`, packed 1): an ID list item's head, `cb`
    /// (the item's size, its own two bytes included; 0 ends the list), then
    /// `abID`, whose first byte minwine's items use as their type. Before:
    /// shell32 `idl.rs`, `read_u16(p)` and `read_u8(p + 2)`.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ShItemId {
        pub cb: u16 = 0 | 0x0,
        /// `BYTE abID[1]`: the item's first data byte.
        pub ab_id: [u8; 1] = 2 | 0x2,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0x14, no_padding)]
    /// `DROPFILES` (`shlobj.h`, packed 1; every field 4-aligned, so the
    /// offsets are the natural ones): the header of an `HDROP` block, the
    /// names at `pFiles` from its start. Before: `shell::drop`'s `P_FILES`
    /// 0, `PT_X` 4, `PT_Y` 8, `F_NC` 12, `F_WIDE` 16 and `HEADER` 20,
    /// which shell32 `drop.rs` read.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DropFiles {
        pub files: u32 = 0 | 0x0,
        pub pt: Point = 4 | 0x4,
        pub nc: u32 = 12 | 0xC,
        pub wide: u32 = 16 | 0x10,
    }
}

// The Shell Link Binary File Format's fixed parts ([MS-SHLLINK], D748):
// a `.lnk` file is little-endian bytes, these structures and the
// variable-length strings `shell::lnk` writes after them. Every field is
// at its natural alignment, so `repr(C)` gives MS-SHLLINK's offsets.

crate::abi_struct! {
    #[layout(size = 76, no_padding, plain)]
    /// `ShellLinkHeader` ([MS-SHLLINK] §2.1): `HeaderSize` 0x4C, the
    /// `LinkCLSID`, the `LinkFlags` naming the structures that follow, the
    /// target's attributes, times and size, then the icon, show command
    /// and hot key, and three reserved fields that are zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ShellLinkHeader {
        pub header_size: u32 = 0,
        pub link_clsid: Guid = 4,
        pub link_flags: u32 = 20,
        pub file_attributes: u32 = 24,
        pub creation_time: FileTime = 28,
        pub access_time: FileTime = 36,
        pub write_time: FileTime = 44,
        pub file_size: u32 = 52,
        pub icon_index: i32 = 56,
        pub show_command: u32 = 60,
        pub hot_key: u16 = 64,
        pub reserved1: u16 = 66,
        pub reserved2: u32 = 68,
        pub reserved3: u32 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// `LinkInfo`'s header ([MS-SHLLINK] §2.3) with `LinkInfoHeaderSize`
    /// 0x1C: the sizes, the flags and the four offsets from the start of
    /// the structure. A header of 0x24 adds `LocalBasePathOffsetUnicode`
    /// and `CommonPathSuffixOffsetUnicode`, two `u32`s, after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LinkInfoHeader {
        pub link_info_size: u32 = 0,
        pub link_info_header_size: u32 = 4,
        pub link_info_flags: u32 = 8,
        pub volume_id_offset: u32 = 12,
        pub local_base_path_offset: u32 = 16,
        pub common_network_relative_link_offset: u32 = 20,
        pub common_path_suffix_offset: u32 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `VolumeID`'s fixed part ([MS-SHLLINK] §2.3.1): its size, the drive
    /// type, the serial number and the label's offset from its start. An
    /// offset of 0x14 means `VolumeLabelOffsetUnicode`, a `u32`, follows.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VolumeIdHeader {
        pub volume_id_size: u32 = 0,
        pub drive_type: u32 = 4,
        pub drive_serial_number: u32 = 8,
        pub volume_label_offset: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding)]
    /// `SHARDAPPIDINFO` and `SHARDAPPIDINFOIDLIST` (`shlobj_core.h`), one
    /// shape: the item (an `IShellItem *`, or an absolute ID list), then
    /// the AppUserModelID string. `SHAddToRecentDocs` reads the item
    /// (D748).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ShardAppIdInfo {
        pub item: crate::Ptr = 0 | 0x0,
        pub app_id: crate::Ptr = 8 | 0x4,
    }
}
