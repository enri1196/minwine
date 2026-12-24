//! The input method structures (D696): `imm.h`'s forms and `immdev.h`'s
//! `INPUTCONTEXT`, on x64. The host stores the forms as the program gives
//! them and writes the `INPUTCONTEXT` into ImmLockIMC's block
//! (`crate::window::imm::LockedImc`).
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code read and wrote before (named at each
//! struct). Holes are named fields (`_pad*`), zero.

use super::gdi::LogFontW;
use super::user::{Point, Rect};
use crate::Ptr;

crate::abi_struct! {
    #[layout(size = 28, x86 = 0x1C, no_padding, plain)]
    /// `COMPOSITIONFORM` (`imm.h`). Before: nt-layer `imm.rs`
    /// `COMPFORM_SIZE` (28), runtime `imm.rs` `area` (style 0, the point at
    /// 4 and 8, the rectangle from 12) and user32 `keyboard.rs` `ime_caret`
    /// (a `[u8; 28]`: style 0, x 4, y 8).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CompositionForm {
        pub style: u32 = 0 | 0x0,
        pub current_pos: Point = 4 | 0x4,
        pub area: Rect = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `CANDIDATEFORM` (`imm.h`). Before: nt-layer `imm.rs` `CANDFORM_SIZE`
    /// (32) and `set_cand_form` (the index at 0), runtime `imm.rs` `area`
    /// (style 4, the point at 8 and 12, the rectangle from 16) and imm32
    /// `ImmSetCandidateWindow` (the index at 0).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CandidateForm {
        pub index: u32 = 0 | 0x0,
        pub style: u32 = 4 | 0x4,
        pub current_pos: Point = 8 | 0x8,
        pub area: Rect = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 352, x86 = 0x140, no_padding, plain)]
    /// `INPUTCONTEXT` (`immdev.h`, which the toolchain lacks; mingw-w64's
    /// `dimm.h` declares the same structure, unpacked). `lfFont` is a
    /// `LOGFONTA`/`LOGFONTW` union; minwine writes the W form. Before:
    /// nt-layer `imm.rs` `INPUT_CONTEXT_SIZE` (352) and
    /// `Context::input_context`'s literals (0, 8, 12, 16, 28, 32, 36, 128,
    /// 156 + 32i, 288 + 8i, 336), which `user32_selfcheck` and
    /// `m9_keyboard_probe` assert in C.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InputContext {
        pub hwnd: Ptr = 0 | 0x0,
        pub open: u32 = 8 | 0x4,
        pub status_wnd_pos: Point = 12 | 0x8,
        pub soft_kbd_pos: Point = 20 | 0x10,
        pub conversion: u32 = 28 | 0x18,
        pub sentence: u32 = 32 | 0x1c,
        pub font: LogFontW = 36 | 0x20,
        pub comp_form: CompositionForm = 128 | 0x7c,
        pub cand_form: [CandidateForm; 4] = 156 | 0x98,
        /// The hole before `hCompStr`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 284 | 0x118,
        pub comp_str: Ptr = 288 | 0x118,
        pub cand_info: Ptr = 296 | 0x11c,
        pub guide_line: Ptr = 304 | 0x120,
        pub private: Ptr = 312 | 0x124,
        pub num_msg_buf: u32 = 320 | 0x128,
        /// The hole before `hMsgBuf`; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 324 | 0x12c,
        pub msg_buf: Ptr = 328 | 0x12c,
        pub init: u32 = 336 | 0x130,
        pub reserve: [u32; 3] = 340 | 0x134,
    }
}
