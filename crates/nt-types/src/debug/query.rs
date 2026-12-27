//! What a process says of itself (D1326): the structures of
//! `RtlQueryProcessDebugInformation` and `LdrQueryProcessModuleInformation`
//! (phnt's `ntrtl.h` and `ntldr.h`), and of `RtlQueryModuleInformation`
//! (`aux_klib.h`'s, which Learn describes for drivers).

use crate::{Ptr, pick};

/// `RTL_QUERY_PROCESS_*`.
pub mod flags {
    pub const MODULES: u32 = 0x1;
    pub const BACKTRACES: u32 = 0x2;
    pub const HEAP_SUMMARY: u32 = 0x4;
    pub const HEAP_TAGS: u32 = 0x8;
    pub const HEAP_ENTRIES: u32 = 0x10;
    pub const LOCKS: u32 = 0x20;
    pub const MODULES32: u32 = 0x40;
    pub const VERIFIER_OPTIONS: u32 = 0x80;
    pub const MODULESEX: u32 = 0x100;
    pub const HEAP_SEGMENTS: u32 = 0x200;
    pub const CS_OWNER: u32 = 0x400;
    /// `RTL_QUERY_PROCESS_NONINVASIVE_CS_OWNER`'s, with [`NONINVASIVE`].
    pub const NONINVASIVE_CS_OWNER: u32 = 0x800;
    pub const NONINVASIVE: u32 = 0x8000_0000;
}

crate::abi_struct! {
    #[layout(size = 208, x86 = 104, no_padding)]
    /// `RTL_DEBUG_INFORMATION`, at the start of a buffer of
    /// `RtlCreateQueryDebugBuffer`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct RtlDebugInformation {
        pub section_handle_client: Ptr = 0 | 0,
        pub view_base_client: Ptr = 8 | 4,
        pub view_base_target: Ptr = 16 | 8,
        pub view_base_delta: Ptr = 24 | 0xC,
        pub event_pair_client: Ptr = 32 | 0x10,
        pub event_pair_target: Ptr = 40 | 0x14,
        pub target_process_id: Ptr = 48 | 0x18,
        pub target_thread_handle: Ptr = 56 | 0x1C,
        pub flags: u32 = 64 | 0x20,
        pub _pad: [u8; pick(4, 0)] = 68 | 0x24,
        /// Where what comes next goes.
        pub offset_free: Ptr = 72 | 0x24,
        pub commit_size: Ptr = 80 | 0x28,
        pub view_size: Ptr = 88 | 0x2C,
        pub modules: Ptr = 96 | 0x30,
        pub back_traces: Ptr = 104 | 0x34,
        pub heaps: Ptr = 112 | 0x38,
        pub locks: Ptr = 120 | 0x3C,
        pub specific_heap: Ptr = 128 | 0x40,
        pub target_process_handle: Ptr = 136 | 0x44,
        pub verifier_options: Ptr = 144 | 0x48,
        pub process_heap: Ptr = 152 | 0x4C,
        pub critical_section: Ptr = 160 | 0x50,
        pub critical_section_owner: Ptr = 168 | 0x54,
        pub reserved: [Ptr; 4] = 176 | 0x58,
    }
}

/// Where the array of `RTL_PROCESS_MODULES`, behind its count, starts.
pub const MODULES_AT: usize = pick(8, 4);

crate::abi_struct! {
    #[layout(size = 296, x86 = 284, no_padding)]
    /// `RTL_PROCESS_MODULE_INFORMATION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RtlProcessModuleInformation {
        pub section: Ptr = 0 | 0,
        pub mapped_base: Ptr = 8 | 4,
        pub image_base: Ptr = 16 | 8,
        pub image_size: u32 = 24 | 0xC,
        pub flags: u32 = 28 | 0x10,
        pub load_order_index: u16 = 32 | 0x14,
        pub init_order_index: u16 = 34 | 0x16,
        pub load_count: u16 = 36 | 0x18,
        pub offset_to_file_name: u16 = 38 | 0x1A,
        pub full_path_name: [u8; 256] = 40 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 320, x86 = 300, no_padding)]
    /// `RTL_PROCESS_MODULE_INFORMATION_EX`: a list of them ends with one whose
    /// `next_offset` is 0.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RtlProcessModuleInformationEx {
        pub next_offset: u16 = 0 | 0,
        pub _pad: [u8; pick(6, 2)] = 2 | 2,
        pub base: RtlProcessModuleInformation = 8 | 4,
        pub image_checksum: u32 = 304 | 0x120,
        pub time_date_stamp: u32 = 308 | 0x124,
        pub default_base: Ptr = 312 | 0x128,
    }
}

/// Where the array of `RTL_PROCESS_HEAPS_V2` starts, in either width.
pub const HEAPS_AT: usize = 8;

crate::abi_struct! {
    #[layout(size = 96, x86 = 72, no_padding)]
    /// `RTL_HEAP_INFORMATION_V2`, Windows 11's.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct RtlHeapInformation {
        pub base_address: Ptr = 0 | 0,
        pub flags: u32 = 8 | 4,
        pub entry_overhead: u16 = 12 | 8,
        pub creator_back_trace_index: u16 = 14 | 0xA,
        pub bytes_allocated: Ptr = 16 | 0xC,
        pub bytes_committed: Ptr = 24 | 0x10,
        pub number_of_tags: u32 = 32 | 0x14,
        pub number_of_entries: u32 = 36 | 0x18,
        pub number_of_pseudo_tags: u32 = 40 | 0x1C,
        pub pseudo_tag_granularity: u32 = 44 | 0x20,
        pub reserved: [u32; 5] = 48 | 0x24,
        pub _pad: [u8; pick(4, 0)] = 68 | 0x38,
        pub tags: Ptr = 72 | 0x38,
        pub entries: Ptr = 80 | 0x3C,
        pub heap_tag: u64 = 88 | 0x40,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 16, no_padding)]
    /// `RTL_HEAP_ENTRY`: of a segment, `value` is the committed size and
    /// `second` the first block; of a block, its settable value and tag.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct RtlHeapEntry {
        pub size: Ptr = 0 | 0,
        pub flags: u16 = 8 | 4,
        pub allocator_back_trace_index: u16 = 10 | 6,
        pub _pad: [u8; pick(4, 0)] = 12 | 8,
        pub value: Ptr = 16 | 8,
        pub second: Ptr = 24 | 0xC,
    }
}

impl RtlHeapEntry {
    /// `RTL_HEAP_UNCOMMITTED_RANGE`; a busy block's and a segment's flags are
    /// `RTL_HEAP_WALK_ENTRY`'s.
    pub const UNCOMMITTED_RANGE: u16 = 0x1000;
}

crate::abi_struct! {
    #[layout(size = 272, x86 = 268, no_padding)]
    /// `AUX_MODULE_EXTENDED_INFO`; `AUX_MODULE_BASIC_INFO` is its first field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct AuxModuleExtendedInfo {
        pub image_base: Ptr = 0 | 0,
        pub image_size: u32 = 8 | 4,
        pub file_name_offset: u16 = 12 | 8,
        pub full_path_name: [u8; 256] = 14 | 0xA,
        pub _pad: [u8; 2] = 270 | 0x10A,
    }
}
