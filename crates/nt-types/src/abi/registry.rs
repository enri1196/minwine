//! The registry's information structures (phnt `ntregapi.h`, x64): what
//! `NtQueryKey`, `NtEnumerateKey`, `NtQueryValueKey` and
//! `NtEnumerateValueKey` write (D690).
//!
//! Each struct is the fixed part, up to the variable-length array that
//! ends the SDK's struct (`Name[1]`, `Data[1]`): its size is that array's
//! offset, which is also the shortest buffer the call accepts (nt-layer
//! `registry/info.rs`, `fixed`). The SDK's `sizeof` counts one element and
//! the padding after it, so it is larger. The offsets are literals from
//! phnt, cross-checked against the bytes nt-layer writes (its tests
//! compare them with native runs r3 and r4) and the offsets the readers
//! use today (named at each struct).

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `KEY_BASIC_INFORMATION` (class `KeyBasicInformation`, 0) up to
    /// `Name`, which follows at 16 (`NameLength` bytes, no NUL); the SDK's
    /// `sizeof` is 24. Today: written by nt-layer `registry/info.rs` `key`
    /// (`kc::BASIC`: the time, 0, the name's length, then the name; fixed
    /// 16); read by ntdll `uilang.rs` (12, 16), kernelbase `registry.rs`
    /// and bcrypt `config.rs` (12, 16), still by hand.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyBasicInformation {
        /// `LARGE_INTEGER LastWriteTime`.
        pub last_write_time: i64 = 0,
        pub title_index: u32 = 8,
        pub name_length: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding)]
    /// `KEY_VALUE_PARTIAL_INFORMATION` (class
    /// `KeyValuePartialInformation`, 2) up to `Data`, which follows at 12
    /// (`DataLength` bytes); the SDK's `sizeof` is 16. Today: written by
    /// nt-layer `registry/info.rs` `value` (`vc::PARTIAL`: 0, the type,
    /// the data's length, then the data; fixed 12); read by ntdll
    /// `uilang.rs` (4, 8, 12), kernelbase `registry.rs` and bcrypt
    /// `config.rs` and `lib.rs` (4, 8, 12), still by hand.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyValuePartialInformation {
        pub title_index: u32 = 0,
        /// `ULONG Type` (`REG_*`).
        pub type_: u32 = 4,
        pub data_length: u32 = 8,
    }
}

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
    }
}
