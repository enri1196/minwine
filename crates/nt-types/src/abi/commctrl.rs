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
    #[layout(size = 56, no_padding, plain)]
    /// `NMMOUSE` (`NMCLICK`): NM_CLICK and the other mouse notifications.
    /// Before: comctl32 `ctl.rs` `notify_mouse`, a zeroed `[u8; 56]` with
    /// the item at 24, its data at 32, the point at 40 and 44 and the hit
    /// information at 48.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmMouse {
        pub hdr: NmHdr = 0,
        /// `dwItemSpec`.
        pub item_spec: u64 = 24,
        /// `dwItemData`.
        pub item_data: u64 = 32,
        pub pt: Point = 40,
        /// `dwHitInfo` (an `LPARAM`).
        pub hit_info: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// `NMCUSTOMDRAW`: one NM_CUSTOMDRAW stage, the head of each control's
    /// larger custom-draw structure. Before: comctl32 `ctl.rs`
    /// `custom_draw` (stage 24, DC 32, rectangle 40, item 56, state 64,
    /// item lParam 72).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmCustomDraw {
        pub hdr: NmHdr = 0,
        /// `dwDrawStage`.
        pub draw_stage: u32 = 24,
        /// The hole before `hdc`.
        pub _pad0: u32 = 28,
        pub hdc: u64 = 32,
        pub rc: Rect = 40,
        /// `dwItemSpec`.
        pub item_spec: u64 = 56,
        /// `uItemState`.
        pub item_state: u32 = 64,
        /// The hole before `lItemlParam`.
        pub _pad1: u32 = 68,
        /// `lItemlParam`.
        pub item_lparam: u64 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 72, no_padding, plain)]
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
        pub cb_size: u32 = 0,
        /// `uFlags` (`TTF_*`).
        pub flags: u32 = 4,
        pub hwnd: u64 = 8,
        /// `uId`.
        pub id: u64 = 16,
        pub rect: Rect = 24,
        pub hinst: u64 = 40,
        /// `lpszText`: a string, `LPSTR_TEXTCALLBACKW` or a resource id.
        pub text: u64 = 48,
        pub lparam: u64 = 56,
        /// `lpReserved`.
        pub reserved: u64 = 64,
    }
}

crate::abi_struct! {
    #[layout(size = 216, no_padding, plain)]
    /// `NMTTDISPINFOW`: TTN_GETDISPINFOW, a tooltip asking a tool's window
    /// for its text. Before: comctl32 `tooltip.rs` `fetch_text`, a zeroed
    /// `[u8; 216]` with lpszText at 24, szText at 32 and the tail (hinst,
    /// uFlags, lParam) after a 160-byte buffer, at 192, 200 and 208.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmTtDispInfoW {
        pub hdr: NmHdr = 0,
        /// `lpszText`: the text, a resource id of `hinst`, or `sz_text`.
        pub text: u64 = 24,
        /// `szText[80]`.
        pub sz_text: [u16; 80] = 32,
        pub hinst: u64 = 192,
        /// `uFlags` (`TTF_*`).
        pub flags: u32 = 200,
        /// The hole before `lParam`.
        pub _pad0: u32 = 204,
        pub lparam: u64 = 208,
    }
}

impl Default for NmTtDispInfoW {
    /// All zero (`Default` is not derived for an 80-unit array).
    fn default() -> Self {
        NmTtDispInfoW { hdr: NmHdr::default(), text: 0, sz_text: [0; 80], hinst: 0, flags: 0, _pad0: 0, lparam: 0 }
    }
}

crate::abi_struct! {
    #[layout(size = 136, no_padding, plain)]
    /// `NMTTDISPINFOA`: TTN_GETDISPINFOA. Its `szText` is 80 bytes, so its
    /// tail starts 80 bytes before [`NmTtDispInfoW`]'s. Before: comctl32
    /// `tooltip.rs` `fetch_text`, the same buffer with the tail after an
    /// 80-byte buffer, at 112, 120 and 128.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NmTtDispInfoA {
        pub hdr: NmHdr = 0,
        /// `lpszText`.
        pub text: u64 = 24,
        /// `szText[80]`.
        pub sz_text: [u8; 80] = 32,
        pub hinst: u64 = 112,
        /// `uFlags` (`TTF_*`).
        pub flags: u32 = 120,
        /// The hole before `lParam`.
        pub _pad0: u32 = 124,
        pub lparam: u64 = 128,
    }
}

