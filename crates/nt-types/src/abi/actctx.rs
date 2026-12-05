//! Activation contexts and thread creation (D688 rule 5, D689): the
//! activation stack and its frames that programs reach through
//! `TEB.ActivationContextStackPointer`, the answers
//! `RtlQueryInformationActivationContext` and the section lookups write
//! into a program's buffer, the `ACTCTX` a program passes to
//! `CreateActCtx`, and the `PS_ATTRIBUTE_LIST` kernelbase and ntdll pass to
//! the host's `NtCreateThreadEx`. On x64.
//!
//! Each size and offset is a literal from phnt (`ntsxs.h`, `ntpebteb.h`,
//! `ntpsapi.h`, read on 2026-12-03 for D683) or the SDK (`winnt.h`,
//! `winbase.h`), cross-checked against the offsets minwine's code reads
//! and writes today, which each struct names. Those users still spell the
//! layouts by hand; each copy goes in the commit that types its user
//! (D689's order).
//!
//! Padding (D688 rule 10, D689 §3): every x64 hole is a named `_pad*`
//! field, always zero, and each struct asserts that its fields add up to
//! its size. A struct written whole then stores the bytes today's writers
//! store: they zero the block first or write each hole as zero.
//! `ActCtxSectionKeyedData` is written only field by field, up to the
//! caller's `cbSize` (D689 §4); its holes are named the same way.

use core::mem::offset_of;

use crate::abi::{Guid, Plain};

/// `RTL_ACTIVATION_CONTEXT_STACK_FRAME_FLAG_*` (phnt `ntsxs.h`), and the
/// `Flags` values native runs showed in frames Windows pushes, under names
/// that say they were observed: phnt names no 0x20 bit.
pub mod frame_flags {
    pub const RELEASE_ON_DEACTIVATION: u32 = 0x1;
    pub const NO_DEACTIVATE: u32 = 0x2;
    pub const ON_FREE_LIST: u32 = 0x4;
    pub const HEAP_ALLOCATED: u32 = 0x8;
    pub const NOT_REALLY_ACTIVATED: u32 = 0x10;

    /// Each frame `ActivateActCtx` pushes (native run r4, D684).
    pub const OBSERVED_PUSHED: u32 = 0x28;
    /// A new thread's inherited frame, which owns its creator's reference
    /// (native run r5, D686): [`OBSERVED_PUSHED`] with
    /// [`RELEASE_ON_DEACTIVATION`] and [`NO_DEACTIVATE`].
    pub const OBSERVED_INHERITED: u32 = 0x2B;
    /// The frame of NULL on top while `DllMain(DLL_THREAD_ATTACH)` runs
    /// (native run r6, D687).
    pub const OBSERVED_INIT_ROUTINE: u32 = 0x20;

    const _: () = assert!(OBSERVED_INHERITED == OBSERVED_PUSHED | RELEASE_ON_DEACTIVATION | NO_DEACTIVATE);
}

