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
    /// `CREATESTRUCTW` (`winuser.h`). Today: user32 `lib.rs` (`cy`..`x` at
    /// 32..44, `style` at 48), `edit.rs` and `state.rs` (`lpszName` at 56),
    /// `combo.rs` (`cy` at 32).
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