impl Default for NmTtDispInfoA {
    /// All zero (`Default` is not derived for an 80-byte array).
    fn default() -> Self {
        NmTtDispInfoA { hdr: NmHdr::default(), text: 0, sz_text: [0; 80], hinst: 0, flags: 0, _pad0: 0, lparam: 0 }
    }
}

crate::abi_struct! {
    #[layout(size = 88, no_padding, plain)]
    /// `TTHITTESTINFOW` (and `TTHITTESTINFOA`, whose `TTTOOLINFOA` has the
    /// same layout): TTM_HITTEST. Before: comctl32 `tooltip.rs`, the window
    /// at 0, the point at 8 and 12 and the TOOLINFO at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TtHitTestInfoW {
        pub hwnd: u64 = 0,
        pub pt: Point = 8,
        pub ti: TtToolInfoW = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `TTGETTITLE`: TTM_GETTITLE. Before: comctl32 `tooltip.rs`, the icon
    /// at 4, the buffer's size at 8 and the buffer at 16.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TtGetTitle {
        /// `dwSize`.
        pub size: u32 = 0,
        /// `uTitleBitmap`.
        pub bitmap: u32 = 4,
        /// `cch`: `title`'s size in characters.
        pub cch: u32 = 8,
        /// The hole before `pszTitle`.
        pub _pad0: u32 = 12,
        /// `pszTitle`.
        pub title: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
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
        pub mask: u32 = 0,
        /// `dwState` (`TCIS_*`).
        pub state: u32 = 4,
        /// `dwStateMask`.
        pub state_mask: u32 = 8,
        /// The hole before `pszText`.
        pub _pad0: u32 = 12,
        /// `pszText`.
        pub text: u64 = 16,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 24,
        /// `iImage`.
        pub image: i32 = 28,
        /// `lParam`: the first 8 bytes of the program's data.
        pub lparam: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `TCHITTESTINFO`: TCM_HITTEST. Before: comctl32 `tab.rs`, the point
    /// at 0 and 4 and the flags at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TcHitTestInfo {
        pub pt: Point = 0,
        /// `flags` (`TCHT_*`).
        pub flags: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 30, no_padding)]
    /// `NMTCKEYDOWN`: TCN_KEYDOWN, declared under `#include <pshpack1.h>`,
    /// so packed to 1 (D688 rule 6): `wVKey` at 24 and `flags` at 26, 30
    /// bytes in all. Windows writes `flags` there (D710, run ctl-defects
    /// r1: bytes 24 to 32 `27 00 4d 01 00 00 00 00` for VK_RIGHT with
    /// lParam 0x014D0001). Before: comctl32 `tab.rs` `key`, a zeroed
    /// `[u8; 32]` with the key at 24 and the flags at 28.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTcKeyDown {
        pub hdr: NmHdr = 0,
        /// `wVKey`.
        pub vkey: u16 = 24,
        /// `flags`: the key message's lParam's high word.
        pub flags: u32 = 26,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `TBBUTTON`: TB_ADDBUTTONS, TB_INSERTBUTTON, TB_GETBUTTON and
    /// NMTOOLBAR's button. Before: comctl32 `toolbar.rs` `read_tbbutton`
    /// and TB_GETBUTTON, the bitmap at 0, the command at 4, the state at
    /// 8, the style at 9, the data at 16 and the string at 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbButton {
        /// `iBitmap`.
        pub bitmap: i32 = 0,
        /// `idCommand`.
        pub id_command: i32 = 4,
        /// `fsState` (`TBSTATE_*`).
        pub state: u8 = 8,
        /// `fsStyle` (`BTNS_*`).
        pub style: u8 = 9,
        /// `bReserved[6]` (x64), the hole before `dwData`.
        pub reserved: [u8; 6] = 10,
        /// `dwData`.
        pub data: u64 = 16,
        /// `iString`: a string pool index or a string.
        pub string: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `TBBUTTONINFOW` (and `TBBUTTONINFOA`, the same layout with an ANSI
    /// `pszText`): TB_GETBUTTONINFO and TB_SETBUTTONINFO. Before: comctl32
    /// `toolbar.rs` `get_info` and `set_info`, the mask at 4, the command
    /// at 8, the image at 12, the state at 16, the style at 17, the width
    /// at 18, the lParam at 24, the text at 32 and its size at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbButtonInfoW {
        pub cb_size: u32 = 0,
        /// `dwMask` (`TBIF_*`).
        pub mask: u32 = 4,
        /// `idCommand`.
        pub id_command: i32 = 8,
        /// `iImage`.
        pub image: i32 = 12,
        /// `fsState`.
        pub state: u8 = 16,
        /// `fsStyle`.
        pub style: u8 = 17,
        pub cx: u16 = 18,
        /// The hole before `lParam`.
        pub _pad0: u32 = 20,
        pub lparam: u64 = 24,
        /// `pszText`.
        pub text: u64 = 32,
        /// `cchText`.
        pub cch_text: i32 = 40,
        /// The tail padding.
        pub _pad1: u32 = 44,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `TBADDBITMAP`: TB_ADDBITMAP. Before: comctl32 `toolbar.rs`
    /// `add_bitmap`, the instance at 0 and the id at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbAddBitmap {
        /// `hInst` (NULL: `id` is an HBITMAP).
        pub hinst: u64 = 0,
        /// `nID`.
        pub id: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 96, no_padding, plain)]
    /// `NMTOOLBARW`: TBN_DROPDOWN and the other toolbar notifications
    /// about a button. Before: comctl32 `toolbar.rs` `dropdown`, a zeroed
    /// `[u8; 96]` with the item at 24, the button at 32 (its state at 40,
    /// style at 41, data at 48 and string at 56) and the rectangle at 80.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmToolbarW {
        pub hdr: NmHdr = 0,
        /// `iItem`: the button's command.
        pub item: i32 = 24,
        /// The hole before `tbButton`.
        pub _pad0: u32 = 28,
        /// `tbButton`.
        pub button: TbButton = 32,
        /// `cchText`.
        pub cch_text: i32 = 64,
        /// The hole before `pszText`.
        pub _pad1: u32 = 68,
        /// `pszText`.
        pub text: u64 = 72,
        /// `rcButton`.
        pub rc_button: Rect = 80,
    }
}

