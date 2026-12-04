//! The window and GDI structures several guest DLL groups share (D688 rule
//! 5): `windef.h`, `winuser.h`, `wingdi.h` and `commctrl.h`, on x64.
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

crate::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// `POINT` (`windef.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Point {
        pub x: i32 = 0,
        pub y: i32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `RECT` (`windef.h`): left, top, right, bottom at 0, 4, 8, 12, as
    /// user32 `rect.rs` (`Rc`), uxtheme `read_rect`, gdi32 `dc.rs` and
    /// comctl32 `ctl.rs` read and wrote them by hand before; they go
    /// through this struct now.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Rect {
        pub left: i32 = 0,
        pub top: i32 = 4,
        pub right: i32 = 8,
        pub bottom: i32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// `SIZE` (`windef.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Size {
        pub cx: i32 = 0,
        pub cy: i32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// `MSG` (`winuser.h`), with the trailing `lPrivate` of the current SDK:
    /// 48 bytes. Before: the `[u8; 48]` buffers of user32 (`menu.rs`
    /// `msg_point` 36/40 and `msg_time` 32, `dialog.rs`, `scroll.rs`) and
    /// its `msg + 8/16/24/32/36/40` reads, comctl32 and ole32. Today:
    /// nt-layer `messages.rs` `Message::bytes`, which writes the 48 bytes
    /// with 12..16 and `lPrivate` zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Msg {
        pub hwnd: u64 = 0,
        pub message: u32 = 8,
        /// The hole before `wParam`; zero.
        pub _pad0: u32 = 12,
        pub w_param: u64 = 16,
        pub l_param: u64 = 24,
        pub time: u32 = 32,
        pub pt: Point = 36,
        pub l_private: u32 = 44,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// `NMHDR` (`winuser.h`). Today: comctl32 `ctl.rs` `notify` (8, 16; the
    /// caller's zeroed buffer holds the tail).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NmHdr {
        pub hwnd_from: u64 = 0,
        pub id_from: u64 = 8,
        pub code: u32 = 16,
        /// The tail padding; zero. `notify` writes only the first 20
        /// bytes, so its typed form stays field by field (rule 10).
        pub _pad0: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding)]
    /// `CREATESTRUCTW` (`winuser.h`), and `CREATESTRUCTA`, whose layout is
    /// the same. Before: user32 `lib.rs` (`create_struct`'s `[u8; 80]`,
    /// `cy`..`x` at 32..44, `style` at 48), `proc.rs` (the A/W copy,
    /// `lpszName` 56 and `lpszClass` 64), `edit.rs` and `state.rs`
    /// (`lpszName` at 56), `combo.rs` (`cy` at 32).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CreateStructW {
        pub create_params: u64 = 0,
        pub instance: u64 = 8,
        pub menu: u64 = 16,
        pub hwnd_parent: u64 = 24,
        pub cy: i32 = 32,
        pub cx: i32 = 36,
        pub y: i32 = 40,
        pub x: i32 = 44,
        pub style: i32 = 48,
        /// The hole before `lpszName`; zero.
        pub _pad0: u32 = 52,
        /// `LPCWSTR`, or a class atom for `lpszClass`.
        pub name: u64 = 56,
        pub class: u64 = 64,
        pub ex_style: u32 = 72,
        /// The tail padding; zero.
        pub _pad1: u32 = 76,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// `DRAWITEMSTRUCT` (`winuser.h`). Today: user32 `controls.rs` (a
    /// `[u8; 64]`: type 0, id 4, action 12, state 16) and comctl32
    /// `status.rs` (id 4, item 8, action 12, window 24, DC 32, rectangle
    /// 40, data 56).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DrawItemStruct {
        pub ctl_type: u32 = 0,
        pub ctl_id: u32 = 4,
        pub item_id: u32 = 8,
        pub item_action: u32 = 12,
        pub item_state: u32 = 16,
        /// The hole before `hwndItem`; zero.
        pub _pad0: u32 = 20,
        pub hwnd_item: u64 = 24,
        pub hdc: u64 = 32,
        pub rc_item: Rect = 40,
        pub item_data: u64 = 56,
    }
}

