//! The window structures several guest DLL groups share (D688 rule 5):
//! `windef.h` and `winuser.h`, on x64; `wingdi.h`'s are in `gdi.rs`.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code reads and writes today (named at each
//! struct). Those users still spell the layouts by hand: each copy goes in
//! the commit that types its user (rule 5), not here.
//!
//! Padding (rule 10): an x64 hole is a named field (`_pad*`), always zero,
//! and each struct asserts that its fields add up to its size, so a
//! whole-struct write stores no unspecified bytes. Every hole here is zero
//! in what minwine writes today (its buffers start zeroed), so naming it
//! changes no byte.

use super::gdi::{LogFontA, LogFontW};
use super::win32::Luid;

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `POINT` (`windef.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Point {
        pub x: i32 = 0 | 0x0,
        pub y: i32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `RECT` (`windef.h`): left, top, right, bottom at 0, 4, 8, 12, as
    /// user32 `rect.rs` (`Rc`), uxtheme `read_rect`, gdi32 `dc.rs` and
    /// comctl32 `ctl.rs` read and wrote them by hand before; they go
    /// through this struct now.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Rect {
        pub left: i32 = 0 | 0x0,
        pub top: i32 = 4 | 0x4,
        pub right: i32 = 8 | 0x8,
        pub bottom: i32 = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `SIZE` (`windef.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Size {
        pub cx: i32 = 0 | 0x0,
        pub cy: i32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x1C, no_padding, plain)]
    /// `MSG` (`winuser.h`), with the trailing `lPrivate` of the current SDK:
    /// 48 bytes. Before: the `[u8; 48]` buffers of user32 (`menu.rs`
    /// `msg_point` 36/40 and `msg_time` 32, `dialog.rs`, `scroll.rs`) and
    /// its `msg + 8/16/24/32/36/40` reads, comctl32 and ole32. Today:
    /// nt-layer `messages.rs` `Message::bytes`, which writes the 48 bytes
    /// with 12..16 and `lPrivate` zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Msg {
        pub hwnd: crate::SPtr = 0 | 0x0,
        pub message: u32 = 8 | 0x4,
        /// The hole before `wParam`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0x8,
        pub w_param: crate::Ptr = 16 | 0x8,
        pub l_param: crate::SPtr = 24 | 0xC,
        pub time: u32 = 32 | 0x10,
        pub pt: Point = 36 | 0x14,
        /// The x64 tail padding (`lPrivate` on Windows); none in x86.
        pub l_private: [u8; crate::pick(4, 0)] = 44 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, no_padding, plain)]
    /// `NMHDR` (`winuser.h`). Today: comctl32 `ctl.rs` `notify` (8, 16; the
    /// caller's zeroed buffer holds the tail).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmHdr {
        pub hwnd_from: crate::SPtr = 0 | 0x0,
        pub id_from: crate::Ptr = 8 | 0x4,
        pub code: u32 = 16 | 0x8,
        /// The tail padding; zero. `notify` writes only the first 20
        /// bytes, so its typed form stays field by field (rule 10).
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x30, no_padding, plain)]
    /// `CREATESTRUCTW` (`winuser.h`), and `CREATESTRUCTA`, whose layout is
    /// the same. Before: user32 `lib.rs` (`create_struct`'s `[u8; 80]`,
    /// `cy`..`x` at 32..44, `style` at 48), `proc.rs` (the A/W copy,
    /// `lpszName` 56 and `lpszClass` 64), `edit.rs` and `state.rs`
    /// (`lpszName` at 56), `combo.rs` (`cy` at 32).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CreateStructW {
        pub create_params: crate::Ptr = 0 | 0x0,
        pub instance: crate::Ptr = 8 | 0x4,
        pub menu: crate::SPtr = 16 | 0x8,
        pub hwnd_parent: crate::SPtr = 24 | 0xC,
        pub cy: i32 = 32 | 0x10,
        pub cx: i32 = 36 | 0x14,
        pub y: i32 = 40 | 0x18,
        pub x: i32 = 44 | 0x1C,
        pub style: i32 = 48 | 0x20,
        /// The hole before `lpszName`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 52 | 0x24,
        /// `LPCWSTR`, or a class atom for `lpszClass`.
        pub name: crate::Ptr = 56 | 0x24,
        pub class: crate::Ptr = 64 | 0x28,
        pub ex_style: u32 = 72 | 0x2C,
        /// The tail padding; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 76 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x30, no_padding, plain)]
    /// `DRAWITEMSTRUCT` (`winuser.h`). Today: user32 `controls.rs` (a
    /// `[u8; 64]`: type 0, id 4, action 12, state 16) and comctl32
    /// `status.rs` (id 4, item 8, action 12, window 24, DC 32, rectangle
    /// 40, data 56).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DrawItemStruct {
        pub ctl_type: u32 = 0 | 0x0,
        pub ctl_id: u32 = 4 | 0x4,
        pub item_id: u32 = 8 | 0x8,
        pub item_action: u32 = 12 | 0xC,
        pub item_state: u32 = 16 | 0x10,
        /// The hole before `hwndItem`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        pub hwnd_item: crate::SPtr = 24 | 0x14,
        pub hdc: crate::SPtr = 32 | 0x18,
        pub rc_item: Rect = 40 | 0x1C,
        pub item_data: crate::Ptr = 56 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x30, no_padding, plain)]
    /// `WNDCLASSEXW` (`winuser.h`). Before: user32 `menu.rs` and
    /// `controls.rs` built it as a `[u8; 80]` (cbSize 0, style 4, the
    /// procedure 8, cbWndExtra 20, hInstance 24, hCursor 40, the brush 48,
    /// the class name 64), and `state.rs` wrote `lpszClassName` at 64 after
    /// the host's GetClassInfoEx. The host's class INFO writes the rest.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WndClassExW {
        pub cb_size: u32 = 0 | 0x0,
        pub style: u32 = 4 | 0x4,
        /// `WNDPROC lpfnWndProc`.
        pub wnd_proc: crate::Ptr = 8 | 0x8,
        pub cls_extra: i32 = 16 | 0xC,
        pub wnd_extra: i32 = 20 | 0x10,
        pub instance: crate::Ptr = 24 | 0x14,
        pub icon: crate::SPtr = 32 | 0x18,
        pub cursor: crate::SPtr = 40 | 0x1C,
        pub background: crate::SPtr = 48 | 0x20,
        /// `LPCWSTR lpszMenuName`.
        pub menu_name: crate::Ptr = 56 | 0x24,
        /// `LPCWSTR lpszClassName`, or an atom.
        pub class_name: crate::Ptr = 64 | 0x28,
        pub icon_sm: crate::SPtr = 72 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x28, no_padding, plain)]
    /// `WNDCLASSW` (`winuser.h`), and `WNDCLASSA`, whose layout is the
    /// same. Before: user32 `lib.rs` `class_ex` copied its 64 bytes from
    /// the procedure on into a `WNDCLASSEXW` at the same offsets, after
    /// the style at 0.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WndClassW {
        pub style: u32 = 0 | 0x0,
        /// The hole before `lpfnWndProc`.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub wnd_proc: crate::Ptr = 8 | 0x4,
        pub cls_extra: i32 = 16 | 0x8,
        pub wnd_extra: i32 = 20 | 0xC,
        pub instance: crate::Ptr = 24 | 0x10,
        pub icon: crate::SPtr = 32 | 0x14,
        pub cursor: crate::SPtr = 40 | 0x18,
        pub background: crate::SPtr = 48 | 0x1C,
        pub menu_name: crate::Ptr = 56 | 0x20,
        pub class_name: crate::Ptr = 64 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `WINDOWPOS` (`winuser.h`). Before: user32 `geometry.rs` `Pos.wp`
    /// (`[u64; 5]`: x, y, cx, cy at 16..32, flags at 32) and `focus.rs`
    /// (flags at 32); the host's `write_windowpos`/`read_windowpos`
    /// (crates/runtime `geometry.rs`) use the same offsets.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowPos {
        pub hwnd: crate::SPtr = 0 | 0x0,
        pub hwnd_insert_after: crate::SPtr = 8 | 0x4,
        pub x: i32 = 16 | 0x8,
        pub y: i32 = 20 | 0xC,
        pub cx: i32 = 24 | 0x10,
        pub cy: i32 = 28 | 0x14,
        pub flags: u32 = 32 | 0x18,
        /// The tail padding; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 36 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x34, no_padding, plain)]
    /// `NCCALCSIZE_PARAMS` (`winuser.h`). Before: user32 `geometry.rs`
    /// `Pos.params` (`[u64; 7]`), which the host fills: three rectangles,
    /// then the `WINDOWPOS` pointer at 48.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NcCalcSizeParams {
        pub rgrc: [Rect; 3] = 0 | 0x0,
        /// `PWINDOWPOS lppos`.
        pub lppos: crate::Ptr = 48 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x28, no_padding, plain)]
    /// `MINMAXINFO` (`winuser.h`). Before: user32 `geometry.rs` `Pos.mm`
    /// and `show_window`, `lib.rs` `create` (`[u64; 5]`), which the host
    /// fills and reads (crates/runtime `geometry.rs` `read_minmax`, ten
    /// `i32`s).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MinMaxInfo {
        pub reserved: Point = 0 | 0x0,
        pub max_size: Point = 8 | 0x8,
        pub max_position: Point = 16 | 0x10,
        pub min_track_size: Point = 24 | 0x18,
        pub max_track_size: Point = 32 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 44, x86 = 0x2C, no_padding, plain)]
    /// `WINDOWPLACEMENT` (`winuser.h`, without the `_MAC` tail). Before:
    /// user32 `geometry.rs` SetWindowPlacement (showCmd at 8,
    /// rcNormalPosition at 28..44); the host's placement call (crates/runtime
    /// `geometry.rs`) reads and writes the rest.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowPlacement {
        pub length: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub show_cmd: u32 = 8 | 0x8,
        pub min_position: Point = 12 | 0xC,
        pub max_position: Point = 20 | 0x14,
        pub normal_position: Rect = 28 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 60, x86 = 0x3C, no_padding, plain)]
    /// `WINDOWINFO` (`winuser.h`). Before: user32 `focus.rs` GetWindowInfo
    /// (the two rectangles at 4..36, styles 36 and 40, status 44, borders
    /// 48 and 52, atom 56, version 58), which writes all but `cbSize`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub window: Rect = 4 | 0x4,
        pub client: Rect = 20 | 0x14,
        pub style: u32 = 36 | 0x24,
        pub ex_style: u32 = 40 | 0x28,
        pub window_status: u32 = 44 | 0x2C,
        pub cx_window_borders: u32 = 48 | 0x30,
        pub cy_window_borders: u32 = 52 | 0x34,
        pub atom_window_type: u16 = 56 | 0x38,
        pub creator_version: u16 = 58 | 0x3A,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x30, no_padding, plain)]
    /// `GUITHREADINFO` (`winuser.h`, D1314): user32 `query.rs`
    /// GetGUIThreadInfo, which writes it whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GuiThreadInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub active: crate::SPtr = 8 | 0x8,
        pub focus: crate::SPtr = 16 | 0xC,
        pub capture: crate::SPtr = 24 | 0x10,
        pub menu_owner: crate::SPtr = 32 | 0x14,
        pub move_size: crate::SPtr = 40 | 0x18,
        pub caret: crate::SPtr = 48 | 0x1C,
        pub caret_rect: Rect = 56 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28)]
    /// `UPDATELAYEREDWINDOWINFO` (`winuser.h`, D1314): user32 `layered.rs`
    /// UpdateLayeredWindowIndirect, which reads it field by field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UpdateLayeredWindowInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub dst_dc: crate::SPtr = 8 | 0x4,
        pub dst: crate::Ptr = 16 | 0x8,
        pub size: crate::Ptr = 24 | 0xC,
        pub src_dc: crate::SPtr = 32 | 0x10,
        pub src: crate::Ptr = 40 | 0x14,
        pub key: u32 = 48 | 0x18,
        pub blend: crate::Ptr = 56 | 0x1C,
        pub flags: u32 = 64 | 0x20,
        pub dirty: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14)]
    /// `BSMINFO` (`winuser.h`, D1314): user32 `broadcast.rs`
    /// BroadcastSystemMessageEx.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BsmInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub desktop: crate::SPtr = 8 | 0x4,
        pub hwnd: crate::SPtr = 16 | 0x8,
        pub luid: [u32; 2] = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 1080, x86 = 0x42C)]
    /// `ICONINFOEXW` (`winuser.h`, D1314): user32 `cursor.rs`
    /// GetIconInfoExW, which writes it field by field. The A form is 560
    /// (0x22C) bytes, the two names of 260 bytes one after the other.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct IconInfoExW {
        pub cb_size: u32 = 0 | 0x0,
        pub icon: u32 = 4 | 0x4,
        pub x_hotspot: u32 = 8 | 0x8,
        pub y_hotspot: u32 = 12 | 0xC,
        pub mask: crate::SPtr = 16 | 0x10,
        pub color: crate::SPtr = 24 | 0x14,
        pub res_id: u16 = 32 | 0x18,
        pub mod_name: [u16; 260] = 34 | 0x1A,
        pub res_name: [u16; 260] = 554 | 0x222,
    }
}

