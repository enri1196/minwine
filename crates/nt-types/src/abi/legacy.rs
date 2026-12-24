//! Structures of older Win32 calls: OpenFile's and the notification
//! area's (D1202).

crate::abi_struct! {
    #[layout(size = 136, x86 = 136, no_padding, plain)]
    /// `OFSTRUCT` (`winbase.h`), the same in both widths.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct OfStruct {
        pub c_bytes: u8 = 0 | 0,
        pub fixed_disk: u8 = 1 | 1,
        pub err_code: u16 = 2 | 2,
        /// `Reserved1` and `Reserved2`: the file's MS-DOS date and time,
        /// which OF_VERIFY compares (inferred, D1202).
        pub date: u16 = 4 | 4,
        pub time: u16 = 6 | 6,
        pub path_name: [u8; 128] = 8 | 8,
    }
}

/// `NOTIFYICONDATAW`'s sizes: the Windows 95, 2000, XP and Vista ones
/// (`shellapi.h`, `NOTIFYICONDATAW_V1_SIZE` and so on).
pub const NOTIFY_ICON_DATA_W_SIZES: [u32; 4] = [
    crate::pick(168, 152) as u32,
    crate::pick(952, 936) as u32,
    crate::pick(968, 952) as u32,
    crate::pick(976, 956) as u32,
];
/// `NOTIFYICONDATAA`'s sizes.
pub const NOTIFY_ICON_DATA_A_SIZES: [u32; 4] = [
    crate::pick(104, 88) as u32,
    crate::pick(504, 488) as u32,
    crate::pick(520, 504) as u32,
    crate::pick(528, 508) as u32,
];
