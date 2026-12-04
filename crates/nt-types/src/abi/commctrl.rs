//! The common controls' structures (D688 rule 5): `commctrl.h`, on x64.
//! `NMHDR` (`winuser.h`), `RECT` and `POINT` (`windef.h`), which these
//! embed, are in `user.rs`.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets comctl32 read and wrote by hand before (named at
//! each struct) and with `offsetof` against mingw-w64's headers.
//!
//! Padding (rule 10): an x64 hole is a named field (`_pad*`), and each
//! struct asserts that its fields add up to its size.

use super::{NmHdr, Point, Rect};

crate::abi_struct! {
    #[layout(size = 56, no_padding)]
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
    #[layout(size = 80, no_padding)]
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
    #[layout(size = 72, no_padding)]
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
    #[layout(size = 216, no_padding)]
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
    #[layout(size = 136, no_padding)]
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
    #[layout(size = 88, no_padding)]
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
    #[layout(size = 24, no_padding)]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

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