crate::abi_struct! {
    #[layout(size = 160, no_padding, plain)]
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
        pub nmcd: NmCustomDraw = 0,
        /// `hbrMonoDither`.
        pub hbr_mono_dither: u64 = 80,
        /// `hbrLines`.
        pub hbr_lines: u64 = 88,
        /// `hpenLines`.
        pub hpen_lines: u64 = 96,
        /// `clrText`.
        pub clr_text: u32 = 104,
        /// `clrMark`.
        pub clr_mark: u32 = 108,
        /// `clrTextHighlight`.
        pub clr_text_highlight: u32 = 112,
        /// `clrBtnFace`.
        pub clr_btn_face: u32 = 116,
        /// `clrBtnHighlight`.
        pub clr_btn_highlight: u32 = 120,
        /// `clrHighlightHotTrack`.
        pub clr_highlight_hot_track: u32 = 124,
        /// `rcText`.
        pub rc_text: Rect = 128,
        /// `nStringBkMode`.
        pub string_bk_mode: i32 = 144,
        /// `nHLStringBkMode`.
        pub hl_string_bk_mode: i32 = 148,
        /// `iListGap`.
        pub list_gap: i32 = 152,
        /// The tail padding.
        pub _pad0: u32 = 156,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `NMTBDISPINFOW`: TBN_GETDISPINFOW. Before: comctl32 `toolbar.rs`
    /// `image_of`, a zeroed `[u8; 64]` with the mask at 24, the command at
    /// 28, the lParam at 32 and the image at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTbDispInfoW {
        pub hdr: NmHdr = 0,
        /// `dwMask` (`TBNF_*`).
        pub mask: u32 = 24,
        /// `idCommand`.
        pub id_command: i32 = 28,
        pub lparam: u64 = 32,
        /// `iImage`.
        pub image: i32 = 40,
        /// The hole before `pszText`.
        pub _pad0: u32 = 44,
        /// `pszText`.
        pub text: u64 = 48,
        /// `cchText`.
        pub cch_text: i32 = 56,
        /// The tail padding.
        pub _pad1: u32 = 60,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `NMTBHOTITEM`: TBN_HOTITEMCHANGE. Before: comctl32 `toolbar.rs`
    /// `set_hot`, a zeroed `[u8; 40]` with the old command at 24, the new
    /// at 28 and the flags at 32.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTbHotItem {
        pub hdr: NmHdr = 0,
        /// `idOld`.
        pub id_old: i32 = 24,
        /// `idNew`.
        pub id_new: i32 = 28,
        /// `dwFlags` (`HICF_*`).
        pub flags: u32 = 32,
        /// The tail padding.
        pub _pad0: u32 = 36,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `NMTBGETINFOTIPW`: TBN_GETINFOTIPW. Before: comctl32 `toolbar.rs`
    /// `tip_text`, a zeroed `[u8; 56]` with the buffer at 24, its size at
    /// 32, the command at 36 and the lParam at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTbGetInfoTipW {
        pub hdr: NmHdr = 0,
        /// `pszText`.
        pub text: u64 = 24,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 32,
        /// `iItem`: the button's command.
        pub item: i32 = 36,
        pub lparam: u64 = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `NMTOOLTIPSCREATED`: NM_TOOLTIPSCREATED. Before: comctl32
    /// `toolbar.rs` WM_CREATE, a zeroed `[u8; 32]` with the tooltip at 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmToolTipsCreated {
        pub hdr: NmHdr = 0,
        /// `hwndToolTips`.
        pub hwnd_tooltips: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `TBINSERTMARK`: TB_GETINSERTMARK and TB_SETINSERTMARK. Before:
    /// comctl32 `toolbar.rs`, the button at 0 and the flags at 4.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbInsertMark {
        /// `iButton` (-1: none).
        pub button: i32 = 0,
        /// `dwFlags` (`TBIMHT_*`).
        pub flags: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `TBMETRICS`: TB_GETMETRICS and TB_SETMETRICS. Before: comctl32
    /// `toolbar.rs`, the mask at 4 and an offset table of the three pairs
    /// at 8, 16 and 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TbMetrics {
        pub cb_size: u32 = 0,
        /// `dwMask` (`TBMF_*`).
        pub mask: u32 = 4,
        /// `cxPad`.
        pub cx_pad: i32 = 8,
        /// `cyPad`.
        pub cy_pad: i32 = 12,
        /// `cxBarPad`.
        pub cx_bar_pad: i32 = 16,
        /// `cyBarPad`.
        pub cy_bar_pad: i32 = 20,
        /// `cxButtonSpacing`.
        pub cx_button_spacing: i32 = 24,
        /// `cyButtonSpacing`.
        pub cy_button_spacing: i32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `REBARINFO`: RB_GETBARINFO and RB_SETBARINFO. Before: comctl32
    /// `rebar.rs`, the size at 0, the mask at 4 and the image list at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RebarInfo {
        pub cb_size: u32 = 0,
        /// `fMask` (`RBIM_IMAGELIST`).
        pub mask: u32 = 4,
        pub himl: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 128, no_padding, plain)]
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
        pub cb_size: u32 = 0,
        /// `fMask` (`RBBIM_*`).
        pub mask: u32 = 4,
        /// `fStyle` (`RBBS_*`).
        pub style: u32 = 8,
        /// `clrFore`.
        pub clr_fore: u32 = 12,
        /// `clrBack`.
        pub clr_back: u32 = 16,
        /// The hole before `lpText`.
        pub _pad0: u32 = 20,
        /// `lpText`.
        pub text: u64 = 24,
        /// `cch`.
        pub cch: u32 = 32,
        /// `iImage`.
        pub image: i32 = 36,
        /// `hwndChild`.
        pub hwnd_child: u64 = 40,
        /// `cxMinChild`.
        pub cx_min_child: u32 = 48,
        /// `cyMinChild`.
        pub cy_min_child: u32 = 52,
        pub cx: u32 = 56,
        /// The hole before `hbmBack`.
        pub _pad1: u32 = 60,
        /// `hbmBack`.
        pub hbm_back: u64 = 64,
        /// `wID`.
        pub id: u32 = 72,
        /// `cyChild`.
        pub cy_child: u32 = 76,
        /// `cyMaxChild`.
        pub cy_max_child: u32 = 80,
        /// `cyIntegral`.
        pub cy_integral: u32 = 84,
        /// `cxIdeal`.
        pub cx_ideal: u32 = 88,
        /// The hole before `lParam`.
        pub _pad2: u32 = 92,
        pub lparam: u64 = 96,
        /// `cxHeader`.
        pub cx_header: u32 = 104,
        /// `rcChevronLocation`.
        pub rc_chevron_location: Rect = 108,
        /// `uChevronState`.
        pub chevron_state: u32 = 124,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// `NMREBAR`: RBN_DELETINGBAND and RBN_DELETEDBAND. Before: comctl32
    /// `rebar.rs` `delete`, a zeroed `[u8; 48]` with the mask at 24, the
    /// band at 28, its style at 32, its id at 36 and its lParam at 40.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmRebar {
        pub hdr: NmHdr = 0,
        /// `dwMask` (`RBNM_*`).
        pub mask: u32 = 24,
        /// `uBand`.
        pub band: u32 = 28,
        /// `fStyle`.
        pub style: u32 = 32,
        /// `wID`.
        pub id: u32 = 36,
        pub lparam: u64 = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `NMREBARCHEVRON`: RBN_CHEVRONPUSHED. Before: comctl32 `rebar.rs`
    /// `chevron`, a zeroed `[u8; 64]` with the band at 24, its id at 28,
    /// its lParam at 32, the chevron at 40 and RB_PUSHCHEVRON's lParam at
    /// 56.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmRebarChevron {
        pub hdr: NmHdr = 0,
        /// `uBand`.
        pub band: u32 = 24,
        /// `wID`.
        pub id: u32 = 28,
        pub lparam: u64 = 32,
        pub rc: Rect = 40,
        /// `lParamNM`.
        pub lparam_nm: u64 = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `NMTRBTHUMBPOSCHANGING`: TRBN_THUMBPOSCHANGING (D743), the new
    /// position and the TB_* code that moves the slider.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTrbThumbPosChanging {
        pub hdr: NmHdr = 0,
        /// `dwPos`.
        pub pos: u32 = 24,
        /// `nReason` (a TB_* code).
        pub reason: i32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `RBHITTESTINFO`: RB_HITTEST. Before: comctl32 `rebar.rs`, the point
    /// at 0 and 4, the flags at 8 and the band at 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RbHitTestInfo {
        pub pt: Point = 0,
        /// `flags` (`RBHT_*`).
        pub flags: u32 = 8,
        /// `iBand` (-1: none).
        pub band: i32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 160, no_padding, plain)]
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
        pub cb_size: u32 = 0,
        /// `hwndParent`.
        pub hwnd_parent: u64 = 4,
        /// `hInstance`.
        pub hinstance: u64 = 12,
        /// `dwFlags` (`TDF_*`).
        pub flags: u32 = 20,
        /// `dwCommonButtons` (`TDCBF_*`).
        pub common_buttons: u32 = 24,
        /// `pszWindowTitle`.
        pub window_title: u64 = 28,
        /// `hMainIcon` or `pszMainIcon`.
        pub main_icon: u64 = 36,
        /// `pszMainInstruction`.
        pub main_instruction: u64 = 44,
        /// `pszContent`.
        pub content: u64 = 52,
        /// `cButtons`.
        pub c_buttons: u32 = 60,
        /// `pButtons` ([`TaskDialogButton`]s).
        pub buttons: u64 = 64,
        /// `nDefaultButton`.
        pub default_button: i32 = 72,
        /// `cRadioButtons`.
        pub c_radio_buttons: u32 = 76,
        /// `pRadioButtons` ([`TaskDialogButton`]s).
        pub radio_buttons: u64 = 80,
        /// `nDefaultRadioButton`.
        pub default_radio_button: i32 = 88,
        /// `pszVerificationText`.
        pub verification_text: u64 = 92,
        /// `pszExpandedInformation`.
        pub expanded_information: u64 = 100,
        /// `pszExpandedControlText`.
        pub expanded_control_text: u64 = 108,
        /// `pszCollapsedControlText`.
        pub collapsed_control_text: u64 = 116,
        /// `hFooterIcon` or `pszFooterIcon`.
        pub footer_icon: u64 = 124,
        /// `pszFooter`.
        pub footer: u64 = 132,
        /// `pfCallback`.
        pub callback: u64 = 140,
        /// `lpCallbackData`.
        pub callback_data: u64 = 148,
        /// `cxWidth` (dialog units).
        pub cx_width: u32 = 156,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `TASKDIALOG_BUTTON`: a custom push button or a radio button,
    /// packed to 1 as [`TaskDialogConfig`] is (D688 rule 6). Before:
    /// comctl32 `taskdialog.rs`, the id at 0, the text at 4 and
    /// `BUTTON_SIZE` 12.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TaskDialogButton {
        /// `nButtonID`.
        pub button_id: i32 = 0,
        /// `pszButtonText`: a string or a string resource id.
        pub button_text: u64 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `DLLVERSIONINFO` (`shlwapi.h`): what `DllGetVersion` fills in after
    /// `cbSize`. Before: comctl32 `lib.rs` `DllGetVersion` (cbSize read at
    /// 0, then the major version at 4, the minor at 8, the build at 12 and
    /// the platform at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DllVersionInfo {
        pub cb_size: u32 = 0,
        /// `dwMajorVersion`.
        pub major_version: u32 = 4,
        /// `dwMinorVersion`.
        pub minor_version: u32 = 8,
        /// `dwBuildNumber`.
        pub build_number: u32 = 12,
        /// `dwPlatformID` (`DLLVER_PLATFORM_*`).
        pub platform_id: u32 = 16,
    }
}

