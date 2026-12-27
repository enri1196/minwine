//! `processsnapshot.h`'s structures (D1326). A `FILETIME` is `[u32; 2]`: it is
//! aligned to 4 bytes.

use crate::{Ptr, pick};

/// `PSS_CAPTURE_FLAGS`.
pub mod capture {
    pub const VA_CLONE: u32 = 0x1;
    pub const HANDLES: u32 = 0x4;
    pub const HANDLE_NAME: u32 = 0x8;
    pub const HANDLE_BASIC: u32 = 0x10;
    pub const HANDLE_TYPE_SPECIFIC: u32 = 0x20;
    pub const HANDLE_TRACE: u32 = 0x40;
    pub const THREADS: u32 = 0x80;
    pub const THREAD_CONTEXT: u32 = 0x100;
    pub const THREAD_CONTEXT_EXTENDED: u32 = 0x200;
    pub const VA_SPACE: u32 = 0x800;
    pub const VA_SPACE_SECTIONS: u32 = 0x1000;
    pub const IPT_TRACE: u32 = 0x2000;
    pub const BREAKAWAY_OPTIONAL: u32 = 0x0400_0000;
    pub const BREAKAWAY: u32 = 0x0800_0000;
    pub const FORCE_BREAKAWAY: u32 = 0x1000_0000;
    pub const USE_VM_ALLOCATIONS: u32 = 0x2000_0000;
    pub const MEASURE_PERFORMANCE: u32 = 0x4000_0000;
    pub const RELEASE_SECTION: u32 = 0x8000_0000;
}

/// `PSS_HANDLE_FLAGS`.
pub mod have {
    pub const TYPE: u32 = 1;
    pub const NAME: u32 = 2;
    pub const BASIC: u32 = 4;
    pub const TYPE_SPECIFIC: u32 = 8;
}

/// `PSS_PROCESS_FLAGS_WOW64`.
pub const PROCESS_WOW64: u32 = 2;
/// `PSS_THREAD_FLAGS_TERMINATED`.
pub const THREAD_TERMINATED: u32 = 1;
/// `MAX_PATH`.
pub const MAX_PATH: usize = 260;

crate::abi_struct! {
    #[layout(size = 704, x86 = 636, no_padding)]
    /// `PSS_PROCESS_INFORMATION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct PssProcessInformation {
        pub exit_status: u32 = 0 | 0,
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub peb_base_address: Ptr = 8 | 4,
        pub affinity_mask: Ptr = 16 | 8,
        pub base_priority: i32 = 24 | 0xC,
        pub process_id: u32 = 28 | 0x10,
        pub parent_process_id: u32 = 32 | 0x14,
        pub flags: u32 = 36 | 0x18,
        /// Created, exited, kernel mode, user mode.
        pub times: [[u32; 2]; 4] = 40 | 0x1C,
        pub priority_class: u32 = 72 | 0x3C,
        pub _pad1: [u8; pick(4, 0)] = 76 | 0x40,
        pub peak_virtual_size: Ptr = 80 | 0x40,
        pub virtual_size: Ptr = 88 | 0x44,
        pub page_fault_count: u32 = 96 | 0x48,
        pub _pad2: [u8; pick(4, 0)] = 100 | 0x4C,
        pub peak_working_set_size: Ptr = 104 | 0x4C,
        pub working_set_size: Ptr = 112 | 0x50,
        /// Peak paged, paged, peak nonpaged, nonpaged.
        pub quota_pool_usage: [Ptr; 4] = 120 | 0x54,
        pub pagefile_usage: Ptr = 152 | 0x64,
        pub peak_pagefile_usage: Ptr = 160 | 0x68,
        pub private_usage: Ptr = 168 | 0x6C,
        pub execute_flags: u32 = 176 | 0x70,
        pub image_file_name: [u16; MAX_PATH] = 180 | 0x74,
        pub _pad3: [u8; pick(4, 0)] = 700 | 0x27C,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 52, no_padding)]
    /// `PSS_VA_SPACE_ENTRY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssVaSpaceEntry {
        pub base_address: Ptr = 0 | 0,
        pub allocation_base: Ptr = 8 | 4,
        pub allocation_protect: u32 = 16 | 8,
        pub _pad0: [u8; pick(4, 0)] = 20 | 0xC,
        pub region_size: Ptr = 24 | 0xC,
        pub state: u32 = 32 | 0x10,
        pub protect: u32 = 36 | 0x14,
        pub type_: u32 = 40 | 0x18,
        pub time_date_stamp: u32 = 44 | 0x1C,
        pub size_of_image: u32 = 48 | 0x20,
        pub _pad1: [u8; pick(4, 0)] = 52 | 0x24,
        pub image_base: Ptr = 56 | 0x24,
        pub check_sum: u32 = 64 | 0x28,
        pub mapped_file_name_length: u16 = 68 | 0x2C,
        pub _pad2: [u8; 2] = 70 | 0x2E,
        pub mapped_file_name: Ptr = 72 | 0x30,
    }
}

/// The bytes of `PSS_HANDLE_ENTRY.TypeSpecificInformation`.
pub const SPECIFIC: usize = pick(48, 32);

