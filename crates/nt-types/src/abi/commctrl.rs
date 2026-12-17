//! The common controls' structures (D688 rule 5): `commctrl.h`, on x64,
//! with `prsht.h`'s `PROPSHEETPAGEW` and `shlwapi.h`'s `DLLVERSIONINFO` and
//! `DLLVERSIONINFO2`, which comctl32's exports take. `NMHDR` (`winuser.h`),
//! `RECT` and `POINT` (`windef.h`), which these embed, are in `user.rs`.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets comctl32 read and wrote by hand before (named at
//! each struct) and with `offsetof` against mingw-w64's headers.
//!
//! Padding (rule 10): an x64 hole is a named field (`_pad*`), and each
//! struct asserts that its fields add up to its size.

use core::mem::{offset_of, size_of};

use super::{NmHdr, Point, Rect};

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x20, no_padding, plain)]
    /// `NMMOUSE` (`NMCLICK`): NM_CLICK and the other mouse notifications.
    /// Before: comctl32 `ctl.rs` `notify_mouse`, a zeroed `[u8; 56]` with
    /// the item at 24, its data at 32, the point at 40 and 44 and the hit
    /// information at 48.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmMouse {
        pub hdr: NmHdr = 0 | 0x0,
        /// `dwItemSpec`.
        pub item_spec: crate::Ptr = 24 | 0xC,
        /// `dwItemData`.
        pub item_data: crate::Ptr = 32 | 0x10,
        pub pt: Point = 40 | 0x14,
        /// `dwHitInfo` (an `LPARAM`).
        pub hit_info: crate::SPtr = 48 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x30, no_padding, plain)]
    /// `NMCUSTOMDRAW`: one NM_CUSTOMDRAW stage, the head of each control's
    /// larger custom-draw structure. Before: comctl32 `ctl.rs`
    /// `custom_draw` (stage 24, DC 32, rectangle 40, item 56, state 64,
    /// item lParam 72).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmCustomDraw {
        pub hdr: NmHdr = 0 | 0x0,
        /// `dwDrawStage`.
        pub draw_stage: u32 = 24 | 0xC,
        /// The hole before `hdc`.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x10,
        pub hdc: crate::SPtr = 32 | 0x10,
        pub rc: Rect = 40 | 0x14,
        /// `dwItemSpec`.
        pub item_spec: crate::Ptr = 56 | 0x24,
        /// `uItemState`.
        pub item_state: u32 = 64 | 0x28,
        /// The hole before `lItemlParam`.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 0x2C,
        /// `lItemlParam`.
        pub item_lparam: crate::SPtr = 72 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x30, no_padding, plain)]
    /// `TTTOOLINFOW` at its current size (`TTTOOLINFOW_V3_SIZE`, 72). The
    /// earlier sizes end before `lParam` (`TTTOOLINFOW_V1_SIZE`, 56) and
    /// before `lpReserved` (`TTTOOLINFOW_V2_SIZE`, 64): a program's
    /// structure is read and written only as far as its `cbSize`. Before:
    /// comctl32 `ctl.rs` `set_tool` and `del_tool`, a zeroed `[u8; 72]`
    /// with cbSize 72, the window at 8, the id at 16, the rectangle at 24
    /// and the text at 48.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TtToolInfoW {
        pub cb_size: u32 = 0 | 0x0,
        /// `uFlags` (`TTF_*`).
        pub flags: u32 = 4 | 0x4,
        pub hwnd: crate::SPtr = 8 | 0x8,
        /// `uId`.
        pub id: crate::Ptr = 16 | 0xC,
        pub rect: Rect = 24 | 0x10,
        pub hinst: crate::Ptr = 40 | 0x20,
        /// `lpszText`: a string, `LPSTR_TEXTCALLBACKW` or a resource id.
        pub text: crate::Ptr = 48 | 0x24,
        pub lparam: crate::SPtr = 56 | 0x28,
        /// `lpReserved`.
        pub reserved: crate::Ptr = 64 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 216, x86 = 0xBC, no_padding, plain)]
    /// `NMTTDISPINFOW`: TTN_GETDISPINFOW, a tooltip asking a tool's window
    /// for its text. Before: comctl32 `tooltip.rs` `fetch_text`, a zeroed
    /// `[u8; 216]` with lpszText at 24, szText at 32 and the tail (hinst,
    /// uFlags, lParam) after a 160-byte buffer, at 192, 200 and 208.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmTtDispInfoW {
        pub hdr: NmHdr = 0 | 0x0,
        /// `lpszText`: the text, a resource id of `hinst`, or `sz_text`.
        pub text: crate::Ptr = 24 | 0xC,
        /// `szText[80]`.
        pub sz_text: [u16; 80] = 32 | 0x10,
        pub hinst: crate::Ptr = 192 | 0xB0,
        /// `uFlags` (`TTF_*`).
        pub flags: u32 = 200 | 0xB4,
        /// The hole before `lParam`.
        pub _pad0: [u8; crate::pick(4, 0)] = 204 | 0xB8,
        pub lparam: crate::SPtr = 208 | 0xB8,
    }
}

impl Default for NmTtDispInfoW {
    /// All zero (`Default` is not derived for an 80-unit array).
    fn default() -> Self {
        NmTtDispInfoW {
            hdr: NmHdr::default(),
            text: 0,
            sz_text: [0; 80],
            hinst: 0,
            flags: 0,
            _pad0: [0; crate::pick(4, 0)],
            lparam: 0,
        }
    }
}

