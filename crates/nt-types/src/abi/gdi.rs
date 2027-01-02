//! The GDI structures several guest DLL groups share (D688 rule 5):
//! `wingdi.h`, on x64. user32 reads them as gdi32's callers do; gdi32's
//! own unit (the step 7 audit's §A unit 10) types its sites onto the same
//! structs.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine's code reads and writes today (named at each
//! struct). Holes and tail padding are named fields (`_pad*`), zero, as in
//! `user.rs`.

use super::user::{Point, Rect};
use super::win32::Luid;

crate::abi_struct! {
    #[layout(size = 92, x86 = 0x5C, no_padding, plain)]
    /// `LOGFONTW` (`wingdi.h`). Before: nt-layer `imm.rs` `LOGFONT_SIZE`
    /// (92), which imm32's `LOGFONTW` repeated (D696); user32
    /// `dialog.rs` `create_font`, a `[u8; 92]` (height 0, weight 16, italic
    /// 20, charset 23, the face from 28); and on the host (§G 20) `text`'s
    /// `LogFont::{from_w, to_w}`, `display::metrics::Font::logfont_w` and
    /// gdi's `create_font` (the face from 28).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogFontW {
        pub height: i32 = 0 | 0x0,
        pub width: i32 = 4 | 0x4,
        pub escapement: i32 = 8 | 0x8,
        pub orientation: i32 = 12 | 0xC,
        pub weight: i32 = 16 | 0x10,
        pub italic: u8 = 20 | 0x14,
        pub underline: u8 = 21 | 0x15,
        pub strike_out: u8 = 22 | 0x16,
        pub char_set: u8 = 23 | 0x17,
        pub out_precision: u8 = 24 | 0x18,
        pub clip_precision: u8 = 25 | 0x19,
        pub quality: u8 = 26 | 0x1A,
        pub pitch_and_family: u8 = 27 | 0x1B,
        /// `LF_FACESIZE` (32) units, NUL-terminated.
        pub face_name: [u16; 32] = 28 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 60, x86 = 0x3C, no_padding, plain)]
    /// `TEXTMETRICW` (`wingdi.h`): eleven `LONG`s, four `WCHAR`s, five
    /// bytes and 3 bytes of tail padding. Before: the `[u8; 60]` buffers of
    /// user32 (`draw.rs` `metrics`: height 0, ascent 4, external leading
    /// 16, average width 20; `combo.rs`, `controls.rs`, `dialog.rs`,
    /// `edit.rs`, `listbox.rs`, `msgbox.rs`: the height) and comctl32
    /// (`ctl.rs` `extent`, `taskdialog.rs`: the height), which
    /// `nt_types::window::gdi_text::METRICS` fills. The host's writer,
    /// `text::TextMetrics::to_w`, writes this struct (§G 21; before: the
    /// longs from 0, the characters from 44, the bytes from 52).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TextMetricW {
        pub height: i32 = 0 | 0x0,
        pub ascent: i32 = 4 | 0x4,
        pub descent: i32 = 8 | 0x8,
        pub internal_leading: i32 = 12 | 0xC,
        pub external_leading: i32 = 16 | 0x10,
        pub ave_char_width: i32 = 20 | 0x14,
        pub max_char_width: i32 = 24 | 0x18,
        pub weight: i32 = 28 | 0x1C,
        pub overhang: i32 = 32 | 0x20,
        pub digitized_aspect_x: i32 = 36 | 0x24,
        pub digitized_aspect_y: i32 = 40 | 0x28,
        pub first_char: u16 = 44 | 0x2C,
        pub last_char: u16 = 46 | 0x2E,
        pub default_char: u16 = 48 | 0x30,
        pub break_char: u16 = 50 | 0x32,
        pub italic: u8 = 52 | 0x34,
        pub underlined: u8 = 53 | 0x35,
        pub struck_out: u8 = 54 | 0x36,
        pub pitch_and_family: u8 = 55 | 0x37,
        pub char_set: u8 = 56 | 0x38,
        /// The tail padding; zero.
        pub _pad0: [u8; 3] = 57 | 0x39,
    }
}

crate::abi_struct! {
    #[layout(size = 60, x86 = 0x3C, no_padding, plain)]
    /// `LOGFONTA` (`wingdi.h`): [`LogFontW`]'s first 28 bytes, then a
    /// 32-byte `lfFaceName`. Before: gdi32 `text.rs` `EnumFontFamiliesA`,
    /// the first 60 bytes of a zeroed `[u8; 188]` (the 28 bytes copied from
    /// the W record, the face narrowed at 28 within 32 bytes); on the host,
    /// `display::metrics::Font::logfont_a` and gdi's `create_font`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogFontA {
        pub height: i32 = 0 | 0x0,
        pub width: i32 = 4 | 0x4,
        pub escapement: i32 = 8 | 0x8,
        pub orientation: i32 = 12 | 0xC,
        pub weight: i32 = 16 | 0x10,
        pub italic: u8 = 20 | 0x14,
        pub underline: u8 = 21 | 0x15,
        pub strike_out: u8 = 22 | 0x16,
        pub char_set: u8 = 23 | 0x17,
        pub out_precision: u8 = 24 | 0x18,
        pub clip_precision: u8 = 25 | 0x19,
        pub quality: u8 = 26 | 0x1A,
        pub pitch_and_family: u8 = 27 | 0x1B,
        /// `LF_FACESIZE` (32) bytes, NUL-terminated.
        pub face_name: [u8; 32] = 28 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x38, no_padding, plain)]
    /// `TEXTMETRICA` (`wingdi.h`, `pshpack4`): [`TextMetricW`]'s eleven
    /// `LONG`s, the four characters as bytes, the five bytes and 3 bytes
    /// of tail padding. Before: gdi32 `text.rs` `EnumFontFamiliesA`, the
    /// longs copied to 0, the characters at 44, the bytes copied to 48. The
    /// host's `text::TextMetrics::to_a` writes this struct for
    /// GetTextMetricsA (§G 21).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TextMetricA {
        pub height: i32 = 0 | 0x0,
        pub ascent: i32 = 4 | 0x4,
        pub descent: i32 = 8 | 0x8,
        pub internal_leading: i32 = 12 | 0xC,
        pub external_leading: i32 = 16 | 0x10,
        pub ave_char_width: i32 = 20 | 0x14,
        pub max_char_width: i32 = 24 | 0x18,
        pub weight: i32 = 28 | 0x1C,
        pub overhang: i32 = 32 | 0x20,
        pub digitized_aspect_x: i32 = 36 | 0x24,
        pub digitized_aspect_y: i32 = 40 | 0x28,
        pub first_char: u8 = 44 | 0x2C,
        pub last_char: u8 = 45 | 0x2D,
        pub default_char: u8 = 46 | 0x2E,
        pub break_char: u8 = 47 | 0x2F,
        pub italic: u8 = 48 | 0x30,
        pub underlined: u8 = 49 | 0x31,
        pub struck_out: u8 = 50 | 0x32,
        pub pitch_and_family: u8 = 51 | 0x33,
        pub char_set: u8 = 52 | 0x34,
        /// The tail padding; zero.
        pub _pad0: [u8; 3] = 53 | 0x35,
    }
}

