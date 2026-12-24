//! The DirectInput structures (D688 rule 5; the step 7 audit's §F unit 2
//! and §H unit 6): `dinput.h`, on x64 and x86, which declares them with no
//! `#pragma pack`. nt-layer's `dinput` writes the instances, the object
//! instances, the capabilities, the records and the property values into
//! the DLL's buffer, and reads the data format and the property header
//! where the program's pointers point; dinput-core reads the data format
//! again only to fault where the operation could not read (D457), and
//! sizes its buffers from these structs.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the sizes and offsets nt-layer's `dinput` and dinput-core wrote
//! by hand before (named at each struct). Holes are named fields
//! (`_pad*`), zero. A DirectX 3 form is the struct's prefix up to its
//! first DirectX 5 field: its size is that field's offset (`DX3_SIZE`).

use core::mem::offset_of;

use super::Guid;

crate::abi_struct! {
    #[layout(size = 32, x86 = 24, no_padding, plain)]
    /// `DIDATAFORMAT` (`dinput.h`). Before: nt-layer `dinput.rs`
    /// `FORMAT_SIZE` (32) and `set_format`'s `u32_at(&h, 0..16)` and
    /// `u64_at(&h, 24)`; dinput-core `set_data_format`'s `format + 16`,
    /// `format + 24` and `touch(format, 32)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiDataFormat {
        /// `dwSize`.
        pub size: u32 = 0 | 0,
        /// `dwObjSize`.
        pub obj_size: u32 = 4 | 4,
        /// `dwFlags` (`DIDF_*`).
        pub flags: u32 = 8 | 8,
        /// `dwDataSize`.
        pub data_size: u32 = 12 | 12,
        /// `dwNumObjs`.
        pub num_objs: u32 = 16 | 16,
        /// The hole before `rgodf`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 20,
        /// `rgodf`: the `dwNumObjs` objects' array.
        pub objects: crate::Ptr = 24 | 20,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 16, no_padding, plain)]
    /// `DIOBJECTDATAFORMAT` (`dinput.h`). Before: nt-layer `dinput.rs`
    /// `FORMAT_OBJECT_SIZE` (24) and `set_format`'s `u64_at(e, 0)`,
    /// `u32_at(e, 8..16)`; dinput-core `set_data_format`'s `24 * count` and
    /// `array + 24 * i`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiObjectDataFormat {
        /// `pguid`: the object's GUID, or NULL for any.
        pub guid: crate::Ptr = 0 | 0,
        /// `dwOfs`.
        pub ofs: u32 = 8 | 4,
        /// `dwType` (`DIDFT_*`).
        pub ty: u32 = 12 | 8,
        /// `dwFlags` (`DIDOI_*`).
        pub flags: u32 = 16 | 12,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 20, no_padding, plain)]
    /// `DIDEVICEOBJECTDATA` (`dinput.h`, DirectInput 8): its first 16 bytes
    /// are `DIDEVICEOBJECTDATA_DX3`. Before: nt-layer `dinput.rs`
    /// `RECORD_SIZE` (24), `RECORD_SIZE_DX3` (16) and `Record::bytes`;
    /// dinput-core `device.rs` `RECORD` and `RECORD_DX3`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiDeviceObjectData {
        /// `dwOfs`.
        pub ofs: u32 = 0 | 0,
        /// `dwData`.
        pub data: u32 = 4 | 4,
        /// `dwTimeStamp`.
        pub time_stamp: u32 = 8 | 8,
        /// `dwSequence`.
        pub sequence: u32 = 12 | 12,
        /// `uAppData`.
        pub app_data: crate::Ptr = 16 | 16,
    }
}

impl DiDeviceObjectData {
    /// `sizeof(DIDEVICEOBJECTDATA_DX3)`: the record without `uAppData`.
    pub const DX3_SIZE: usize = offset_of!(DiDeviceObjectData, app_data);
}

