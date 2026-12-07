//! The GDI+ flat API's structures gdiplus.dll reads and writes (D744):
//! `gdiplusinit.h`, `gdiplustypes.h` and `gdiplusimaging.h`, on x64. Each
//! size and offset is a literal from the SDK header; holes are named
//! fields (`_pad*`), zero.

use super::win32::Guid;

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `GdiplusStartupInput` (`gdiplusinit.h`): read by gdiplus.dll
    /// `GdiplusStartup`. Version 2's `GdiplusStartupInputEx` adds a
    /// field after these, not read.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GdiplusStartupInput {
        pub gdiplus_version: u32 = 0,
        pub _pad0: u32 = 4,
        pub debug_event_callback: u64 = 8,
        pub suppress_background_thread: i32 = 16,
        pub suppress_external_codecs: i32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `GdiplusStartupOutput` (`gdiplusinit.h`): the notification hook and
    /// unhook functions, written by gdiplus.dll `GdiplusStartup`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GdiplusStartupOutput {
        pub notification_hook: u64 = 0,
        pub notification_unhook: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `RectF` (`gdiplustypes.h`, the flat API's `GpRectF`): four `REAL`s.
    /// Read by gdiplus.dll `GdipDrawString`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct RectF {
        pub x: f32 = 0,
        pub y: f32 = 4,
        pub width: f32 = 8,
        pub height: f32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `ImageCodecInfo` (`gdiplusimaging.h`): written by gdiplus.dll
    /// `GdipGetImageEncoders`, its strings and signature after the array.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ImageCodecInfo {
        pub clsid: Guid = 0,
        pub format_id: Guid = 16,
        pub codec_name: u64 = 32,
        pub dll_name: u64 = 40,
        pub format_description: u64 = 48,
        pub filename_extension: u64 = 56,
        pub mime_type: u64 = 64,
        pub flags: u32 = 72,
        pub version: u32 = 76,
        pub sig_count: u32 = 80,
        pub sig_size: u32 = 84,
        pub sig_pattern: u64 = 88,
        pub sig_mask: u64 = 96,
    }
}
