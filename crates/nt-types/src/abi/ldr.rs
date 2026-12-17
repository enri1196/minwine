//! The loader's structures (phnt `ntldr.h`, `ntpsapi.h`, x64): the
//! resource structures ntdll's `LdrFindResource_U`, `LdrEnumResources` and
//! the other resource lookups take and fill, and kernelbase's resource
//! functions pass (D688 rule 5); and the loader data `PEB.Ldr` names, which
//! the host writes (the step 7 audit's part 2 §I unit 7).
//!
//! Each size and offset is a literal from phnt, cross-checked against the
//! offsets minwine's code reads and writes today (named at each struct).

use super::{ListEntry, UnicodeString};

crate::abi_struct! {
    #[layout(size = 24, x86 = 12, no_padding, plain)]
    /// `LDR_RESOURCE_INFO`: the key of each level of a resource lookup,
    /// an ID (below 0x10000) or the address of a NUL-terminated UTF-16
    /// name, as three `ULONG_PTR`s. `LdrResSearchResource`'s path is the
    /// same keys as an array of `ResourcePathCount`. Today: ntdll
    /// `resource.rs` (the keys at `info + 8 * depth`, `info + 16`) and
    /// kernelbase `resource.rs` (`[type, name, language]` arrays).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LdrResourceInfo {
        pub type_: crate::Ptr = 0 | 0,
        pub name: crate::Ptr = 8 | 4,
        pub language: crate::Ptr = 16 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x18, no_padding, plain)]
    /// `LDR_ENUM_RESOURCE_ENTRY`: one resource `LdrEnumResources` finds.
    /// `Path` is its type, name and language keys, each an ID or the
    /// address of the tree's counted name; then its data and size, and a
    /// reserved `ULONG` minwine writes as 0. Today: ntdll `resource.rs`
    /// (`out + 40 * found`, the fields at 0 to 36) and kernelbase
    /// `resource.rs` (`entries + 40 * i`, the key at `8 * level`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LdrEnumResourceEntry {
        pub path: [crate::Ptr; 3] = 0 | 0x0,
        pub data: crate::Ptr = 24 | 0xC,
        pub size: u32 = 32 | 0x10,
        pub reserved: u32 = 36 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 0x58, x86 = 0x30, no_padding, plain)]
    /// `PEB_LDR_DATA` (phnt `ntpsapi.h`; checked under the oracle, M4): the
    /// heads of the three module lists `PEB.Ldr` names. The loader writes
    /// it (`ldr.rs` `ldr_data`) and the runtime keeps its list heads
    /// (`modules.rs` `write_lists`) and sets `ShutdownInProgress`; ntdll
    /// (`image.rs`, `process.rs` `RtlDllShutdownInProgress`) and programs
    /// walking `PEB.Ldr` read it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PebLdrData {
        /// The structure's size, [`PebLdrData`]'s 0x58.
        pub length: u32 = 0x00 | 0x0,
        pub initialized: u8 = 0x04 | 0x4,
        /// The hole before `SsHandle`.
        pub _pad0: [u8; 3] = 0x05 | 0x5,
        /// `SsHandle`.
        pub _r0: [u8; crate::pick(8, 4)] = 0x08 | 0x8,
        pub in_load_order_module_list: ListEntry = 0x10 | 0xC,
        pub in_memory_order_module_list: ListEntry = 0x20 | 0x14,
        pub in_initialization_order_module_list: ListEntry = 0x30 | 0x1C,
        pub entry_in_progress: crate::Ptr = 0x40 | 0x24,
        pub shutdown_in_progress: u8 = 0x48 | 0x28,
        /// The hole before `ShutdownThreadId`.
        pub _pad1: [u8; crate::pick(7, 3)] = 0x49 | 0x29,
        pub shutdown_thread_id: crate::SPtr = 0x50 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 0x120, x86 = 0xB8, no_padding, plain)]
    /// `LDR_DATA_TABLE_ENTRY` as 10.0.19045 lays it out (phnt `ntldr.h`;
    /// the fields used were checked under the oracle, M4). Each `*Links` is
    /// a `LIST_ENTRY` pointing at the same field of the neighbours. The
    /// loader writes one per module (`ldr.rs` `entry`, in its `LdrSlot`);
    /// the runtime chains the lists (`modules.rs` `write_lists`) and sets
    /// `Flags` bits (`set_ldr_flags`); ntdll (`image.rs`, `resource.rs`),
    /// kernelbase (`module.rs`) and programs read it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LdrDataTableEntry {
        pub in_load_order_links: ListEntry = 0x00 | 0x0,
        pub in_memory_order_links: ListEntry = 0x10 | 0x8,
        pub in_initialization_order_links: ListEntry = 0x20 | 0x10,
        pub dll_base: crate::Ptr = 0x30 | 0x18,
        pub entry_point: crate::Ptr = 0x38 | 0x1C,
        pub size_of_image: u32 = 0x40 | 0x20,
        /// The hole before `FullDllName`.
        pub _pad0: [u8; crate::pick(4, 0)] = 0x44 | 0x24,
        pub full_dll_name: UnicodeString = 0x48 | 0x24,
        pub base_dll_name: UnicodeString = 0x58 | 0x2C,
        /// The `LdrDataTableEntry::*` flag bits.
        pub flags: u32 = 0x68 | 0x34,
        pub obsolete_load_count: u16 = 0x6C | 0x38,
        pub tls_index: u16 = 0x6E | 0x3A,
        pub hash_links: ListEntry = 0x70 | 0x3C,
        pub time_date_stamp: u32 = 0x80 | 0x44,
        /// The hole before `EntryPointActivationContext`.
        pub _pad1: [u8; crate::pick(4, 0)] = 0x84 | 0x48,
        /// `EntryPointActivationContext`, `Lock`, `DdagNode`,
        /// `NodeModuleLink`, `LoadContext`, `ParentDllBase`,
        /// `SwitchBackContext`, `BaseAddressIndexNode`,
        /// `MappingInfoIndexNode`.
        pub _r0: [u64; crate::pick(14, 7)] = 0x88 | 0x48,
        pub original_base: crate::Ptr = 0xF8 | 0x80,
        /// The hole before `LoadTime` on i686 only.
        pub _pad2: [u8; crate::pick(0, 4)] = 0x100 | 0x84,
        /// `LoadTime`.
        pub _r1: [u8; 8] = 0x100 | 0x88,
        pub base_name_hash_value: u32 = 0x108 | 0x90,
        /// `LDR_DLL_LOAD_REASON`.
        pub load_reason: u32 = 0x10C | 0x94,
        /// `ImplicitPathOptions`.
        pub _r2: [u8; 4] = 0x110 | 0x98,
        pub reference_count: u32 = 0x114 | 0x9C,
        /// `DependentLoadFlags`, `SigningLevel` and the tail padding.
        pub _r3: [u8; crate::pick(8, 24)] = 0x118 | 0xA0,
    }
}

impl LdrDataTableEntry {
    /// `Flags` bits.
    pub const IMAGE_DLL: u32 = 0x0000_0004;
    pub const LOAD_NOTIFICATIONS_SENT: u32 = 0x0000_0008;
    pub const PROCESS_STATIC_IMPORT: u32 = 0x0000_0020;
    pub const IN_LEGACY_LISTS: u32 = 0x0000_0040;
    pub const ENTRY_PROCESSED: u32 = 0x0000_4000;
    pub const DONT_CALL_FOR_THREADS: u32 = 0x0004_0000;
    pub const PROCESS_ATTACH_CALLED: u32 = 0x0008_0000;
    /// `ObsoleteLoadCount` of a module that is never unloaded.
    pub const PINNED_LOAD_COUNT: u16 = 0xFFFF;
    /// `LDR_DLL_LOAD_REASON` values.
    pub const LOAD_REASON_STATIC_DEPENDENCY: u32 = 0;
    pub const LOAD_REASON_DYNAMIC_LOAD: u32 = 4;
}