crate::abi_struct! {
    #[layout(size = 136, x86 = 0x6C, no_padding, plain)]
    /// `NMTTDISPINFOA`: TTN_GETDISPINFOA. Its `szText` is 80 bytes, so its
    /// tail starts 80 bytes before [`NmTtDispInfoW`]'s. Before: comctl32
    /// `tooltip.rs` `fetch_text`, the same buffer with the tail after an
    /// 80-byte buffer, at 112, 120 and 128.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmTtDispInfoA {
        pub hdr: NmHdr = 0 | 0x0,
        /// `lpszText`.
        pub text: crate::Ptr = 24 | 0xC,
        /// `szText[80]`.
        pub sz_text: [u8; 80] = 32 | 0x10,
        pub hinst: crate::Ptr = 112 | 0x60,
        /// `uFlags` (`TTF_*`).
        pub flags: u32 = 120 | 0x64,
        /// The hole before `lParam`.
        pub _pad0: [u8; crate::pick(4, 0)] = 124 | 0x68,
        pub lparam: crate::SPtr = 128 | 0x68,
    }
}

impl Default for NmTtDispInfoA {
    /// All zero (`Default` is not derived for an 80-byte array).
    fn default() -> Self {
        NmTtDispInfoA {
            hdr: NmHdr::default(),
            text: 0,
            sz_text: [0; 80],
            hinst: 0,
            flags: 0,
            _pad0: [0; crate::pick(4, 0)],
            lparam: 0,
        }
    }
}