crate::abi_struct! {
    #[layout(size = 0x28, no_padding, plain)]
    /// `ACTIVATION_CONTEXT_STACK` (phnt `ntsxs.h`): what
    /// `TEB.ActivationContextStackPointer` (0x2C8) points to. Today: ntdll
    /// `actctx.rs` `mod st` (`ACTIVE` 0, `FLAGS` 0x18, `NEXT_SEQ` 0x1C, `ID`
    /// 0x20, `SIZE` 0x28), a zeroed process-heap block whose `Flags`,
    /// sequence and id `stack` writes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActivationContextStack {
        /// `PRTL_ACTIVATION_CONTEXT_STACK_FRAME ActiveFrame`.
        pub active_frame: u64 = 0,
        /// `LIST_ENTRY FrameListCache` (`Flink`, `Blink`); minwine keeps
        /// it zero.
        pub frame_list_cache: [u64; 2] = 0x8,
        pub flags: u32 = 0x18,
        pub next_cookie_sequence_number: u32 = 0x1C,
        pub stack_id: u32 = 0x20,
        /// The tail padding; zero.
        pub _pad: u32 = 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 0x18, no_padding, plain)]
    /// `RTL_ACTIVATION_CONTEXT_STACK_FRAME` (phnt `ntsxs.h`; D683 item 8).
    /// Today: ntdll `actctx.rs` `mod fr` (`PREV` 0, `CTX` 8, `FLAGS` 0x10,
    /// `HEADER` 0x18); `push` and `push_init_frame` write the 4 bytes after
    /// `Flags` as zero. minwine's frame block puts its cookie after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RtlActivationContextStackFrame {
        pub previous: u64 = 0,
        pub activation_context: u64 = 0x8,
        /// [`frame_flags`].
        pub flags: u32 = 0x10,
        /// The tail padding; zero.
        pub _pad: u32 = 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `ACTIVATION_CONTEXT_BASIC_INFORMATION` (`winnt.h`), information
    /// class 1. Today: ntdll `RtlQueryInformationActivationContext` writes
    /// the handle at 0 and a zero `u64` at 8 (`dwFlags` and the hole).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActivationContextBasicInformation {
        pub act_ctx: u64 = 0,
        pub flags: u32 = 8,
        /// The tail padding; zero.
        pub _pad: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `ACTIVATION_CONTEXT_DETAILED_INFORMATION` (`winnt.h`), class 2: the
    /// fixed part, before the strings ntdll writes after it. Today: ntdll
    /// `actctx.rs` `detailed` zeroes 64 bytes, then writes 4, 8, 12, 16,
    /// 20, 28, 32, 40 and 56.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActivationContextDetailedInformation {
        pub flags: u32 = 0,
        pub format_version: u32 = 4,
        pub assembly_count: u32 = 8,
        pub root_manifest_path_type: u32 = 12,
        pub root_manifest_path_chars: u32 = 16,
        pub root_configuration_path_type: u32 = 20,
        pub root_configuration_path_chars: u32 = 24,
        pub app_dir_path_type: u32 = 28,
        pub app_dir_path_chars: u32 = 32,
        /// The hole before `lpRootManifestPath`; zero.
        pub _pad: u32 = 36,
        pub root_manifest_path: u64 = 40,
        pub root_configuration_path: u64 = 48,
        pub app_dir_path: u64 = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION` (`winnt.h`),
    /// class 3: the fixed part. The lengths are in bytes. Today: ntdll
    /// `actctx.rs` `assembly` zeroes 104 bytes, then writes 0, 4, 8, 12,
    /// 24, 44, 60, 64, 72 and 88.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActivationContextAssemblyDetailedInformation {
        pub flags: u32 = 0,
        pub encoded_assembly_identity_length: u32 = 4,
        pub manifest_path_type: u32 = 8,
        pub manifest_path_length: u32 = 12,
        /// `LARGE_INTEGER liManifestLastWriteTime`.
        pub manifest_last_write_time: u64 = 16,
        pub policy_path_type: u32 = 24,
        pub policy_path_length: u32 = 28,
        /// `LARGE_INTEGER liPolicyLastWriteTime`.
        pub policy_last_write_time: u64 = 32,
        pub metadata_satellite_roster_index: u32 = 40,
        pub manifest_version_major: u32 = 44,
        pub manifest_version_minor: u32 = 48,
        pub policy_version_major: u32 = 52,
        pub policy_version_minor: u32 = 56,
        pub assembly_directory_name_length: u32 = 60,
        pub assembly_encoded_assembly_identity: u64 = 64,
        pub assembly_manifest_path: u64 = 72,
        pub assembly_policy_path: u64 = 80,
        pub assembly_directory_name: u64 = 88,
        pub file_count: u32 = 96,
        /// The tail padding; zero.
        pub _pad: u32 = 100,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `ACTIVATION_CONTEXT_RUN_LEVEL_INFORMATION` (`winnt.h`), class 5;
    /// `RunLevel` is the `ACTCTX_REQUESTED_RUN_LEVEL` enum. Today: ntdll
    /// writes 0, the level and the UI access at 0, 4 and 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActivationContextRunLevelInformation {
        pub flags: u32 = 0,
        pub run_level: u32 = 4,
        pub ui_access: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `ACTIVATION_CONTEXT_COMPATIBILITY_INFORMATION` (`winnt.h`), class 6:
    /// the header only. Its `COMPATIBILITY_CONTEXT_ELEMENT Elements[]`
    /// (32 bytes each, 8-aligned) start at 8; minwine copies them from the
    /// compiled context as bytes. Today: ntdll writes the count at 0, zero
    /// at 4 and the elements from 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActivationContextCompatibilityInformation {
        pub element_count: u32 = 0,
        /// The hole before `Elements`; zero.
        pub _pad: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `COMPATIBILITY_CONTEXT_ELEMENT` (`winnt.h`): one of
    /// [`ActivationContextCompatibilityInformation`]'s elements, and the
    /// record of the compiled context's compatibility section (D708),
    /// which ntdll copies after the header. `type` is
    /// `ACTCTX_COMPATIBILITY_ELEMENT_TYPE` (1 `supportedOS`, 3
    /// `maxversiontested`, run r1). Before: `manifest::compile` wrote the
    /// GUID at 0, the type at 16, zero at 20 and `MaxVersionTested` at 24;
    /// `manifest::policy` read the GUID and the type byte at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CompatibilityContextElement {
        pub id: Guid = 0,
        pub kind: u32 = 16,
        /// The hole before `MaxVersionTested`; zero.
        pub _pad0: u32 = 20,
        pub max_version_tested: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// The DLL redirection section's `lpData` header
    /// (`ACTIVATION_CONTEXT_DATA_DLL_REDIRECTION` in ReactOS's and phnt's
    /// headers; not in the SDK), then its path segments
    /// ([`ActCtxDataDllRedirectionPathSegment`]) at `path_segment_offset`
    /// (D313, D708). Run r1 shows `ulLength` 20 for an entry: `size`. The
    /// other fields' meanings come from those headers. Before:
    /// `manifest::compile` `file` (size 0, flags 4, total path length 8,
    /// segment count 12, segment offset 16) and `manifest::blob`
    /// `dll_path`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActCtxDataDllRedirection {
        pub size: u32 = 0,
        pub flags: u32 = 4,
        pub total_path_length: u32 = 8,
        pub path_segment_count: u32 = 12,
        /// From the start of this header.
        pub path_segment_offset: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// One path segment of [`ActCtxDataDllRedirection`]
    /// (`ACTIVATION_CONTEXT_DATA_DLL_REDIRECTION_PATH_SEGMENT`, ReactOS and
    /// phnt): its length in bytes and its offset from the header. Before:
    /// `manifest::compile` `file` (20 and 24 from the header) and
    /// `manifest::blob` `dll_path`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActCtxDataDllRedirectionPathSegment {
        pub length: u32 = 0,
        pub offset: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// The window class section's `lpData`
    /// (`ACTIVATION_CONTEXT_DATA_WINDOW_CLASS_REDIRECTION` in ReactOS's and
    /// phnt's headers; not in the SDK), each offset from its start (D313,
    /// D708). Run r1 read a versioned class name through it; the other
    /// fields' meanings come from those headers. Before: `manifest::compile`
    /// `window_class` (size 0, flags 4, the versioned name's length 8 and
    /// offset 12, the DLL name's length 16 and offset 20).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActCtxDataWindowClassRedirection {
        pub size: u32 = 0,
        pub flags: u32 = 4,
        pub version_specific_class_name_length: u32 = 8,
        pub version_specific_class_name_offset: u32 = 12,
        pub dll_name_length: u32 = 16,
        pub dll_name_offset: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `ACTCTX_SECTION_KEYED_DATA_ASSEMBLY_METADATA` (`winnt.h`): the tail
    /// of [`ActCtxSectionKeyedData`]. ntdll does not write it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActCtxSectionKeyedDataAssemblyMetadata {
        pub information: u64 = 0,
        pub section_base: u64 = 8,
        pub section_length: u32 = 16,
        /// The hole before `lpSectionGlobalDataBase`.
        pub _pad0: u32 = 20,
        pub section_global_data_base: u64 = 24,
        pub section_global_data_length: u32 = 32,
        /// The tail padding.
        pub _pad1: u32 = 36,
    }
}

crate::abi_struct! {
    #[layout(size = 112, no_padding, plain)]
    /// `ACTCTX_SECTION_KEYED_DATA` (`winbase.h`): the answer of a section
    /// lookup, written up to the caller's `cbSize` and never whole (D689
    /// §4); see the `SIZE_*` constants. Today: ntdll `actctx.rs`
    /// `fill_keyed` (4, 8, 16, 24, 32, 40, 48, 56, then 64 and 68 when
    /// `cbSize` reaches 68 and 72) and `RtlFindActivationContextSectionGuid`
    /// (24 and 32); combase passes the 0x48 form (`activate.rs`
    /// `keyed_data`, [`SIZE_TO_FLAGS`](Self::SIZE_TO_FLAGS)) and reads
    /// `lpData`, `lpSectionGlobalData` and its length; comctl32 passes the
    /// 112-byte form.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActCtxSectionKeyedData {
        pub cb_size: u32 = 0,
        pub data_format_version: u32 = 4,
        pub data: u64 = 8,
        pub length: u32 = 16,
        /// The hole before `lpSectionGlobalData`.
        pub _pad0: u32 = 20,
        pub section_global_data: u64 = 24,
        pub section_global_data_length: u32 = 32,
        /// The hole before `lpSectionBase`.
        pub _pad1: u32 = 36,
        pub section_base: u64 = 40,
        pub section_total_length: u32 = 48,
        /// The hole before `hActCtx`.
        pub _pad2: u32 = 52,
        pub act_ctx: u64 = 56,
        pub assembly_roster_index: u32 = 64,
        pub flags: u32 = 68,
        pub assembly_metadata: ActCtxSectionKeyedDataAssemblyMetadata = 72,
    }
}

impl ActCtxSectionKeyedData {
    /// The `cbSize` that ends with `hActCtx` (0x40): the smallest ntdll
    /// accepts.
    pub const SIZE_TO_ACT_CTX: u32 = (offset_of!(ActCtxSectionKeyedData, act_ctx) + 8) as u32;
    /// The `cbSize` that ends with `ulAssemblyRosterIndex` (68): from it
    /// on, ntdll writes the index.
    pub const SIZE_TO_ASSEMBLY_ROSTER_INDEX: u32 =
        (offset_of!(ActCtxSectionKeyedData, assembly_roster_index) + 4) as u32;
    /// The `cbSize` that ends with `ulFlags` (72, the 0x48 form combase
    /// passes): from it on, ntdll writes the flags.
    pub const SIZE_TO_FLAGS: u32 = (offset_of!(ActCtxSectionKeyedData, flags) + 4) as u32;
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `ACTCTXW` (`winbase.h`). Today: kernelbase `actctx.rs` `create`
    /// reads `cbSize` 0, `dwFlags` 4, `lpSource` 8, `lpAssemblyDirectory`
    /// 24 and `lpResourceName` 32, field by field (D689 §4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActCtxW {
        pub cb_size: u32 = 0,
        pub flags: u32 = 4,
        pub source: u64 = 8,
        pub processor_architecture: u16 = 16,
        pub lang_id: u16 = 18,
        /// The hole before `lpAssemblyDirectory`.
        pub _pad: u32 = 20,
        pub assembly_directory: u64 = 24,
        pub resource_name: u64 = 32,
        pub application_name: u64 = 40,
        pub module: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `ACTCTXA` (`winbase.h`): [`ActCtxW`]'s layout with ANSI strings.
    /// Today: kernelbase `CreateActCtxA` reads it whole as `[u64; 7]` and
    /// replaces the strings at 8, 24, 32 and 40 (D689 §4: one 56-byte
    /// read).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ActCtxA {
        pub cb_size: u32 = 0,
        pub flags: u32 = 4,
        pub source: u64 = 8,
        pub processor_architecture: u16 = 16,
        pub lang_id: u16 = 18,
        /// The hole before `lpAssemblyDirectory`.
        pub _pad: u32 = 20,
        pub assembly_directory: u64 = 24,
        pub resource_name: u64 = 32,
        pub application_name: u64 = 40,
        pub module: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `PS_ATTRIBUTE` (phnt `ntpsapi.h`): `ULONG_PTR Attribute`, `SIZE_T
    /// Size`, the `Value`/`ValuePtr` union and `PSIZE_T ReturnLength`.
    /// Today: kernelbase `CreateRemoteThreadEx` and ntdll
    /// `RtlCreateUserThread` build it in `u64` arrays; the host's nt-abi
    /// `thread_attributes` reads it in 32-byte chunks.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PsAttribute {
        /// `PS_ATTRIBUTE_*` (`nt_types::sync::thread::ATTRIBUTE_*`).
        pub attribute: u64 = 0,
        pub size: u64 = 8,
        pub value: u64 = 16,
        pub return_length: u64 = 24,
    }
}

