//! The delay-load structures (the step 7 audit's part 2 §G unit 2): the
//! `IMAGE_DELAYLOAD_DESCRIPTOR` of an image's delay-import directory
//! (`winnt.h`), which rtl's `delayload` reads field by field from the
//! loaded image, and the `DELAYLOAD_INFO` a failure hook receives
//! (`delayloadhandler.h`), which ntdll builds on its stack.
//!
//! Each size and offset is a literal from llvm-mingw's headers (compiled
//! with `offsetof`), cross-checked against the offsets rtl's `delayload`
//! read and wrote before it used these (named at each struct). An x64 hole
//! is a named `_pad*` field, zero in everything minwine writes (D688 rule
//! 10).

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `IMAGE_DELAYLOAD_DESCRIPTOR` (`winnt.h`): every field after the
    /// attributes is an RVA, except the time stamp. Before: rtl
    /// `delayload.rs`'s `Descriptor` (these fields, read as the `u32`s at
    /// `addr + 4 * i`, `DESCRIPTOR_SIZE` 32; the DLL name's RVA at 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ImageDelayloadDescriptor {
        /// `Attributes.AllAttributes`: bit 0 is `RvaBased`
        /// ([`ATTRIBUTE_RVA_BASED`](Self::ATTRIBUTE_RVA_BASED)).
        pub attributes: u32 = 0 | 0x0,
        /// `DllNameRVA`.
        pub dll_name_rva: u32 = 4 | 0x4,
        /// `ModuleHandleRVA`.
        pub module_handle_rva: u32 = 8 | 0x8,
        /// `ImportAddressTableRVA`.
        pub import_address_table_rva: u32 = 12 | 0xC,
        /// `ImportNameTableRVA`.
        pub import_name_table_rva: u32 = 16 | 0x10,
        /// `BoundImportAddressTableRVA`.
        pub bound_import_address_table_rva: u32 = 20 | 0x14,
        /// `UnloadInformationTableRVA`.
        pub unload_information_table_rva: u32 = 24 | 0x18,
        pub time_date_stamp: u32 = 28 | 0x1C,
    }
}

impl ImageDelayloadDescriptor {
    /// `Attributes.RvaBased`.
    pub const ATTRIBUTE_RVA_BASED: u32 = 1;
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `DELAYLOAD_PROC_DESCRIPTOR` (`delayloadhandler.h`): the import a
    /// failed bind wanted.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DelayloadProcDescriptor {
        /// 1 when `Description` is a name, 0 for an ordinal.
        pub import_described_by_name: u32 = 0 | 0x0,
        /// The hole before `Description`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `Description`: the union of `LPCSTR Name` and `DWORD Ordinal`;
        /// an ordinal is written as the whole quadword.
        pub description: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, no_padding, plain)]
    /// `DELAYLOAD_INFO` (`delayloadhandler.h`, x64; native run r1 of
    /// `m9_delayload_probe`: `size=72`): what the DLL failure hook gets.
    /// Before: rtl `delayload.rs` `Info::to_bytes` (`Size` 0, the
    /// descriptor 8, the thunk 16, the DLL name 24, the procedure
    /// descriptor 32 and 40, the module 48, `Unused` 56, `LastError` 64,
    /// `INFO_SIZE` 72, every other byte zero).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DelayloadInfo {
        /// `sizeof(DELAYLOAD_INFO)`.
        pub size: u32 = 0 | 0x0,
        /// The hole before `DelayloadDescriptor`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `PCIMAGE_DELAYLOAD_DESCRIPTOR DelayloadDescriptor`.
        pub delayload_descriptor: crate::Ptr = 8 | 0x4,
        /// `PIMAGE_THUNK_DATA ThunkAddress`.
        pub thunk_address: crate::Ptr = 16 | 0x8,
        /// `LPCSTR TargetDllName`.
        pub target_dll_name: crate::Ptr = 24 | 0xC,
        pub target_api_descriptor: DelayloadProcDescriptor = 32 | 0x10,
        pub target_module_base: crate::Ptr = 48 | 0x18,
        pub unused: crate::Ptr = 56 | 0x1C,
        pub last_error: u32 = 64 | 0x20,
        /// The tail padding; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 0x24,
    }
}
