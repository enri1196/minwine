//! The structures of the blob (D941), declared once with their layouts:
//! Windows' `hidpi.h` records (x64) and minwine's own header, counts and
//! per-cap extension. Read and written through `nt_types::abi::Plain`.

nt_types::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `HIDP_CAPS`. `counts` are `NumberInputButtonCaps`,
    /// `NumberInputValueCaps`, `NumberInputDataIndices`, then the same for
    /// output and feature.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HidpCaps {
        pub usage: u16 = 0,
        pub usage_page: u16 = 2,
        pub report_byte_length: [u16; 3] = 4,
        pub reserved: [u16; 17] = 10,
        pub number_link_collection_nodes: u16 = 44,
        pub counts: [u16; 9] = 46,
    }
}

nt_types::abi_struct! {
    #[layout(size = 72, no_padding, plain)]
    /// `HIDP_VALUE_CAPS`. `range` is the `Range`/`NotRange` union as its
    /// eight words: usage, string, designator and data index, each a
    /// (min, max) pair (`NotRange`'s second words are reserved, 0).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HidpValueCaps {
        pub usage_page: u16 = 0,
        pub report_id: u8 = 2,
        pub is_alias: u8 = 3,
        pub bit_field: u16 = 4,
        pub link_collection: u16 = 6,
        pub link_usage: u16 = 8,
        pub link_usage_page: u16 = 10,
        pub is_range: u8 = 12,
        pub is_string_range: u8 = 13,
        pub is_designator_range: u8 = 14,
        pub is_absolute: u8 = 15,
        pub has_null: u8 = 16,
        pub reserved: u8 = 17,
        pub bit_size: u16 = 18,
        pub report_count: u16 = 20,
        pub reserved2: [u16; 5] = 22,
        pub units_exp: u32 = 32,
        pub units: u32 = 36,
        pub logical_min: i32 = 40,
        pub logical_max: i32 = 44,
        pub physical_min: i32 = 48,
        pub physical_max: i32 = 52,
        pub range: [u16; 8] = 56,
    }
}

nt_types::abi_struct! {
    #[layout(size = 72, no_padding, plain)]
    /// `HIDP_BUTTON_CAPS` (the Windows 10 SDK's: `ReportCount` in the
    /// first reserved word); `range` as [`HidpValueCaps`]'.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HidpButtonCaps {
        pub usage_page: u16 = 0,
        pub report_id: u8 = 2,
        pub is_alias: u8 = 3,
        pub bit_field: u16 = 4,
        pub link_collection: u16 = 6,
        pub link_usage: u16 = 8,
        pub link_usage_page: u16 = 10,
        pub is_range: u8 = 12,
        pub is_string_range: u8 = 13,
        pub is_designator_range: u8 = 14,
        pub is_absolute: u8 = 15,
        pub report_count: u16 = 16,
        pub reserved2: u16 = 18,
        pub reserved: [u32; 9] = 20,
        pub range: [u16; 8] = 56,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `HIDP_LINK_COLLECTION_NODE`: `bits` holds `CollectionType` (bits 0
    /// to 7) and `IsAlias` (bit 8); `UserContext` is 0.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HidpLinkNode {
        pub link_usage: u16 = 0,
        pub link_usage_page: u16 = 2,
        pub parent: u16 = 4,
        pub number_of_children: u16 = 6,
        pub next_sibling: u16 = 8,
        pub first_child: u16 = 10,
        pub bits: u32 = 12,
        pub user_context: u64 = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// The blob's header: magic, version, total size.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Header {
        pub magic: [u8; 8] = 0,
        pub version: u32 = 8,
        pub size: u32 = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// After `HIDP_CAPS`: the link node and cap counts, and whether the
    /// collection's reports carry IDs.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Counts {
        pub nodes: u16 = 0,
        pub caps: u16 = 2,
        pub numbered: u8 = 4,
        pub reserved: [u8; 3] = 5,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// minwine's part of a cap's record, after the Windows structure:
    /// report kind, flags, field size, start bit and logical range (a
    /// button's structure has no field for the last three).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CapExt {
        pub kind: u8 = 0,
        pub flags: u8 = 1,
        pub bit_size: u16 = 2,
        pub start_bit: u32 = 4,
        pub logical_min: i32 = 8,
        pub logical_max: i32 = 12,
    }
}
