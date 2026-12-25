//! The registry's information structures (`wdm.h`, phnt `ntregapi.h`,
//! x64): what `NtQueryKey`, `NtEnumerateKey`, `NtQueryValueKey` and
//! `NtEnumerateValueKey` write, laid out as D305 records them, and the
//! entries of `NtQueryMultipleValueKey` and `RegQueryMultipleValues`.
//!
//! Each information struct is the fixed part, up to the variable-length
//! array that ends the SDK's struct (`Name[1]`, `Class[1]`, `Data[1]`): its
//! size is that array's offset, which is also the shortest buffer the call
//! accepts (nt-layer `registry/info.rs`, `fixed`). The SDK's `sizeof`
//! counts one element and the padding after it, so it is larger. The
//! offsets are literals from the SDK, cross-checked against the bytes
//! nt-layer writes (its tests compare them with native runs r3 and r4) and
//! the offsets the readers used (named at each struct). nt-layer writes
//! them; ntdll `uilang.rs`, kernelbase `registry.rs`/`registry_a.rs` and
//! bcrypt `config.rs`/`lib.rs` read them (D688 rule 5: one definition).
//!
//! `NtQueryOpenSubKeysEx`'s answer, [`KeyOpenSubkeysInformation`] and its
//! [`KeyPidArray`] entries, is laid out the same way: the fixed part, then
//! the array.

