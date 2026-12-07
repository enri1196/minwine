//! WinINet's structures (`wininet.h`).

crate::abi_struct! {
    #[layout(size = 104, plain)]
    /// `URL_COMPONENTSA` and `URL_COMPONENTSW` (`wininet.h`): the same
    /// layout, the string pointers to bytes or to UTF-16 units
    /// (`InternetCrackUrlA/W`, D737). wininet.dll reads and writes it
    /// whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UrlComponents {
        pub struct_size: u32 = 0,
        pub scheme: u64 = 8,
        pub scheme_length: u32 = 16,
        pub n_scheme: i32 = 20,
        pub host_name: u64 = 24,
        pub host_name_length: u32 = 32,
        pub port: u16 = 36,
        pub user_name: u64 = 40,
        pub user_name_length: u32 = 48,
        pub password: u64 = 56,
        pub password_length: u32 = 64,
        pub url_path: u64 = 72,
        pub url_path_length: u32 = 80,
        pub extra_info: u64 = 88,
        pub extra_info_length: u32 = 96,
    }
}
