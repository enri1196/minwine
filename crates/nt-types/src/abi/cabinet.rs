//! The File Decompression Interface's structures (`fdi.h`, D1627). The header
//! packs them to 4 bytes on x86 only, where that changes nothing.

use crate::Ptr;

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `ERF`: an operation's error.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CabErf {
        /// `FDIERROR_*`.
        pub oper: i32 = 0,
        pub kind: i32 = 4,
        pub error: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `FDICABINETINFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FdiCabinetInfo {
        pub size: u32 = 0,
        pub folders: u16 = 4,
        pub files: u16 = 6,
        pub set_id: u16 = 8,
        pub index: u16 = 10,
        pub reserve: u32 = 12,
        pub has_previous: u32 = 16,
        pub has_next: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x28, plain)]
    /// `FDINOTIFICATION`: what `FDICopy` tells its caller.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FdiNotification {
        pub cb: i32 = 0 | 0x0,
        pub psz1: Ptr = 8 | 0x4,
        pub psz2: Ptr = 16 | 0x8,
        pub psz3: Ptr = 24 | 0xc,
        pub user: Ptr = 32 | 0x10,
        pub file: Ptr = 40 | 0x14,
        pub date: u16 = 48 | 0x18,
        pub time: u16 = 50 | 0x1a,
        pub attributes: u16 = 52 | 0x1c,
        pub set_id: u16 = 54 | 0x1e,
        pub index: u16 = 56 | 0x20,
        pub folder: u16 = 58 | 0x22,
        pub error: i32 = 60 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, plain)]
    /// What an `HFDI` of our cabinet.dll points to: the caller's functions, in
    /// a block of the caller's allocator. Not Windows' own layout, which
    /// nothing documents.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FdiContext {
        pub signature: u32 = 0 | 0x0,
        pub alloc: Ptr = 8 | 0x4,
        pub free: Ptr = 16 | 0x8,
        pub open: Ptr = 24 | 0xc,
        pub read: Ptr = 32 | 0x10,
        pub write: Ptr = 40 | 0x14,
        pub close: Ptr = 48 | 0x18,
        pub seek: Ptr = 56 | 0x1c,
        pub erf: Ptr = 64 | 0x20,
    }
}