crate::abi_struct! {
    #[layout(size = 44, x86 = 0x2C, no_padding, plain)]
    /// `TITLEBARINFO` (`winuser.h`, D1314): user32 `query.rs`
    /// GetTitleBarInfo, which writes it whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TitleBarInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub title_bar: Rect = 4 | 0x4,
        /// `rgstate`: the bar, reserved, minimize, maximize, help, close.
        pub states: [u32; 6] = 20 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x14, no_padding, plain)]
    /// `CURSORINFO` (`winuser.h`, D798): user32 `cursor.rs` GetCursorInfo.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CursorInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub h_cursor: crate::SPtr = 8 | 0x8,
        pub pt_screen_pos: Point = 16 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `LASTINPUTINFO` (`winuser.h`, D798): user32 `mouse.rs`
    /// GetLastInputInfo.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LastInputInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub time: u32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `FLASHWINFO` (`winuser.h`). Before: user32 `focus.rs` FlashWindowEx
    /// (cbSize 0, hwnd 8, dwFlags 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FlashWInfo {
        pub cb_size: u32 = 0 | 0x0,
        /// The hole before `hwnd`.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub hwnd: crate::SPtr = 8 | 0x4,
        pub flags: u32 = 16 | 0x8,
        pub count: u32 = 20 | 0xC,
        pub timeout: u32 = 24 | 0x10,
        /// The tail padding.
        pub _pad1: [u8; crate::pick(4, 0)] = 28 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x40, no_padding, plain)]
    /// `PAINTSTRUCT` (`winuser.h`). Before: user32 `lib.rs` BeginPaint
    /// (`fErase` at 8); the host's BeginPaint writes the rest.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PaintStruct {
        pub hdc: crate::SPtr = 0 | 0x0,
        pub erase: u32 = 8 | 0x4,
        pub rc_paint: Rect = 12 | 0x8,
        pub restore: u32 = 28 | 0x18,
        pub inc_update: u32 = 32 | 0x1C,
        pub reserved: [u8; 32] = 36 | 0x20,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 68 | 0x40,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `TRACKMOUSEEVENT` (`winuser.h`). Before: user32 `mouse.rs`
    /// TrackMouseEvent (cbSize 0, dwFlags 4, hwndTrack 8, dwHoverTime 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TrackMouseEvent {
        pub cb_size: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub hwnd_track: crate::SPtr = 8 | 0x8,
        pub hover_time: u32 = 16 | 0xC,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `CWPSTRUCT` (`winuser.h`): WH_CALLWNDPROC's lParam. Before: user32
    /// `hooks.rs` `around_sent`, a `[u64; 4]` (lParam, wParam, message,
    /// hwnd).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CwpStruct {
        pub l_param: crate::SPtr = 0 | 0x0,
        pub w_param: crate::Ptr = 8 | 0x4,
        pub message: u32 = 16 | 0x8,
        /// The hole before `hwnd`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0xC,
        pub hwnd: crate::SPtr = 24 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `CWPRETSTRUCT` (`winuser.h`): WH_CALLWNDPROCRET's lParam. Before:
    /// user32 `hooks.rs` `around_sent`, a `[u64; 5]` (lResult, lParam,
    /// wParam, message, hwnd).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CwpRetStruct {
        pub l_result: crate::SPtr = 0 | 0x0,
        pub l_param: crate::SPtr = 8 | 0x4,
        pub w_param: crate::Ptr = 16 | 0x8,
        pub message: u32 = 24 | 0xC,
        /// The hole before `hwnd`.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x10,
        pub hwnd: crate::SPtr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `MOUSEINPUT` (`winuser.h`): the union of an [`InputMouse`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MouseInput {
        pub dx: i32 = 0 | 0x0,
        pub dy: i32 = 4 | 0x4,
        pub mouse_data: u32 = 8 | 0x8,
        pub flags: u32 = 12 | 0xC,
        pub time: u32 = 16 | 0x10,
        /// The hole before `dwExtraInfo`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        pub extra_info: crate::Ptr = 24 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `KEYBDINPUT` (`winuser.h`) and the union's bytes behind it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeybdInput {
        pub vk: u16 = 0 | 0x0,
        pub scan: u16 = 2 | 0x2,
        pub flags: u32 = 4 | 0x4,
        pub time: u32 = 8 | 0x8,
        /// The hole before `dwExtraInfo`.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        pub extra_info: crate::Ptr = 16 | 0xC,
        pub _rest: [u8; 8] = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `INPUT` (`winuser.h`) with its MOUSEINPUT; [`InputKeyboard`] is the
    /// other view of the union.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InputMouse {
        pub ty: u32 = 0 | 0x0,
        /// The hole before the union.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub mi: MouseInput = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `INPUT` with its KEYBDINPUT.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InputKeyboard {
        pub ty: u32 = 0 | 0x0,
        /// The hole before the union.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub ki: KeybdInput = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `MOUSEHOOKSTRUCT` (`winuser.h`): WH_MOUSE's lParam. Before: user32
    /// `hooks.rs` `input_blocked`, a `[u64; 4]` (the point, hwnd, the hit
    /// test, the extra information).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MouseHookStruct {
        pub pt: Point = 0 | 0x0,
        pub hwnd: crate::SPtr = 8 | 0x8,
        pub hit_test_code: u32 = 16 | 0xC,
        /// The hole before `dwExtraInfo`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x10,
        pub extra_info: crate::Ptr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `CBT_CREATEWNDW` (`winuser.h`): WH_CBT's HCBT_CREATEWND lParam.
    /// Before: user32 `lib.rs` `create`, a `[u64; 2]` (the CREATESTRUCTW
    /// pointer, hwndInsertAfter).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CbtCreateWnd {
        /// `LPCREATESTRUCTW lpcs`.
        pub lpcs: crate::Ptr = 0 | 0x0,
        pub hwnd_insert_after: crate::SPtr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `CBTACTIVATESTRUCT` (`winuser.h`): WH_CBT's HCBT_ACTIVATE lParam.
    /// Before: user32 `focus.rs` `activation_vetoed`, a `[u64; 2]` (fMouse,
    /// hWndActive).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CbtActivateStruct {
        /// `BOOL fMouse`.
        pub mouse: u32 = 0 | 0x0,
        /// The hole before `hWndActive`.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub hwnd_active: crate::SPtr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `MEASUREITEMSTRUCT` (`winuser.h`): WM_MEASUREITEM's lParam. Before:
    /// user32 `listbox.rs` `measure`, a `[u8; 32]` (type 0, id 4, item 8,
    /// height 16, data 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MeasureItemStruct {
        pub ctl_type: u32 = 0 | 0x0,
        pub ctl_id: u32 = 4 | 0x4,
        pub item_id: u32 = 8 | 0x8,
        pub item_width: u32 = 12 | 0xC,
        pub item_height: u32 = 16 | 0x10,
        /// The hole before `itemData`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        pub item_data: crate::Ptr = 24 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `DELETEITEMSTRUCT` (`winuser.h`): WM_DELETEITEM's lParam. Before:
    /// user32 `listbox.rs` `delete_item_message`, a `[u8; 32]` (type 0, id
    /// 4, item 8, window 16, data 24), and `combo.rs` `forward_owner_draw`
    /// (the window at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DeleteItemStruct {
        pub ctl_type: u32 = 0 | 0x0,
        pub ctl_id: u32 = 4 | 0x4,
        pub item_id: u32 = 8 | 0x8,
        /// The hole before `hwndItem`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        pub hwnd_item: crate::SPtr = 16 | 0xC,
        pub item_data: crate::Ptr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x20, no_padding, plain)]
    /// `COMPAREITEMSTRUCT` (`winuser.h`): WM_COMPAREITEM's lParam. Before:
    /// user32 `listbox.rs` `compare_item`, a `[u8; 56]` (type 0, id 4,
    /// window 8, the items 16 and 32, their data 24 and 40, the locale
    /// 48), and `combo.rs` `forward_owner_draw` (the window at 8).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CompareItemStruct {
        pub ctl_type: u32 = 0 | 0x0,
        pub ctl_id: u32 = 4 | 0x4,
        pub hwnd_item: crate::SPtr = 8 | 0x8,
        pub item_id1: u32 = 16 | 0xC,
        /// The hole before `itemData1`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x10,
        pub item_data1: crate::Ptr = 24 | 0x10,
        pub item_id2: u32 = 32 | 0x14,
        /// The hole before `itemData2`; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 36 | 0x18,
        pub item_data2: crate::Ptr = 40 | 0x18,
        pub locale_id: u32 = 48 | 0x1C,
        /// The tail padding; zero.
        pub _pad2: [u8; crate::pick(4, 0)] = 52 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 28, x86 = 0x1C, no_padding, plain)]
    /// `SCROLLINFO` (`winuser.h`). Before: user32 `scroll.rs` (`read_info`
    /// 4 to 20, `write_info` 8 to 24 by `fMask`, and the `[u32; 7]` locals
    /// of SetScrollPos, SetScrollRange and `set_bar`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScrollInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub mask: u32 = 4 | 0x4,
        pub min: i32 = 8 | 0x8,
        pub max: i32 = 12 | 0xC,
        pub page: u32 = 16 | 0x10,
        pub pos: i32 = 20 | 0x14,
        pub track_pos: i32 = 24 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 60, x86 = 0x3C, no_padding, plain)]
    /// `SCROLLBARINFO` (`winuser.h`), `rgstate` of `CCHILDREN_SCROLLBAR + 1`
    /// (6). Before: user32 `scroll.rs` `fill_barinfo` (the rectangle at 4,
    /// 20 to 32, the states from 36).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScrollBarInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub rc_scroll_bar: Rect = 4 | 0x4,
        pub dxy_line_button: i32 = 20 | 0x14,
        pub xy_thumb_top: i32 = 24 | 0x18,
        pub xy_thumb_bottom: i32 = 28 | 0x1C,
        pub reserved: i32 = 32 | 0x20,
        pub rgstate: [u32; 6] = 36 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x34, no_padding, plain)]
    /// `COMBOBOXINFO` (`winuser.h`). Before: user32 `combo.rs`
    /// CB_GETCOMBOBOXINFO (the rectangles at 4 and 20, the button's state
    /// 36, the windows 40, 48 and 56).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ComboBoxInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub rc_item: Rect = 4 | 0x4,
        pub rc_button: Rect = 20 | 0x14,
        pub state_button: u32 = 36 | 0x24,
        pub hwnd_combo: crate::SPtr = 40 | 0x28,
        pub hwnd_item: crate::SPtr = 48 | 0x2C,
        pub hwnd_list: crate::SPtr = 56 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0x14, no_padding, plain)]
    /// `DRAWTEXTPARAMS` (`winuser.h`). Before: user32 `draw.rs` `draw_text`
    /// (the tab length 4, the margins 8 and 12, `uiLengthDrawn` 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DrawTextParams {
        pub cb_size: u32 = 0 | 0x0,
        pub tab_length: i32 = 4 | 0x4,
        pub left_margin: i32 = 8 | 0x8,
        pub right_margin: i32 = 12 | 0xC,
        pub length_drawn: u32 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 6, x86 = 0x6, no_padding, plain)]
    /// `ACCEL` (`winuser.h`): no `#pragma pack` around it, so its natural
    /// layout, 2-aligned, has `key` at 2 after a pad byte: the 6 bytes the
    /// step 7 audit read as packed. Before: user32 `accel.rs` (`ENTRY` 6,
    /// `key_at` 2, the command at 4). nt-layer `accels.rs` `Accel::read` and
    /// `bytes` repeat it on the host (part 2's §H unit 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Accel {
        /// `fVirt`: `FVIRTKEY`, `FSHIFT`, `FCONTROL`, `FALT`.
        pub virt: u8 = 0 | 0x0,
        /// The pad byte before `key`.
        pub _pad0: u8 = 1 | 0x1,
        pub key: u16 = 2 | 0x2,
        pub cmd: u16 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `MSGBOXPARAMSW` (`winuser.h`), and `MSGBOXPARAMSA`, whose layout is
    /// the same. Before: user32 `msgbox.rs` `indirect` (owner 8, instance
    /// 16, text 24, caption 32, style 40, icon 48, help id 56, callback
    /// 64).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MsgBoxParamsW {
        pub cb_size: u32 = 0 | 0x0,
        /// The hole before `hwndOwner`.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub hwnd_owner: crate::SPtr = 8 | 0x4,
        pub instance: crate::Ptr = 16 | 0x8,
        /// `LPCWSTR lpszText`.
        pub text: crate::Ptr = 24 | 0xC,
        pub caption: crate::Ptr = 32 | 0x10,
        pub style: u32 = 40 | 0x14,
        /// The hole before `lpszIcon`.
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 0x18,
        /// `LPCWSTR lpszIcon`, or a resource ordinal.
        pub icon: crate::Ptr = 48 | 0x18,
        pub context_help_id: crate::Ptr = 56 | 0x1C,
        /// `MSGBOXCALLBACK lpfnMsgBoxCallback`.
        pub callback: crate::Ptr = 64 | 0x20,
        pub language_id: u32 = 72 | 0x24,
        /// The tail padding.
        pub _pad2: [u8; crate::pick(4, 0)] = 76 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `HELPINFO` (`winuser.h`): WM_HELP's lParam. Before: user32
    /// `msgbox.rs` `help`, a `[u8; 40]` (cbSize 0, the context type 4, the
    /// window 16, the context id 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HelpInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub context_type: i32 = 4 | 0x4,
        pub ctrl_id: i32 = 8 | 0x8,
        /// The hole before `hItemHandle`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        pub item_handle: crate::SPtr = 16 | 0xC,
        pub context_id: crate::Ptr = 24 | 0x10,
        pub mouse_pos: Point = 32 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 504, x86 = 0x1F8, no_padding, plain)]
    /// `NONCLIENTMETRICSW` (`winuser.h`, `WINVER >= 0x0600`):
    /// SPI_GETNONCLIENTMETRICS' buffer. Before: user32 `msgbox.rs` and
    /// comctl32 `taskdialog.rs` `message_font`, a `[u8; 504]` (cbSize 0,
    /// lfMessageFont's height 408 and face 436). The host's writer,
    /// `display::NonClient::bytes_w`, writes this struct (504 bytes, or
    /// the first 500 without iPaddedBorderWidth; §G 22).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NonClientMetricsW {
        pub cb_size: u32 = 0 | 0x0,
        pub border_width: i32 = 4 | 0x4,
        pub scroll_width: i32 = 8 | 0x8,
        pub scroll_height: i32 = 12 | 0xC,
        pub caption_width: i32 = 16 | 0x10,
        pub caption_height: i32 = 20 | 0x14,
        pub caption_font: LogFontW = 24 | 0x18,
        pub sm_caption_width: i32 = 116 | 0x74,
        pub sm_caption_height: i32 = 120 | 0x78,
        pub sm_caption_font: LogFontW = 124 | 0x7C,
        pub menu_width: i32 = 216 | 0xD8,
        pub menu_height: i32 = 220 | 0xDC,
        pub menu_font: LogFontW = 224 | 0xE0,
        pub status_font: LogFontW = 316 | 0x13C,
        pub message_font: LogFontW = 408 | 0x198,
        pub padded_border_width: i32 = 500 | 0x1F4,
    }
}

