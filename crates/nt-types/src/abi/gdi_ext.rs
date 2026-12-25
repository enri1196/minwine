//! `wingdi.h` structures of gdi32's further functions (P10, D1179), with
//! the SDK's layouts at both widths.

use super::gdi::{FontSignature, Panose, TextMetricA};
use super::user::{Point, Rect};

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
    #[layout(size = 32, no_padding, plain)]
    /// `CHARSETINFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CharsetInfo {
        pub charset: u32 = 0,
        pub acp: u32 = 4,
        pub signature: FontSignature = 8,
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
    #[layout(size = 64, x86 = 36)]
    /// `GCP_RESULTSW` and `GCP_RESULTSA`: arrays of the caller's, each NULL
    /// when not asked for.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GcpResults {
        pub size: u32 = 0 | 0,
        pub out_string: crate::Ptr = 8 | 4,
        pub order: crate::Ptr = 16 | 8,
        pub dx: crate::Ptr = 24 | 12,
        pub caret_pos: crate::Ptr = 32 | 16,
        pub class: crate::Ptr = 40 | 20,
        pub glyphs: crate::Ptr = 48 | 24,
        pub n_glyphs: u32 = 56 | 28,
        pub max_fit: i32 = 60 | 32,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 40)]
    /// `POLYTEXTW` and `POLYTEXTA`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PolyText {
        pub x: i32 = 0 | 0,
        pub y: i32 = 4 | 4,
        pub n: u32 = 8 | 8,
        pub string: crate::Ptr = 16 | 12,
        pub flags: u32 = 24 | 16,
        pub rect: Rect = 28 | 20,
        pub dx: crate::Ptr = 48 | 36,
    }
}

crate::abi_struct! {
    #[layout(size = 232, x86 = 212, plain)]
    /// `OUTLINETEXTMETRICA`: the W structure with a 56-byte TEXTMETRICA.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OutlineTextMetricA {
        pub size: u32 = 0 | 0,
        pub text_metrics: TextMetricA = 4 | 4,
        pub filler: u8 = 60 | 60,
        pub panose_number: Panose = 61 | 61,
        pub _pad0: u8 = 71 | 71,
        pub fs_selection: u32 = 72 | 72,
        pub fs_type: u32 = 76 | 76,
        pub char_slope_rise: i32 = 80 | 80,
        pub char_slope_run: i32 = 84 | 84,
        pub italic_angle: i32 = 88 | 88,
        pub em_square: u32 = 92 | 92,
        pub ascent: i32 = 96 | 96,
        pub descent: i32 = 100 | 100,
        pub line_gap: u32 = 104 | 104,
        pub cap_em_height: u32 = 108 | 108,
        pub x_height: u32 = 112 | 112,
        pub font_box: Rect = 116 | 116,
        pub mac_ascent: i32 = 132 | 132,
        pub mac_descent: i32 = 136 | 136,
        pub mac_line_gap: u32 = 140 | 140,
        pub minimum_ppem: u32 = 144 | 144,
        pub subscript_size: Point = 148 | 148,
        pub subscript_offset: Point = 156 | 156,
        pub superscript_size: Point = 164 | 164,
        pub superscript_offset: Point = 172 | 172,
        pub strikeout_size: u32 = 180 | 180,
        pub strikeout_position: i32 = 184 | 184,
        pub underscore_size: i32 = 188 | 188,
        pub underscore_position: i32 = 192 | 192,
        /// The hole before the names on x64; none on x86.
        pub _pad1: [u8; crate::pick(4, 0)] = 196 | 196,
        pub family_name: crate::Ptr = 200 | 196,
        pub face_name: crate::Ptr = 208 | 200,
        pub style_name: crate::Ptr = 216 | 204,
        pub full_name: crate::Ptr = 224 | 208,
    }
}