crate::abi_struct! {
    #[layout(size = 88, x86 = 0x3C, no_padding, plain)]
    /// `TTHITTESTINFOW` (and `TTHITTESTINFOA`, whose `TTTOOLINFOA` has the
    /// same layout): TTM_HITTEST. Before: comctl32 `tooltip.rs`, the window
    /// at 0, the point at 8 and 12 and the TOOLINFO at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TtHitTestInfoW {
        pub hwnd: crate::SPtr = 0 | 0x0,
        pub pt: Point = 8 | 0x4,
        pub ti: TtToolInfoW = 16 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `TTGETTITLE`: TTM_GETTITLE. Before: comctl32 `tooltip.rs`, the icon
    /// at 4, the buffer's size at 8 and the buffer at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TtGetTitle {
        /// `dwSize`.
        pub size: u32 = 0 | 0x0,
        /// `uTitleBitmap`.
        pub bitmap: u32 = 4 | 0x4,
        /// `cch`: `title`'s size in characters.
        pub cch: u32 = 8 | 0x8,
        /// The hole before `pszTitle`.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        /// `pszTitle`.
        pub title: crate::Ptr = 16 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `TCITEMW` (and `TCITEMA`, the same layout with an ANSI `pszText`):
    /// TCM_INSERTITEM, TCM_SETITEM and TCM_GETITEM. After TCM_SETITEMEXTRA
    /// the program's structure is `TCITEMHEADER` (these fields up to
    /// `iImage`) followed by its own bytes from `lParam`'s offset on, as
    /// many as it asked for (8 to 200 here): those are copied raw, from
    /// `lparam`'s address. Before: comctl32 `tab.rs` `set_item` and
    /// `get_item`, the mask at 0, the state at 4, its mask at 8, the text
    /// at 16, its buffer's size at 24, the image at 28 and the data at 32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TcItemW {
        /// `mask` (`TCIF_*`).
        pub mask: u32 = 0 | 0x0,
        /// `dwState` (`TCIS_*`).
        pub state: u32 = 4 | 0x4,
        /// `dwStateMask`.
        pub state_mask: u32 = 8 | 0x8,
        /// The hole before `pszText`.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        /// `pszText`.
        pub text: crate::Ptr = 16 | 0xC,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 24 | 0x10,
        /// `iImage`.
        pub image: i32 = 28 | 0x14,
        /// `lParam`: the first 8 bytes of the program's data.
        pub lparam: crate::SPtr = 32 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0xC, no_padding, plain)]
    /// `TCHITTESTINFO`: TCM_HITTEST. Before: comctl32 `tab.rs`, the point
    /// at 0 and 4 and the flags at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TcHitTestInfo {
        pub pt: Point = 0 | 0x0,
        /// `flags` (`TCHT_*`).
        pub flags: u32 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 30, x86 = 0x12, no_padding)]
    /// `NMTCKEYDOWN`: TCN_KEYDOWN, declared under `#include <pshpack1.h>`,
    /// so packed to 1 (D688 rule 6): `wVKey` at 24 and `flags` at 26, 30
    /// bytes in all. Windows writes `flags` there (D710, run ctl-defects
    /// r1: bytes 24 to 32 `27 00 4d 01 00 00 00 00` for VK_RIGHT with
    /// lParam 0x014D0001). Before: comctl32 `tab.rs` `key`, a zeroed
    /// `[u8; 32]` with the key at 24 and the flags at 28.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTcKeyDown {
        pub hdr: NmHdr = 0 | 0x0,
        /// `wVKey`.
        pub vkey: u16 = 24 | 0xC,
        /// `flags`: the key message's lParam's high word.
        pub flags: u32 = 26 | 0xE,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `TBBUTTON`: TB_ADDBUTTONS, TB_INSERTBUTTON, TB_GETBUTTON and
    /// NMTOOLBAR's button. Before: comctl32 `toolbar.rs` `read_tbbutton`
    /// and TB_GETBUTTON, the bitmap at 0, the command at 4, the state at
    /// 8, the style at 9, the data at 16 and the string at 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbButton {
        /// `iBitmap`.
        pub bitmap: i32 = 0 | 0x0,
        /// `idCommand`.
        pub id_command: i32 = 4 | 0x4,
        /// `fsState` (`TBSTATE_*`).
        pub state: u8 = 8 | 0x8,
        /// `fsStyle` (`BTNS_*`).
        pub style: u8 = 9 | 0x9,
        /// `bReserved[6]` (x64), the hole before `dwData`.
        pub reserved: [u8; crate::pick(6, 2)] = 10 | 0xA,
        /// `dwData`.
        pub data: crate::Ptr = 16 | 0xC,
        /// `iString`: a string pool index or a string.
        pub string: crate::SPtr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, no_padding, plain)]
    /// `TBBUTTONINFOW` (and `TBBUTTONINFOA`, the same layout with an ANSI
    /// `pszText`): TB_GETBUTTONINFO and TB_SETBUTTONINFO. Before: comctl32
    /// `toolbar.rs` `get_info` and `set_info`, the mask at 4, the command
    /// at 8, the image at 12, the state at 16, the style at 17, the width
    /// at 18, the lParam at 24, the text at 32 and its size at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbButtonInfoW {
        pub cb_size: u32 = 0 | 0x0,
        /// `dwMask` (`TBIF_*`).
        pub mask: u32 = 4 | 0x4,
        /// `idCommand`.
        pub id_command: i32 = 8 | 0x8,
        /// `iImage`.
        pub image: i32 = 12 | 0xC,
        /// `fsState`.
        pub state: u8 = 16 | 0x10,
        /// `fsStyle`.
        pub style: u8 = 17 | 0x11,
        pub cx: u16 = 18 | 0x12,
        /// The hole before `lParam`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        pub lparam: crate::Ptr = 24 | 0x14,
        /// `pszText`.
        pub text: crate::Ptr = 32 | 0x18,
        /// `cchText`.
        pub cch_text: i32 = 40 | 0x1C,
        /// The tail padding.
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `TBADDBITMAP`: TB_ADDBITMAP. Before: comctl32 `toolbar.rs`
    /// `add_bitmap`, the instance at 0 and the id at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbAddBitmap {
        /// `hInst` (NULL: `id` is an HBITMAP).
        pub hinst: crate::Ptr = 0 | 0x0,
        /// `nID`.
        pub id: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 0x3C, no_padding, plain)]
    /// `NMTOOLBARW`: TBN_DROPDOWN and the other toolbar notifications
    /// about a button. Before: comctl32 `toolbar.rs` `dropdown`, a zeroed
    /// `[u8; 96]` with the item at 24, the button at 32 (its state at 40,
    /// style at 41, data at 48 and string at 56) and the rectangle at 80.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmToolbarW {
        pub hdr: NmHdr = 0 | 0x0,
        /// `iItem`: the button's command.
        pub item: i32 = 24 | 0xC,
        /// The hole before `tbButton`.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x10,
        /// `tbButton`.
        pub button: TbButton = 32 | 0x10,
        /// `cchText`.
        pub cch_text: i32 = 64 | 0x24,
        /// The hole before `pszText`.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 0x28,
        /// `pszText`.
        pub text: crate::Ptr = 72 | 0x28,
        /// `rcButton`.
        pub rc_button: Rect = 80 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 160, x86 = 0x70, no_padding, plain)]
    /// `NMTBCUSTOMDRAW`: the toolbar's NM_CUSTOMDRAW, an [`NmCustomDraw`]
    /// and the colours and modes a program may change. Before: comctl32
    /// `toolbar.rs` `paint` and `erase`, a zeroed `[u8; 160]`, and
    /// `draw_button` with the text colour at 104, the highlighted text's
    /// at 112, the face's at 116, the highlight's at 120, the hot track's
    /// at 124 and the background mode at 144.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTbCustomDraw {
        /// `nmcd`.
        pub nmcd: NmCustomDraw = 0 | 0x0,
        /// `hbrMonoDither`.
        pub hbr_mono_dither: crate::SPtr = 80 | 0x30,
        /// `hbrLines`.
        pub hbr_lines: crate::SPtr = 88 | 0x34,
        /// `hpenLines`.
        pub hpen_lines: crate::SPtr = 96 | 0x38,
        /// `clrText`.
        pub clr_text: u32 = 104 | 0x3C,
        /// `clrMark`.
        pub clr_mark: u32 = 108 | 0x40,
        /// `clrTextHighlight`.
        pub clr_text_highlight: u32 = 112 | 0x44,
        /// `clrBtnFace`.
        pub clr_btn_face: u32 = 116 | 0x48,
        /// `clrBtnHighlight`.
        pub clr_btn_highlight: u32 = 120 | 0x4C,
        /// `clrHighlightHotTrack`.
        pub clr_highlight_hot_track: u32 = 124 | 0x50,
        /// `rcText`.
        pub rc_text: Rect = 128 | 0x54,
        /// `nStringBkMode`.
        pub string_bk_mode: i32 = 144 | 0x64,
        /// `nHLStringBkMode`.
        pub hl_string_bk_mode: i32 = 148 | 0x68,
        /// `iListGap`.
        pub list_gap: i32 = 152 | 0x6C,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 156 | 0x70,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x24, no_padding, plain)]
    /// `NMTBDISPINFOW`: TBN_GETDISPINFOW. Before: comctl32 `toolbar.rs`
    /// `image_of`, a zeroed `[u8; 64]` with the mask at 24, the command at
    /// 28, the lParam at 32 and the image at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTbDispInfoW {
        pub hdr: NmHdr = 0 | 0x0,
        /// `dwMask` (`TBNF_*`).
        pub mask: u32 = 24 | 0xC,
        /// `idCommand`.
        pub id_command: i32 = 28 | 0x10,
        pub lparam: crate::Ptr = 32 | 0x14,
        /// `iImage`.
        pub image: i32 = 40 | 0x18,
        /// The hole before `pszText`.
        pub _pad0: [u8; crate::pick(4, 0)] = 44 | 0x1C,
        /// `pszText`.
        pub text: crate::Ptr = 48 | 0x1C,
        /// `cchText`.
        pub cch_text: i32 = 56 | 0x20,
        /// The tail padding.
        pub _pad1: [u8; crate::pick(4, 0)] = 60 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x18, no_padding, plain)]
    /// `NMTBHOTITEM`: TBN_HOTITEMCHANGE. Before: comctl32 `toolbar.rs`
    /// `set_hot`, a zeroed `[u8; 40]` with the old command at 24, the new
    /// at 28 and the flags at 32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTbHotItem {
        pub hdr: NmHdr = 0 | 0x0,
        /// `idOld`.
        pub id_old: i32 = 24 | 0xC,
        /// `idNew`.
        pub id_new: i32 = 28 | 0x10,
        /// `dwFlags` (`HICF_*`).
        pub flags: u32 = 32 | 0x14,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 36 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x1C, no_padding, plain)]
    /// `NMTBGETINFOTIPW`: TBN_GETINFOTIPW. Before: comctl32 `toolbar.rs`
    /// `tip_text`, a zeroed `[u8; 56]` with the buffer at 24, its size at
    /// 32, the command at 36 and the lParam at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTbGetInfoTipW {
        pub hdr: NmHdr = 0 | 0x0,
        /// `pszText`.
        pub text: crate::Ptr = 24 | 0xC,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 32 | 0x10,
        /// `iItem`: the button's command.
        pub item: i32 = 36 | 0x14,
        pub lparam: crate::SPtr = 40 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `NMTOOLTIPSCREATED`: NM_TOOLTIPSCREATED. Before: comctl32
    /// `toolbar.rs` WM_CREATE, a zeroed `[u8; 32]` with the tooltip at 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmToolTipsCreated {
        pub hdr: NmHdr = 0 | 0x0,
        /// `hwndToolTips`.
        pub hwnd_tooltips: crate::SPtr = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `TBINSERTMARK`: TB_GETINSERTMARK and TB_SETINSERTMARK. Before:
    /// comctl32 `toolbar.rs`, the button at 0 and the flags at 4.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbInsertMark {
        /// `iButton` (-1: none).
        pub button: i32 = 0 | 0x0,
        /// `dwFlags` (`TBIMHT_*`).
        pub flags: u32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `TBMETRICS`: TB_GETMETRICS and TB_SETMETRICS. Before: comctl32
    /// `toolbar.rs`, the mask at 4 and an offset table of the three pairs
    /// at 8, 16 and 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbMetrics {
        pub cb_size: u32 = 0 | 0x0,
        /// `dwMask` (`TBMF_*`).
        pub mask: u32 = 4 | 0x4,
        /// `cxPad`.
        pub cx_pad: i32 = 8 | 0x8,
        /// `cyPad`.
        pub cy_pad: i32 = 12 | 0xC,
        /// `cxBarPad`.
        pub cx_bar_pad: i32 = 16 | 0x10,
        /// `cyBarPad`.
        pub cy_bar_pad: i32 = 20 | 0x14,
        /// `cxButtonSpacing`.
        pub cx_button_spacing: i32 = 24 | 0x18,
        /// `cyButtonSpacing`.
        pub cy_button_spacing: i32 = 28 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xC, no_padding, plain)]
    /// `REBARINFO`: RB_GETBARINFO and RB_SETBARINFO. Before: comctl32
    /// `rebar.rs`, the size at 0, the mask at 4 and the image list at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RebarInfo {
        pub cb_size: u32 = 0 | 0x0,
        /// `fMask` (`RBIM_IMAGELIST`).
        pub mask: u32 = 4 | 0x4,
        pub himl: crate::SPtr = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 128, x86 = 0x64, no_padding, plain)]
    /// `REBARBANDINFOW` (and `REBARBANDINFOA`, the same layout with an
    /// ANSI `lpText`) at its current size, 128. The earlier sizes end
    /// after `wID` (`REBARBANDINFOW_V3_SIZE`, 76) and after `cxHeader`
    /// (`REBARBANDINFOW_V6_SIZE`, 108): a program's structure is read and
    /// written only as far as its `cbSize`. Before: comctl32 `rebar.rs`
    /// `set_band` and `get_band`, the mask at 4, the style at 8, the
    /// colours at 12 and 16, the text at 24, its buffer's size at 32, the
    /// image at 36, the child at 40, its sizes at 48 and 52, the width at
    /// 56, the bitmap at 64, the id at 72, the child's heights at 76, 80
    /// and 84, the ideal width at 88, the lParam at 96, the header at
    /// 104, the chevron at 108 and its state at 124.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RebarBandInfoW {
        pub cb_size: u32 = 0 | 0x0,
        /// `fMask` (`RBBIM_*`).
        pub mask: u32 = 4 | 0x4,
        /// `fStyle` (`RBBS_*`).
        pub style: u32 = 8 | 0x8,
        /// `clrFore`.
        pub clr_fore: u32 = 12 | 0xC,
        /// `clrBack`.
        pub clr_back: u32 = 16 | 0x10,
        /// The hole before `lpText`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        /// `lpText`.
        pub text: crate::Ptr = 24 | 0x14,
        /// `cch`.
        pub cch: u32 = 32 | 0x18,
        /// `iImage`.
        pub image: i32 = 36 | 0x1C,
        /// `hwndChild`.
        pub hwnd_child: crate::SPtr = 40 | 0x20,
        /// `cxMinChild`.
        pub cx_min_child: u32 = 48 | 0x24,
        /// `cyMinChild`.
        pub cy_min_child: u32 = 52 | 0x28,
        pub cx: u32 = 56 | 0x2C,
        /// The hole before `hbmBack`.
        pub _pad1: [u8; crate::pick(4, 0)] = 60 | 0x30,
        /// `hbmBack`.
        pub hbm_back: crate::SPtr = 64 | 0x30,
        /// `wID`.
        pub id: u32 = 72 | 0x34,
        /// `cyChild`.
        pub cy_child: u32 = 76 | 0x38,
        /// `cyMaxChild`.
        pub cy_max_child: u32 = 80 | 0x3C,
        /// `cyIntegral`.
        pub cy_integral: u32 = 84 | 0x40,
        /// `cxIdeal`.
        pub cx_ideal: u32 = 88 | 0x44,
        /// The hole before `lParam`.
        pub _pad2: [u8; crate::pick(4, 0)] = 92 | 0x48,
        pub lparam: crate::SPtr = 96 | 0x48,
        /// `cxHeader`.
        pub cx_header: u32 = 104 | 0x4C,
        /// `rcChevronLocation`.
        pub rc_chevron_location: Rect = 108 | 0x50,
        /// `uChevronState`.
        pub chevron_state: u32 = 124 | 0x60,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, no_padding, plain)]
    /// `NMREBAR`: RBN_DELETINGBAND and RBN_DELETEDBAND. Before: comctl32
    /// `rebar.rs` `delete`, a zeroed `[u8; 48]` with the mask at 24, the
    /// band at 28, its style at 32, its id at 36 and its lParam at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmRebar {
        pub hdr: NmHdr = 0 | 0x0,
        /// `dwMask` (`RBNM_*`).
        pub mask: u32 = 24 | 0xC,
        /// `uBand`.
        pub band: u32 = 28 | 0x10,
        /// `fStyle`.
        pub style: u32 = 32 | 0x14,
        /// `wID`.
        pub id: u32 = 36 | 0x18,
        pub lparam: crate::SPtr = 40 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x2C, no_padding, plain)]
    /// `NMREBARCHEVRON`: RBN_CHEVRONPUSHED. Before: comctl32 `rebar.rs`
    /// `chevron`, a zeroed `[u8; 64]` with the band at 24, its id at 28,
    /// its lParam at 32, the chevron at 40 and RB_PUSHCHEVRON's lParam at
    /// 56.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmRebarChevron {
        pub hdr: NmHdr = 0 | 0x0,
        /// `uBand`.
        pub band: u32 = 24 | 0xC,
        /// `wID`.
        pub id: u32 = 28 | 0x10,
        pub lparam: crate::SPtr = 32 | 0x14,
        pub rc: Rect = 40 | 0x18,
        /// `lParamNM`.
        pub lparam_nm: crate::SPtr = 56 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `NMTRBTHUMBPOSCHANGING`: TRBN_THUMBPOSCHANGING (D743), the new
    /// position and the TB_* code that moves the slider.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTrbThumbPosChanging {
        pub hdr: NmHdr = 0 | 0x0,
        /// `dwPos`.
        pub pos: u32 = 24 | 0xC,
        /// `nReason` (a TB_* code).
        pub reason: i32 = 28 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `RBHITTESTINFO`: RB_HITTEST. Before: comctl32 `rebar.rs`, the point
    /// at 0 and 4, the flags at 8 and the band at 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RbHitTestInfo {
        pub pt: Point = 0 | 0x0,
        /// `flags` (`RBHT_*`).
        pub flags: u32 = 8 | 0x8,
        /// `iBand` (-1: none).
        pub band: i32 = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 160, x86 = 0x60, no_padding, plain)]
    /// `TASKDIALOGCONFIG`: TaskDialogIndirect's configuration, declared
    /// under `#include <pshpack1.h>`, so packed to 1 (D688 rule 6) with its
    /// pointers at 4 mod 8. Before: comctl32 `taskdialog.rs`'s `C_*`
    /// offsets (parent 4, instance 12, flags 20, common buttons 24, title
    /// 28, main icon 36, instruction 44, content 52, button count 60,
    /// buttons 64, default button 72, radio count 76, radios 80, default
    /// radio 88, verification 92, expanded 100, footer icon 124, footer
    /// 132, callback 140, its data 148, width 156) and `CONFIG_SIZE` 160.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TaskDialogConfig {
        pub cb_size: u32 = 0 | 0x0,
        /// `hwndParent`.
        pub hwnd_parent: crate::SPtr = 4 | 0x4,
        /// `hInstance`.
        pub hinstance: crate::Ptr = 12 | 0x8,
        /// `dwFlags` (`TDF_*`).
        pub flags: u32 = 20 | 0xC,
        /// `dwCommonButtons` (`TDCBF_*`).
        pub common_buttons: u32 = 24 | 0x10,
        /// `pszWindowTitle`.
        pub window_title: crate::Ptr = 28 | 0x14,
        /// `hMainIcon` or `pszMainIcon`.
        pub main_icon: crate::Ptr = 36 | 0x18,
        /// `pszMainInstruction`.
        pub main_instruction: crate::Ptr = 44 | 0x1C,
        /// `pszContent`.
        pub content: crate::Ptr = 52 | 0x20,
        /// `cButtons`.
        pub c_buttons: u32 = 60 | 0x24,
        /// `pButtons` ([`TaskDialogButton`]s).
        pub buttons: crate::Ptr = 64 | 0x28,
        /// `nDefaultButton`.
        pub default_button: i32 = 72 | 0x2C,
        /// `cRadioButtons`.
        pub c_radio_buttons: u32 = 76 | 0x30,
        /// `pRadioButtons` ([`TaskDialogButton`]s).
        pub radio_buttons: crate::Ptr = 80 | 0x34,
        /// `nDefaultRadioButton`.
        pub default_radio_button: i32 = 88 | 0x38,
        /// `pszVerificationText`.
        pub verification_text: crate::Ptr = 92 | 0x3C,
        /// `pszExpandedInformation`.
        pub expanded_information: crate::Ptr = 100 | 0x40,
        /// `pszExpandedControlText`.
        pub expanded_control_text: crate::Ptr = 108 | 0x44,
        /// `pszCollapsedControlText`.
        pub collapsed_control_text: crate::Ptr = 116 | 0x48,
        /// `hFooterIcon` or `pszFooterIcon`.
        pub footer_icon: crate::Ptr = 124 | 0x4C,
        /// `pszFooter`.
        pub footer: crate::Ptr = 132 | 0x50,
        /// `pfCallback`.
        pub callback: crate::Ptr = 140 | 0x54,
        /// `lpCallbackData`.
        pub callback_data: crate::SPtr = 148 | 0x58,
        /// `cxWidth` (dialog units).
        pub cx_width: u32 = 156 | 0x5C,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0x8, no_padding, plain)]
    /// `TASKDIALOG_BUTTON`: a custom push button or a radio button,
    /// packed to 1 as [`TaskDialogConfig`] is (D688 rule 6). Before:
    /// comctl32 `taskdialog.rs`, the id at 0, the text at 4 and
    /// `BUTTON_SIZE` 12.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TaskDialogButton {
        /// `nButtonID`.
        pub button_id: i32 = 0 | 0x0,
        /// `pszButtonText`: a string or a string resource id.
        pub button_text: crate::Ptr = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 20, no_padding, plain)]
    /// `DLLVERSIONINFO` (`shlwapi.h`): what `DllGetVersion` fills in after
    /// `cbSize`. Before: comctl32 `lib.rs` `DllGetVersion` (cbSize read at
    /// 0, then the major version at 4, the minor at 8, the build at 12 and
    /// the platform at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DllVersionInfo {
        pub cb_size: u32 = 0 | 0,
        /// `dwMajorVersion`.
        pub major_version: u32 = 4 | 4,
        /// `dwMinorVersion`.
        pub minor_version: u32 = 8 | 8,
        /// `dwBuildNumber`.
        pub build_number: u32 = 12 | 12,
        /// `dwPlatformID` (`DLLVER_PLATFORM_*`).
        pub platform_id: u32 = 16 | 16,
    }
}

