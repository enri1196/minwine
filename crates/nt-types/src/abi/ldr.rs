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

crate::abi_struct! {
    #[layout(size = 0x58, no_padding, plain)]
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
        pub length: u32 = 0x00,
        pub initialized: u8 = 0x04,
        /// The hole before `SsHandle`.
        pub _pad0: [u8; 3] = 0x05,
        /// `SsHandle`.
        pub _r0: [u8; 8] = 0x08,
        pub in_load_order_module_list: ListEntry = 0x10,
        pub in_memory_order_module_list: ListEntry = 0x20,
        pub in_initialization_order_module_list: ListEntry = 0x30,
        pub entry_in_progress: u64 = 0x40,
        pub shutdown_in_progress: u8 = 0x48,
        /// The hole before `ShutdownThreadId`.
        pub _pad1: [u8; 7] = 0x49,
        pub shutdown_thread_id: u64 = 0x50,
    }
}

crate::abi_struct! {
    #[layout(size = 0x120, no_padding, plain)]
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
        pub in_load_order_links: ListEntry = 0x00,
        pub in_memory_order_links: ListEntry = 0x10,
        pub in_initialization_order_links: ListEntry = 0x20,
        pub dll_base: u64 = 0x30,
        pub entry_point: u64 = 0x38,
        pub size_of_image: u32 = 0x40,
        /// The hole before `FullDllName`.
        pub _pad0: u32 = 0x44,
        pub full_dll_name: UnicodeString = 0x48,
        pub base_dll_name: UnicodeString = 0x58,
        /// The `LdrDataTableEntry::*` flag bits.
        pub flags: u32 = 0x68,
        pub obsolete_load_count: u16 = 0x6C,
        pub tls_index: u16 = 0x6E,
        pub hash_links: ListEntry = 0x70,
        pub time_date_stamp: u32 = 0x80,
        /// The hole before `EntryPointActivationContext`.
        pub _pad1: u32 = 0x84,
        /// `EntryPointActivationContext`, `Lock`, `DdagNode`,
        /// `NodeModuleLink`, `LoadContext`, `ParentDllBase`,
        /// `SwitchBackContext`, `BaseAddressIndexNode`,
        /// `MappingInfoIndexNode`.
        pub _r0: [u64; 14] = 0x88,
        pub original_base: u64 = 0xF8,
        /// `LoadTime`.
        pub _r1: [u8; 8] = 0x100,
        pub base_name_hash_value: u32 = 0x108,
        /// `LDR_DLL_LOAD_REASON`.
        pub load_reason: u32 = 0x10C,
        /// `ImplicitPathOptions`.
        pub _r2: [u8; 4] = 0x110,
        pub reference_count: u32 = 0x114,
        /// `DependentLoadFlags`, `SigningLevel` and the tail padding.
        pub _r3: [u8; 8] = 0x118,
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