crate::abi_struct! {
    #[layout(size = 76, x86 = 0x4C, no_padding, plain)]
    /// `NEWTEXTMETRICW` (`wingdi.h`, `pshpack4`). The header repeats
    /// TEXTMETRICW's fields inline; `tm` holds them, with the same offsets
    /// (`tmCharSet` 56, its 3 bytes of padding, `ntmFlags` 60). Before:
    /// gdi32 `text.rs`, the W record's metrics read at 0, 44, 52 and 60.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NewTextMetricW {
        pub tm: TextMetricW = 0 | 0x0,
        /// `NTM_ITALIC`, `NTM_BOLD`, `NTM_REGULAR`, ...
        pub ntm_flags: u32 = 60 | 0x3C,
        pub ntm_size_em: u32 = 64 | 0x40,
        pub ntm_cell_height: u32 = 68 | 0x44,
        pub ntm_avg_width: u32 = 72 | 0x48,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x48, no_padding)]
    /// `NEWTEXTMETRICA` (`wingdi.h`, `pshpack4`): TEXTMETRICA's fields
    /// inline (`tm`, `tmCharSet` 52, 3 bytes of padding), `ntmFlags` at 56.
    /// Before: gdi32 `text.rs` `EnumFontFamiliesA`, the ntm fields copied
    /// to 56.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NewTextMetricA {
        pub tm: TextMetricA = 0 | 0x0,
        pub ntm_flags: u32 = 56 | 0x38,
        pub ntm_size_em: u32 = 60 | 0x3C,
        pub ntm_cell_height: u32 = 64 | 0x40,
        pub ntm_avg_width: u32 = 68 | 0x44,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding, plain)]
    /// `FONTSIGNATURE` (`wingdi.h`): `fsUsb[4]`, then `fsCsb[2]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FontSignature {
        pub usb: [u32; 4] = 0 | 0x0,
        pub csb: [u32; 2] = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 100, x86 = 0x64, no_padding, plain)]
    /// `NEWTEXTMETRICEXW` (`wingdi.h`): what EnumFontFamiliesExW's
    /// procedure gets. Today: the second part of a
    /// `nt_types::window::gdi_text::ENUM` record, from
    /// [`ENUM_METRICS`](crate::window::gdi_text::ENUM_METRICS), written by
    /// the host's `text::Enumerated::metrics_w` (TEXTMETRICW at 0, the ntm
    /// fields from 60, FONTSIGNATURE from 76).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NewTextMetricExW {
        pub ntm_tm: NewTextMetricW = 0 | 0x0,
        pub ntm_font_sig: FontSignature = 76 | 0x4C,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 0x60, no_padding)]
    /// `NEWTEXTMETRICEXA` (`wingdi.h`). Before: gdi32 `text.rs`
    /// `EnumFontFamiliesA`, a zeroed `[u8; 96]` (the ntm fields and
    /// FONTSIGNATURE copied to 56).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NewTextMetricExA {
        pub ntm_tm: NewTextMetricA = 0 | 0x0,
        pub ntm_font_sig: FontSignature = 72 | 0x48,
    }
}

crate::abi_struct! {
    #[layout(size = 348, x86 = 0x15C, no_padding, plain)]
    /// `ENUMLOGFONTEXW` (`wingdi.h`): what EnumFontFamiliesExW's procedure
    /// gets; ENUMLOGFONTW is its first 284 bytes. Today: the first part of
    /// a `nt_types::window::gdi_text::ENUM` record, written by the host's
    /// `text::Enumerated::logfont_w` (LOGFONTW at 0, the full name at 92,
    /// the style at 220, the script at 284).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EnumLogFontExW {
        pub elf_log_font: LogFontW = 0 | 0x0,
        /// `LF_FULLFACESIZE` (64) units.
        pub elf_full_name: [u16; 64] = 92 | 0x5C,
        /// `LF_FACESIZE` (32) units.
        pub elf_style: [u16; 32] = 220 | 0xDC,
        pub elf_script: [u16; 32] = 284 | 0x11C,
    }
}

impl Default for EnumLogFontExW {
    /// All zero (`Default` is not derived for a 64-unit array).
    fn default() -> Self {
        EnumLogFontExW {
            elf_log_font: LogFontW::default(),
            elf_full_name: [0; 64],
            elf_style: [0; 32],
            elf_script: [0; 32],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 188, x86 = 0xBC, no_padding)]
    /// `ENUMLOGFONTEXA` (`wingdi.h`). Before: gdi32 `text.rs`
    /// `EnumFontFamiliesA`, a zeroed `[u8; 188]` (LOGFONTA at 0, the full
    /// name narrowed at 60, the style at 124, the script at 156).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EnumLogFontExA {
        pub elf_log_font: LogFontA = 0 | 0x0,
        /// `LF_FULLFACESIZE` (64) bytes.
        pub elf_full_name: [u8; 64] = 60 | 0x3C,
        /// `LF_FACESIZE` (32) bytes.
        pub elf_style: [u8; 32] = 124 | 0x7C,
        pub elf_script: [u8; 32] = 156 | 0x9C,
    }
}

impl Default for EnumLogFontExA {
    /// All zero (`Default` is not derived for a 64-byte array).
    fn default() -> Self {
        EnumLogFontExA {
            elf_log_font: LogFontA::default(),
            elf_full_name: [0; 64],
            elf_style: [0; 32],
            elf_script: [0; 32],
        }
    }
}

