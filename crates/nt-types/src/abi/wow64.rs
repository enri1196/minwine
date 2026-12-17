//! The x86 forms of the small structs the host writes for, or reads from,
//! a WoW64 (i386) process's 32-bit code (D1112). The host is x64, where
//! [`super::UnicodeString`] and [`super::IoStatusBlock`] have their 64-bit
//! layouts, so the 32-bit ones are separate structs with `u32` pointers.
//! Offsets are the SDK's for x86 (`winternl.h`, `ntdef.h`).

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `UNICODE_STRING` in 32-bit code: written by loader
    /// `process::x86::process_parameters` for each string of the 32-bit
    /// process parameters.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UnicodeString32 {
        pub length: u16 = 0,
        pub maximum_length: u16 = 2,
        pub buffer: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `CLIENT_ID` in 32-bit code: written by loader `process::x86::teb`
    /// at the TEB32's `ClientId`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClientId32 {
        pub unique_process: u32 = 0,
        pub unique_thread: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `IO_STATUS_BLOCK` in 32-bit code: written by nt-abi `wow64::finish`
    /// from the x64 block the handler filled in.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IoStatusBlock32 {
        pub status: u32 = 0,
        pub information: u32 = 4,
    }
}
