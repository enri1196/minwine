//! The process, system and virtual-memory information the kernel32 process
//! and memory functions exchange (D1111, D1112): class numbers, structures
//! and the private advice operations.
//!
//! The structures and flags `winnt.h` and `psapi.h` declare are documented
//! (`IO_COUNTERS`, `QUOTA_LIMITS_EX`, the working-set and file-cache flags).
//! The class numbers are phnt's; a comment says which ones a native run
//! shows to exist, and the layouts behind undocumented classes are inferred.

/// `ProcessQuotaLimits`: [`QuotaLimitsEx`] or its first 48 bytes.
pub const PROCESS_QUOTA_LIMITS: u32 = 1;
/// `ProcessIoCounters`: [`IoCounters`].
pub const PROCESS_IO_COUNTERS: u32 = 2;
/// `ProcessDebugPort` (documented for `NtQueryInformationProcess`): a
/// pointer-sized value, 0 without a debugger.
pub const PROCESS_DEBUG_PORT: u32 = 7;
/// `ProcessDebugObjectHandle`: a handle to the debug object, and
/// `ProcessDebugFlags`: a `ULONG`, 0 when the process's children are not
/// debugged with it (D1326).
pub const PROCESS_DEBUG_OBJECT_HANDLE: u32 = 30;
pub const PROCESS_DEBUG_FLAGS: u32 = 31;
/// `ProcessPriorityBoost`: a `ULONG`, 1 when the boost is disabled.
pub const PROCESS_PRIORITY_BOOST: u32 = 22;
/// `ProcessBreakOnTermination` (documented): a `ULONG`, 1 for a critical
/// process.
pub const PROCESS_BREAK_ON_TERMINATION: u32 = 29;
/// `ProcessPagePriority`: a `ULONG`, 1 to 5.
pub const PROCESS_PAGE_PRIORITY: u32 = 39;
/// `ProcessPowerThrottlingState`: [`PowerThrottling`].
pub const PROCESS_POWER_THROTTLING: u32 = 77;

/// `SystemProcessorPerformanceInformation` (documented): a
/// [`ProcessorPerformance`] per processor.
pub const SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION: u32 = 8;
/// `SystemRegistryQuotaInformation` (documented by name): [`RegistryQuota`].
pub const SYSTEM_REGISTRY_QUOTA_INFORMATION: u32 = 37;

/// `NtLockVirtualMemory`'s and `NtUnlockVirtualMemory`'s `MapType`:
/// `MAP_PROCESS` and `MAP_SYSTEM`.
pub const MAP_PROCESS: u32 = 1;
pub const MAP_SYSTEM: u32 = 2;

/// `VIRTUAL_MEMORY_INFORMATION_CLASS`: `VmPrefetchInformation`, a `ULONG` of
/// flags, 0. One past the last class known to phnt.
pub const VM_PREFETCH_INFORMATION: u32 = 0;
pub const VM_MAX_CLASS: u32 = 8;
/// The most ranges one `NtSetInformationVirtualMemory` takes here.
pub const VM_MAX_RANGES: u64 = 1 << 16;

/// The private `MinwineAdviseVirtualMemory(Operation, Address, Size)`
/// (D1111): what `DiscardVirtualMemory`, `OfferVirtualMemory` and
/// `ReclaimVirtualMemory` ask.
pub mod advise {
    pub const DISCARD: u32 = 1;
    pub const OFFER: u32 = 2;
    pub const RECLAIM: u32 = 3;
}

/// A process's working-set limits before anything sets them: 50 and 345
/// pages (Learn, `SetProcessWorkingSetSize`).
pub const DEFAULT_WORKING_SET_MIN: u64 = 50 << 12;
pub const DEFAULT_WORKING_SET_MAX: u64 = 345 << 12;
/// The smallest limits (Learn): 20 and 13 pages; a smaller value is raised.
pub const LEAST_WORKING_SET_MIN: u64 = 20 << 12;
pub const LEAST_WORKING_SET_MAX: u64 = 13 << 12;
/// Pages of the minimum working set that cannot be locked, "a small
/// overhead" (Learn): 6 (native run 51620172278, `lock-most-*`, D1156).
pub const LOCK_OVERHEAD_PAGES: u64 = 6;

