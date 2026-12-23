//! WinINet's structures (`wininet.h`).

use crate::Ptr;

crate::abi_struct! {
    #[layout(size = 104, x86 = 0x3c, plain)]
    /// `URL_COMPONENTSA` and `URL_COMPONENTSW` (`wininet.h`): the same
    /// layout, the string pointers to bytes or to UTF-16 units
    /// (`InternetCrackUrlA/W`, D737). wininet.dll reads and writes it
    /// whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UrlComponents {
        pub struct_size: u32 = 0 | 0x0,
        pub scheme: Ptr = 8 | 0x4,
        pub scheme_length: u32 = 16 | 0x8,
        pub n_scheme: i32 = 20 | 0xc,
        pub host_name: Ptr = 24 | 0x10,
        pub host_name_length: u32 = 32 | 0x14,
        pub port: u16 = 36 | 0x18,
        pub user_name: Ptr = 40 | 0x1c,
        pub user_name_length: u32 = 48 | 0x20,
        pub password: Ptr = 56 | 0x24,
        pub password_length: u32 = 64 | 0x28,
        pub url_path: Ptr = 72 | 0x2c,
        pub url_path_length: u32 = 80 | 0x30,
        pub extra_info: Ptr = 88 | 0x34,
        pub extra_info_length: u32 = 96 | 0x38,
    }
}