use super::UnicodeString;

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `KEY_BASIC_INFORMATION` (class `KeyBasicInformation`, 0) up to
    /// `Name`, which follows at 16 (`NameLength` bytes, no NUL); the SDK's
    /// `sizeof` is 24. Written by nt-layer `registry/info.rs` `key`
    /// (`kc::BASIC`: the time, 0, the name's length, then the name; fixed
    /// 16); read by ntdll `uilang.rs`, kernelbase `registry.rs` (`sid`,
    /// `clear`, `merge`: 12, 16) and bcrypt `config.rs` (12, 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyBasicInformation {
        /// `LARGE_INTEGER LastWriteTime`.
        pub last_write_time: i64 = 0 | 0x0,
        pub title_index: u32 = 8 | 0x8,
        pub name_length: u32 = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding, plain)]
    /// `KEY_NODE_INFORMATION` (class `KeyNodeInformation`, 1) up to `Name`,
    /// which follows at 24; the class, when the key has one, is at
    /// `ClassOffset` from the start (`u32::MAX` without one); the SDK's
    /// `sizeof` is 32. Written by nt-layer `registry/info.rs` `key`
    /// (`kc::NODE`: fixed 24, the class at the name's end aligned to 4,
    /// r4 `fullinfo-key`); read by kernelbase `registry.rs`
    /// (`RegEnumKeyExW`, `copy_tree`: 12, 16, 20, 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyNodeInformation {
        /// `LARGE_INTEGER LastWriteTime`.
        pub last_write_time: i64 = 0 | 0x0,
        pub title_index: u32 = 8 | 0x8,
        pub class_offset: u32 = 12 | 0xC,
        pub class_length: u32 = 16 | 0x10,
        pub name_length: u32 = 20 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 44, x86 = 0x2C, no_padding, plain)]
    /// `KEY_FULL_INFORMATION` (class `KeyFullInformation`, 2) up to
    /// `Class`, which follows at 44 (`ClassOffset` is 44 with a class,
    /// `u32::MAX` without); the SDK's `sizeof` is 48. Packed to 4 so the
    /// fixed part ends at 44: `LastWriteTime`'s 8-byte alignment would round
    /// the size to 48, and every SDK offset stays where it is (asserted).
    /// Written by nt-layer `registry/info.rs` `key` (`kc::FULL`, fixed 44,
    /// the class offset a literal 44 before); read by kernelbase
    /// `registry.rs` `query_info` (0, 12 to 40).
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyFullInformation {
        /// `LARGE_INTEGER LastWriteTime`.
        pub last_write_time: i64 = 0 | 0x0,
        pub title_index: u32 = 8 | 0x8,
        pub class_offset: u32 = 12 | 0xC,
        pub class_length: u32 = 16 | 0x10,
        pub sub_keys: u32 = 20 | 0x14,
        /// Bytes, as every length here.
        pub max_name_len: u32 = 24 | 0x18,
        pub max_class_len: u32 = 28 | 0x1C,
        pub values: u32 = 32 | 0x20,
        pub max_value_name_len: u32 = 36 | 0x24,
        pub max_value_data_len: u32 = 40 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `KEY_NAME_INFORMATION` (class `KeyNameInformation`, 3) up to `Name`,
    /// which follows at 4 (`NameLength` bytes, the key's full NT name, no
    /// NUL); the SDK's `sizeof` is 8. Written by nt-layer
    /// `registry/info.rs` `key` (`kc::NAME`, fixed 4); read by kernelbase
    /// `registry.rs` `name_of` and shell32 `lib.rs` `sid` (the length at 0,
    /// the name at 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyNameInformation {
        pub name_length: u32 = 0 | 0x0,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0xC, no_padding, plain)]
    /// `KEY_VALUE_BASIC_INFORMATION` (class `KeyValueBasicInformation`, 0)
    /// up to `Name`, which follows at 12; the SDK's `sizeof` is 16. Written
    /// by nt-layer `registry/info.rs` `value` (`vc::BASIC`, fixed 12); read
    /// by kernelbase `registry.rs` (`clear`, `merge`: 8, 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyValueBasicInformation {
        pub title_index: u32 = 0 | 0x0,
        /// `ULONG Type` (`REG_*`).
        pub type_: u32 = 4 | 0x4,
        pub name_length: u32 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0x14, no_padding, plain)]
    /// `KEY_VALUE_FULL_INFORMATION` (classes `KeyValueFullInformation`, 1,
    /// and `KeyValueFullInformationAlign64`, 3) up to `Name`, which follows
    /// at 20; the data is at `DataOffset` from the start; the SDK's
    /// `sizeof` is 24. Written by nt-layer `registry/info.rs` `value`
    /// (`vc::FULL`: fixed 20, the data at the name's end aligned to 8, r4
    /// `fullinfo`); read by kernelbase `registry.rs` (`enum_value`,
    /// `copy_tree`: 4 to 20).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyValueFullInformation {
        pub title_index: u32 = 0 | 0x0,
        /// `ULONG Type` (`REG_*`).
        pub type_: u32 = 4 | 0x4,
        pub data_offset: u32 = 8 | 0x8,
        pub data_length: u32 = 12 | 0xC,
        pub name_length: u32 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0xC, no_padding, plain)]
    /// `KEY_VALUE_PARTIAL_INFORMATION` (class
    /// `KeyValuePartialInformation`, 2) up to `Data`, which follows at 12
    /// (`DataLength` bytes); the SDK's `sizeof` is 16. Written by nt-layer
    /// `registry/info.rs` `value` (`vc::PARTIAL`: 0, the type, the data's
    /// length, then the data; fixed 12); read by ntdll `uilang.rs`,
    /// kernelbase `registry.rs` `value` and bcrypt `config.rs` and
    /// `lib.rs` (4, 8, 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyValuePartialInformation {
        pub title_index: u32 = 0 | 0x0,
        /// `ULONG Type` (`REG_*`).
        pub type_: u32 = 4 | 0x4,
        pub data_length: u32 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `KEY_VALUE_ENTRY` (`wdm.h`, `winternl.h`), an element of
    /// `NtQueryMultipleValueKey`'s `ValueEntries`. The caller sets
    /// `ValueName`; the call writes `DataLength`, `DataOffset` (into the
    /// value buffer) and `Type`, the 12 bytes from 8, and never the name or
    /// the hole at 20. Today: nt-abi `registry.rs` reads the name (stride
    /// 24, `VALUE_ENTRY_SIZE` before), nt-layer `registry/calls.rs` writes
    /// 8 to 20, and kernelbase `registry.rs` `RegQueryMultipleValuesW`
    /// builds the array and reads it back (0, 8, 12, 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyValueEntry {
        /// `PUNICODE_STRING ValueName`.
        pub value_name: crate::Ptr = 0 | 0x0,
        pub data_length: u32 = 8 | 0x4,
        pub data_offset: u32 = 12 | 0x8,
        /// `ULONG Type` (`REG_*`).
        pub type_: u32 = 16 | 0xC,
        /// The hole after `Type`; no one writes it.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `VALENTW` (`winreg.h` `value_entW`), an element of
    /// `RegQueryMultipleValuesW`'s list: the program sets `ve_valuename`,
    /// the call stores `ve_valuelen`, `ve_valueptr` and `ve_type` in that
    /// order and never the holes. kernelbase `registry.rs` (8, 16, 24 and
    /// the stride 32 before). `VALENTA` is the same layout
    /// ([`ValentA`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ValentW {
        /// `LPWSTR ve_valuename`.
        pub valuename: crate::Ptr = 0 | 0x0,
        pub valuelen: u32 = 8 | 0x4,
        /// The hole before `ve_valueptr`; never written.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0x8,
        /// `DWORD_PTR ve_valueptr`.
        pub valueptr: crate::Ptr = 16 | 0x8,
        pub type_: u32 = 24 | 0xC,
        /// The hole after `ve_type`; never written.
        pub _pad1: [u8; crate::pick(4, 0)] = 28 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `KEY_OPEN_SUBKEYS_INFORMATION` (phnt `ntregapi.h`,
    /// `NtQueryOpenSubKeysEx`) up to `KeyArray`, which follows at 8 (`Count`
    /// [`KeyPidArray`] entries, then the names they point to); the SDK's
    /// `sizeof` is 32. Written by nt-layer `registry/hivefile.rs`
    /// `open_subkeys` (the count at 0, the array at 8: once `8 + 24 * i`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyOpenSubkeysInformation {
        pub count: u32 = 0,
        /// The hole before `KeyArray`, which is 8-aligned; zero.
        pub _pad0: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, no_padding, plain)]
    /// `KEY_PID_ARRAY` (phnt `ntregapi.h`): one open key of
    /// [`KeyOpenSubkeysInformation`], the process holding it and the key's
    /// full name. Written by nt-layer `registry/hivefile.rs` `open_subkeys`
    /// (the pid at 0, `Length` and `MaximumLength` at 8 and 10, `Buffer` at
    /// 16, the name in the same buffer after the array).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyPidArray {
        /// `HANDLE ProcessId`.
        pub process_id: crate::Ptr = 0 | 0x0,
        pub key_name: UnicodeString = 8 | 0x4,
    }
}