/// `QUOTA_LIMITS_HARDWS_MIN_ENABLE` and its three companions (`winnt.h`).
pub const HARDWS_MIN_ENABLE: u32 = 1;
pub const HARDWS_MIN_DISABLE: u32 = 2;
pub const HARDWS_MAX_ENABLE: u32 = 4;
pub const HARDWS_MAX_DISABLE: u32 = 8;
/// `QUOTA_LIMITS_USE_DEFAULT_LIMITS` (`winnt.h`).
pub const USE_DEFAULT_LIMITS: u32 = 0x10;

/// `PROCESS_POWER_THROTTLING_STATE.Version` and its valid mask bits:
/// execution speed and ignored timer resolution.
pub const POWER_THROTTLING_VERSION: u32 = 1;
pub const POWER_THROTTLING_VALID: u32 = 1 | 4;

/// `MEMORY_PRIORITY_NORMAL`, the default, and the lowest priority.
pub const MEMORY_PRIORITY_NORMAL: u32 = 5;
pub const MEMORY_PRIORITY_VERY_LOW: u32 = 1;

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `IO_COUNTERS` (`winnt.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IoCounters {
        pub read_operations: u64 = 0,
        pub write_operations: u64 = 8,
        pub other_operations: u64 = 16,
        pub read_bytes: u64 = 24,
        pub write_bytes: u64 = 32,
        pub other_bytes: u64 = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 88, x86 = 56, plain)]
    /// `QUOTA_LIMITS_EX` (`winnt.h`); its first 48 bytes are `QUOTA_LIMITS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct QuotaLimitsEx {
        pub paged_pool: crate::Ptr = 0 | 0,
        pub non_paged_pool: crate::Ptr = 8 | 4,
        pub min_working_set: crate::Ptr = 16 | 8,
        pub max_working_set: crate::Ptr = 24 | 12,
        pub pagefile: crate::Ptr = 32 | 16,
        pub time_limit: u64 = 40 | 24,
        pub working_set_limit: crate::Ptr = 48 | 32,
        pub reserved: [crate::Ptr; 3] = 56 | 36,
        /// `QUOTA_LIMITS_HARDWS_*`.
        pub flags: u32 = 80 | 48,
        pub cpu_rate_limit: u32 = 84 | 52,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 32, plain)]
    /// `QUOTA_LIMITS` (`winnt.h`), the short form of [`QuotaLimitsEx`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct QuotaLimits {
        pub paged_pool: crate::Ptr = 0 | 0,
        pub non_paged_pool: crate::Ptr = 8 | 4,
        pub min_working_set: crate::Ptr = 16 | 8,
        pub max_working_set: crate::Ptr = 24 | 12,
        pub pagefile: crate::Ptr = 32 | 16,
        pub time_limit: u64 = 40 | 24,
    }
}
/// `sizeof(QUOTA_LIMITS)`.
pub const QUOTA_LIMITS_SIZE: usize = size_of::<QuotaLimits>();

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `PROCESS_POWER_THROTTLING_STATE` (`processthreadsapi.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PowerThrottling {
        pub version: u32 = 0,
        pub control_mask: u32 = 4,
        pub state_mask: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION` (`winternl.h`, whose
    /// reserved members are phnt's DPC and interrupt times and interrupt
    /// count): 100 ns units, the kernel time with the idle time in it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessorPerformance {
        pub idle_time: i64 = 0,
        pub kernel_time: i64 = 8,
        pub user_time: i64 = 16,
        pub dpc_time: i64 = 24,
        pub interrupt_time: i64 = 32,
        pub interrupt_count: u32 = 40,
        pub _reserved: u32 = 44,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding, plain)]
    /// `SYSTEM_REGISTRY_QUOTA_INFORMATION` (phnt's layout, inferred).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RegistryQuota {
        pub allowed: u32 = 0 | 0,
        pub used: u32 = 4 | 4,
        pub paged_pool: crate::Ptr = 8 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding, plain)]
    /// `MEMORY_RANGE_ENTRY`, which is `WIN32_MEMORY_RANGE_ENTRY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryRange {
        pub address: crate::Ptr = 0 | 0,
        pub size: crate::Ptr = 8 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding, plain)]
    /// `PROCESS_INSTRUMENTATION_CALLBACK_INFORMATION` (phnt's name): the long
    /// form of `ProcessInstrumentationCallback` (D990, D1192).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InstrumentationCallback {
        /// 0 for 64-bit code; 32-bit code gives 1 (inferred, D1192).
        pub version: u32 = 0 | 0,
        pub reserved: u32 = 4 | 4,
        pub callback: crate::Ptr = 8 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 16, no_padding, plain)]
    /// `LOADPARMS32`, the parameter block of `LoadModule` (Learn): its three
    /// strings, and a reserved `DWORD` with the padding after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LoadParms {
        pub environment: crate::Ptr = 0 | 0,
        pub command_line: crate::Ptr = 8 | 4,
        pub show: crate::Ptr = 16 | 8,
        pub reserved: crate::Ptr = 24 | 12,
    }
}