// The ENUM record the host writes is ENUMLOGFONTEXW then NEWTEXTMETRICEXW
// (D695).
const _: () = {
    use crate::window::gdi_text::{ENUM_METRICS, ENUM_RECORD};
    assert!(size_of::<EnumLogFontExW>() as u64 == ENUM_METRICS);
    assert!((size_of::<EnumLogFontExW>() + size_of::<NewTextMetricExW>()) as u64 == ENUM_RECORD);
};

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xC, no_padding, plain)]
    /// `LOGBRUSH` (`wingdi.h`): ExtCreatePen's brush, and GetObject's answer
    /// for a brush. Before: gdi32 `dc.rs` `ExtCreatePen`, `lbStyle` at 0,
    /// `lbColor` at 4 and `lbHatch` at 8; gdi's `object_bytes` (§G 22).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogBrush {
        pub style: u32 = 0 | 0x0,
        /// `COLORREF`.
        pub color: u32 = 4 | 0x4,
        /// `ULONG_PTR lbHatch`: a hatch style, or a packed DIB's handle.
        pub hatch: crate::Ptr = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `LOGPEN` (`wingdi.h`): GetObject's answer for a pen. Before: gdi's
    /// `object_bytes`, `lopnStyle` at 0, `lopnWidth.x` at 4 (`.y` zero) and
    /// `lopnColor` at 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogPen {
        pub style: u32 = 0,
        pub width: Point = 4,
        /// `COLORREF`.
        pub color: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x1C, no_padding, plain)]
    /// `EXTLOGPEN` (`wingdi.h`): GetObject's answer for an ExtCreatePen pen,
    /// its first style entry included; the others follow it (D438).
    /// Before: gdi's `object_bytes`, the style at 0, width 4, brush style
    /// 8, colour 12, hatch 16, entry count 24 and the entries from 28.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExtLogPen {
        pub pen_style: u32 = 0 | 0x0,
        pub width: u32 = 4 | 0x4,
        pub brush_style: u32 = 8 | 0x8,
        /// `COLORREF`.
        pub color: u32 = 12 | 0xC,
        /// `ULONG_PTR elpHatch`.
        pub hatch: crate::Ptr = 16 | 0x10,
        pub num_entries: u32 = 24 | 0x14,
        /// `elpStyleEntry[1]`.
        pub style_entry: [u32; 1] = 28 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x28, no_padding, plain)]
    /// `BITMAPINFOHEADER` (`wingdi.h`): a DIB's header, as CreateDIBSection,
    /// the DIB transfers and GetDIBits read it and as GetDIBits and
    /// GetObject's `DIBSECTION` write it. Before (§G 22): gdi's `dib.rs`
    /// `Info::read` and `section`, and `get_dibits`, the size at 0, width
    /// 4, height 8, planes 12, bit count 14, compression 16, image size 20,
    /// pixels per metre 24 and 28, colours used 32 and important 36.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BitmapInfoHeader {
        pub size: u32 = 0 | 0x0,
        pub width: i32 = 4 | 0x4,
        pub height: i32 = 8 | 0x8,
        pub planes: u16 = 12 | 0xC,
        pub bit_count: u16 = 14 | 0xE,
        pub compression: u32 = 16 | 0x10,
        pub size_image: u32 = 20 | 0x14,
        pub x_pels_per_meter: i32 = 24 | 0x18,
        pub y_pels_per_meter: i32 = 28 | 0x1C,
        pub clr_used: u32 = 32 | 0x20,
        pub clr_important: u32 = 36 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `BITMAPCOREHEADER` (`wingdi.h`): an OS/2-style DIB's header, its
    /// palette RGBTRIPLEs. LoadBitmap's RT_BITMAP takes one; CreateDIBSection
    /// refuses it (gdi's `dib.rs`, run r1 dib-hdr-12). Before: nt-layer
    /// `cursors.rs` `decode_dib`, the size at 0, width 4, height 6 (WORDs)
    /// and bit count 10.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BitmapCoreHeader {
        pub size: u32 = 0,
        pub width: u16 = 4,
        pub height: u16 = 6,
        pub planes: u16 = 8,
        pub bit_count: u16 = 10,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x30, no_padding)]
    /// `BITMAPINFO` (`wingdi.h`) with two `RGBQUAD`s in `bmiColors` (at
    /// 40): a 1-bit DIB's black and white palette; the 32-bit formats read
    /// none. Before: uxtheme `lib.rs`'s own `BitmapInfo2` (the header, then
    /// the colours), and comctl32 `imagelist.rs` `section`, a `[u8; 48]`
    /// (the header from 0, `biClrUsed` 2 at 32, white at 44).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BitmapInfo2 {
        pub header: BitmapInfoHeader = 0 | 0x0,
        /// `RGBQUAD bmiColors[2]` as `0x00RRGGBB`.
        pub colors: [u32; 2] = 40 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `BITMAP` (`wingdi.h`): GetObject's answer for a bitmap. Before: gdi's
    /// `bitmap_object`, the width at 4, height 8, width bytes 12, planes 16,
    /// bits per pixel 18 and the bits 24 (§G 22).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Bitmap {
        pub ty: i32 = 0 | 0x0,
        pub width: i32 = 4 | 0x4,
        pub height: i32 = 8 | 0x8,
        pub width_bytes: i32 = 12 | 0xC,
        pub planes: u16 = 16 | 0x10,
        pub bits_pixel: u16 = 18 | 0x12,
        /// The hole before `bmBits`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x14,
        /// `LPVOID bmBits`.
        pub bits: crate::Ptr = 24 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 0x54, no_padding, plain)]
    /// `DIBSECTION` (`wingdi.h`): GetObject's answer for a DIB section and
    /// a buffer that holds it. Before: gdi's `bitmap_object`, the `BITMAP`,
    /// the header from 32 and the masks from 72, zero from 84 to 104
    /// (§G 22).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DibSection {
        pub bm: Bitmap = 0 | 0x0,
        pub bmih: BitmapInfoHeader = 32 | 0x18,
        pub bitfields: [u32; 3] = 72 | 0x40,
        /// The hole before `dshSection`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 84 | 0x4C,
        /// `HANDLE dshSection`.
        pub section: crate::SPtr = 88 | 0x4C,
        pub offset: u32 = 96 | 0x50,
        /// The tail padding; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 100 | 0x54,
    }
}

crate::abi_struct! {
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `FIXED` (`wingdi.h`): a 16.16 number, the fraction first.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Fixed {
        pub fract: u16 = 0 | 0x0,
        pub value: i16 = 2 | 0x2,
    }
}

