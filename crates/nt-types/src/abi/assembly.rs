//! The global assembly cache's structures (`fusion.h`, D1634).

use crate::Ptr;

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, plain)]
    /// `ASSEMBLY_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AssemblyInfo {
        pub size: u32 = 0 | 0x0,
        /// `ASSEMBLYINFO_FLAG_*`.
        pub flags: u32 = 4 | 0x4,
        pub kilobytes: u64 = 8 | 0x8,
        pub path: Ptr = 16 | 0x10,
        pub path_room: u32 = 24 | 0x14,
    }
}
