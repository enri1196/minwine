//! advapi32's structures of the CryptoAPI, services and credentials that a
//! program gives (M11, D1308, D1309): `wincrypt.h`, `winsvc.h`,
//! `wincred.h`.

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `HMAC_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HmacInfo {
        pub alg: u32 = 0 | 0x0,
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub inner: crate::Ptr = 8 | 0x4,
        pub inner_len: u32 = 16 | 0x8,
        pub _pad2: [u8; crate::pick(4, 0)] = 20 | 0xC,
        pub outer: crate::Ptr = 24 | 0xC,
        pub outer_len: u32 = 32 | 0x10,
        pub _pad3: [u8; crate::pick(4, 0)] = 36 | 0x14,
    }
}