impl Fixed {
    /// The 32 bits as one 16.16 value (`value` high, `fract` low).
    pub const fn bits(self) -> u32 {
        ((self.value as u16 as u32) << 16) | self.fract as u32
    }

    /// The `FIXED` of a 16.16 value.
    pub const fn from_bits(v: i32) -> Fixed {
        Fixed { fract: v as u16, value: (v >> 16) as i16 }
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `POINTFX` (`wingdi.h`): a point of 16.16 values.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PointFx {
        pub x: Fixed = 0,
        pub y: Fixed = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `TTPOLYGONHEADER` (`wingdi.h`): a contour of GetGlyphOutline's
    /// GGO_NATIVE and GGO_BEZIER buffers, `cb` bytes with its curves.
    /// Before: `text::glyph` wrote `cb` at 0, `TT_POLYGON_TYPE` at 4 and the
    /// start point's x and y at 8 and 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TtPolygonHeader {
        pub cb: u32 = 0,
        pub dw_type: u32 = 4,
        pub pfx_start: PointFx = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `TTPOLYCURVE`'s head (`wingdi.h`): its type and point count, which
    /// `cpfx` `POINTFX`s follow (`apfx`, at 4). Before: `text::glyph`
    /// wrote the two `WORD`s, then the points.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TtPolyCurveHead {
        pub w_type: u16 = 0,
        pub cpfx: u16 = 2,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `GLYPHMETRICS` (`wingdi.h`). Before: `text::GlyphMetrics::to_bytes`
    /// (the black box at 0 and 4, the origin at 8, the cell increments at
    /// 16 and 18).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GlyphMetrics {
        pub black_box_x: u32 = 0,
        pub black_box_y: u32 = 4,
        pub glyph_origin: Point = 8,
        pub cell_inc_x: i16 = 16,
        pub cell_inc_y: i16 = 18,
    }
}

crate::abi_struct! {
    #[layout(size = 10, no_padding, plain)]
    /// `PANOSE` (`wingdi.h`): ten classification bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Panose {
        pub bytes: [u8; 10] = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 232, x86 = 0xD8, no_padding, plain)]
    /// `OUTLINETEXTMETRICW` (`wingdi.h`) on x64, without the strings its
    /// four name members point to (as offsets from its start). Before:
    /// `text::glyph::outline_metrics` (`OTM_SIZE` 232; `otmSize` 0,
    /// TEXTMETRICW at 4, PANOSE at 65, `otmfsSelection` 76 to
    /// `otmsUnderscorePosition` 196, the names at 200, 208, 216 and 224),
    /// checked by native-shaped values in its host test.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OutlineTextMetricW {
        pub size: u32 = 0 | 0x0,
        pub text_metrics: TextMetricW = 4 | 0x4,
        pub filler: u8 = 64 | 0x40,
        pub panose_number: Panose = 65 | 0x41,
        /// The hole before `otmfsSelection`; zero.
        pub _pad0: u8 = 75 | 0x4B,
        pub fs_selection: u32 = 76 | 0x4C,
        pub fs_type: u32 = 80 | 0x50,
        pub char_slope_rise: i32 = 84 | 0x54,
        pub char_slope_run: i32 = 88 | 0x58,
        pub italic_angle: i32 = 92 | 0x5C,
        pub em_square: u32 = 96 | 0x60,
        pub ascent: i32 = 100 | 0x64,
        pub descent: i32 = 104 | 0x68,
        pub line_gap: u32 = 108 | 0x6C,
        pub cap_em_height: u32 = 112 | 0x70,
        pub x_height: u32 = 116 | 0x74,
        pub font_box: Rect = 120 | 0x78,
        pub mac_ascent: i32 = 136 | 0x88,
        pub mac_descent: i32 = 140 | 0x8C,
        pub mac_line_gap: u32 = 144 | 0x90,
        pub minimum_ppem: u32 = 148 | 0x94,
        pub subscript_size: Point = 152 | 0x98,
        pub subscript_offset: Point = 160 | 0xA0,
        pub superscript_size: Point = 168 | 0xA8,
        pub superscript_offset: Point = 176 | 0xB0,
        pub strikeout_size: u32 = 184 | 0xB8,
        pub strikeout_position: i32 = 188 | 0xBC,
        pub underscore_size: i32 = 192 | 0xC0,
        pub underscore_position: i32 = 196 | 0xC4,
        pub family_name: crate::Ptr = 200 | 0xC8,
        pub face_name: crate::Ptr = 208 | 0xCC,
        pub style_name: crate::Ptr = 216 | 0xD0,
        pub full_name: crate::Ptr = 224 | 0xD4,
    }
}

crate::abi_struct! {
    #[layout(size = 232, x86 = 0xD4, no_padding, plain)]
    /// `OUTLINETEXTMETRICA` (`wingdi.h`): [`OutlineTextMetricW`] over
    /// TEXTMETRICA, its names' offsets as in it (D1200).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OutlineTextMetricA {
        pub size: u32 = 0 | 0x0,
        pub text_metrics: TextMetricA = 4 | 0x4,
        pub filler: u8 = 60 | 0x3C,
        pub panose_number: Panose = 61 | 0x3D,
        /// The hole before `otmfsSelection`; zero.
        pub _pad0: u8 = 71 | 0x47,
        pub fs_selection: u32 = 72 | 0x48,
        pub fs_type: u32 = 76 | 0x4C,
        pub char_slope_rise: i32 = 80 | 0x50,
        pub char_slope_run: i32 = 84 | 0x54,
        pub italic_angle: i32 = 88 | 0x58,
        pub em_square: u32 = 92 | 0x5C,
        pub ascent: i32 = 96 | 0x60,
        pub descent: i32 = 100 | 0x64,
        pub line_gap: u32 = 104 | 0x68,
        pub cap_em_height: u32 = 108 | 0x6C,
        pub x_height: u32 = 112 | 0x70,
        pub font_box: Rect = 116 | 0x74,
        pub mac_ascent: i32 = 132 | 0x84,
        pub mac_descent: i32 = 136 | 0x88,
        pub mac_line_gap: u32 = 140 | 0x8C,
        pub minimum_ppem: u32 = 144 | 0x90,
        pub subscript_size: Point = 148 | 0x94,
        pub subscript_offset: Point = 156 | 0x9C,
        pub superscript_size: Point = 164 | 0xA4,
        pub superscript_offset: Point = 172 | 0xAC,
        pub strikeout_size: u32 = 180 | 0xB4,
        pub strikeout_position: i32 = 184 | 0xB8,
        pub underscore_size: i32 = 188 | 0xBC,
        pub underscore_position: i32 = 192 | 0xC0,
        /// The hole before the names; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 196 | 0xC4,
        pub family_name: crate::Ptr = 200 | 0xC4,
        pub face_name: crate::Ptr = 208 | 0xC8,
        pub style_name: crate::Ptr = 216 | 0xCC,
        pub full_name: crate::Ptr = 224 | 0xD0,
    }
}