crate::abi_struct! {
    #[layout(size = 44, no_padding, plain)]
    /// `DIDEVCAPS` (`dinput.h`): its first 24 bytes are `DIDEVCAPS_DX3`.
    /// Before: nt-layer `dinput.rs` `CAPS` (44), `CAPS_DX3` (24) and
    /// `caps`' word array; dinput-core `device.rs` `CAPS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiDevCaps {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `dwFlags` (`DIDC_*`).
        pub flags: u32 = 4,
        /// `dwDevType`.
        pub dev_type: u32 = 8,
        /// `dwAxes`.
        pub axes: u32 = 12,
        /// `dwButtons`.
        pub buttons: u32 = 16,
        /// `dwPOVs`.
        pub povs: u32 = 20,
        /// `dwFFSamplePeriod`.
        pub ff_sample_period: u32 = 24,
        /// `dwFFMinTimeResolution`.
        pub ff_min_time_resolution: u32 = 28,
        /// `dwFirmwareRevision`.
        pub firmware_revision: u32 = 32,
        /// `dwHardwareRevision`.
        pub hardware_revision: u32 = 36,
        /// `dwFFDriverVersion`.
        pub ff_driver_version: u32 = 40,
    }
}

impl DiDevCaps {
    /// `sizeof(DIDEVCAPS_DX3)`: up to `dwPOVs`.
    pub const DX3_SIZE: usize = offset_of!(DiDevCaps, ff_sample_period);
}

crate::abi_struct! {
    #[layout(size = 1100, no_padding, plain)]
    /// `DIDEVICEINSTANCEW` (`dinput.h`): its first 1080 bytes are
    /// `DIDEVICEINSTANCE_DX3W`. Before: nt-layer `objects.rs` `INSTANCE_W`
    /// (1100), `INSTANCE_W_DX3` (1080) and `instance_bytes`' field order;
    /// dinput-core `di.rs` and `device.rs` `INSTANCE_W` (1100).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DiDeviceInstanceW {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `guidInstance`.
        pub instance: Guid = 4,
        /// `guidProduct`.
        pub product: Guid = 20,
        /// `dwDevType`.
        pub dev_type: u32 = 36,
        /// `tszInstanceName`: `MAX_PATH` units, NUL-terminated.
        pub instance_name: [u16; 260] = 40,
        /// `tszProductName`.
        pub product_name: [u16; 260] = 560,
        /// `guidFFDriver`.
        pub ff_driver: Guid = 1080,
        /// `wUsagePage`.
        pub usage_page: u16 = 1096,
        /// `wUsage`.
        pub usage: u16 = 1098,
    }
}

impl DiDeviceInstanceW {
    /// `sizeof(DIDEVICEINSTANCE_DX3W)`: up to `tszProductName`.
    pub const DX3_SIZE: usize = offset_of!(DiDeviceInstanceW, ff_driver);
}

crate::abi_struct! {
    #[layout(size = 580, no_padding, plain)]
    /// `DIDEVICEINSTANCEA` (`dinput.h`): its first 560 bytes are
    /// `DIDEVICEINSTANCE_DX3A`. Before: nt-layer `objects.rs` `INSTANCE_A`
    /// (580), `INSTANCE_A_DX3` (560); dinput-core `di.rs` `INSTANCE_A`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DiDeviceInstanceA {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `guidInstance`.
        pub instance: Guid = 4,
        /// `guidProduct`.
        pub product: Guid = 20,
        /// `dwDevType`.
        pub dev_type: u32 = 36,
        /// `tszInstanceName`: `MAX_PATH` bytes, NUL-terminated.
        pub instance_name: [u8; 260] = 40,
        /// `tszProductName`.
        pub product_name: [u8; 260] = 300,
        /// `guidFFDriver`.
        pub ff_driver: Guid = 560,
        /// `wUsagePage`.
        pub usage_page: u16 = 576,
        /// `wUsage`.
        pub usage: u16 = 578,
    }
}

impl DiDeviceInstanceA {
    /// `sizeof(DIDEVICEINSTANCE_DX3A)`: up to `tszProductName`.
    pub const DX3_SIZE: usize = offset_of!(DiDeviceInstanceA, ff_driver);
}