impl DllVersionInfo {
    /// `DLLVER_PLATFORM_NT`.
    pub const PLATFORM_NT: u32 = 2;
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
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
        pub info1: DllVersionInfo = 0,
        /// `dwFlags` (reserved).
        pub flags: u32 = 20,
        /// `ullVersion`.
        pub version: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `INITCOMMONCONTROLSEX`. Before: comctl32 `lib.rs`
    /// `InitCommonControlsEx` (dwSize at 0, then dwICC at 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InitCommonControlsEx {
        /// `dwSize` (8).
        pub size: u32 = 0,
        /// `dwICC` (`ICC_*`).
        pub icc: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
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
        pub size: u32 = 0,
        /// `dwFlags` (`PSP_*`).
        pub flags: u32 = 4,
        /// `hInstance`.
        pub instance: u64 = 8,
        /// `pszTemplate` or `pResource`.
        pub template: u64 = 16,
        /// `hIcon` or `pszIcon`.
        pub icon: u64 = 24,
        /// `pszTitle`.
        pub title: u64 = 32,
        /// `pfnDlgProc`.
        pub dlg_proc: u64 = 40,
        pub lparam: u64 = 48,
        /// `pfnCallback`.
        pub callback: u64 = 56,
        /// `pcRefParent` (a `UINT *`).
        pub ref_parent: u64 = 64,
        /// `pszHeaderTitle` (from V2).
        pub header_title: u64 = 72,
        /// `pszHeaderSubTitle` (from V2).
        pub header_subtitle: u64 = 80,
        /// `hActCtx` (from V3).
        pub act_ctx: u64 = 88,
        /// `hbmHeader` or `pszbmHeader` (V4).
        pub header_bitmap: u64 = 96,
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
    assert!(PropSheetPageW::SIZE_V1 == 72);
    assert!(PropSheetPageW::SIZE_V2 == 88);
    assert!(PropSheetPageW::SIZE_V3 == 96);
    assert!(PropSheetPageW::SIZE_V4 == 104);
};

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `IMAGEINFO`: `ImageList_GetImageInfo`'s answer, written whole.
    /// Before: comctl32 `imagelist.rs` (the image bitmap at 0, the mask at
    /// 8, zeros at 16 and 20, the rectangle at 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ImageInfo {
        /// `hbmImage`.
        pub image: u64 = 0,
        /// `hbmMask` (NULL without a mask).
        pub mask: u64 = 8,
        /// `Unused1`.
        pub _unused1: i32 = 16,
        /// `Unused2`.
        pub _unused2: i32 = 20,
        /// `rcImage`.
        pub rc_image: Rect = 24,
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
