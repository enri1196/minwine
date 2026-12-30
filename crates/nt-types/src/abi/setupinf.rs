//! setupapi.dll's structures for INF files and cabinets (`setupapi.h`,
//! D1629). The header packs them to a byte on x86, where only the ends move:
//! no field has another place for it.

use crate::Ptr;

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, plain)]
    /// `INFCONTEXT`: a line of an open INF.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InfContext {
        /// `HINF`s.
        pub inf: Ptr = 0 | 0x0,
        pub current: Ptr = 8 | 0x4,
        pub section: u32 = 16 | 0x8,
        pub line: u32 = 20 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, plain)]
    /// `FILEPATHS_A` and `FILEPATHS_W`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FilePaths {
        pub target: Ptr = 0 | 0x0,
        pub source: Ptr = 8 | 0x4,
        pub error: u32 = 16 | 0x8,
        pub flags: u32 = 20 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, plain)]
    /// `CABINET_INFO_A` and `CABINET_INFO_W`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CabinetInfo {
        /// The next cabinet's folder, its name and its disk's.
        pub path: Ptr = 0 | 0x0,
        pub file: Ptr = 8 | 0x4,
        pub disk: Ptr = 16 | 0x8,
        pub set_id: u16 = 24 | 0xc,
        pub number: u16 = 26 | 0xe,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x14, plain)]
    /// `FILE_IN_CABINET_INFO_A` and `FILE_IN_CABINET_INFO_W` up to
    /// `FullTargetName`, which begins at [`FileInCabinet::TARGET`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileInCabinet {
        pub name: Ptr = 0 | 0x0,
        pub size: u32 = 8 | 0x4,
        pub error: u32 = 12 | 0x8,
        pub date: u16 = 16 | 0xc,
        pub time: u16 = 18 | 0xe,
        pub attributes: u16 = 20 | 0x10,
    }
}

impl FileInCabinet {
    /// `FullTargetName`'s offset, for characters of either width.
    pub const TARGET: usize = crate::pick(22, 18);
    /// `MAX_PATH`, its characters.
    pub const TARGET_ROOM: usize = 260;
}
