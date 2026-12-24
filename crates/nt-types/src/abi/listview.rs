//! The list view's, header's, tree view's and progress bar's structures
//! (D1124): `commctrl.h`, for x64 and x86. `commctrl.rs` has the other
//! controls'.
//!
//! Each offset was printed by clang with `offsetof` from mingw-w64's header
//! for both targets. A hole is a named field (`_pad*`), as in `commctrl.rs`.

use super::{NmCustomDraw, NmHdr, Point, Rect};

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding)]
    /// `PBRANGE`: PBM_GETRANGE.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PbRange {
        /// `iLow`.
        pub low: i32 = 0 | 0x0,
        /// `iHigh`.
        pub high: i32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 88, x86 = 0x3C, no_padding)]
    /// `LVITEMW`: LVM_INSERTITEM and the other item messages (and LVITEMA,
    /// the same layout with an ANSI text). A program compiled for an old
    /// common-control version gives one that ends earlier, so only the fields
    /// `mask` names are read.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LvItemW {
        /// `mask`.
        pub mask: u32 = 0 | 0x0,
        /// `iItem`.
        pub item: i32 = 4 | 0x4,
        /// `iSubItem`.
        pub sub_item: i32 = 8 | 0x8,
        /// `state`.
        pub state: u32 = 12 | 0xC,
        /// `stateMask`.
        pub state_mask: u32 = 16 | 0x10,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        /// `pszText`.
        pub text: crate::Ptr = 24 | 0x14,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 32 | 0x18,
        /// `iImage`.
        pub image: i32 = 36 | 0x1C,
        /// `lParam`.
        pub lparam: crate::SPtr = 40 | 0x20,
        /// `iIndent`.
        pub indent: i32 = 48 | 0x24,
        /// `iGroupId`.
        pub group_id: i32 = 52 | 0x28,
        /// `cColumns`.
        pub columns: u32 = 56 | 0x2C,
        /// A hole.
        pub _pad1: [u8; crate::pick(4, 0)] = 60 | 0x30,
        /// `puColumns`.
        pub column_indexes: crate::Ptr = 64 | 0x30,
        /// `piColFmt`.
        pub column_formats: crate::Ptr = 72 | 0x34,
        /// `iGroup`.
        pub group: i32 = 80 | 0x38,
        /// A hole.
        pub _pad2: [u8; crate::pick(4, 0)] = 84 | 0x3C,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x2C, no_padding)]
    /// `LVCOLUMNW`: LVM_INSERTCOLUMN and its kin; read by its `mask`, as
    /// `LvItemW` is.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LvColumnW {
        /// `mask`.
        pub mask: u32 = 0 | 0x0,
        /// `fmt`.
        pub fmt: i32 = 4 | 0x4,
        /// `cx`.
        pub cx: i32 = 8 | 0x8,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        /// `pszText`.
        pub text: crate::Ptr = 16 | 0xC,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 24 | 0x10,
        /// `iSubItem`.
        pub sub_item: i32 = 28 | 0x14,
        /// `iImage`.
        pub image: i32 = 32 | 0x18,
        /// `iOrder`.
        pub order: i32 = 36 | 0x1C,
        /// `cxMin`.
        pub cx_min: i32 = 40 | 0x20,
        /// `cxDefault`.
        pub cx_default: i32 = 44 | 0x24,
        /// `cxIdeal`.
        pub cx_ideal: i32 = 48 | 0x28,
        /// A hole.
        pub _pad1: [u8; crate::pick(4, 0)] = 52 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding)]
    /// `LVHITTESTINFO`: LVM_HITTEST (its first four fields) and
    /// LVM_SUBITEMHITTEST.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LvHitTestInfo {
        /// `pt`.
        pub pt: Point = 0 | 0x0,
        /// `flags`.
        pub flags: u32 = 8 | 0x8,
        /// `iItem`.
        pub item: i32 = 12 | 0xC,
        /// `iSubItem`.
        pub sub_item: i32 = 16 | 0x10,
        /// `iGroup`.
        pub group: i32 = 20 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x18, no_padding)]
    /// `LVFINDINFOW`: LVM_FINDITEM.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LvFindInfoW {
        /// `flags`.
        pub flags: u32 = 0 | 0x0,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `psz`.
        pub text: crate::Ptr = 8 | 0x4,
        /// `lParam`.
        pub lparam: crate::SPtr = 16 | 0x8,
        /// `pt`.
        pub pt: Point = 24 | 0xC,
        /// `vkDirection`.
        pub direction: u32 = 32 | 0x14,
        /// A hole.
        pub _pad1: [u8; crate::pick(4, 0)] = 36 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x2C, no_padding)]
    /// `NMLISTVIEW`: LVN_ITEMCHANGING, LVN_ITEMCHANGED, LVN_COLUMNCLICK,
    /// LVN_DELETEITEM.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmListView {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `iItem`.
        pub item: i32 = 24 | 0xC,
        /// `iSubItem`.
        pub sub_item: i32 = 28 | 0x10,
        /// `uNewState`.
        pub new_state: u32 = 32 | 0x14,
        /// `uOldState`.
        pub old_state: u32 = 36 | 0x18,
        /// `uChanged`.
        pub changed: u32 = 40 | 0x1C,
        /// `ptAction`.
        pub action: Point = 44 | 0x20,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 52 | 0x28,
        /// `lParam`.
        pub lparam: crate::SPtr = 56 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x30, no_padding)]
    /// `NMITEMACTIVATE`: LVN_ITEMACTIVATE and a list view's NM_CLICK family.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmItemActivate {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `iItem`.
        pub item: i32 = 24 | 0xC,
        /// `iSubItem`.
        pub sub_item: i32 = 28 | 0x10,
        /// `uNewState`.
        pub new_state: u32 = 32 | 0x14,
        /// `uOldState`.
        pub old_state: u32 = 36 | 0x18,
        /// `uChanged`.
        pub changed: u32 = 40 | 0x1C,
        /// `ptAction`.
        pub action: Point = 44 | 0x20,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 52 | 0x28,
        /// `lParam`.
        pub lparam: crate::SPtr = 56 | 0x28,
        /// `uKeyFlags`.
        pub key_flags: u32 = 64 | 0x2C,
        /// A hole.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 112, x86 = 0x48, no_padding)]
    /// `NMLVDISPINFOW`: LVN_GETDISPINFO.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmLvDispInfoW {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `item`.
        pub item: LvItemW = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 30, x86 = 0x12, no_padding)]
    /// `NMLVKEYDOWN`: LVN_KEYDOWN and TVN_KEYDOWN (`NMTVKEYDOWN` is the
    /// same), packed to 1.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmLvKeyDown {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `wVKey`.
        pub vkey: u16 = 24 | 0xC,
        /// `flags`.
        pub flags: u32 = 26 | 0xE,
    }
}