crate::abi_struct! {
    #[layout(size = 576, no_padding, plain)]
    /// `DIDEVICEOBJECTINSTANCEW` (`dinput.h`): its first 552 bytes are
    /// `DIDEVICEOBJECTINSTANCE_DX3W`. Before: nt-layer `objects.rs`
    /// `OBJECT_W` (576), `OBJECT_W_DX3` (552) and `object_bytes`' field
    /// order; dinput-core `device.rs` `OBJECT_W`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DiDeviceObjectInstanceW {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `guidType`.
        pub guid_type: Guid = 4,
        /// `dwOfs`.
        pub ofs: u32 = 20,
        /// `dwType` (`DIDFT_*`).
        pub ty: u32 = 24,
        /// `dwFlags` (`DIDOI_*`).
        pub flags: u32 = 28,
        /// `tszName`: `MAX_PATH` units, NUL-terminated.
        pub name: [u16; 260] = 32,
        /// `dwFFMaxForce`.
        pub ff_max_force: u32 = 552,
        /// `dwFFForceResolution`.
        pub ff_force_resolution: u32 = 556,
        /// `wCollectionNumber`.
        pub collection_number: u16 = 560,
        /// `wDesignatorIndex`.
        pub designator_index: u16 = 562,
        /// `wUsagePage`.
        pub usage_page: u16 = 564,
        /// `wUsage`.
        pub usage: u16 = 566,
        /// `dwDimension`.
        pub dimension: u32 = 568,
        /// `wExponent`.
        pub exponent: u16 = 572,
        /// `wReportId`.
        pub report_id: u16 = 574,
    }
}

impl DiDeviceObjectInstanceW {
    /// `sizeof(DIDEVICEOBJECTINSTANCE_DX3W)`: up to `tszName`.
    pub const DX3_SIZE: usize = offset_of!(DiDeviceObjectInstanceW, ff_max_force);
}

crate::abi_struct! {
    #[layout(size = 316, no_padding, plain)]
    /// `DIDEVICEOBJECTINSTANCEA` (`dinput.h`): its first 292 bytes are
    /// `DIDEVICEOBJECTINSTANCE_DX3A`. Before: nt-layer `objects.rs`
    /// `OBJECT_A` (316), `OBJECT_A_DX3` (292); dinput-core `enum_objects`'
    /// bare 316.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DiDeviceObjectInstanceA {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `guidType`.
        pub guid_type: Guid = 4,
        /// `dwOfs`.
        pub ofs: u32 = 20,
        /// `dwType` (`DIDFT_*`).
        pub ty: u32 = 24,
        /// `dwFlags` (`DIDOI_*`).
        pub flags: u32 = 28,
        /// `tszName`: `MAX_PATH` bytes, NUL-terminated.
        pub name: [u8; 260] = 32,
        /// `dwFFMaxForce`.
        pub ff_max_force: u32 = 292,
        /// `dwFFForceResolution`.
        pub ff_force_resolution: u32 = 296,
        /// `wCollectionNumber`.
        pub collection_number: u16 = 300,
        /// `wDesignatorIndex`.
        pub designator_index: u16 = 302,
        /// `wUsagePage`.
        pub usage_page: u16 = 304,
        /// `wUsage`.
        pub usage: u16 = 306,
        /// `dwDimension`.
        pub dimension: u32 = 308,
        /// `wExponent`.
        pub exponent: u16 = 312,
        /// `wReportId`.
        pub report_id: u16 = 314,
    }
}

impl DiDeviceObjectInstanceA {
    /// `sizeof(DIDEVICEOBJECTINSTANCE_DX3A)`: up to `tszName`.
    pub const DX3_SIZE: usize = offset_of!(DiDeviceObjectInstanceA, ff_max_force);
}