/// `VALENTA` (`winreg.h` `value_entA`): `VALENTW`'s layout, the name an
/// `LPSTR`; kernelbase `registry_a.rs` `RegQueryMultipleValuesA` (8, 16,
/// 24, stride 32 before). One definition, so the offsets
/// `RegQueryMultipleValuesW`'s case checks are the ones the A form uses.
pub type ValentA = ValentW;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn the_headers_are_what_nt_layer_writes() {
        // nt-layer `registry/info.rs` `value_classes_match_the_native_bytes`
        // (r3 `buf-ntqueryvalue`, "sz" = "hello"): the header's 12 bytes,
        // then the data.
        let h = KeyValuePartialInformation { title_index: 0, type_: 1, data_length: 12 };
        let mut b = [0xAAu8; 12];
        h.write_to(&mut b);
        assert_eq!(b, [0, 0, 0, 0, 1, 0, 0, 0, 12, 0, 0, 0]);
        let k = KeyBasicInformation { last_write_time: 0x0102_0304_0506_0708, title_index: 0, name_length: 6 };
        let mut b = [0xAAu8; 16];
        k.write_to(&mut b);
        assert_eq!(b, [8, 7, 6, 5, 4, 3, 2, 1, 0, 0, 0, 0, 6, 0, 0, 0]);
        // r3 `buf-ntquerykey`, "buf" with no class: node information's
        // fixed part from 8 (the time before it is 0).
        let n = KeyNodeInformation { class_offset: u32::MAX, name_length: 6, ..Default::default() };
        let mut b = [0xAAu8; 24];
        n.write_to(&mut b);
        assert_eq!(b[8..], [0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 6, 0, 0, 0]);
        // r4 `fullinfo`: a value named "sz" with 12 bytes of data at 24.
        let f = KeyValueFullInformation { title_index: 0, type_: 1, data_offset: 24, data_length: 12, name_length: 4 };
        let mut b = [0xAAu8; 20];
        f.write_to(&mut b);
        assert_eq!(b, [0, 0, 0, 0, 1, 0, 0, 0, 24, 0, 0, 0, 12, 0, 0, 0, 4, 0, 0, 0]);
    }

    #[test]
    fn open_subkeys_entries_are_key_pid_arrays() {
        // nt-layer `m9_registry` `hive_files_save_load_unload_and_restore`:
        // Count at 0 and a zero hole before the array at 8; each entry's pid,
        // its name's two equal lengths and the name's address.
        let mut b = [0xAAu8; 8];
        KeyOpenSubkeysInformation { count: 2, _pad0: 0 }.write_to(&mut b);
        assert_eq!(b, [2, 0, 0, 0, 0, 0, 0, 0]);
        let name = UnicodeString { length: 0x30, maximum_length: 0x30, buffer: crate::abi::BuffPtr::new(0x3_0038) };
        let mut b = [0xAAu8; 24];
        KeyPidArray { process_id: 8, key_name: name }.write_to(&mut b);
        assert_eq!(b, [8, 0, 0, 0, 0, 0, 0, 0, 0x30, 0, 0x30, 0, 0, 0, 0, 0, 0x38, 0, 3, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn full_information_is_packed_to_its_class_offset() {
        assert_eq!((KeyFullInformation::SIZE, core::mem::align_of::<KeyFullInformation>()), (44, 4));
        let k =
            KeyFullInformation { last_write_time: 1, class_offset: 44, max_value_data_len: 0x0C, ..Default::default() };
        let mut b = [0xAAu8; 44];
        k.write_to(&mut b);
        assert_eq!(b[..8], [1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(b[12..16], [44, 0, 0, 0]);
        assert_eq!(b[40..], [0x0C, 0, 0, 0]);
    }
}
