//! GDI's clear/blit subset (M9 Task 24): the logic behind gdi32 and
//! user32's painting functions, in safe Rust, tested on the host against
//! what native runs printed (`docs/m9-evidence/task24-gdi-probe-r*-windows/`).
//!
//! - [`rect`] and [`region`]: rectangles and y-x banded regions;
//! - [`format`]: pixel formats, layouts, guest and owned bits, dithering;
//! - [`dib`]: BITMAPINFO and Windows' rules for DIB sections and transfers;
//! - [`rop`]: ternary raster operations;
//! - [`stretch`]: which source pixels a stretched pixel takes;
//! - [`blit`]: gathering a source and applying a ROP under a clip;
//! - [`xform`]: coordinate spaces, the mapping and the world transform (D438);
//! - [`raster`]: lines, polygons, ellipses and wide strokes as pixel rows (D438);
//! - [`gradient`]: GdiGradientFill's rectangles and triangles (D737);
//! - [`objects`]: the handle table and every operation of the subset.

pub mod blit;
pub mod dib;
pub mod format;
pub mod gradient;
pub mod objects;
pub mod raster;
pub mod rect;
pub mod region;
pub mod rop;
pub mod stock;
pub mod stretch;
pub mod xform;