impl DllVersionInfo {
    /// `DLLVER_PLATFORM_NT`.
    pub const PLATFORM_NT: u32 = 2;
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 32, no_padding, plain)]
    /// `DLLVERSIONINFO2` (`shlwapi.h`): [`DllVersionInfo`], then `dwFlags`
    /// and the packed `ullVersion` (`MAKEDLLVERULL`: major, minor, build
    /// and QFE, 16 bits each from the top). A caller's `cbSize` (20 or 32)
    /// says which form it passed; the tail is written only for the 32-byte
    /// one. Before: comctl32 `lib.rs` `DllGetVersion` (dwFlags at 20,
    /// ullVersion at 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DllVersionInfo2 {
        /// `info1`.
        pub info1: DllVersionInfo = 0 | 0,
        /// `dwFlags` (reserved).
        pub flags: u32 = 20 | 20,
        /// `ullVersion`.
        pub version: u64 = 24 | 24,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `INITCOMMONCONTROLSEX`. Before: comctl32 `lib.rs`
    /// `InitCommonControlsEx` (dwSize at 0, then dwICC at 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InitCommonControlsEx {
        /// `dwSize` (8).
        pub size: u32 = 0 | 0x0,
        /// `dwICC` (`ICC_*`).
        pub icc: u32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 0x38, no_padding, plain)]
    /// `PROPSHEETPAGEW` (`prsht.h`) at its largest form, V4
    /// (`PROPSHEETPAGEW_V4_SIZE`, 104). The earlier forms end before
    /// `pszHeaderTitle` (V1, 72), before `hActCtx` (V2, 88) and before
    /// `hbmHeader` (V3, 96): a program's page is read, and its copy
    /// reached, only as far as its `dwSize` (see [`SIZES`](Self::SIZES)).
    /// Before: comctl32 `lib.rs` `CreatePropertySheetPageW` and
    /// `DestroyPropertySheetPage` (dwFlags 4, pfnCallback 56, pcRefParent
    /// 64, and in `page_strings` the strings at 32, 72 and 80) and
    /// `controls::imagelist::PSP_SIZES` ([72, 88, 96, 104]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropSheetPageW {
        /// `dwSize`.
        pub size: u32 = 0 | 0x0,
        /// `dwFlags` (`PSP_*`).
        pub flags: u32 = 4 | 0x4,
        /// `hInstance`.
        pub instance: crate::Ptr = 8 | 0x8,
        /// `pszTemplate` or `pResource`.
        pub template: crate::Ptr = 16 | 0xC,
        /// `hIcon` or `pszIcon`.
        pub icon: crate::Ptr = 24 | 0x10,
        /// `pszTitle`.
        pub title: crate::Ptr = 32 | 0x14,
        /// `pfnDlgProc`.
        pub dlg_proc: crate::Ptr = 40 | 0x18,
        pub lparam: crate::SPtr = 48 | 0x1C,
        /// `pfnCallback`.
        pub callback: crate::Ptr = 56 | 0x20,
        /// `pcRefParent` (a `UINT *`).
        pub ref_parent: crate::Ptr = 64 | 0x24,
        /// `pszHeaderTitle` (from V2).
        pub header_title: crate::Ptr = 72 | 0x28,
        /// `pszHeaderSubTitle` (from V2).
        pub header_subtitle: crate::Ptr = 80 | 0x2C,
        /// `hActCtx` (from V3).
        pub act_ctx: crate::SPtr = 88 | 0x30,
        /// `hbmHeader` or `pszbmHeader` (V4).
        pub header_bitmap: crate::Ptr = 96 | 0x34,
    }
}

