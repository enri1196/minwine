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
    #[layout(size = 32, no_padding, plain)]
    /// `CANDIDATEFORM` (`imm.h`). Before: nt-layer `imm.rs` `CANDFORM_SIZE`
    /// (32) and `set_cand_form` (the index at 0), runtime `imm.rs` `area`
    /// (style 4, the point at 8 and 12, the rectangle from 16) and imm32
    /// `ImmSetCandidateWindow` (the index at 0).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CandidateForm {
        pub index: u32 = 0,
        pub style: u32 = 4,
        pub current_pos: Point = 8,
        pub area: Rect = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 352, no_padding, plain)]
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
        pub hwnd: u64 = 0,
        pub open: u32 = 8,
        pub status_wnd_pos: Point = 12,
        pub soft_kbd_pos: Point = 20,
        pub conversion: u32 = 28,
        pub sentence: u32 = 32,
        pub font: LogFontW = 36,
        pub comp_form: CompositionForm = 128,
        pub cand_form: [CandidateForm; 4] = 156,
        /// The hole before `hCompStr`; zero.
        pub _pad0: u32 = 284,
        pub comp_str: u64 = 288,
        pub cand_info: u64 = 296,
        pub guide_line: u64 = 304,
        pub private: u64 = 312,
        pub num_msg_buf: u32 = 320,
        /// The hole before `hMsgBuf`; zero.
        pub _pad1: u32 = 324,
        pub msg_buf: u64 = 328,
        pub init: u32 = 336,
        pub reserve: [u32; 3] = 340,
    }
}