crate::abi_struct! {
    #[layout(size = 344, no_padding, plain)]
    /// `NONCLIENTMETRICSA` (`winuser.h`, `WINVER >= 0x0600`): [`NonClientMetricsW`]
    /// with `LOGFONTA`s. Before: `display::NonClient::bytes_a` (344, or 340
    /// without iPaddedBorderWidth; the fonts at 24, 92, 160, 220 and 280).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NonClientMetricsA {
        pub cb_size: u32 = 0,
        pub border_width: i32 = 4,
        pub scroll_width: i32 = 8,
        pub scroll_height: i32 = 12,
        pub caption_width: i32 = 16,
        pub caption_height: i32 = 20,
        pub caption_font: LogFontA = 24,
        pub sm_caption_width: i32 = 84,
        pub sm_caption_height: i32 = 88,
        pub sm_caption_font: LogFontA = 92,
        pub menu_width: i32 = 152,
        pub menu_height: i32 = 156,
        pub menu_font: LogFontA = 160,
        pub status_font: LogFontA = 220,
        pub message_font: LogFontA = 280,
        pub padded_border_width: i32 = 340,
    }
}

crate::abi_struct! {
    #[layout(size = 108, no_padding, plain)]
    /// `ICONMETRICSW` (`winuser.h`), SPI_GETICONMETRICS' buffer. Before:
    /// crates/runtime `geometry.rs` `spi_call` (`cbSize`, the two spacings
    /// and `iTitleWrap` as four `i32`s, then the `LOGFONTW` at 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IconMetricsW {
        pub cb_size: u32 = 0,
        pub horz_spacing: i32 = 4,
        pub vert_spacing: i32 = 8,
        pub title_wrap: i32 = 12,
        pub font: LogFontW = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 76, no_padding, plain)]
    /// `ICONMETRICSA` (`winuser.h`): [`IconMetricsW`] with a `LOGFONTA`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IconMetricsA {
        pub cb_size: u32 = 0,
        pub horz_spacing: i32 = 4,
        pub vert_spacing: i32 = 8,
        pub title_wrap: i32 = 12,
        pub font: LogFontA = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x28, no_padding, plain)]
    /// `MONITORINFO` (`winuser.h`), the head of [`MonitorInfoExW`] and
    /// [`MonitorInfoExA`]. Before: crates/runtime `geometry.rs`
    /// `monitor_info` (`cbSize`, the two rectangles at 4 and 20, `dwFlags`
    /// at 36).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MonitorInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub monitor: Rect = 4 | 0x4,
        pub work: Rect = 20 | 0x14,
        pub flags: u32 = 36 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `MONITORINFOEXW` (`winuser.h`): the device name after the head.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MonitorInfoExW {
        pub info: MonitorInfo = 0,
        /// `CCHDEVICENAME` units, NUL-padded.
        pub device: [u16; 32] = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 72, no_padding, plain)]
    /// `MONITORINFOEXA` (`winuser.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MonitorInfoExA {
        pub info: MonitorInfo = 0,
        pub device: [u8; 32] = 40,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, no_padding, plain)]
    /// `COPYDATASTRUCT` (`winuser.h`), WM_COPYDATA's lParam. Before:
    /// crates/runtime `windows.rs` `send_foreign` (`dwData` 0, `cbData` 8,
    /// `lpData` 16) and `copy_in` (the same, the data after it).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CopyDataStruct {
        /// `ULONG_PTR dwData`.
        pub data: crate::Ptr = 0 | 0x0,
        pub cb_data: u32 = 8 | 0x4,
        /// The hole before `lpData`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0x8,
        pub lp_data: crate::Ptr = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x30, no_padding, plain)]
    /// `MENUITEMINFOW` (`winuser.h`, `_WIN32_WINNT >= 0x0500`); its
    /// 72-byte form, without `hbmpItem`, is the same up to 72. Before:
    /// crates/runtime `menu.rs` `read_item_info`, `write_item_info` and
    /// GET_ITEM (`fMask` 4, `fType` 8, `fState` 12, `wID` 16, `hSubMenu`
    /// 24, the checkmarks 32 and 40, `dwItemData` 48, `dwTypeData` 56,
    /// `cch` 64, `hbmpItem` 72), read and written up to `cbSize` (D688 rule
    /// 10); user32 `menu.rs` `from_flags`, a `[u8; 80]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MenuItemInfoW {
        pub cb_size: u32 = 0 | 0x0,
        pub mask: u32 = 4 | 0x4,
        pub kind: u32 = 8 | 0x8,
        pub state: u32 = 12 | 0xC,
        pub id: u32 = 16 | 0x10,
        /// The hole before `hSubMenu`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        pub sub_menu: crate::SPtr = 24 | 0x14,
        pub bmp_checked: crate::SPtr = 32 | 0x18,
        pub bmp_unchecked: crate::SPtr = 40 | 0x1C,
        pub item_data: crate::Ptr = 48 | 0x20,
        pub type_data: crate::Ptr = 56 | 0x24,
        pub cch: u32 = 64 | 0x28,
        /// The hole before `hbmpItem`.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 0x2C,
        pub bmp_item: crate::SPtr = 72 | 0x2C,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `MENUINFO` (`winuser.h`). Before: crates/runtime `menu.rs`
    /// `read_menu_info` and INFO_GET (`cbSize` 0, `fMask` 4, `dwStyle` 8,
    /// `cyMax` 12, `hbrBack` 16, `dwContextHelpID` 24, `dwMenuData` 32).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MenuInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub mask: u32 = 4 | 0x4,
        pub style: u32 = 8 | 0x8,
        pub cy_max: u32 = 12 | 0xC,
        pub hbr_back: crate::SPtr = 16 | 0x10,
        pub context_help_id: u32 = 24 | 0x14,
        /// The hole before `dwMenuData`.
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x18,
        pub menu_data: crate::Ptr = 32 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, no_padding, plain)]
    /// `MENUBARINFO` (`winuser.h`). Before: crates/runtime `menu.rs`
    /// `bar_info`, a `[u8; 48]` (`cbSize` 0, `rcBar` 4, `hMenu` 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MenuBarInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub bar: Rect = 4 | 0x4,
        /// The hole before `hMenu`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        pub menu: crate::SPtr = 24 | 0x14,
        pub hwnd_menu: crate::SPtr = 32 | 0x18,
        /// `fBarFocused` (bit 0) and `fFocused` (bit 1).
        pub focus: u32 = 40 | 0x1C,
        /// The tail padding; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x14, no_padding, plain)]
    /// `KBDLLHOOKSTRUCT` (`winuser.h`). Before: crates/runtime `hooks.rs`
    /// `kbd` (vkCode 0, scanCode 4, flags 8, time 12; `dwExtraInfo` at 16
    /// zero), of which `hook::LL_EVENT` copies these 24 bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KbdLlHookStruct {
        pub vk_code: u32 = 0 | 0x0,
        pub scan_code: u32 = 4 | 0x4,
        pub flags: u32 = 8 | 0x8,
        pub time: u32 = 12 | 0xC,
        pub extra_info: crate::Ptr = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `MSLLHOOKSTRUCT` (`winuser.h`). Before: crates/runtime `hooks.rs`
    /// `msll` (the point at 0, mouseData 8, flags 12 zero, time 16,
    /// `dwExtraInfo` 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MsLlHookStruct {
        pub pt: Point = 0 | 0x0,
        pub mouse_data: u32 = 8 | 0x8,
        pub flags: u32 = 12 | 0xC,
        pub time: u32 = 16 | 0x10,
        /// The hole before `dwExtraInfo`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        pub extra_info: crate::Ptr = 24 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `ICONINFO` (`winuser.h`). Before: crates/runtime `cursor.rs`
    /// GetIconInfo's `[u8; 32]` and `icon_indirect` (`fIcon` 0, the hot
    /// spot 4 and 8, `hbmMask` 16, `hbmColor` 24).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IconInfo {
        pub icon: u32 = 0 | 0x0,
        pub x_hotspot: u32 = 4 | 0x4,
        pub y_hotspot: u32 = 8 | 0x8,
        /// The hole before `hbmMask`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xC,
        pub mask: crate::SPtr = 16 | 0xC,
        pub color: crate::SPtr = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `CHANGEFILTERSTRUCT` (`winuser.h`). Before: crates/runtime
    /// `shape.rs` `message_filter` (`cbSize` 0, `ExtStatus` 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ChangeFilterStruct {
        pub cb_size: u32 = 0,
        pub ext_status: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 18, x86 = 0x12, no_padding, plain)]
    /// `DLGTEMPLATE` (`winuser.h`, `pshpack2`): a dialog template's fixed
    /// head, which the menu, class and title fields follow. A format
    /// (D688 rule 12): `controls::dialog::header` decodes it from the
    /// template's units. Before: `header` read `style` at 0,
    /// `dwExtendedStyle` at 4, then `cdit`, `x`, `y`, `cx`, `cy` from 8.
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DlgTemplate {
        pub style: u32 = 0 | 0x0,
        pub extended_style: u32 = 4 | 0x4,
        pub cdit: u16 = 8 | 0x8,
        pub x: i16 = 10 | 0xA,
        pub y: i16 = 12 | 0xC,
        pub cx: i16 = 14 | 0xE,
        pub cy: i16 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 26, x86 = 26, no_padding, plain)]
    /// `DLGTEMPLATEEX`'s fixed head ("DLGTEMPLATEEX structure", Learn; no
    /// SDK header declares it): `dlgVer` 1 and `signature` 0xFFFF mark it.
    /// The menu, class, title and font fields follow. A format, as
    /// [`DlgTemplate`]. Before: `controls::dialog::header` read the words
    /// at 0 and 2, `helpID` at 4, `exStyle` at 8, `style` at 12, then
    /// `cDlgItems`, `x`, `y`, `cx`, `cy` from 16.
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DlgTemplateEx {
        pub dlg_ver: u16 = 0 | 0,
        pub signature: u16 = 2 | 2,
        pub help_id: u32 = 4 | 4,
        pub ex_style: u32 = 8 | 8,
        pub style: u32 = 12 | 12,
        pub c_dlg_items: u16 = 16 | 16,
        pub x: i16 = 18 | 18,
        pub y: i16 = 20 | 20,
        pub cx: i16 = 22 | 22,
        pub cy: i16 = 24 | 24,
    }
}

