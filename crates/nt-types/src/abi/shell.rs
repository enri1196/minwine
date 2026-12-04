//! The shell structures (`shtypes.h`, `shlobj.h`), on x64: what shell32
//! reads from the program's ID lists and `HDROP` blocks. Both headers
//! declare them under `#pragma pack(1)` (`pshpack1.h`), so they are packed
//! (D688 rule 6) and reached only by field projection.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code read before (named at each struct).

use super::user::Point;

crate::abi_struct! {
    #[layout(size = 3, no_padding)]
    /// `SHITEMID` (`shtypes.h`, packed 1): an ID list item's head, `cb`
    /// (the item's size, its own two bytes included; 0 ends the list), then
    /// `abID`, whose first byte minwine's items use as their type. Before:
    /// shell32 `idl.rs`, `read_u16(p)` and `read_u8(p + 2)`.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ShItemId {
        pub cb: u16 = 0,
        /// `BYTE abID[1]`: the item's first data byte.
        pub ab_id: [u8; 1] = 2,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding)]
    /// `DROPFILES` (`shlobj.h`, packed 1; every field 4-aligned, so the
    /// offsets are the natural ones): the header of an `HDROP` block, the
    /// names at `pFiles` from its start. Before: `shell::drop`'s `P_FILES`
    /// 0, `PT_X` 4, `PT_Y` 8, `F_NC` 12, `F_WIDE` 16 and `HEADER` 20,
    /// which shell32 `drop.rs` read.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DropFiles {
        pub files: u32 = 0,
        pub pt: Point = 4,
        pub nc: u32 = 12,
        pub wide: u32 = 16,
    }
}
