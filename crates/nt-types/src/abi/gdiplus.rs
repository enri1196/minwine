//! The GDI+ flat API's structures gdiplus.dll reads and writes (D744):
//! `gdiplusinit.h`, `gdiplustypes.h` and `gdiplusimaging.h`, on x64. Each
//! size and offset is a literal from the SDK header; holes are named
//! fields (`_pad*`), zero.

use super::win32::Guid;
use crate::Ptr;

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `GdiplusStartupInput` (`gdiplusinit.h`): read by gdiplus.dll
    /// `GdiplusStartup`. Version 2's `GdiplusStartupInputEx` adds a
    /// field after these, not read.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GdiplusStartupInput {
        pub gdiplus_version: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub debug_event_callback: Ptr = 8 | 0x4,
        pub suppress_background_thread: i32 = 16 | 0x8,
        pub suppress_external_codecs: i32 = 20 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `GdiplusStartupOutput` (`gdiplusinit.h`): the notification hook and
    /// unhook functions, written by gdiplus.dll `GdiplusStartup`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GdiplusStartupOutput {
        pub notification_hook: Ptr = 0 | 0x0,
        pub notification_unhook: Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `RectF` (`gdiplustypes.h`, the flat API's `GpRectF`): four `REAL`s.
    /// Read by gdiplus.dll `GdipDrawString`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct RectF {
        pub x: f32 = 0 | 0x0,
        pub y: f32 = 4 | 0x4,
        pub width: f32 = 8 | 0x8,
        pub height: f32 = 12 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 0x4c, no_padding, plain)]
    /// `ImageCodecInfo` (`gdiplusimaging.h`): written by gdiplus.dll
    /// `GdipGetImageEncoders`, its strings and signature after the array.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ImageCodecInfo {
        pub clsid: Guid = 0 | 0x0,
        pub format_id: Guid = 16 | 0x10,
        pub codec_name: Ptr = 32 | 0x20,
        pub dll_name: Ptr = 40 | 0x24,
        pub format_description: Ptr = 48 | 0x28,
        pub filename_extension: Ptr = 56 | 0x2c,
        pub mime_type: Ptr = 64 | 0x30,
        pub flags: u32 = 72 | 0x34,
        pub version: u32 = 76 | 0x38,
        pub sig_count: u32 = 80 | 0x3c,
        pub sig_size: u32 = 84 | 0x40,
        pub sig_pattern: Ptr = 88 | 0x44,
        pub sig_mask: Ptr = 96 | 0x48,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `BitmapData` (`gdiplusimaging.h`): read and written by gdiplus.dll
    /// `GdipBitmapLockBits` and `GdipBitmapUnlockBits`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BitmapData {
        pub width: u32 = 0 | 0x0,
        pub height: u32 = 4 | 0x4,
        pub stride: i32 = 8 | 0x8,
        pub pixel_format: u32 = 12 | 0xc,
        pub scan0: Ptr = 16 | 0x10,
        pub reserved: Ptr = 24 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `Rect` (`gdiplustypes.h`, the flat API's `GpRect`): a corner and a size,
    /// not `RECT`'s two corners.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GpRect {
        pub x: i32 = 0 | 0x0,
        pub y: i32 = 4 | 0x4,
        pub width: i32 = 8 | 0x8,
        pub height: i32 = 12 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `PointF` (`gdiplustypes.h`): read by gdiplus.dll `GdipFillPolygon`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct PointF {
        pub x: f32 = 0 | 0x0,
        pub y: f32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `ColorPalette` (`gdipluspixelformats.h`) up to its entries, one ARGB
    /// each: read and written by gdiplus.dll `GdipSetImagePalette` and
    /// `GdipGetImagePalette`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ColorPaletteHead {
        pub flags: u32 = 0 | 0x0,
        pub count: u32 = 4 | 0x4,
    }
}
