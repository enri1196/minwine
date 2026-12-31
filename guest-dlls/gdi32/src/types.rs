//! What gdi32's pointers point at where `nt_types::abi` has no structure for
//! it: whole numbers of the size `wingdi.h` gives them (D1468).

/// `XFORM`: eM11, eM12, eM21, eM22, eDx and eDy.
pub type XForm = [f32; 6];
/// `COLORADJUSTMENT`.
pub type ColorAdjustment = [u16; 12];
/// `TRIVERTEX`: x and y, then red, green, blue and alpha.
pub type TriVertex = [u32; 4];
/// `PALETTEENTRY` and `RGBQUAD`, four bytes in one.
pub type Color = u32;
/// `LOGPALETTE`: its version and its number of entries, which are behind it.
pub type LogPalette = [u16; 2];
/// `RGNDATAHEADER`, the rectangles behind it.
pub type RgnData = [u32; 8];
/// `ABC`, `ABCFLOAT`, `INT` or `FLOAT`: what the function says a width is.
pub type Width = u32;
/// `CHWIDTHINFO`, which is in no header.
pub type CharWidthInfo = [i32; 3];
/// `GLYPHSET`'s first field, its own size.
pub type GlyphSet = u32;
/// The three `WORD` ramps of 256 entries each.
pub type GammaRamp = [u16; 768];
/// `DEVMODE` and `DOCINFO`, which nothing here reads.
pub type Unread = u8;
/// `PIXELFORMATDESCRIPTOR`, which only `opengl32.dll` reads.
pub type PixelFormat = u8;