crate::abi_struct! {
    #[layout(size = 18, x86 = 0x12, no_padding, plain)]
    /// `DLGITEMTEMPLATE` (`winuser.h`, `pshpack2`): an item's fixed head,
    /// which the class, title and creation data follow. A format, as
    /// [`DlgTemplate`]. Before: `controls::dialog::item` read `style` at
    /// 0, `dwExtendedStyle` at 4, `x`, `y`, `cx`, `cy` from 8 and `id` at
    /// 16.
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DlgItemTemplate {
        pub style: u32 = 0 | 0x0,
        pub extended_style: u32 = 4 | 0x4,
        pub x: i16 = 8 | 0x8,
        pub y: i16 = 10 | 0xA,
        pub cx: i16 = 12 | 0xC,
        pub cy: i16 = 14 | 0xE,
        pub id: u16 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 24, no_padding, plain)]
    /// `DLGITEMTEMPLATEEX`'s fixed head ("DLGITEMTEMPLATEEX structure",
    /// Learn; no SDK header declares it), with a 32-bit `id`. A format, as
    /// [`DlgTemplate`]. Before: `controls::dialog::item` read `helpID` at
    /// 0, `exStyle` at 4, `style` at 8, `x`, `y`, `cx`, `cy` from 12 and
    /// `id` at 20.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DlgItemTemplateEx {
        pub help_id: u32 = 0 | 0,
        pub ex_style: u32 = 4 | 4,
        pub style: u32 = 8 | 8,
        pub x: i16 = 12 | 12,
        pub y: i16 = 14 | 14,
        pub cx: i16 = 16 | 16,
        pub cy: i16 = 18 | 18,
        pub id: u32 = 20 | 20,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn a_message_encodes_as_the_host_writes_it() {
        // nt-layer `Message::bytes`' layout: the point at 36 and 40, the
        // hole and lPrivate zero.
        let m = Msg {
            hwnd: 0x1122,
            message: 0x0201,
            w_param: 1,
            l_param: 0x0005_0004,
            time: 77,
            pt: Point { x: -3, y: 9 },
            ..Msg::default()
        };
        let mut b = [0xAAu8; 48];
        m.write_to(&mut b);
        assert_eq!(&b[8..16], &[1, 2, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&b[32..48], &[77, 0, 0, 0, 0xFD, 0xFF, 0xFF, 0xFF, 9, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(Msg::read_from(&b), Some(m));
    }

    #[test]
    fn a_draw_item_struct_nests_its_rectangle_at_40() {
        let d = DrawItemStruct { rc_item: Rect { left: 1, top: 2, right: 3, bottom: 4 }, ..Default::default() };
        let mut b = [0u8; 64];
        d.write_to(&mut b);
        assert_eq!(&b[40..56], &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0]);
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0x14, no_padding, plain)]
    /// `DISPLAYCONFIG_DEVICE_INFO_HEADER` (`wingdi.h`): the packet's type,
    /// its size in bytes, the adapter and the source or target id; the
    /// packet's own fields follow at 20. Today: user32 `display_config.rs`
    /// `DisplayConfigGetDeviceInfo` (D764).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DisplayConfigDeviceInfoHeader {
        pub kind: u32 = 0 | 0x0,
        pub size: u32 = 4 | 0x4,
        pub adapter_id: Luid = 8 | 0x8,
        pub id: u32 = 16 | 0x10,
    }
}
