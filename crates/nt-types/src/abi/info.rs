//! The NT information classes of process, thread, object, synchronization,
//! section and token objects (phnt `ntpsapi.h`, `ntobapi.h`, `ntexapi.h`,
//! `ntioapi.h`, `ntmmapi.h`, `winnt.h`; x64), part 2's §H unit 8: what
//! nt-layer answers `NtQueryInformationProcess`, `NtQueryObject`,
//! `NtQueryEvent`, `NtQueryMutant`, `NtQuerySemaphore`,
//! `NtQueryIoCompletion`, `NtRemoveIoCompletionEx`, `NtQuerySection` and
//! `NtQueryInformationToken` with, and what kernelbase and ntdll read back.
//!
//! Each size and offset is a literal from the header, cross-checked against
//! the constants and literal offsets the writers and readers used (named at
//! each struct). nt-layer builds each answer as the whole struct (holes
//! zero, as its zeroed buffers left them).
//!
//! Part 2's §I unit 12 adds the timer classes nt-abi and the runtime
//! handle (`NtQueryTimer`, `NtSetTimerEx`) and the security descriptor's
//! and ACL's heads that nt-abi reads, beside `SID`.

use super::{ClientId, IoStatusBlock};

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x18, no_padding, plain)]
    /// `PROCESS_BASIC_INFORMATION`. It replaces
    /// `layout::process_basic_information` (`EXIT_STATUS` 0,
    /// `PEB_BASE_ADDRESS` 8, `AFFINITY_MASK` 16, `BASE_PRIORITY` 24,
    /// `UNIQUE_PROCESS_ID` 32, `INHERITED_FROM_UNIQUE_PROCESS_ID` 40, size
    /// 48); asserted against it before it went. Written by nt-layer
    /// `info.rs` `query_process` and `process.rs` `query`; read by kernelbase
    /// `create.rs` `basic` (once `[u64; 6]`: the exit status in word 0, the
    /// id in word 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProcessBasicInformation {
        /// `NTSTATUS ExitStatus`.
        pub exit_status: u32 = 0 | 0x0,
        /// The hole before `PebBaseAddress`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub peb_base_address: crate::Ptr = 8 | 0x4,
        /// `KAFFINITY AffinityMask`.
        pub affinity_mask: crate::Ptr = 16 | 0x8,
        /// `KPRIORITY BasePriority`.
        pub base_priority: i32 = 24 | 0xC,
        /// The hole before `UniqueProcessId`; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 28 | 0x10,
        pub unique_process_id: crate::SPtr = 32 | 0x10,
        pub inherited_from_unique_process_id: crate::SPtr = 40 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `KERNEL_USER_TIMES` (`ProcessTimes`, D278): four `LARGE_INTEGER`s. It
    /// replaces `layout::kernel_user_times` (0, 8, 16, 24, size 32); asserted
    /// against it before it went. Written by nt-layer `process.rs` `query`;
    /// read by kernelbase `create.rs` `GetProcessTimes` (once `[u64; 4]`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KernelUserTimes {
        pub create_time: i64 = 0 | 0x0,
        pub exit_time: i64 = 8 | 0x8,
        pub kernel_time: i64 = 16 | 0x10,
        pub user_time: i64 = 24 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `EVENT_BASIC_INFORMATION`. It replaces `sync::event::
    /// BASIC_INFORMATION_SIZE` (8). Written by nt-layer `waits.rs` `query`
    /// (the type, then the state, in order).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EventBasicInformation {
        /// `EVENT_TYPE EventType`: `NotificationEvent` 0,
        /// `SynchronizationEvent` 1.
        pub event_type: u32 = 0,
        /// `LONG EventState`: 1 signaled, 0 not.
        pub event_state: i32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `MUTANT_BASIC_INFORMATION`. It replaces `sync::mutant::
    /// BASIC_INFORMATION_SIZE` (8). Written by nt-layer `waits.rs` `query`
    /// (the count, the two flags as bytes, two zero bytes).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MutantBasicInformation {
        /// `LONG CurrentCount`: 1 free, less when owned.
        pub current_count: i32 = 0,
        /// `BOOLEAN OwnedByCaller`.
        pub owned_by_caller: u8 = 4,
        /// `BOOLEAN AbandonedState`.
        pub abandoned_state: u8 = 5,
        /// The tail padding; zero.
        pub _pad: [u8; 2] = 6,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `MUTANT_OWNER_INFORMATION`: the owner's `CLIENT_ID`. It replaces
    /// `sync::mutant::OWNER_INFORMATION_SIZE` (16). Written by nt-layer
    /// `waits.rs` `query` (the process id, then the thread id, as `u64`s).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MutantOwnerInformation {
        pub client_id: ClientId = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `SEMAPHORE_BASIC_INFORMATION`. It replaces `sync::semaphore::
    /// BASIC_INFORMATION_SIZE` (8). Written by nt-layer `waits.rs` `query`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SemaphoreBasicInformation {
        pub current_count: i32 = 0,
        pub maximum_count: i32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `IO_COMPLETION_BASIC_INFORMATION`. It replaces `sync::io_completion::
    /// BASIC_INFORMATION_SIZE` (4). Written by nt-layer `ports.rs` `query`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IoCompletionBasicInformation {
        /// `LONG Depth`: the packets queued.
        pub depth: i32 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `FILE_IO_COMPLETION_INFORMATION`, the entries of
    /// `NtRemoveIoCompletionEx` (`OVERLAPPED_ENTRY` has the same layout). It
    /// replaces `sync::io_completion::entry` (`KEY` 0, `CONTEXT` 8, `STATUS`
    /// 16, `INFORMATION` 24, size 32); asserted against it before it went.
    /// Written by nt-layer `ports.rs` `RemoveOp::reply` (one per packet, in
    /// order; the status zero-extended into the `IO_STATUS_BLOCK`'s first
    /// word, as `Output::io_status` writes it).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileIoCompletionInformation {
        /// `PVOID KeyContext`: the file's completion key.
        pub key_context: u64 = 0,
        /// `PVOID ApcContext`.
        pub apc_context: u64 = 8,
        pub io_status_block: IoStatusBlock = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `SECTION_BASIC_INFORMATION`. It replaces `section::basic_information`
    /// (`BASE_ADDRESS` 0, `ATTRIBUTES` 8, `MAXIMUM_SIZE` 16, size 24);
    /// asserted against it before it went. Written by nt-layer `sections.rs`
    /// `query` (the base address 0).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SectionBasicInformation {
        pub base_address: u64 = 0,
        /// `ULONG AllocationAttributes` (`SEC_*`).
        pub allocation_attributes: u32 = 8,
        /// The hole before `MaximumSize`; zero.
        pub _pad: u32 = 12,
        /// `LARGE_INTEGER MaximumSize`.
        pub maximum_size: i64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x30, no_padding, plain)]
    /// `SECTION_IMAGE_INFORMATION`: the one definition of the layout (part
    /// 2's §G unit 23 and §H unit 8). It replaces
    /// `section::image_information`'s offsets (`TRANSFER_ADDRESS` 0x00,
    /// `ZERO_BITS` 0x08, `MAXIMUM_STACK_SIZE` 0x10, `COMMITTED_STACK_SIZE`
    /// 0x18, `SUBSYSTEM_TYPE` 0x20, `SUBSYSTEM_VERSION` 0x24 (minor, then
    /// major), `OPERATING_SYSTEM_VERSION` 0x28 (major, then minor),
    /// `IMAGE_CHARACTERISTICS` 0x2C, `DLL_CHARACTERISTICS` 0x2E, `MACHINE`
    /// 0x30, `IMAGE_CONTAINS_CODE` 0x32, `IMAGE_FLAGS` 0x33, `LOADER_FLAGS`
    /// 0x34, `IMAGE_FILE_SIZE` 0x38, `CHECKSUM` 0x3C, size 0x40); asserted
    /// against them before they went. Built by `pe::section_image` from the
    /// headers (D445), kept in nt-layer's `ImageSection`, and copied out by
    /// nt-layer `sections.rs` `query`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SectionImageInformation {
        pub transfer_address: crate::Ptr = 0x00 | 0x0,
        pub zero_bits: u32 = 0x08 | 0x4,
        /// The hole before `MaximumStackSize`; zero.
        pub _pad: [u8; crate::pick(4, 0)] = 0x0C | 0x8,
        pub maximum_stack_size: crate::Ptr = 0x10 | 0x8,
        pub committed_stack_size: crate::Ptr = 0x18 | 0xc,
        pub sub_system_type: u32 = 0x20 | 0x10,
        pub sub_system_minor_version: u16 = 0x24 | 0x14,
        pub sub_system_major_version: u16 = 0x26 | 0x16,
        pub major_operating_system_version: u16 = 0x28 | 0x18,
        pub minor_operating_system_version: u16 = 0x2A | 0x1a,
        pub image_characteristics: u16 = 0x2C | 0x1c,
        pub dll_characteristics: u16 = 0x2E | 0x1e,
        pub machine: u16 = 0x30 | 0x20,
        /// `BOOLEAN ImageContainsCode`.
        pub image_contains_code: u8 = 0x32 | 0x22,
        /// `ImageFlags` (`section::image_flags`).
        pub image_flags: u8 = 0x33 | 0x23,
        pub loader_flags: u32 = 0x34 | 0x24,
        pub image_file_size: u32 = 0x38 | 0x28,
        pub check_sum: u32 = 0x3C | 0x2c,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x38, no_padding, plain)]
    /// `OBJECT_BASIC_INFORMATION` (`ObjectBasicInformation`). It replaces
    /// `layout::object_basic_information` (`ATTRIBUTES` 0, `GRANTED_ACCESS`
    /// 4, `HANDLE_COUNT` 8, `POINTER_COUNT` 12, size 56); asserted against it
    /// before it went. Written by nt-layer `objects.rs` `query`; kernelbase
    /// `mapping.rs` `CreateFileMappingW` queries it to check a handle.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectBasicInformation {
        /// `OBJ_*`.
        pub attributes: u32 = 0 | 0x0,
        pub granted_access: u32 = 4 | 0x4,
        pub handle_count: u32 = 8 | 0x8,
        pub pointer_count: u32 = 12 | 0xC,
        pub paged_pool_charge: u32 = 16 | 0x10,
        pub non_paged_pool_charge: u32 = 20 | 0x14,
        pub reserved: [u32; 3] = 24 | 0x18,
        pub name_info_size: u32 = 36 | 0x24,
        pub type_info_size: u32 = 40 | 0x28,
        pub security_descriptor_size: u32 = 44 | 0x2C,
        /// `LARGE_INTEGER CreationTime`.
        pub creation_time: i64 = 48 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 2, no_padding, plain)]
    /// `OBJECT_HANDLE_FLAG_INFORMATION` (`ObjectHandleFlagInformation`). It
    /// replaces `layout::object_handle_flag_information` (`INHERIT` 0,
    /// `PROTECT_FROM_CLOSE` 1, size 2); asserted against it before it went.
    /// Written by nt-layer `objects.rs` `query` and read by its `set`; read
    /// and written by kernelbase `process.rs` `GetHandleInformation` and
    /// `SetHandleInformation` (once `[u8; 2]`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectHandleFlagInformation {
        /// `BOOLEAN Inherit`.
        pub inherit: u8 = 0,
        /// `BOOLEAN ProtectFromClose`.
        pub protect_from_close: u8 = 1,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `OBJECT_TYPE_INFORMATION` (`ObjectTypeInformation`) up to the type
    /// name's text, which nt-layer places right after it. It replaces
    /// nt-layer `objects.rs`'s `TYPE_INFO_SIZE` (0x68). Written by nt-layer
    /// `objects.rs` `query`: `TypeName` (its `Buffer` the text after the
    /// struct), every other field zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectTypeInformation {
        pub type_name: super::UnicodeString = 0,
        pub total_number_of_objects: u32 = 16,
        pub total_number_of_handles: u32 = 20,
        pub total_paged_pool_usage: u32 = 24,
        pub total_non_paged_pool_usage: u32 = 28,
        pub total_name_pool_usage: u32 = 32,
        pub total_handle_table_usage: u32 = 36,
        pub high_water_number_of_objects: u32 = 40,
        pub high_water_number_of_handles: u32 = 44,
        pub high_water_paged_pool_usage: u32 = 48,
        pub high_water_non_paged_pool_usage: u32 = 52,
        pub high_water_name_pool_usage: u32 = 56,
        pub high_water_handle_table_usage: u32 = 60,
        pub invalid_attributes: u32 = 64,
        /// `GENERIC_MAPPING GenericMapping`: read, write, execute, all.
        pub generic_mapping: [u32; 4] = 68,
        pub valid_access_mask: u32 = 84,
        /// `BOOLEAN SecurityRequired`.
        pub security_required: u8 = 88,
        /// `BOOLEAN MaintainHandleCount`.
        pub maintain_handle_count: u8 = 89,
        pub type_index: u8 = 90,
        pub reserved_byte: u8 = 91,
        pub pool_type: u32 = 92,
        pub default_paged_pool_charge: u32 = 96,
        pub default_non_paged_pool_charge: u32 = 100,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `SID_AND_ATTRIBUTES` (`winnt.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SidAndAttributes {
        /// `PSID Sid`.
        pub sid: u64 = 0,
        pub attributes: u32 = 8,
        /// The tail padding; zero.
        pub _pad: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `TOKEN_MANDATORY_LABEL` (`winnt.h`, `TokenIntegrityLevel`). Written by
    /// nt-layer `tokens.rs` `integrity_level` (the SID right after it, its
    /// address at 0, the attributes at 8), which once wrote it by literal.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TokenMandatoryLabel {
        pub label: SidAndAttributes = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `TOKEN_OWNER` (`winnt.h`, `TokenOwner`). Written by nt-layer
    /// `tokens.rs` (D802), the owner SID right after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TokenOwner {
        /// `PSID Owner`.
        pub owner: u64 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `TOKEN_PRIMARY_GROUP` (`winnt.h`, `TokenPrimaryGroup`). Written by
    /// nt-layer `tokens.rs` (D802), the group SID right after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TokenPrimaryGroup {
        /// `PSID PrimaryGroup`.
        pub primary_group: u64 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `TOKEN_DEFAULT_DACL` (`winnt.h`, `TokenDefaultDacl`). Written by
    /// nt-layer `tokens.rs` (D802), the ACL right after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TokenDefaultDacl {
        /// `PACL DefaultDacl`.
        pub default_dacl: u64 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `SID` (`winnt.h`) with one sub-authority, the SDK's `sizeof(SID)`: a
    /// SID has `SubAuthorityCount` of them. Written by nt-layer `tokens.rs`
    /// `integrity_level` (the label's S-1-16-x: revision at 16, count at 17,
    /// the authority's last byte at 23, the RID at 24, after the 16-byte
    /// label).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Sid {
        pub revision: u8 = 0,
        pub sub_authority_count: u8 = 1,
        /// `SID_IDENTIFIER_AUTHORITY`: six bytes, big-endian.
        pub identifier_authority: [u8; 6] = 2,
        pub sub_authority: [u32; 1] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `TIMER_BASIC_INFORMATION` (phnt `ntexapi.h`), `NtQueryTimer`'s class
    /// 0. It replaces nt-abi `local::TIMER_BASIC_INFORMATION` (16). Runtime
    /// `timers.rs` `query_timer` writes `RemainingTime`, then `TimerState`,
    /// and leaves the 7 bytes after it as they are (timer probe run r1
    /// query-*, D345): never written whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimerBasicInformation {
        /// `LARGE_INTEGER RemainingTime`.
        pub remaining_time: i64 = 0,
        /// `BOOLEAN TimerState`: 1 signalled.
        pub timer_state: u8 = 8,
        /// The tail padding, which `NtQueryTimer` does not write.
        pub _pad: [u8; 7] = 9,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, no_padding, plain)]
    /// `TIMER_SET_COALESCABLE_TIMER_INFO` (phnt `ntexapi.h`),
    /// `NtSetTimerEx`'s class 0. It replaces nt-abi
    /// `local::TIMER_SET_COALESCABLE` (48) and the literals
    /// `decode_set_timer_ex` read it at (0, 8, 16, 24, 32, 40). Copied in
    /// whole by that decoder; `TolerableDelay` is not kept (D345).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimerSetCoalescableTimerInfo {
        /// `LARGE_INTEGER DueTime`.
        pub due_time: i64 = 0 | 0x0,
        /// `PTIMER_APC_ROUTINE TimerApcRoutine`.
        pub timer_apc_routine: crate::Ptr = 8 | 0x8,
        pub timer_context: crate::Ptr = 16 | 0xC,
        /// `PCOUNTED_REASON_CONTEXT WakeContext`.
        pub wake_context: crate::Ptr = 24 | 0x10,
        /// `ULONG Period`, which a negative `LONG` refuses.
        pub period: u32 = 32 | 0x14,
        pub tolerable_delay: u32 = 36 | 0x18,
        /// `PBOOLEAN PreviousState`.
        pub previous_state: crate::Ptr = 40 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// The head of `COUNTED_REASON_CONTEXT` (phnt `ntpoapi.h`; 40 bytes on
    /// x64 with its string union after these): `Version` and `Flags`, the
    /// only bytes nt-abi `decode_set_timer_ex` reads of a `WakeContext`
    /// (D345). The union is never read, so no struct covers it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CountedReasonContextHead {
        /// `POWER_REQUEST_CONTEXT_VERSION` (0).
        pub version: u32 = 0,
        /// `POWER_REQUEST_CONTEXT_SIMPLE_STRING` (1) or `_DETAILED_STRING`
        /// (2).
        pub flags: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0x14, no_padding, plain)]
    /// `SECURITY_DESCRIPTOR_RELATIVE` (`winnt.h`): the self-relative
    /// descriptor's head, its parts at byte offsets from its start (0 for
    /// none). nt-abi `registry.rs` `read_security_descriptor` reads it (one
    /// 20-byte read, as before) and builds its answer on it; the literals
    /// it used were 0, 2, 4 + 4 * i and the 20-byte size. nt-layer
    /// `registry/security.rs` builds a key's descriptor on it (`build`) and
    /// reads one (`parts`), once by the same literals.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SecurityDescriptorRelative {
        /// `SECURITY_DESCRIPTOR_REVISION` (1).
        pub revision: u8 = 0 | 0x0,
        pub sbz1: u8 = 1 | 0x1,
        /// `SECURITY_DESCRIPTOR_CONTROL` (`SE_*`).
        pub control: u16 = 2 | 0x2,
        pub owner: u32 = 4 | 0x4,
        pub group: u32 = 8 | 0x8,
        pub sacl: u32 = 12 | 0xC,
        pub dacl: u32 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `SECURITY_DESCRIPTOR` (`winnt.h`, x64): the absolute descriptor, its
    /// parts as pointers (NULL for none). Revision and Control are where
    /// [`SecurityDescriptorRelative`] has them. nt-abi `registry.rs`
    /// `read_security_descriptor` reads the 20-byte relative head first,
    /// then, without `SE_SELF_RELATIVE`, this whole (one 40-byte read, as
    /// before; the pointers once at `8 + 8 * i`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SecurityDescriptor {
        /// `SECURITY_DESCRIPTOR_REVISION` (1).
        pub revision: u8 = 0 | 0x0,
        pub sbz1: u8 = 1 | 0x1,
        /// `SECURITY_DESCRIPTOR_CONTROL` (`SE_*`).
        pub control: u16 = 2 | 0x2,
        /// The hole before `Owner`; never read.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `PSID Owner`.
        pub owner: crate::Ptr = 8 | 0x4,
        /// `PSID Group`.
        pub group: crate::Ptr = 16 | 0x8,
        /// `PACL Sacl`.
        pub sacl: crate::Ptr = 24 | 0xC,
        /// `PACL Dacl`.
        pub dacl: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `ACL` (`winnt.h`): the header its `AceCount` ACEs follow, `AclSize`
    /// bytes in all. nt-abi `registry.rs` reads its first 4 bytes, as
    /// before, for `AclSize` (once the literal 2). nt-layer
    /// `registry/security.rs` writes it (`acl`) and reads it (`entries`,
    /// `parts`), once by the literals 2 and 4.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Acl {
        pub acl_revision: u8 = 0 | 0x0,
        pub sbz1: u8 = 1 | 0x1,
        pub acl_size: u16 = 2 | 0x2,
        pub ace_count: u16 = 4 | 0x4,
        pub sbz2: u16 = 6 | 0x6,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `TRUSTEE_W` / `TRUSTEE_A` (`accctrl.h`, x64): who an access entry
    /// is for. advapi32 `security.rs` fills it (`BuildTrusteeWithNameW`)
    /// and reads it (`BuildSecurityDescriptorW`'s owner and group, D794).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Trustee {
        /// `PTRUSTEE pMultipleTrustee`: NULL (Learn: not supported).
        pub multiple_trustee: crate::Ptr = 0 | 0x0,
        /// `MULTIPLE_TRUSTEE_OPERATION`: `NO_MULTIPLE_TRUSTEE` (0).
        pub multiple_trustee_operation: u32 = 8 | 0x4,
        /// `TRUSTEE_FORM`: `TRUSTEE_IS_SID` (0), `TRUSTEE_IS_NAME` (1), ...
        pub trustee_form: u32 = 12 | 0x8,
        /// `TRUSTEE_TYPE`: `TRUSTEE_IS_UNKNOWN` (0), ...
        pub trustee_type: u32 = 16 | 0xC,
        /// The hole before `ptstrName`.
        pub _pad: [u8; crate::pick(4, 0)] = 20 | 0x10,
        /// `LPWSTR ptstrName`: the name, or the SID by `trustee_form`.
        pub name: crate::Ptr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, no_padding, plain)]
    /// `EXPLICIT_ACCESS_W` / `_A` (`accctrl.h`, x64): one access entry,
    /// its `TRUSTEE` inline from offset 16 (the fields of [`Trustee`],
    /// prefixed). advapi32 `security.rs` fills it
    /// (`BuildExplicitAccessWithNameW`) and reads it
    /// (`BuildSecurityDescriptorW`, D794).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExplicitAccess {
        pub access_permissions: u32 = 0 | 0x0,
        /// `ACCESS_MODE`: `GRANT_ACCESS` (1), `SET_ACCESS` (2), ...
        pub access_mode: u32 = 4 | 0x4,
        /// `grfInheritance`: the ACE inheritance flags.
        pub inheritance: u32 = 8 | 0x8,
        /// The hole before `Trustee`.
        pub _pad: [u8; crate::pick(4, 0)] = 12 | 0xC,
        pub trustee_multiple_trustee: crate::Ptr = 16 | 0xC,
        pub trustee_multiple_trustee_operation: u32 = 24 | 0x10,
        pub trustee_form: u32 = 28 | 0x14,
        pub trustee_type: u32 = 32 | 0x18,
        pub trustee_pad: [u8; crate::pick(4, 0)] = 36 | 0x1C,
        pub trustee_name: crate::Ptr = 40 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x28, no_padding, plain)]
    /// `OBJECTS_AND_SID` (`accctrl.h`): what a `TRUSTEE_IS_OBJECTS_AND_SID`
    /// trustee's name points to. advapi32 `trustee.rs` fills it (D1281).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectsAndSid {
        /// `ACE_OBJECT_TYPE_PRESENT` (1), `ACE_INHERITED_OBJECT_TYPE_PRESENT` (2).
        pub objects_present: u32 = 0 | 0x0,
        pub object_type_guid: [u8; 16] = 4 | 0x4,
        pub inherited_object_type_guid: [u8; 16] = 20 | 0x14,
        /// The hole before `pSid`.
        pub _pad: [u8; crate::pick(4, 0)] = 36 | 0x24,
        pub sid: crate::Ptr = 40 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `OBJECTS_AND_NAME_W` / `_A` (`accctrl.h`): what a
    /// `TRUSTEE_IS_OBJECTS_AND_NAME` trustee's name points to. advapi32
    /// `trustee.rs` fills it (D1281).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectsAndName {
        /// As [`ObjectsAndSid::objects_present`].
        pub objects_present: u32 = 0 | 0x0,
        /// `SE_OBJECT_TYPE`.
        pub object_type: u32 = 4 | 0x4,
        pub object_type_name: crate::Ptr = 8 | 0x8,
        pub inherited_object_type_name: crate::Ptr = 16 | 0xC,
        pub name: crate::Ptr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `INHERITED_FROMW` / `A` (`accctrl.h`): where an access entry was
    /// inherited from. advapi32 `inheritance.rs` fills and frees it (D1281).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InheritedFrom {
        /// 0 for an explicit entry, 1 for the parent's, 2 for its parent's.
        pub generation_gap: i32 = 0 | 0x0,
        /// The hole before `AncestorName`.
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub ancestor_name: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `ACE_HEADER` (`winnt.h`): the head of every ACE, `AceSize` bytes in
    /// all. nt-layer `registry/security.rs` writes and reads it as part of
    /// [`AccessAllowedAce`] (once the literals 0, 1, `at + 2`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AceHeader {
        /// `ACCESS_ALLOWED_ACE_TYPE` (0), `ACCESS_DENIED_ACE_TYPE` (1), ...
        pub ace_type: u8 = 0 | 0x0,
        /// `OBJECT_INHERIT_ACE` (1), `CONTAINER_INHERIT_ACE` (2), ...
        pub ace_flags: u8 = 1 | 0x1,
        pub ace_size: u16 = 2 | 0x2,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `ACCESS_ALLOWED_ACE` (`winnt.h`) up to `SidStart`, the first 4
    /// bytes of the SID that follows at 8 (`AceSize - 8` bytes); the SDK's
    /// `sizeof` is 12. The access-denied and audit ACEs share this layout.
    /// nt-layer `registry/security.rs` builds a key's DACL of these (`acl`)
    /// and reads any ACL's entries through it (`entries`: once `at + 4` for
    /// the mask and `at + 8` for the SID).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AccessAllowedAce {
        pub header: AceHeader = 0 | 0x0,
        /// `ACCESS_MASK Mask`.
        pub mask: u32 = 4 | 0x4,
    }
}