// The DirectX 3 forms' sizes, as the SDK's `_DX3` structs have them.
const _: () = {
    assert!(DiDeviceObjectData::DX3_SIZE == 16);
    assert!(DiDevCaps::DX3_SIZE == 24);
    assert!(DiDeviceInstanceW::DX3_SIZE == 1080);
    assert!(DiDeviceInstanceA::DX3_SIZE == 560);
    assert!(DiDeviceObjectInstanceW::DX3_SIZE == 552);
    assert!(DiDeviceObjectInstanceA::DX3_SIZE == 292);
};

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `DIPROPHEADER` (`dinput.h`). Before: nt-layer `props.rs`
    /// `HEADER_SIZE` (16) and `target`'s `u32_at(h, 0..12)`; dinput-core
    /// `get_property`'s and `set_property`'s `header + 16` and
    /// `touch(header, 16)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiPropHeader {
        /// `dwSize`: the whole property structure's.
        pub size: u32 = 0,
        /// `dwHeaderSize`: 16.
        pub header_size: u32 = 4,
        /// `dwObj`.
        pub obj: u32 = 8,
        /// `dwHow` (`DIPH_*`).
        pub how: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `DIPROPDWORD` (`dinput.h`). Before: nt-layer `props.rs`
    /// `prop_size`'s 20 and `u32_at(data, 0)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiPropDword {
        /// `diph`.
        pub header: DiPropHeader = 0,
        /// `dwData`.
        pub data: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `DIPROPRANGE` (`dinput.h`). Before: nt-layer `props.rs`
    /// `prop_size`'s 24 and `u32_at(data, 0)`/`u32_at(data, 4)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiPropRange {
        /// `diph`.
        pub header: DiPropHeader = 0,
        /// `lMin`.
        pub min: i32 = 16,
        /// `lMax`.
        pub max: i32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 20, no_padding, plain)]
    /// `DIPROPPOINTER` (`dinput.h`, DirectInput 8). Before: nt-layer
    /// `props.rs` `prop_size`'s 24 for `DIPROP_APPDATA` and
    /// `u64_at(data, 0)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DiPropPointer {
        /// `diph`.
        pub header: DiPropHeader = 0 | 0,
        /// `uData`.
        pub data: crate::Ptr = 16 | 16,
    }
}

crate::abi_struct! {
    #[layout(size = 536, no_padding, plain)]
    /// `DIPROPSTRING` (`dinput.h`). Before: nt-layer `props.rs`
    /// `prop_size`'s 536 and `get_prop`'s header bytes then
    /// `tchars(.., 260, true)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DiPropString {
        /// `diph`.
        pub header: DiPropHeader = 0,
        /// `wsz`: `MAX_PATH` units, NUL-terminated.
        pub text: [u16; 260] = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 552, no_padding, plain)]
    /// `DIPROPGUIDANDPATH` (`dinput.h`). Before: nt-layer `props.rs`
    /// `prop_size`'s 552 and `get_prop`'s header bytes, the GUID, then
    /// `tchars(.., 260, true)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DiPropGuidAndPath {
        /// `diph`.
        pub header: DiPropHeader = 0,
        /// `guidClass`.
        pub class: Guid = 16,
        /// `wszPath`: `MAX_PATH` units, NUL-terminated.
        pub path: [u16; 260] = 32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn a_guid_reads_back_from_its_bytes() {
        let g = Guid {
            data1: 0x6F1D_2B61,
            data2: 0xD5A0,
            data3: 0x11CF,
            data4: [0xBF, 0xC7, 0x44, 0x45, 0x53, 0x54, 0, 0],
        };
        let mut b = [0u8; 16];
        g.write_to(&mut b);
        assert_eq!(b[..8], [0x61, 0x2B, 0x1D, 0x6F, 0xA0, 0xD5, 0xCF, 0x11]);
        assert_eq!(Guid::from_bytes(b), g);
    }

    #[test]
    fn a_record_s_dx3_form_is_its_first_16_bytes() {
        let r = DiDeviceObjectData { ofs: 0x1E, data: 0x80, time_stamp: 7, sequence: 9, app_data: u64::MAX };
        let mut b = [0u8; 24];
        r.write_to(&mut b);
        assert_eq!(b[..16], [0x1E, 0, 0, 0, 0x80, 0, 0, 0, 7, 0, 0, 0, 9, 0, 0, 0]);
        assert_eq!(b[16..], [0xFF; 8]);
    }
}
