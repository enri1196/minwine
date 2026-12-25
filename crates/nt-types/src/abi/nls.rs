//! winnls.h's structures of the calendar and version functions (D1279).

crate::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// CALDATETIME (Learn; no SDK header has it).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CalDateTime {
        pub calendar: u32 = 0,
        pub era: u32 = 4,
        pub year: u32 = 8,
        pub month: u32 = 12,
        pub day: u32 = 16,
        pub day_of_week: u32 = 20,
        pub hour: u32 = 24,
        pub minute: u32 = 28,
        pub second: u32 = 32,
        /// 100 ns within the second.
        pub tick: u32 = 36,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// NLSVERSIONINFOEX; NLSVERSIONINFO is its first 12 bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NlsVersionInfoEx {
        pub size: u32 = 0,
        pub nls_version: u32 = 4,
        pub defined_version: u32 = 8,
        pub effective_id: u32 = 12,
        pub custom_version: [u32; 4] = 16,
    }
}