impl PropSheetPageW {
    /// `PROPSHEETPAGEW_V1_SIZE`: up to `pcRefParent`.
    pub const SIZE_V1: u32 = offset_of!(PropSheetPageW, header_title) as u32;
    /// `PROPSHEETPAGEW_V2_SIZE`: up to `pszHeaderSubTitle`.
    pub const SIZE_V2: u32 = offset_of!(PropSheetPageW, act_ctx) as u32;
    /// `PROPSHEETPAGEW_V3_SIZE`: up to `hActCtx`.
    pub const SIZE_V3: u32 = offset_of!(PropSheetPageW, header_bitmap) as u32;
    /// `PROPSHEETPAGEW_V4_SIZE`: the whole structure.
    pub const SIZE_V4: u32 = size_of::<PropSheetPageW>() as u32;
    /// The sizes a page may have (D372, run r3 `cc-psp-create-bad-size
    /// 0`: any other is refused).
    pub const SIZES: [u32; 4] = [Self::SIZE_V1, Self::SIZE_V2, Self::SIZE_V3, Self::SIZE_V4];

    /// `size` is one of [`SIZES`](Self::SIZES).
    pub fn is_size(size: u32) -> bool {
        Self::SIZES.contains(&size)
    }
}

const _: () = {
    assert!(PropSheetPageW::SIZE_V1 == crate::pick(72, 40) as u32);
    assert!(PropSheetPageW::SIZE_V2 == crate::pick(88, 48) as u32);
    assert!(PropSheetPageW::SIZE_V3 == crate::pick(96, 52) as u32);
    assert!(PropSheetPageW::SIZE_V4 == crate::pick(104, 56) as u32);
};

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x20, no_padding, plain)]
    /// `IMAGEINFO`: `ImageList_GetImageInfo`'s answer, written whole.
    /// Before: comctl32 `imagelist.rs` (the image bitmap at 0, the mask at
    /// 8, zeros at 16 and 20, the rectangle at 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ImageInfo {
        /// `hbmImage`.
        pub image: crate::SPtr = 0 | 0x0,
        /// `hbmMask` (NULL without a mask).
        pub mask: crate::SPtr = 8 | 0x4,
        /// `Unused1`.
        pub _unused1: i32 = 16 | 0x8,
        /// `Unused2`.
        pub _unused2: i32 = 20 | 0xC,
        /// `rcImage`.
        pub rc_image: Rect = 24 | 0x10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn a_tab_item_keeps_the_offsets_comctl32_used() {
        let t = TcItemW {
            mask: 1,
            state: 2,
            state_mask: 3,
            text: 4,
            cch_text_max: 5,
            image: -1,
            lparam: 6,
            ..TcItemW::default()
        };
        let mut b = [0xAAu8; 40];
        t.write_to(&mut b);
        for (at, v) in [(0, 1u8), (4, 2), (8, 3), (16, 4), (24, 5), (32, 6)] {
            assert_eq!(b[at], v);
        }
        assert_eq!(&b[12..16], &[0; 4]);
        assert_eq!(&b[28..32], &[0xFF; 4]);
    }

    #[test]
    fn a_tool_with_its_text_asked_for_encodes_as_comctl32_built_it() {
        // `set_tool`'s bytes before: cbSize 72, the window, the id, the
        // rectangle and LPSTR_TEXTCALLBACK, every other byte zero.
        let t = TtToolInfoW {
            cb_size: 72,
            hwnd: 0x1234,
            id: 7,
            rect: Rect { left: 1, top: 2, right: 3, bottom: 4 },
            text: u64::MAX,
            ..TtToolInfoW::default()
        };
        let mut b = [0xAAu8; 72];
        t.write_to(&mut b);
        let mut want = [0u8; 72];
        want[0] = 72;
        want[8..10].copy_from_slice(&[0x34, 0x12]);
        want[16] = 7;
        for (i, v) in [1u8, 2, 3, 4].into_iter().enumerate() {
            want[24 + 4 * i] = v;
        }
        want[48..56].copy_from_slice(&[0xFF; 8]);
        assert_eq!(b, want);
    }

    #[test]
    fn the_two_dispinfo_forms_differ_in_their_tails_by_80_bytes() {
        // `fetch_text`'s offsets before: hinst, uFlags and lParam at 32 +
        // 160 (W) or 32 + 80 (A), then + 8 and + 16.
        let w = NmTtDispInfoW { hinst: 1, flags: 2, lparam: 3, ..NmTtDispInfoW::default() };
        let a = NmTtDispInfoA { hinst: 1, flags: 2, lparam: 3, ..NmTtDispInfoA::default() };
        let (mut bw, mut ba) = ([0xAAu8; 216], [0xAAu8; 136]);
        w.write_to(&mut bw);
        a.write_to(&mut ba);
        for (b, tail) in [(&bw[..], 192), (&ba[..], 112)] {
            assert_eq!(b[tail], 1);
            assert_eq!(b[tail + 8], 2);
            assert_eq!(b[tail + 16], 3);
            assert!(b[..tail].iter().all(|&x| x == 0));
        }
    }

    #[test]
    fn a_dropdown_notification_carries_the_button_at_32() {
        // `dropdown`'s bytes before: the item at 24, the bitmap and command
        // at 32, the state and style at 40, the data at 48, the string at
        // 56 and the rectangle at 80, every other byte zero.
        let n = NmToolbarW {
            item: 7,
            button: TbButton {
                bitmap: 1,
                id_command: 7,
                state: 4,
                style: 8,
                data: 9,
                string: 10,
                ..TbButton::default()
            },
            rc_button: Rect { left: 1, top: 2, right: 3, bottom: 4 },
            ..NmToolbarW::default()
        };
        let mut b = [0xAAu8; 96];
        n.write_to(&mut b);
        let mut want = [0u8; 96];
        for (at, v) in
            [(24, 7u8), (32, 1), (36, 7), (40, 4), (41, 8), (48, 9), (56, 10), (80, 1), (84, 2), (88, 3), (92, 4)]
        {
            want[at] = v;
        }
        assert_eq!(b, want);
    }

    #[test]
    fn page_sizes_are_the_four_forms() {
        assert_eq!(PropSheetPageW::SIZES, [72, 88, 96, 104]);
        assert!(PropSheetPageW::is_size(104) && PropSheetPageW::is_size(72));
        assert!(!PropSheetPageW::is_size(8) && !PropSheetPageW::is_size(112));
    }

    #[test]
    fn a_version_answer_encodes_as_dllgetversion_wrote_it() {
        // `DllGetVersion`'s stores before, for a 32-byte DLLVERSIONINFO2:
        // 6, 16, 10586 and 2 at 4 to 16, 0 at 20 and the packed version at
        // 24 (cbSize is the caller's).
        let v = DllVersionInfo2 {
            info1: DllVersionInfo {
                cb_size: 32,
                major_version: 6,
                minor_version: 16,
                build_number: 10586,
                platform_id: DllVersionInfo::PLATFORM_NT,
            },
            flags: 0,
            version: (6 << 48) | (16 << 32) | (10586 << 16),
        };
        let mut b = [0xAAu8; 32];
        v.write_to(&mut b);
        let mut want = [0u8; 32];
        for (at, x) in [(0, 32u32), (4, 6), (8, 16), (12, 10586), (16, 2)] {
            want[at..at + 4].copy_from_slice(&x.to_le_bytes());
        }
        want[24..32].copy_from_slice(&0x0006_0010_295A_0000u64.to_le_bytes());
        assert_eq!(b, want);
    }

    #[test]
    fn image_info_puts_its_rectangle_at_24() {
        let i = ImageInfo {
            image: 1,
            mask: 2,
            rc_image: Rect { left: 0, top: 16, right: 16, bottom: 32 },
            ..ImageInfo::default()
        };
        let mut b = [0xAAu8; 40];
        i.write_to(&mut b);
        let mut want = [0u8; 40];
        want[0] = 1;
        want[8] = 2;
        for (k, v) in [0u8, 16, 16, 32].into_iter().enumerate() {
            want[24 + 4 * k] = v;
        }
        assert_eq!(b, want);
    }

    #[test]
    fn a_mouse_notification_puts_its_point_at_40() {
        let m = NmMouse { item_spec: 1, item_data: 2, pt: Point { x: -1, y: 5 }, hit_info: 3, ..NmMouse::default() };
        let mut b = [0u8; 56];
        m.write_to(&mut b);
        assert_eq!(
            &b[24..56],
            &[
                1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 5, 0, 0, 0, 3, 0, 0, 0, 0, 0,
                0, 0
            ]
        );
    }
}