// ------------------------------------------------------- information classes (D1645)
//
// Structures of the native query calls. Their sizes are native run
// 52788880156's; the fields are phnt's (inferred).

crate::abi_struct! {
    #[layout(size = 64, x86 = 32, no_padding, plain)]
    /// `PROCESS_EXTENDED_BASIC_INFORMATION`: `ProcessBasicInformation`'s long
    /// form.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessExtendedBasicInformation {
        /// The size of the structure.
        pub size: crate::Ptr = 0 | 0,
        pub basic: crate::abi::ProcessBasicInformation = 8 | 4,
        /// Bit 1 is `IsWow64Process`.
        pub flags: u32 = 56 | 28,
        pub _pad: [u8; crate::pick(4, 0)] = 60 | 32,
    }
}

/// `PROCESS_EXTENDED_BASIC_INFORMATION.Flags.IsWow64Process`.
pub const EXTENDED_IS_WOW64: u32 = 2;

crate::abi_struct! {
    #[layout(size = 48, x86 = 48, no_padding, plain)]
    /// `SYSTEM_TIMEOFDAY_INFORMATION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemTimeOfDay {
        /// NT system times.
        pub boot_time: u64 = 0 | 0,
        pub current_time: u64 = 8 | 8,
        pub time_zone_bias: i64 = 16 | 16,
        pub time_zone_id: u32 = 24 | 24,
        pub reserved: u32 = 28 | 28,
        pub boot_time_bias: u64 = 32 | 32,
        pub sleep_time_bias: u64 = 40 | 40,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 12, no_padding, plain)]
    /// `SYSTEM_QUERY_TIME_ADJUST_INFORMATION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimeAdjustment {
        pub adjustment: u32 = 0 | 0,
        pub increment: u32 = 4 | 4,
        /// `GetSystemTimeAdjustment`'s `lpTimeAdjustmentDisabled`.
        pub disabled: u32 = 8 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 20, no_padding, plain)]
    /// The head of `SYSTEM_NUMA_INFORMATION` and its first node's processors.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NumaProcessorMap {
        pub highest_node: u32 = 0 | 0,
        pub reserved: u32 = 4 | 4,
        pub node0: crate::abi::GroupAffinity = 8 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 16, no_padding, plain)]
    /// `SYSTEM_BASIC_PERFORMANCE_INFORMATION`, in pages.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BasicPerformance {
        pub available: crate::Ptr = 0 | 0,
        pub committed: crate::Ptr = 8 | 4,
        pub commit_limit: crate::Ptr = 16 | 8,
        pub peak_commitment: crate::Ptr = 24 | 12,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 56, no_padding, plain)]
    /// `SYSTEM_MEMORY_USAGE_INFORMATION`, in bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MemoryUsage {
        pub total_physical: u64 = 0 | 0,
        pub available: u64 = 8 | 8,
        pub resident_available: u64 = 16 | 16,
        pub committed: u64 = 24 | 24,
        pub shared_committed: u64 = 32 | 32,
        pub commit_limit: u64 = 40 | 40,
        pub peak_commitment: u64 = 48 | 48,
    }
}