/// `PS_ATTRIBUTE_LIST` (phnt `ntpsapi.h`) with room for `N` attributes:
/// `SIZE_T TotalLength`, then the attributes. `TotalLength` counts the ones
/// in use, which may be fewer than `N`. Today: kernelbase's `[u64; 9]`
/// (`N` = 2, `TotalLength` 40 or 72) and ntdll's `[u64; 5]` (`N` = 1).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PsAttributeList<const N: usize> {
    pub total_length: u64,
    pub attributes: [PsAttribute; N],
}

impl<const N: usize> Plain for PsAttributeList<N> {
    const SIZE: usize = core::mem::size_of::<Self>();

    fn write_to(&self, out: &mut [u8]) {
        let out = &mut out[..Self::SIZE];
        self.total_length.write_to(&mut out[offset_of!(Self, total_length)..]);
        self.attributes.write_to(&mut out[offset_of!(Self, attributes)..]);
    }

    fn read_from(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.get(..Self::SIZE)?;
        Some(PsAttributeList {
            total_length: u64::read_from(&bytes[offset_of!(Self, total_length)..])?,
            attributes: <[PsAttribute; N]>::read_from(&bytes[offset_of!(Self, attributes)..])?,
        })
    }
}

crate::assert_layout!(PsAttributeList<1>, size = 40, no_padding, { total_length: 0, attributes: 8 });
crate::assert_layout!(PsAttributeList<2>, size = 72, no_padding, { total_length: 0, attributes: 8 });

#[cfg(test)]
mod tests;