crate::abi_struct! {
    #[layout(size = 92, no_padding)]
    /// `LOGFONTW` (`wingdi.h`). Today: nt-layer `imm.rs` `LOGFONT_SIZE`
    /// (92), which imm32's `LOGFONT_SIZE` repeats.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogFontW {
        pub height: i32 = 0,
        pub width: i32 = 4,
        pub escapement: i32 = 8,
        pub orientation: i32 = 12,
        pub weight: i32 = 16,
        pub italic: u8 = 20,
        pub underline: u8 = 21,
        pub strike_out: u8 = 22,
        pub char_set: u8 = 23,
        pub out_precision: u8 = 24,
        pub clip_precision: u8 = 25,
        pub quality: u8 = 26,
        pub pitch_and_family: u8 = 27,
        /// `LF_FACESIZE` (32) units, NUL-terminated.
        pub face_name: [u16; 32] = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding)]
    /// `WNDCLASSEXW` (`winuser.h`). Before: user32 `menu.rs` and
    /// `controls.rs` built it as a `[u8; 80]` (cbSize 0, style 4, the
    /// procedure 8, cbWndExtra 20, hInstance 24, hCursor 40, the brush 48,
    /// the class name 64), and `state.rs` wrote `lpszClassName` at 64 after
    /// the host's GetClassInfoEx. The host's class INFO writes the rest.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WndClassExW {
        pub cb_size: u32 = 0,
        pub style: u32 = 4,
        /// `WNDPROC lpfnWndProc`.
        pub wnd_proc: u64 = 8,
        pub cls_extra: i32 = 16,
        pub wnd_extra: i32 = 20,
        pub instance: u64 = 24,
        pub icon: u64 = 32,
        pub cursor: u64 = 40,
        pub background: u64 = 48,
        /// `LPCWSTR lpszMenuName`.
        pub menu_name: u64 = 56,
        /// `LPCWSTR lpszClassName`, or an atom.
        pub class_name: u64 = 64,
        pub icon_sm: u64 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 72, no_padding)]
    /// `WNDCLASSW` (`winuser.h`), and `WNDCLASSA`, whose layout is the
    /// same. Before: user32 `lib.rs` `class_ex` copied its 64 bytes from
    /// the procedure on into a `WNDCLASSEXW` at the same offsets, after
    /// the style at 0.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WndClassW {
        pub style: u32 = 0,
        /// The hole before `lpfnWndProc`.
        pub _pad0: u32 = 4,
        pub wnd_proc: u64 = 8,
        pub cls_extra: i32 = 16,
        pub wnd_extra: i32 = 20,
        pub instance: u64 = 24,
        pub icon: u64 = 32,
        pub cursor: u64 = 40,
        pub background: u64 = 48,
        pub menu_name: u64 = 56,
        pub class_name: u64 = 64,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// `WINDOWPOS` (`winuser.h`). Before: user32 `geometry.rs` `Pos.wp`
    /// (`[u64; 5]`: x, y, cx, cy at 16..32, flags at 32) and `focus.rs`
    /// (flags at 32); the host's `write_windowpos`/`read_windowpos`
    /// (crates/runtime `geometry.rs`) use the same offsets.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowPos {
        pub hwnd: u64 = 0,
        pub hwnd_insert_after: u64 = 8,
        pub x: i32 = 16,
        pub y: i32 = 20,
        pub cx: i32 = 24,
        pub cy: i32 = 28,
        pub flags: u32 = 32,
        /// The tail padding; zero.
        pub _pad0: u32 = 36,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding)]
    /// `NCCALCSIZE_PARAMS` (`winuser.h`). Before: user32 `geometry.rs`
    /// `Pos.params` (`[u64; 7]`), which the host fills: three rectangles,
    /// then the `WINDOWPOS` pointer at 48.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NcCalcSizeParams {
        pub rgrc: [Rect; 3] = 0,
        /// `PWINDOWPOS lppos`.
        pub lppos: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// `MINMAXINFO` (`winuser.h`). Before: user32 `geometry.rs` `Pos.mm`
    /// and `show_window`, `lib.rs` `create` (`[u64; 5]`), which the host
    /// fills and reads (crates/runtime `geometry.rs` `read_minmax`, ten
    /// `i32`s).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MinMaxInfo {
        pub reserved: Point = 0,
        pub max_size: Point = 8,
        pub max_position: Point = 16,
        pub min_track_size: Point = 24,
        pub max_track_size: Point = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 44, no_padding)]
    /// `WINDOWPLACEMENT` (`winuser.h`, without the `_MAC` tail). Before:
    /// user32 `geometry.rs` SetWindowPlacement (showCmd at 8,
    /// rcNormalPosition at 28..44); the host's placement call (crates/runtime
    /// `geometry.rs`) reads and writes the rest.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowPlacement {
        pub length: u32 = 0,
        pub flags: u32 = 4,
        pub show_cmd: u32 = 8,
        pub min_position: Point = 12,
        pub max_position: Point = 20,
        pub normal_position: Rect = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 60, no_padding)]
    /// `WINDOWINFO` (`winuser.h`). Before: user32 `focus.rs` GetWindowInfo
    /// (the two rectangles at 4..36, styles 36 and 40, status 44, borders
    /// 48 and 52, atom 56, version 58), which writes all but `cbSize`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowInfo {
        pub cb_size: u32 = 0,
        pub window: Rect = 4,
        pub client: Rect = 20,
        pub style: u32 = 36,
        pub ex_style: u32 = 40,
        pub window_status: u32 = 44,
        pub cx_window_borders: u32 = 48,
        pub cy_window_borders: u32 = 52,
        pub atom_window_type: u16 = 56,
        pub creator_version: u16 = 58,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// `FLASHWINFO` (`winuser.h`). Before: user32 `focus.rs` FlashWindowEx
    /// (cbSize 0, hwnd 8, dwFlags 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FlashWInfo {
        pub cb_size: u32 = 0,
        /// The hole before `hwnd`.
        pub _pad0: u32 = 4,
        pub hwnd: u64 = 8,
        pub flags: u32 = 16,
        pub count: u32 = 20,
        pub timeout: u32 = 24,
        /// The tail padding.
        pub _pad1: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 72, no_padding)]
    /// `PAINTSTRUCT` (`winuser.h`). Before: user32 `lib.rs` BeginPaint
    /// (`fErase` at 8); the host's BeginPaint writes the rest.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PaintStruct {
        pub hdc: u64 = 0,
        pub erase: u32 = 8,
        pub rc_paint: Rect = 12,
        pub restore: u32 = 28,
        pub inc_update: u32 = 32,
        pub reserved: [u8; 32] = 36,
        /// The tail padding.
        pub _pad0: u32 = 68,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// `TRACKMOUSEEVENT` (`winuser.h`). Before: user32 `mouse.rs`
    /// TrackMouseEvent (cbSize 0, dwFlags 4, hwndTrack 8, dwHoverTime 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TrackMouseEvent {
        pub cb_size: u32 = 0,
        pub flags: u32 = 4,
        pub hwnd_track: u64 = 8,
        pub hover_time: u32 = 16,
        /// The tail padding.
        pub _pad0: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// `CWPSTRUCT` (`winuser.h`): WH_CALLWNDPROC's lParam. Before: user32
    /// `hooks.rs` `around_sent`, a `[u64; 4]` (lParam, wParam, message,
    /// hwnd).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CwpStruct {
        pub l_param: u64 = 0,
        pub w_param: u64 = 8,
        pub message: u32 = 16,
        /// The hole before `hwnd`.
        pub _pad0: u32 = 20,
        pub hwnd: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// `CWPRETSTRUCT` (`winuser.h`): WH_CALLWNDPROCRET's lParam. Before:
    /// user32 `hooks.rs` `around_sent`, a `[u64; 5]` (lResult, lParam,
    /// wParam, message, hwnd).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CwpRetStruct {
        pub l_result: u64 = 0,
        pub l_param: u64 = 8,
        pub w_param: u64 = 16,
        pub message: u32 = 24,
        /// The hole before `hwnd`.
        pub _pad0: u32 = 28,
        pub hwnd: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// `MOUSEHOOKSTRUCT` (`winuser.h`): WH_MOUSE's lParam. Before: user32
    /// `hooks.rs` `input_blocked`, a `[u64; 4]` (the point, hwnd, the hit
    /// test, the extra information).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MouseHookStruct {
        pub pt: Point = 0,
        pub hwnd: u64 = 8,
        pub hit_test_code: u32 = 16,
        /// The hole before `dwExtraInfo`.
        pub _pad0: u32 = 20,
        pub extra_info: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `CBT_CREATEWNDW` (`winuser.h`): WH_CBT's HCBT_CREATEWND lParam.
    /// Before: user32 `lib.rs` `create`, a `[u64; 2]` (the CREATESTRUCTW
    /// pointer, hwndInsertAfter).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CbtCreateWnd {
        /// `LPCREATESTRUCTW lpcs`.
        pub lpcs: u64 = 0,
        pub hwnd_insert_after: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `CBTACTIVATESTRUCT` (`winuser.h`): WH_CBT's HCBT_ACTIVATE lParam.
    /// Before: user32 `focus.rs` `activation_vetoed`, a `[u64; 2]` (fMouse,
    /// hWndActive).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CbtActivateStruct {
        /// `BOOL fMouse`.
        pub mouse: u32 = 0,
        /// The hole before `hWndActive`.
        pub _pad0: u32 = 4,
        pub hwnd_active: u64 = 8,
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
