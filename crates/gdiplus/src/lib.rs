//! GDI+'s drawing for gdiplus.dll (M9 Task 46, D744): the part of the 35
//! functions SumatraPDF 3.6.1 reaches that works on pixels. The objects
//! (graphics, bitmaps, brushes, pens, fonts, string formats) are the guest
//! DLL's; the runtime reads the guest's blocks and calls these.
//!
//! - [`cov`]: coverage of rectangles and stroked lines on GDI+'s pixel
//!   grid (centres at integer coordinates), anti-aliased or not;
//! - [`compose`]: a colour through a coverage onto a `gdi` surface, by
//!   GDI+'s compositing modes and the target's alpha rule;
//! - [`layout`]: one line of a string placed in a layout rectangle by a
//!   StringFormat's alignment, line alignment and trimming;
//! - [`png`]: a GDI+ bitmap's rows encoded as PNG (zune-png).

pub mod compose;
pub mod cov;
pub mod layout;
pub mod png;

/// GDI+'s `PixelFormat` values minwine's bitmaps take (doc, D744).
pub mod format {
    pub const RGB24: u32 = 0x0002_1808;
    pub const RGB32: u32 = 0x0002_2009;
    pub const ARGB32: u32 = 0x0026_200A;
    pub const PARGB32: u32 = 0x000E_200B;

    /// Bytes per pixel of a supported format.
    pub fn bytes(format: u32) -> Option<u32> {
        match format {
            RGB24 => Some(3),
            RGB32 | ARGB32 | PARGB32 => Some(4),
            _ => None,
        }
    }
}

/// `SmoothingMode` (doc): whether it anti-aliases.
pub fn anti_aliased(smoothing: u32) -> bool {
    matches!(smoothing, 2 | 4 | 5)
}

/// `TextRenderingHint` (doc): SingleBitPerPixelGridFit (1) and
/// SingleBitPerPixel (2) draw without anti-aliasing.
pub fn text_anti_aliased(hint: u32) -> bool {
    !matches!(hint, 1 | 2)
}