crate::abi_struct! {
    #[layout(size = 136, x86 = 0x68, no_padding)]
    /// `NMLVCUSTOMDRAW`: a list view's NM_CUSTOMDRAW.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmLvCustomDraw {
        /// `nmcd`.
        pub draw: NmCustomDraw = 0 | 0x0,
        /// `clrText`.
        pub text_color: u32 = 80 | 0x30,
        /// `clrTextBk`.
        pub back_color: u32 = 84 | 0x34,
        /// `iSubItem`.
        pub sub_item: i32 = 88 | 0x38,
        /// `dwItemType`.
        pub item_type: u32 = 92 | 0x3C,
        /// `clrFace`.
        pub face_color: u32 = 96 | 0x40,
        /// `iIconEffect`.
        pub icon_effect: i32 = 100 | 0x44,
        /// `iIconPhase`.
        pub icon_phase: i32 = 104 | 0x48,
        /// `iPartId`.
        pub part: i32 = 108 | 0x4C,
        /// `iStateId`.
        pub state: i32 = 112 | 0x50,
        /// `rcText`.
        pub rc_text: Rect = 116 | 0x54,
        /// `uAlign`.
        pub align: u32 = 132 | 0x64,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x30, no_padding)]
    /// `HDITEMW`: HDM_INSERTITEM, HDM_SETITEM and HDM_GETITEM; read by its
    /// `mask`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HdItemW {
        /// `mask`.
        pub mask: u32 = 0 | 0x0,
        /// `cxy`.
        pub cxy: i32 = 4 | 0x4,
        /// `pszText`.
        pub text: crate::Ptr = 8 | 0x8,
        /// `hbm`.
        pub bitmap: crate::SPtr = 16 | 0xC,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 24 | 0x10,
        /// `fmt`.
        pub fmt: i32 = 28 | 0x14,
        /// `lParam`.
        pub lparam: crate::SPtr = 32 | 0x18,
        /// `iImage`.
        pub image: i32 = 40 | 0x1C,
        /// `iOrder`.
        pub order: i32 = 44 | 0x20,
        /// `type`.
        pub kind: u32 = 48 | 0x24,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 52 | 0x28,
        /// `pvFilter`.
        pub filter: crate::Ptr = 56 | 0x28,
        /// `state`.
        pub state: u32 = 64 | 0x2C,
        /// A hole.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding)]
    /// `HDLAYOUT`: HDM_LAYOUT.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HdLayout {
        /// `prc`.
        pub rect: crate::Ptr = 0 | 0x0,
        /// `pwpos`.
        pub pos: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding)]
    /// `HDHITTESTINFO`: HDM_HITTEST.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HdHitTestInfo {
        /// `pt`.
        pub pt: Point = 0 | 0x0,
        /// `flags`.
        pub flags: u32 = 8 | 0x8,
        /// `iItem`.
        pub item: i32 = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x18, no_padding)]
    /// `NMHEADERW`: HDN_ITEMCLICK, HDN_BEGINTRACK and the other header
    /// notifications.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmHeaderW {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `iItem`.
        pub item: i32 = 24 | 0xC,
        /// `iButton`.
        pub button: i32 = 28 | 0x10,
        /// `pitem`.
        pub data: crate::Ptr = 32 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x3C, no_padding)]
    /// `TVITEMEXW`: TVM_SETITEM and TVM_GETITEM (`TVITEMW` ends after
    /// `lParam`), read by its `mask`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TvItemExW {
        /// `mask`.
        pub mask: u32 = 0 | 0x0,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `hItem`.
        pub item: crate::Ptr = 8 | 0x4,
        /// `state`.
        pub state: u32 = 16 | 0x8,
        /// `stateMask`.
        pub state_mask: u32 = 20 | 0xC,
        /// `pszText`.
        pub text: crate::Ptr = 24 | 0x10,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 32 | 0x14,
        /// `iImage`.
        pub image: i32 = 36 | 0x18,
        /// `iSelectedImage`.
        pub selected_image: i32 = 40 | 0x1C,
        /// `cChildren`.
        pub children: i32 = 44 | 0x20,
        /// `lParam`.
        pub lparam: crate::SPtr = 48 | 0x24,
        /// `iIntegral`.
        pub integral: i32 = 56 | 0x28,
        /// `uStateEx`.
        pub state_ex: u32 = 60 | 0x2C,
        /// `hwnd`.
        pub hwnd: crate::SPtr = 64 | 0x30,
        /// `iExpandedImage`.
        pub expanded_image: i32 = 72 | 0x34,
        /// `iReserved`.
        pub reserved: i32 = 76 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x28, no_padding)]
    /// `TVITEMW`: TVN_GETDISPINFO's and NMTREEVIEW's item.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TvItemW {
        /// `mask`.
        pub mask: u32 = 0 | 0x0,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `hItem`.
        pub item: crate::Ptr = 8 | 0x4,
        /// `state`.
        pub state: u32 = 16 | 0x8,
        /// `stateMask`.
        pub state_mask: u32 = 20 | 0xC,
        /// `pszText`.
        pub text: crate::Ptr = 24 | 0x10,
        /// `cchTextMax`.
        pub cch_text_max: i32 = 32 | 0x14,
        /// `iImage`.
        pub image: i32 = 36 | 0x18,
        /// `iSelectedImage`.
        pub selected_image: i32 = 40 | 0x1C,
        /// `cChildren`.
        pub children: i32 = 44 | 0x20,
        /// `lParam`.
        pub lparam: crate::SPtr = 48 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 0x44, no_padding)]
    /// `TVINSERTSTRUCTW`: TVM_INSERTITEM.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TvInsertStructW {
        /// `hParent`.
        pub parent: crate::Ptr = 0 | 0x0,
        /// `hInsertAfter`.
        pub after: crate::Ptr = 8 | 0x4,
        /// `itemex`.
        pub item: TvItemExW = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding)]
    /// `TVHITTESTINFO`: TVM_HITTEST.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TvHitTestInfo {
        /// `pt`.
        pub pt: Point = 0 | 0x0,
        /// `flags`.
        pub flags: u32 = 8 | 0x8,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        /// `hItem`.
        pub item: crate::Ptr = 16 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, no_padding)]
    /// `TVSORTCB`: TVM_SORTCHILDRENCB.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TvSortCb {
        /// `hParent`.
        pub parent: crate::Ptr = 0 | 0x0,
        /// `lpfnCompare`.
        pub compare: crate::Ptr = 8 | 0x4,
        /// `lParam`.
        pub lparam: crate::SPtr = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 152, x86 = 0x68, no_padding)]
    /// `NMTREEVIEWW`: TVN_SELCHANGING, TVN_ITEMEXPANDING and their kin.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTreeViewW {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `action`.
        pub action: u32 = 24 | 0xC,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x10,
        /// `itemOld`.
        pub old: TvItemW = 32 | 0x10,
        /// `itemNew`.
        pub new: TvItemW = 88 | 0x38,
        /// `ptDrag`.
        pub point: Point = 144 | 0x60,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x34, no_padding)]
    /// `NMTVDISPINFOW`: TVN_GETDISPINFO.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTvDispInfoW {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `item`.
        pub item: TvItemW = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 0x3C, no_padding)]
    /// `NMTVCUSTOMDRAW`: a tree view's NM_CUSTOMDRAW.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmTvCustomDraw {
        /// `nmcd`.
        pub draw: NmCustomDraw = 0 | 0x0,
        /// `clrText`.
        pub text_color: u32 = 80 | 0x30,
        /// `clrTextBk`.
        pub back_color: u32 = 84 | 0x34,
        /// `iLevel`.
        pub level: i32 = 88 | 0x38,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 92 | 0x3C,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding)]
    /// `NMLVCACHEHINT`: LVN_ODCACHEHINT and (`NMLVODSTATECHANGE` begins
    /// alike) the items it is about.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmLvCacheHint {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `iFrom`.
        pub from: i32 = 24 | 0xC,
        /// `iTo`.
        pub to: i32 = 28 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x28, no_padding)]
    /// `NMLVFINDITEMW`: LVN_ODFINDITEM.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmLvFindItemW {
        /// `hdr`.
        pub hdr: NmHdr = 0 | 0x0,
        /// `iStart`.
        pub start: i32 = 24 | 0xC,
        /// A hole.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x10,
        /// `lvfi`.
        pub find: LvFindInfoW = 32 | 0x10,
    }
}
