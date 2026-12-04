//! The loader's resource structures (phnt `ntldr.h`, x64): what ntdll's
//! `LdrFindResource_U`, `LdrEnumResources` and the other resource lookups
//! take and fill, and kernelbase's resource functions pass (D688 rule 5).
//!
//! Each size and offset is a literal from phnt, cross-checked against the
//! offsets minwine's code reads and writes today (named at each struct).

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `LDR_RESOURCE_INFO`: the key of each level of a resource lookup,
    /// an ID (below 0x10000) or the address of a NUL-terminated UTF-16
    /// name, as three `ULONG_PTR`s. `LdrResSearchResource`'s path is the
    /// same keys as an array of `ResourcePathCount`. Today: ntdll
    /// `resource.rs` (the keys at `info + 8 * depth`, `info + 16`) and
    /// kernelbase `resource.rs` (`[type, name, language]` arrays).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LdrResourceInfo {
        pub type_: u64 = 0,
        pub name: u64 = 8,
        pub language: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `LDR_ENUM_RESOURCE_ENTRY`: one resource `LdrEnumResources` finds.
    /// `Path` is its type, name and language keys, each an ID or the
    /// address of the tree's counted name; then its data and size, and a
    /// reserved `ULONG` minwine writes as 0. Today: ntdll `resource.rs`
    /// (`out + 40 * found`, the fields at 0 to 36) and kernelbase
    /// `resource.rs` (`entries + 40 * i`, the key at `8 * level`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LdrEnumResourceEntry {
        pub path: [u64; 3] = 0,
        pub data: u64 = 24,
        pub size: u32 = 32,
        pub reserved: u32 = 36,
    }
}
