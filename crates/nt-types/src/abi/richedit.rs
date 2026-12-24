//! RichEdit's structures (`richedit.h`), which the header packs to 4 on both
//! targets (D1144). Offsets from llvm-mingw's header with clang's `offsetof`.

use super::{NmHdr, Rect};

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `CHARRANGE`: `max` -1 is the text's end.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CharRange {
        pub min: i32 = 0,
        pub max: i32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0xC, no_padding, plain)]
    /// `EDITSTREAM`: EM_STREAMIN and EM_STREAMOUT.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EditStream {
        pub cookie: crate::Ptr = 0 | 0x0,
        pub error: u32 = 8 | 0x4,
        pub callback: crate::Ptr = 12 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xC, no_padding, plain)]
    /// `TEXTRANGEW` and `FINDTEXTW`, and their A forms.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TextRange {
        pub range: CharRange = 0 | 0x0,
        pub text: crate::Ptr = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x14, no_padding, plain)]
    /// `FINDTEXTEXW` and its A form.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FindTextEx {
        pub find: TextRange = 0 | 0x0,
        pub found: CharRange = 16 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 28, x86 = 0x14, no_padding, plain)]
    /// `GETTEXTEX`.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GetTextEx {
        /// The buffer's size in bytes.
        pub size: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub code_page: u32 = 8 | 0x8,
        pub default_char: crate::Ptr = 12 | 0xC,
        pub used_default: crate::Ptr = 20 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `SETTEXTEX` and `GETTEXTLENGTHEX`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TextEx {
        pub flags: u32 = 0,
        pub code_page: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 26, no_padding, plain)]
    /// `CHARFORMATA` and `CHARFORMATW` up to the face name, which follows as
    /// 32 bytes or 32 units.
    #[repr(C, packed(2))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CharFormat {
        /// 60 A, 92 W; 84 and 116 with `CHARFORMAT2`'s fields.
        pub size: u32 = 0,
        pub mask: u32 = 4,
        pub effects: u32 = 8,
        /// Twips.
        pub height: i32 = 12,
        pub offset: i32 = 16,
        pub color: u32 = 20,
        pub char_set: u8 = 24,
        pub pitch_and_family: u8 = 25,
    }
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// `PARAFORMAT` up to its 32 tab stops; `PARAFORMAT2` goes on after
    /// them.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ParaFormat {
        /// 156, or 188 for `PARAFORMAT2`.
        pub size: u32 = 0,
        pub mask: u32 = 4,
        pub numbering: u16 = 8,
        pub effects: u16 = 10,
        pub start_indent: i32 = 12,
        pub right_indent: i32 = 16,
        pub offset: i32 = 20,
        pub alignment: u16 = 24,
        pub tab_count: u16 = 26,
    }
}

crate::abi_struct! {
    #[layout(size = 44, x86 = 0x18, no_padding, plain)]
    /// `MSGFILTER`: EN_MSGFILTER.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MsgFilter {
        pub hdr: NmHdr = 0 | 0x0,
        pub message: u32 = 24 | 0xC,
        pub w_param: crate::Ptr = 28 | 0x10,
        pub l_param: crate::SPtr = 36 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 36, x86 = 0x18, no_padding, plain)]
    /// `SELCHANGE`: EN_SELCHANGE.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SelChange {
        pub hdr: NmHdr = 0 | 0x0,
        pub range: CharRange = 24 | 0xC,
        /// `SEL_*`.
        pub kind: u16 = 32 | 0x14,
        /// The tail padding; zero.
        pub _pad0: u16 = 34 | 0x16,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1C, no_padding, plain)]
    /// `REQRESIZE`: EN_REQUESTRESIZE.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ReqResize {
        pub hdr: NmHdr = 0 | 0x0,
        pub rect: Rect = 24 | 0xC,
    }
}
