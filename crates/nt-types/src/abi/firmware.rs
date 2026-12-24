//! The firmware tables (M11, D797): `SYSTEM_FIRMWARE_TABLE_INFORMATION`,
//! the head of `NtQuerySystemInformation(SystemFirmwareTableInformation)`
//! that kernelbase's `GetSystemFirmwareTable` and
//! `EnumSystemFirmwareTables` send (phnt `ntexapi.h`; inferred, Learn does
//! not document it), `RawSMBIOSData`'s head (Learn, `GetSystemFirmwareTable`)
//! and the formatted areas of the SMBIOS structures minwine's table has
//! (DMTF DSP0134, SMBIOS 3.x: 7.1 BIOS Information, 7.2 System
//! Information, 7.4 System Enclosure, 7.33 System Boot Information, 7.45
//! End-of-Table). nt-layer `firmware.rs` builds the table from them.
//!
//! The SMBIOS structures are byte-packed (the specification places each
//! field at an offset with no alignment), so they are `packed`; each offset
//! is the specification's.

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `SYSTEM_FIRMWARE_TABLE_INFORMATION` (phnt `ntexapi.h`, inferred):
    /// `ProviderSignature`, `Action` (`SystemFirmwareTable_Enumerate` 0,
    /// `SystemFirmwareTable_Get` 1), `TableID`, `TableBufferLength`, then
    /// `TableBuffer[]` at 16. On output `TableBufferLength` is the length of
    /// the table (or the length needed); on input minwine does not read it,
    /// the room being the buffer's (D1030).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SystemFirmwareTableInformation {
        pub provider_signature: u32 = 0 | 0x0,
        pub action: u32 = 4 | 0x4,
        pub table_id: u32 = 8 | 0x8,
        pub table_buffer_length: u32 = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `RawSMBIOSData`'s head (Learn, `GetSystemFirmwareTable`):
    /// `Used20CallingMethod`, `SMBIOSMajorVersion`, `SMBIOSMinorVersion`,
    /// `DmiRevision`, `Length` (the structure table's bytes, which follow).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RawSmbiosData {
        pub used20_calling_method: u8 = 0,
        pub smbios_major_version: u8 = 1,
        pub smbios_minor_version: u8 = 2,
        pub dmi_revision: u8 = 3,
        pub length: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// An SMBIOS structure's header (DSP0134 6.1.2): `Type`, `Length` (of
    /// the formatted area, this header included), `Handle`.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SmbiosHeader {
        pub kind: u8 = 0,
        pub length: u8 = 1,
        pub handle: u16 = 2,
    }
}

crate::abi_struct! {
    #[layout(size = 26, no_padding, plain)]
    /// Type 0, BIOS Information (DSP0134 7.1), the 3.1+ formatted area
    /// (length 1Ah). String fields hold a string number, 0 for none.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SmbiosBiosInformation {
        pub header: SmbiosHeader = 0,
        pub vendor: u8 = 4,
        pub bios_version: u8 = 5,
        pub starting_address_segment: u16 = 6,
        pub release_date: u8 = 8,
        pub rom_size: u8 = 9,
        pub characteristics: u64 = 10,
        pub characteristics_extension: [u8; 2] = 18,
        pub system_bios_major_release: u8 = 20,
        pub system_bios_minor_release: u8 = 21,
        pub ec_firmware_major_release: u8 = 22,
        pub ec_firmware_minor_release: u8 = 23,
        pub extended_rom_size: u16 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 27, no_padding, plain)]
    /// Type 1, System Information (DSP0134 7.2), the 2.4+ formatted area
    /// (length 1Bh). `uuid` is in the 2.6+ byte order (7.2.1: the first
    /// three fields little-endian).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SmbiosSystemInformation {
        pub header: SmbiosHeader = 0,
        pub manufacturer: u8 = 4,
        pub product_name: u8 = 5,
        pub version: u8 = 6,
        pub serial_number: u8 = 7,
        pub uuid: [u8; 16] = 8,
        pub wake_up_type: u8 = 24,
        pub sku_number: u8 = 25,
        pub family: u8 = 26,
    }
}

crate::abi_struct! {
    #[layout(size = 22, no_padding, plain)]
    /// Type 3, System Enclosure (DSP0134 7.4), the 2.7+ formatted area
    /// with no contained elements (n = 0, m = 0: length 15h + 0 + 1).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SmbiosSystemEnclosure {
        pub header: SmbiosHeader = 0,
        pub manufacturer: u8 = 4,
        pub kind: u8 = 5,
        pub version: u8 = 6,
        pub serial_number: u8 = 7,
        pub asset_tag: u8 = 8,
        pub boot_up_state: u8 = 9,
        pub power_supply_state: u8 = 10,
        pub thermal_state: u8 = 11,
        pub security_status: u8 = 12,
        pub oem_defined: u32 = 13,
        pub height: u8 = 17,
        pub power_cords: u8 = 18,
        pub contained_element_count: u8 = 19,
        pub contained_element_record_length: u8 = 20,
        pub sku_number: u8 = 21,
    }
}

crate::abi_struct! {
    #[layout(size = 11, no_padding, plain)]
    /// Type 32, System Boot Information (DSP0134 7.33): six reserved bytes,
    /// then the first byte of the boot status (length 0Bh).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SmbiosSystemBoot {
        pub header: SmbiosHeader = 0,
        pub reserved: [u8; 6] = 4,
        pub boot_status: u8 = 10,
    }
}