impl OutlineTextMetricA {
    /// `w`'s numbers over `tm`; the size and the names stay 0.
    pub fn from_w(w: &OutlineTextMetricW, tm: TextMetricA) -> OutlineTextMetricA {
        OutlineTextMetricA {
            text_metrics: tm,
            filler: w.filler,
            panose_number: w.panose_number,
            fs_selection: w.fs_selection,
            fs_type: w.fs_type,
            char_slope_rise: w.char_slope_rise,
            char_slope_run: w.char_slope_run,
            italic_angle: w.italic_angle,
            em_square: w.em_square,
            ascent: w.ascent,
            descent: w.descent,
            line_gap: w.line_gap,
            cap_em_height: w.cap_em_height,
            x_height: w.x_height,
            font_box: w.font_box,
            mac_ascent: w.mac_ascent,
            mac_descent: w.mac_descent,
            mac_line_gap: w.mac_line_gap,
            minimum_ppem: w.minimum_ppem,
            subscript_size: w.subscript_size,
            subscript_offset: w.subscript_offset,
            superscript_size: w.superscript_size,
            superscript_offset: w.superscript_offset,
            strikeout_size: w.strikeout_size,
            strikeout_position: w.strikeout_position,
            underscore_size: w.underscore_size,
            underscore_position: w.underscore_position,
            ..OutlineTextMetricA::default()
        }
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `CHARSETINFO` (`wingdi.h`): TranslateCharsetInfo's answer (D1200).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CharsetInfo {
        pub charset: u32 = 0 | 0x0,
        pub acp: u32 = 4 | 0x4,
        pub fs: FontSignature = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x24, no_padding, plain)]
    /// `GCP_RESULTSA` and `GCP_RESULTSW` (`wingdi.h`): the arrays
    /// GetCharacterPlacement fills, those that are not NULL (D1200).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GcpResults {
        pub struct_size: u32 = 0 | 0x0,
        /// The hole before `lpOutString`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub out_string: crate::Ptr = 8 | 0x4,
        pub order: crate::Ptr = 16 | 0x8,
        pub dx: crate::Ptr = 24 | 0xC,
        pub caret_pos: crate::Ptr = 32 | 0x10,
        pub class: crate::Ptr = 40 | 0x14,
        pub glyphs: crate::Ptr = 48 | 0x18,
        pub n_glyphs: u32 = 56 | 0x1C,
        pub max_fit: i32 = 60 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding)]
    /// `MAT2` (`wingdi.h`): GetGlyphOutline's transform. Before: gdi32
    /// `font.rs` `GetGlyphOutlineW`, four `u32`s at 0, 4, 8 and 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Mat2 {
        pub m11: Fixed = 0 | 0x0,
        pub m12: Fixed = 4 | 0x4,
        pub m21: Fixed = 8 | 0x8,
        pub m22: Fixed = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 840, x86 = 0x348, no_padding, plain)]
    /// `DISPLAY_DEVICEW` (`wingdi.h`). Before: crates/runtime
    /// `geometry.rs` `display_device` (`cb`, the name's 32 units at 4, the
    /// string's 128 at 68, `StateFlags` at 324, the id and key, 128 units
    /// each, at 328 and 584), written up to `cb` bytes (D688 rule 10).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DisplayDeviceW {
        pub cb: u32 = 0 | 0x0,
        pub device_name: [u16; 32] = 4 | 0x4,
        pub device_string: [u16; 128] = 68 | 0x44,
        pub state_flags: u32 = 324 | 0x144,
        pub device_id: [u16; 128] = 328 | 0x148,
        pub device_key: [u16; 128] = 584 | 0x248,
    }
}

crate::abi_struct! {
    #[layout(size = 424, no_padding, plain)]
    /// `DISPLAY_DEVICEA` (`wingdi.h`): [`DisplayDeviceW`] in bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DisplayDeviceA {
        pub cb: u32 = 0,
        pub device_name: [u8; 32] = 4,
        pub device_string: [u8; 128] = 36,
        pub state_flags: u32 = 164,
        pub device_id: [u8; 128] = 168,
        pub device_key: [u8; 128] = 296,
    }
}

crate::abi_struct! {
    #[layout(size = 220, x86 = 220, no_padding, plain)]
    /// `DEVMODEW` (`wingdi.h`), with the display arm of its unions
    /// (`dmPosition`, `dmDisplayOrientation`, `dmDisplayFixedOutput`;
    /// `dmDisplayFlags`). Before: crates/runtime `geometry.rs` `devmode`
    /// (written up to `dmDisplayFrequency`, 188 bytes, or whole for the Ex
    /// form) and `change_display` (`dmSize` at 68, `dmFields` at 72,
    /// `dmBitsPerPel` to `dmDisplayFrequency` at 168 to 184).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DevModeW {
        pub device_name: [u16; 32] = 0 | 0,
        pub spec_version: u16 = 64 | 64,
        pub driver_version: u16 = 66 | 66,
        pub size: u16 = 68 | 68,
        pub driver_extra: u16 = 70 | 70,
        pub fields: u32 = 72 | 72,
        pub position: Point = 76 | 76,
        pub display_orientation: u32 = 84 | 84,
        pub display_fixed_output: u32 = 88 | 88,
        pub color: i16 = 92 | 92,
        pub duplex: i16 = 94 | 94,
        pub y_resolution: i16 = 96 | 96,
        pub tt_option: i16 = 98 | 98,
        pub collate: i16 = 100 | 100,
        pub form_name: [u16; 32] = 102 | 102,
        pub log_pixels: u16 = 166 | 166,
        pub bits_per_pel: u32 = 168 | 168,
        pub pels_width: u32 = 172 | 172,
        pub pels_height: u32 = 176 | 176,
        pub display_flags: u32 = 180 | 180,
        pub display_frequency: u32 = 184 | 184,
        pub icm_method: u32 = 188 | 188,
        pub icm_intent: u32 = 192 | 192,
        pub media_type: u32 = 196 | 196,
        pub dither_type: u32 = 200 | 200,
        pub reserved1: u32 = 204 | 204,
        pub reserved2: u32 = 208 | 208,
        pub panning_width: u32 = 212 | 212,
        pub panning_height: u32 = 216 | 216,
    }
}

