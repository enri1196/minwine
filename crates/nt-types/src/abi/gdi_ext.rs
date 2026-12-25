//! `wingdi.h` structures of gdi32's further functions (P10, D1310), with
//! the SDK's layouts at both widths.

use super::user::Rect;

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `RGNDATAHEADER`: the start of an `RGNDATA`, whose RECTs follow.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RgnDataHeader {
        /// 32.
        pub size: u32 = 0,
        /// `RDH_RECTANGLES` (1).
        pub kind: u32 = 4,
        pub count: u32 = 8,
        pub rgn_size: u32 = 12,
        pub bound: Rect = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `COLORADJUSTMENT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ColorAdjustment {
        pub size: u16 = 0,
        pub flags: u16 = 2,
        pub illuminant: u16 = 4,
        pub red_gamma: u16 = 6,
        pub green_gamma: u16 = 8,
        pub blue_gamma: u16 = 10,
        pub reference_black: u16 = 12,
        pub reference_white: u16 = 14,
        pub contrast: i16 = 16,
        pub brightness: i16 = 18,
        pub colorfulness: i16 = 20,
        pub red_green_tint: i16 = 22,
    }
}

crate::abi_struct! {
    #[layout(size = 6, no_padding, plain)]
    /// `RASTERIZER_STATUS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RasterizerStatus {
        pub size: i16 = 0,
        pub flags: i16 = 2,
        pub language: i16 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `ABCFLOAT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct AbcFloat {
        pub a: f32 = 0,
        pub b: f32 = 4,
        pub c: f32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `KERNINGPAIR`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KerningPair {
        pub first: u16 = 0,
        pub second: u16 = 2,
        pub amount: i32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `GLYPHSET` up to its `WCRANGE` pairs (first, count).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GlyphSetHead {
        pub size: u32 = 0,
        pub accel: u32 = 4,
        pub glyphs: u32 = 8,
        pub ranges: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 40, no_padding, plain)]
    /// `POLYTEXTW` and `POLYTEXTA`; the holes are zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PolyText {
        pub x: i32 = 0 | 0,
        pub y: i32 = 4 | 4,
        pub n: u32 = 8 | 8,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 12,
        pub string: crate::Ptr = 16 | 12,
        pub flags: u32 = 24 | 16,
        pub rect: Rect = 28 | 20,
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 36,
        pub dx: crate::Ptr = 48 | 36,
    }
}