crate::abi_struct! {
    #[layout(size = 136, x86 = 104, no_padding)]
    /// `PSS_HANDLE_ENTRY`: its union as bytes, which one of the `Pss*Object`s
    /// fills from the start.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct PssHandleEntry {
        pub handle: Ptr = 0 | 0,
        pub flags: u32 = 8 | 4,
        pub object_type: u32 = 12 | 8,
        pub capture_time: [u32; 2] = 16 | 0xC,
        pub attributes: u32 = 24 | 0x14,
        pub granted_access: u32 = 28 | 0x18,
        pub handle_count: u32 = 32 | 0x1C,
        pub pointer_count: u32 = 36 | 0x20,
        pub paged_pool_charge: u32 = 40 | 0x24,
        pub non_paged_pool_charge: u32 = 44 | 0x28,
        pub creation_time: [u32; 2] = 48 | 0x2C,
        pub type_name_length: u16 = 56 | 0x34,
        pub _pad0: [u8; pick(6, 2)] = 58 | 0x36,
        pub type_name: Ptr = 64 | 0x38,
        pub object_name_length: u16 = 72 | 0x3C,
        pub _pad1: [u8; pick(6, 2)] = 74 | 0x3E,
        pub object_name: Ptr = 80 | 0x40,
        // The union has a LARGE_INTEGER.
        pub _pad2: [u8; pick(0, 4)] = 88 | 0x44,
        pub specific: [u8; SPECIFIC] = 88 | 0x48,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 28, no_padding, plain)]
    /// `TypeSpecificInformation.Process`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssProcessObject {
        pub exit_status: u32 = 0 | 0,
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub peb_base_address: Ptr = 8 | 4,
        pub affinity_mask: Ptr = 16 | 8,
        pub base_priority: i32 = 24 | 0xC,
        pub process_id: u32 = 28 | 0x10,
        pub parent_process_id: u32 = 32 | 0x14,
        pub flags: u32 = 36 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 32, no_padding, plain)]
    /// `TypeSpecificInformation.Thread`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssThreadObject {
        pub exit_status: u32 = 0 | 0,
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub teb_base_address: Ptr = 8 | 4,
        pub process_id: u32 = 16 | 8,
        pub thread_id: u32 = 20 | 0xC,
        pub affinity_mask: Ptr = 24 | 0x10,
        pub priority: i32 = 32 | 0x14,
        pub base_priority: i32 = 36 | 0x18,
        pub win32_start_address: Ptr = 40 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 16, no_padding, plain)]
    /// `TypeSpecificInformation.Section`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssSectionObject {
        pub base_address: Ptr = 0 | 0,
        pub allocation_attributes: u32 = 8 | 4,
        pub _pad0: [u8; pick(4, 0)] = 12 | 8,
        pub maximum_size: i64 = 16 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 120, x86 = 92, no_padding)]
    /// `PSS_THREAD_ENTRY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssThreadEntry {
        pub exit_status: u32 = 0 | 0,
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub teb_base_address: Ptr = 8 | 4,
        pub process_id: u32 = 16 | 8,
        pub thread_id: u32 = 20 | 0xC,
        pub affinity_mask: Ptr = 24 | 0x10,
        pub priority: i32 = 32 | 0x14,
        pub base_priority: i32 = 36 | 0x18,
        pub last_syscall_first_argument: Ptr = 40 | 0x1C,
        pub last_syscall_number: u16 = 48 | 0x20,
        pub _pad1: [u8; 2] = 50 | 0x22,
        /// Created, exited, kernel mode, user mode.
        pub times: [[u32; 2]; 4] = 52 | 0x24,
        pub _pad2: [u8; pick(4, 0)] = 84 | 0x44,
        pub win32_start_address: Ptr = 88 | 0x44,
        pub capture_time: [u32; 2] = 96 | 0x48,
        pub flags: u32 = 104 | 0x50,
        pub suspend_count: u16 = 108 | 0x54,
        pub size_of_context_record: u16 = 110 | 0x56,
        pub context_record: Ptr = 112 | 0x58,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// What a part of `PSS_PERFORMANCE_COUNTERS` took: its cycles, and its time
    /// in units of 1/`PSS_PERF_RESOLUTION` seconds, microseconds.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssCost {
        pub cycles: u64 = 0,
        pub period: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 96, no_padding)]
    /// `PSS_PERFORMANCE_COUNTERS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssPerformanceCounters {
        pub total: PssCost = 0,
        pub va_clone: PssCost = 16,
        pub va_space: PssCost = 32,
        pub aux_pages: PssCost = 48,
        pub handles: PssCost = 64,
        pub threads: PssCost = 80,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 12, no_padding)]
    /// `PSS_ALLOCATOR`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssAllocator {
        pub context: Ptr = 0 | 0,
        /// `void *(WINAPI *)(void *Context, DWORD Size)`
        pub alloc_routine: Ptr = 8 | 4,
        /// `void (WINAPI *)(void *Context, void *Address)`
        pub free_routine: Ptr = 16 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// `count` entries at `at` bytes into the snapshot.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PssList {
        pub at: u32 = 0,
        pub count: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 864, x86 = 800, no_padding)]
    /// The start of a snapshot, kernelbase's own (D1326). What it holds is
    /// `size` bytes, used up to `low` and from `high`; a pointer of its entries
    /// is an offset into it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct PssSnapshot {
        pub magic: u64 = 0 | 0,
        pub size: u64 = 8 | 8,
        pub low: u64 = 16 | 16,
        pub high: u64 = 24 | 24,
        pub flags: u32 = 32 | 32,
        pub context_length: u32 = 36 | 36,
        pub regions: PssList = 40 | 40,
        pub handles: PssList = 48 | 48,
        pub threads: PssList = 56 | 56,
        pub costs: PssPerformanceCounters = 64 | 64,
        pub process: PssProcessInformation = 160 | 160,
        pub _pad: [u8; pick(0, 4)] = 864 | 796,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// A walk marker, kernelbase's own (D1326): the blocks that hold what its
    /// entries point to, each with the next one's address first.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct PssWalkMarker {
        pub magic: u64 = 0,
        pub position: u64 = 8,
        pub blocks: u64 = 16,
        /// The [`PssAllocator`]'s, 0 for the process heap.
        pub context: u64 = 24,
        pub alloc_routine: u64 = 32,
        pub free_routine: u64 = 40,
    }
}