crate::abi_struct! {
    #[layout(size = 156, no_padding, plain)]
    /// `DEVMODEA` (`wingdi.h`): [`DevModeW`] with byte names. Before:
    /// crates/runtime `geometry.rs` `devmode` (written up to
    /// `dmDisplayFrequency`, 124 bytes) and `change_display` (`dmSize` at
    /// 36, `dmFields` at 40, `dmBitsPerPel` at 104).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DevModeA {
        pub device_name: [u8; 32] = 0,
        pub spec_version: u16 = 32,
        pub driver_version: u16 = 34,
        pub size: u16 = 36,
        pub driver_extra: u16 = 38,
        pub fields: u32 = 40,
        pub position: Point = 44,
        pub display_orientation: u32 = 52,
        pub display_fixed_output: u32 = 56,
        pub color: i16 = 60,
        pub duplex: i16 = 62,
        pub y_resolution: i16 = 64,
        pub tt_option: i16 = 66,
        pub collate: i16 = 68,
        pub form_name: [u8; 32] = 70,
        pub log_pixels: u16 = 102,
        pub bits_per_pel: u32 = 104,
        pub pels_width: u32 = 108,
        pub pels_height: u32 = 112,
        pub display_flags: u32 = 116,
        pub display_frequency: u32 = 120,
        pub icm_method: u32 = 124,
        pub icm_intent: u32 = 128,
        pub media_type: u32 = 132,
        pub dither_type: u32 = 136,
        pub reserved1: u32 = 140,
        pub reserved2: u32 = 144,
        pub panning_width: u32 = 148,
        pub panning_height: u32 = 152,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding, plain)]
    /// `XFORM` (`wingdi.h`): six `FLOAT`s. Before: crates/runtime
    /// `gdi_dc.rs` SetWorldTransform (`[f32; 6]` at `4 * k`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct XForm {
        pub m11: f32 = 0 | 0x0,
        pub m12: f32 = 4 | 0x4,
        pub m21: f32 = 8 | 0x8,
        pub m22: f32 = 12 | 0xc,
        pub dx: f32 = 16 | 0x10,
        pub dy: f32 = 20 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `PALETTEENTRY` (`wingdi.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PaletteEntry {
        pub red: u8 = 0,
        pub green: u8 = 1,
        pub blue: u8 = 2,
        pub flags: u8 = 3,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `LOGPALETTE` (`wingdi.h`): the header, then `palNumEntries`
    /// entries from `palPalEntry` on (declared with one). Before:
    /// crates/runtime `gdi_dc.rs` CreatePalette (`palNumEntries` at 2, the
    /// entries from 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LogPalette {
        pub version: u16 = 0,
        pub num_entries: u16 = 2,
        pub pal_entry: [PaletteEntry; 1] = 4,
    }
}

/// All zero (`Default` is not derived for arrays past 32): the start of
/// each structure the host fills.
macro_rules! zeroed_default {
    ($($t:ty),+) => { $(
        impl Default for $t {
            fn default() -> Self {
                <$t as crate::abi::Plain>::read_from(&[0; <$t as crate::abi::Plain>::SIZE]).expect("SIZE bytes")
            }
        }
    )+ };
}

zeroed_default!(DisplayDeviceW, DisplayDeviceA, DevModeW, DevModeA);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn text_metrics_decode_as_the_host_writes_them() {
        // `text::TextMetrics::to_w`'s layout: the longs from 0, the
        // characters from 44, the bytes from 52, 57..60 zero.
        let mut b = [0u8; 60];
        b[0..4].copy_from_slice(&16i32.to_le_bytes());
        b[20..24].copy_from_slice(&7i32.to_le_bytes());
        b[44..46].copy_from_slice(&0x20u16.to_le_bytes());
        b[56] = 1;
        let tm = TextMetricW::read_from(&b).expect("60 bytes");
        assert_eq!((tm.height, tm.ave_char_width, tm.first_char, tm.char_set), (16, 7, 0x20, 1));
        assert_eq!(tm._pad0, [0; 3]);
    }

    #[test]
    fn outline_metrics_keep_their_numbers_in_ansi() {
        let w = OutlineTextMetricW {
            size: 300,
            em_square: 2048,
            underscore_position: -7,
            family_name: 232,
            ..OutlineTextMetricW::default()
        };
        let a = OutlineTextMetricA::from_w(&w, TextMetricA { height: 16, ..TextMetricA::default() });
        assert_eq!((a.text_metrics.height, a.em_square, a.underscore_position), (16, 2048, -7));
        assert_eq!((a.size, a.family_name), (0, 0));
    }

    #[test]
    fn fixed_bits_are_the_value_then_the_fraction() {
        // -0.5 is value -1, fraction 0x8000: the 16.16 integer 0xFFFF8000.
        assert_eq!(Fixed { fract: 0x8000, value: -1 }.bits(), 0xFFFF_8000);
        assert_eq!(Fixed { fract: 0, value: 1 }.bits(), 0x0001_0000);
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `TRIVERTEX` (`wingdi.h`): a logical point and four `COLOR16`
    /// channels, 0 to 0xff00 (GdiGradientFill, D737; the runtime reads
    /// it).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TriVertex {
        pub x: i32 = 0,
        pub y: i32 = 4,
        pub red: u16 = 8,
        pub green: u16 = 10,
        pub blue: u16 = 12,
        pub alpha: u16 = 14,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `GRADIENT_TRIANGLE` (`wingdi.h`): three indices into the vertices
    /// (GdiGradientFill, D737). `GRADIENT_RECT` is its first eight bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GradientTriangle {
        pub vertex1: u32 = 0,
        pub vertex2: u32 = 4,
        pub vertex3: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `GRADIENT_RECT` (`wingdi.h`): the upper-left and lower-right
    /// vertices' indices (GdiGradientFill, D737).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GradientRect {
        pub upper_left: u32 = 0,
        pub lower_right: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `D3DKMT_OPENADAPTERFROMLUID` (`d3dkmthk.h`): the LUID in, the
    /// adapter's handle out. Today: gdi32 `d3dkmt.rs` (D764).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtOpenAdapterFromLuid {
        pub adapter_luid: Luid = 0,
        pub h_adapter: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 36, no_padding, plain)]
    /// `D3DKMT_CREATEDEVICE` (`d3dkmthk.h`): `hAdapter` shares its
    /// union with `pAdapter` (on x64 the high half is `_pad0`); `hDevice` out, and the
    /// command buffer and the lists the device's creator is given. Today:
    /// gdi32 `d3dkmt.rs` writes `h_device` and zeroes the rest (D764).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtCreateDevice {
        pub h_adapter: u32 = 0 | 0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        pub flags: u32 = 8 | 4,
        pub h_device: u32 = 12 | 8,
        pub command_buffer: crate::Ptr = 16 | 12,
        pub command_buffer_size: u32 = 24 | 16,
        pub _pad1: [u8; crate::pick(4, 0)] = 28 | 20,
        pub allocation_list: crate::Ptr = 32 | 20,
        pub allocation_list_size: u32 = 40 | 24,
        pub _pad2: [u8; crate::pick(4, 0)] = 44 | 28,
        pub patch_location_list: crate::Ptr = 48 | 28,
        pub patch_location_list_size: u32 = 56 | 32,
        pub _pad3: [u8; crate::pick(4, 0)] = 60 | 36,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 44, no_padding, plain)]
    /// `D3DKMT_OPENRESOURCE` (`d3dkmthk.h`): a resource by its global share
    /// handle (D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtOpenResource {
        pub h_device: u32 = 0 | 0,
        pub h_global_share: u32 = 4 | 4,
        pub num_allocations: u32 = 8 | 8,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 12,
        pub open_allocation_info: crate::Ptr = 16 | 12,
        pub private_runtime_data: crate::Ptr = 24 | 16,
        pub private_runtime_data_size: u32 = 32 | 20,
        pub _pad1: [u8; crate::pick(4, 0)] = 36 | 24,
        pub resource_private_driver_data: crate::Ptr = 40 | 24,
        pub resource_private_driver_data_size: u32 = 48 | 28,
        pub _pad2: [u8; crate::pick(4, 0)] = 52 | 32,
        pub total_private_driver_data_buffer: crate::Ptr = 56 | 32,
        pub total_private_driver_data_buffer_size: u32 = 64 | 36,
        pub h_resource: u32 = 68 | 40,
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 60, no_padding, plain)]
    /// `D3DKMT_OPENRESOURCEFROMNTHANDLE` (`d3dkmthk.h`): a resource, and the
    /// keyed mutex and synchronization object shared with it (D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtOpenResourceFromNtHandle {
        pub h_device: u32 = 0 | 0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        pub h_nt_handle: crate::SPtr = 8 | 4,
        pub num_allocations: u32 = 16 | 8,
        pub _pad1: [u8; crate::pick(4, 0)] = 20 | 12,
        pub open_allocation_info2: crate::Ptr = 24 | 12,
        pub private_runtime_data_size: u32 = 32 | 16,
        pub _pad2: [u8; crate::pick(4, 0)] = 36 | 20,
        pub private_runtime_data: crate::Ptr = 40 | 20,
        pub resource_private_driver_data_size: u32 = 48 | 24,
        pub _pad3: [u8; crate::pick(4, 0)] = 52 | 28,
        pub resource_private_driver_data: crate::Ptr = 56 | 28,
        pub total_private_driver_data_buffer_size: u32 = 64 | 32,
        pub _pad4: [u8; crate::pick(4, 0)] = 68 | 36,
        pub total_private_driver_data_buffer: crate::Ptr = 72 | 36,
        pub h_resource: u32 = 80 | 40,
        pub h_keyed_mutex: u32 = 84 | 44,
        pub keyed_mutex_private_runtime_data: crate::Ptr = 88 | 48,
        pub keyed_mutex_private_runtime_data_size: u32 = 96 | 52,
        pub h_sync_object: u32 = 100 | 56,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 28, no_padding, plain)]
    /// `D3DKMT_QUERYRESOURCEINFO` (`d3dkmthk.h`, D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtQueryResourceInfo {
        pub h_device: u32 = 0 | 0,
        pub h_global_share: u32 = 4 | 4,
        pub private_runtime_data: crate::Ptr = 8 | 8,
        pub private_runtime_data_size: u32 = 16 | 12,
        pub total_private_driver_data_size: u32 = 20 | 16,
        pub resource_private_driver_data_size: u32 = 24 | 20,
        pub num_allocations: u32 = 28 | 24,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 28, no_padding, plain)]
    /// `D3DKMT_QUERYRESOURCEINFOFROMNTHANDLE` (`d3dkmthk.h`, D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtQueryResourceInfoFromNtHandle {
        pub h_device: u32 = 0 | 0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        pub h_nt_handle: crate::SPtr = 8 | 4,
        pub private_runtime_data: crate::Ptr = 16 | 8,
        pub private_runtime_data_size: u32 = 24 | 12,
        pub total_private_driver_data_size: u32 = 28 | 16,
        pub resource_private_driver_data_size: u32 = 32 | 20,
        pub num_allocations: u32 = 36 | 24,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 16, no_padding, plain)]
    /// `D3DKMT_DESTROYALLOCATION` (`d3dkmthk.h`): a resource, or the
    /// allocations of a list (D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtDestroyAllocation {
        pub h_device: u32 = 0 | 0,
        pub h_resource: u32 = 4 | 4,
        pub allocation_list: crate::Ptr = 8 | 8,
        pub allocation_count: u32 = 16 | 12,
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 16,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 28, no_padding, plain)]
    /// `D3DKMT_ESCAPE` (`d3dkmthk.h`, D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtEscape {
        pub h_adapter: u32 = 0 | 0,
        pub h_device: u32 = 4 | 4,
        pub ty: u32 = 8 | 8,
        pub flags: u32 = 12 | 12,
        pub private_driver_data: crate::Ptr = 16 | 16,
        pub private_driver_data_size: u32 = 24 | 20,
        pub h_context: u32 = 28 | 24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 32, no_padding, plain)]
    /// `D3DKMT_CREATEKEYEDMUTEX2` (`d3dkmthk.h`): `flags` bit 0 is
    /// `NtSecuritySharing` (D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtCreateKeyedMutex2 {
        pub initial_value: u64 = 0 | 0,
        pub h_shared_handle: u32 = 8 | 8,
        pub h_keyed_mutex: u32 = 12 | 12,
        pub private_runtime_data: crate::Ptr = 16 | 16,
        pub private_runtime_data_size: u32 = 24 | 20,
        pub flags: u32 = 28 | 24,
        pub _pad0: [u8; crate::pick(0, 4)] = 32 | 28,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 32, no_padding, plain)]
    /// `D3DKMT_ACQUIREKEYEDMUTEX` (`d3dkmthk.h`): `timeout` is the address of
    /// a `LARGE_INTEGER` (D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtAcquireKeyedMutex {
        pub h_keyed_mutex: u32 = 0 | 0,
        pub _pad0: [u8; 4] = 4 | 4,
        pub key: u64 = 8 | 8,
        pub timeout: crate::Ptr = 16 | 16,
        pub _pad1: [u8; crate::pick(0, 4)] = 24 | 20,
        pub fence_value: u64 = 24 | 24,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `D3DKMT_RELEASEKEYEDMUTEX` (`d3dkmthk.h`, D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtReleaseKeyedMutex {
        pub h_keyed_mutex: u32 = 0,
        pub _pad0: [u8; 4] = 4,
        pub key: u64 = 8,
        pub fence_value: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding, plain)]
    /// `D3DKMT_OPENSYNCOBJECTFROMNTHANDLE` (`d3dkmthk.h`, D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtOpenSyncObjectFromNtHandle {
        pub h_nt_handle: crate::SPtr = 0 | 0,
        pub h_sync_object: u32 = 8 | 4,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `D3DKMT_OPENKEYEDMUTEX`, and the members of
    /// `D3DKMT_OPENSYNCHRONIZATIONOBJECT` before its reserved ones
    /// (`d3dkmthk.h`): the global share handle in, the object's out (D1661).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtOpenByGlobal {
        pub h_shared_handle: u32 = 0,
        pub h_object: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `D3DKMT_ADAPTERINFO` (`d3dkmthk.h`): one adapter of
    /// `D3DKMTEnumAdapters` and `D3DKMTEnumAdapters2` (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtAdapterInfo {
        pub h_adapter: u32 = 0,
        pub adapter_luid: Luid = 4,
        pub num_of_sources: u32 = 12,
        pub precise_present_regions_preferred: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 324, no_padding, plain)]
    /// `D3DKMT_ENUMADAPTERS` (`d3dkmthk.h`): the count, then
    /// `MAX_ENUM_ADAPTERS` (16) records (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtEnumAdapters {
        pub num_adapters: u32 = 0,
        pub adapters: [D3dkmtAdapterInfo; 16] = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding, plain)]
    /// `D3DKMT_ENUMADAPTERS2` (`d3dkmthk.h`): the count in and out, and the
    /// caller's array of `D3DKMT_ADAPTERINFO` or NULL (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtEnumAdapters2 {
        pub num_adapters: u32 = 0 | 0,
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 4,
        pub adapters: crate::Ptr = 8 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 16, no_padding, plain)]
    /// `D3DKMT_QUERYADAPTERINFO` (`d3dkmthk.h`): the adapter, the
    /// `KMTQUERYADAPTERINFOTYPE` and the caller's buffer (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtQueryAdapterInfo {
        pub h_adapter: u32 = 0 | 0,
        pub ty: u32 = 4 | 4,
        pub private_driver_data: crate::Ptr = 8 | 8,
        pub private_driver_data_size: u32 = 16 | 12,
        pub _pad: [u8; crate::pick(4, 0)] = 20 | 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `D3DKMT_SEGMENTSIZEINFO` (`d3dkmthk.h`), `KMTQAITYPE_GETSEGMENTSIZE`'s
    /// answer (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtSegmentSizeInfo {
        pub dedicated_video_memory_size: u64 = 0,
        pub dedicated_system_memory_size: u64 = 8,
        pub shared_system_memory_size: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `D3DKMT_ADAPTERADDRESS` (`d3dkmthk.h`): the PCI bus, device and
    /// function (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtAdapterAddress {
        pub bus_number: u32 = 0,
        pub device_number: u32 = 4,
        pub function_number: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 2080, no_padding, plain)]
    /// `D3DKMT_ADAPTERREGISTRYINFO` (`d3dkmthk.h`): four `MAX_PATH` UTF-16
    /// strings (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct D3dkmtAdapterRegistryInfo {
        pub adapter_string: [u16; 260] = 0,
        pub bios_string: [u16; 260] = 520,
        pub dac_type: [u16; 260] = 1040,
        pub chip_type: [u16; 260] = 1560,
    }
}

impl Default for D3dkmtAdapterRegistryInfo {
    fn default() -> D3dkmtAdapterRegistryInfo {
        D3dkmtAdapterRegistryInfo {
            adapter_string: [0; 260],
            bios_string: [0; 260],
            dac_type: [0; 260],
            chip_type: [0; 260],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// `D3DKMT_QUERY_DEVICE_IDS` (`d3dkmthk.h`): the physical adapter's
    /// index in, its `D3DKMT_DEVICE_IDS` out (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtQueryDeviceIds {
        pub physical_adapter_index: u32 = 0,
        pub vendor_id: u32 = 4,
        pub device_id: u32 = 8,
        pub sub_vendor_id: u32 = 12,
        pub sub_system_id: u32 = 16,
        pub revision_id: u32 = 20,
        pub bus_type: u32 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `D3DKMT_SEGMENTGROUPSIZEINFO` (`d3dkmthk.h`): the physical adapter's
    /// index in, its segment sizes out (D849).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3dkmtSegmentGroupSizeInfo {
        pub physical_adapter_index: u32 = 0,
        pub _pad: u32 = 4,
        pub legacy_info: D3dkmtSegmentSizeInfo = 8,
        pub local_memory: u64 = 32,
        pub non_local_memory: u64 = 40,
        pub non_budget_memory: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// The card's identity in AMD's `KMTQAITYPE_UMDRIVERPRIVATE` record
    /// (D1021): the GPU family and external revision amdgpu reports. Where
    /// it sits in the record is `gpu_driver::kmt::AMD_UMD_PRIVATE_IDS`
    /// (inferred, not in any public header).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AmdUmdPrivateIds {
        pub family: u32 = 0,
        pub revision: u32 = 4,
    }
}
