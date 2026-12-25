//! `commctrl.h`'s structures of the up-down control and of ComboBoxEx
//! (D1223, D1224), written and checked as `commctrl.rs`'s are.

use super::NmHdr;

/// `CBEMAXSTRLEN`: the characters of [`NmCbeEndEditW`]'s text.
pub const CBE_MAX_STR_LEN: usize = 260;

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `UDACCEL`: UDM_SETACCEL and UDM_GETACCEL.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UdAccel {
        /// `nSec`: the seconds after which `inc` holds.
        pub sec: u32 = 0 | 0x0,
        /// `nInc`.
        pub inc: u32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `NMUPDOWN`: UDN_DELTAPOS.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmUpDown {
        pub hdr: NmHdr = 0 | 0x0,
        /// `iPos`.
        pub pos: i32 = 24 | 0xC,
        /// `iDelta`.
        pub delta: i32 = 28 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x24, no_padding, plain)]
    /// `COMBOBOXEXITEMW` (and `COMBOBOXEXITEMA`, the same layout with an
    /// ANSI `pszText`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ComboBoxExItemW {
        /// `mask` (`CBEIF_*`).
        pub mask: u32 = 0 | 0x0,
        /// The hole before `iItem`.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `iItem`.
        pub item: crate::SPtr = 8 | 0x4,
        /// `pszText`.
        pub text: crate::Ptr = 16 | 0x8,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 24 | 0xC,
        /// `iImage`.
        pub image: i32 = 28 | 0x10,
        /// `iSelectedImage`.
        pub selected_image: i32 = 32 | 0x14,
        /// `iOverlay`.
        pub overlay: i32 = 36 | 0x18,
        /// `iIndent`.
        pub indent: i32 = 40 | 0x1C,
        /// The hole before `lParam`.
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 0x20,
        pub lparam: crate::SPtr = 48 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x30, no_padding, plain)]
    /// `NMCOMBOBOXEXW` (and A): CBEN_INSERTITEM, CBEN_DELETEITEM and
    /// CBEN_GETDISPINFO.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmComboBoxExW {
        pub hdr: NmHdr = 0 | 0x0,
        /// `ceItem`.
        pub item: ComboBoxExItemW = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 560, x86 = 0x220, no_padding, plain)]
    /// `NMCBEENDEDITW`: CBEN_ENDEDITW.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmCbeEndEditW {
        pub hdr: NmHdr = 0 | 0x0,
        /// `fChanged`.
        pub changed: u32 = 24 | 0xC,
        /// `iNewSelection`.
        pub selection: i32 = 28 | 0x10,
        /// `szText`.
        pub text: [u16; CBE_MAX_STR_LEN] = 32 | 0x14,
        /// `iWhy` (`CBENF_*`).
        pub why: u32 = 552 | 0x21C,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 556 | 0x220,
    }
}

impl Default for NmCbeEndEditW {
    fn default() -> Self {
        NmCbeEndEditW {
            hdr: NmHdr::default(),
            changed: 0,
            selection: 0,
            text: [0; CBE_MAX_STR_LEN],
            why: 0,
            _pad0: [0; crate::pick(4, 0)],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 296, x86 = 0x11C, no_padding, plain)]
    /// `NMCBEENDEDITA`: CBEN_ENDEDITA.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmCbeEndEditA {
        pub hdr: NmHdr = 0 | 0x0,
        pub changed: u32 = 24 | 0xC,
        pub selection: i32 = 28 | 0x10,
        pub text: [u8; CBE_MAX_STR_LEN] = 32 | 0x14,
        pub why: u32 = 292 | 0x118,
    }
}

impl Default for NmCbeEndEditA {
    fn default() -> Self {
        NmCbeEndEditA { hdr: NmHdr::default(), changed: 0, selection: 0, text: [0; CBE_MAX_STR_LEN], why: 0 }
    }
}

crate::abi_struct! {
    #[layout(size = 552, x86 = 0x218, no_padding, plain)]
    /// `NMCBEDRAGBEGINW`: CBEN_DRAGBEGINW.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmCbeDragBeginW {
        pub hdr: NmHdr = 0 | 0x0,
        /// `iItemid`.
        pub item: i32 = 24 | 0xC,
        /// `szText`.
        pub text: [u16; CBE_MAX_STR_LEN] = 28 | 0x10,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 548 | 0x218,
    }
}

impl Default for NmCbeDragBeginW {
    fn default() -> Self {
        NmCbeDragBeginW { hdr: NmHdr::default(), item: 0, text: [0; CBE_MAX_STR_LEN], _pad0: [0; crate::pick(4, 0)] }
    }
}

crate::abi_struct! {
    #[layout(size = 288, x86 = 0x114, no_padding, plain)]
    /// `NMCBEDRAGBEGINA`: CBEN_DRAGBEGINA.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmCbeDragBeginA {
        pub hdr: NmHdr = 0 | 0x0,
        pub item: i32 = 24 | 0xC,
        pub text: [u8; CBE_MAX_STR_LEN] = 28 | 0x10,
    }
}

impl Default for NmCbeDragBeginA {
    fn default() -> Self {
        NmCbeDragBeginA { hdr: NmHdr::default(), item: 0, text: [0; CBE_MAX_STR_LEN] }
    }
}
