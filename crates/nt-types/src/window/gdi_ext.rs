//! More [`GDI_DC`](super::GDI_DC) selectors (P10, D1310): what gdi32's
//! mapping, region, path, query, palette and bitmap functions ask of the
//! host. They continue [`gdi_dc`](super::gdi_dc)'s numbers from
//! [`LP_TO_DP`] on; 47 to 50 are D1200's. One the runtime does not serve is
//! ERROR_INVALID_PARAMETER.

/// `[hdc, points*, count]`: LPtoDP, in place.
pub const LP_TO_DP: u64 = 51;
/// `[hdc, mode, xform*]`: ModifyWorldTransform.
pub const MODIFY_WORLD: u64 = 52;
/// `[hdc, which, xform*]`: GetWorldTransform (`which` [`WORLD_TO_PAGE`])
/// and GetTransform.
pub const GET_TRANSFORM: u64 = 53;
/// GetTransform's `which` values (named by what they answer; not
/// documented, and known from Wine only).
pub const WORLD_TO_PAGE: u64 = 0x203;
pub const PAGE_TO_DEVICE: u64 = 0x304;
pub const WORLD_TO_DEVICE: u64 = 0x204;
pub const DEVICE_TO_WORLD: u64 = 0x402;
/// `[out*, a*, b*]`: CombineTransform: `a` then `b`. A DC is not part of it.
pub const COMBINE_XFORM: u64 = 54;

/// `[points*, counts*, polygons, mode]`: CreatePolyPolygonRgn.
pub const POLY_RGN: u64 = 55;
/// `[hrgn, l, t, r, b]`: SetRectRgn.
pub const SET_RECT_RGN: u64 = 56;
/// `[hrgn, x, y]`: OffsetRgn; the region's type.
pub const OFFSET_RGN: u64 = 57;
/// `[a, b]`: EqualRgn.
pub const EQUAL_RGN: u64 = 58;
/// `[hrgn, l, t, r, b]`: RectInRegion.
pub const RECT_IN_RGN: u64 = 59;
/// `[hrgn, size, data*]`: GetRegionData.
pub const RGN_DATA: u64 = 60;
/// `[xform*, size, data*]`: ExtCreateRegion.
pub const EXT_RGN: u64 = 61;
/// `[hdc, x, y]`: OffsetClipRgn; the new clip's type.
pub const OFFSET_CLIP: u64 = 62;
/// `[hdc, hrgn, which]`: GetRandomRgn and GetMetaRgn;
/// [`super::gdi_dc::OK`] with 1 or 0.
pub const RANDOM_RGN: u64 = 63;
/// `[hdc]`: SetMetaRgn; the region's type.
pub const SET_META: u64 = 64;

/// `[hdc, color]`: GetNearestColor, [`super::gdi_dc::OK`] with it.
pub const NEAREST_COLOR: u64 = 65;
/// `[hdc, set, rect*, flags]`: SetBoundsRect (`set` 1) and GetBoundsRect.
pub const BOUNDS: u64 = 66;
/// `[hdc, adjustment*, set]`: SetColorAdjustment and GetColorAdjustment.
pub const COLOR_ADJUST: u64 = 67;
/// `[hdc, which, set, value]`: one of the DC's further values
/// ([`VALUE_ARC_DIRECTION`] on), [`super::gdi_dc::OK`] with the one before.
pub const VALUE: u64 = 68;
/// SetArcDirection: AD_COUNTERCLOCKWISE (1) or AD_CLOCKWISE (2).
pub const VALUE_ARC_DIRECTION: u64 = 0;
/// SetMiterLimit's FLOAT, as its bits.
pub const VALUE_MITER: u64 = 1;
/// SetTextCharacterExtra.
pub const VALUE_CHAR_EXTRA: u64 = 2;
/// SetMapperFlags.
pub const VALUE_MAPPER: u64 = 3;
/// SetTextJustification, which is only set: the extra space is the value,
/// and the breaks are one more slot after it. The value is 1.
pub const VALUE_JUSTIFY: u64 = 4;
/// SetICMMode: ICM_OFF (1) or ICM_ON (2) (P11, D1312).
pub const VALUE_ICM_MODE: u64 = 5;
/// The arc direction on the device while a metafile plays (AD_*), whatever
/// the DC's mode and mapping; 0 for none (P11, D1312).
pub const VALUE_PLAYED_DIRECTION: u64 = 6;

/// `[hdc, op, a]`: a DC's path ([`path`]).
pub const PATH: u64 = 69;
/// `[hdc, points*, types*, count]`: GetPath; [`super::gdi_dc::OK`] with the
/// number of points (all of them for `count` 0).
pub const GET_PATH: u64 = 70;
/// `[hdc, points*, count, to]`: PolyBezier, or PolyBezierTo with `to` 1.
pub const BEZIER: u64 = 71;
/// `[hdc, points*, count]`: PolylineTo.
pub const POLYLINE_TO: u64 = 72;
/// `[hdc, points*, types*, count]`: PolyDraw.
pub const POLY_DRAW: u64 = 73;
/// `[hdc, points*, counts*, polygons, closed]`: PolyPolygon (`closed` 1) and
/// PolyPolyline.
pub const POLY_POLY: u64 = 74;
/// `[hdc, l, t, r, b, x1, y1, x2, y2]`: ArcTo.
pub const ARC_TO: u64 = 75;
/// `[hdc, x, y, radius, start, sweep]`: AngleArc, the angles as FLOAT bits.
pub const ANGLE_ARC: u64 = 76;

/// `[hpal, start, count, entries*]`: SetPaletteEntries, and with a second
/// slot of 1 after it AnimatePalette.
pub const SET_PALETTE: u64 = 77;
/// `[hpal, count]`: ResizePalette.
pub const RESIZE_PALETTE: u64 = 78;
/// `[hpal, color]`: GetNearestPaletteIndex, [`super::gdi_dc::OK`] with it.
pub const NEAREST_INDEX: u64 = 79;
/// `[hbitmap, count, bits*]`: SetBitmapBits; the bytes used.
pub const SET_BITMAP_BITS: u64 = 80;
/// `[hbitmap, set, w, h, size*]`: SetBitmapDimensionEx (`set` 1) and
/// GetBitmapDimensionEx.
pub const BITMAP_DIMENSION: u64 = 81;
/// `[info*, bits*, usage]`: CreateDIBPatternBrushPt's brush.
pub const DIB_PATTERN: u64 = 82;
/// `[dst, points*, src, sx, sy, sw, sh, mask, mx, my]`: PlgBlt.
pub const PLG_BLT: u64 = 83;

// Metafiles and colour spaces (P11, D1312).

/// `[wmf]`: a DC that records an EMF (0) or a WMF (1): it keeps the state,
/// the path and what drawing covers; gdi32 writes the records.
pub const META_DC: u64 = 84;
/// `[op, enh, a]`: a metafile's handle ([`meta_file`]).
pub const META_FILE: u64 = 85;
/// `[hdc, points*, count, out*]`: the rectangle around logical points joins
/// what drawing on a metafile's DC covers (`count` 0 adds none); with `out`
/// the device RECT covered since the last call that asked goes there and is
/// forgotten. The value is 1, or with `out` 1 when it is not empty and 2
/// when it is.
pub const META_COVER: u64 = 86;
/// `[hbrush, out*, capacity]`: a pattern brush's pixels: a
/// [`PatternHead`](super::PatternHead), then one u32 a pixel, the rows from
/// the top. The value is the size of it all; it is written when `capacity`
/// holds it.
pub const BRUSH_PATTERN: u64 = 87;
/// `[logcolorspace*]`: CreateColorSpaceW.
pub const COLOR_SPACE: u64 = 88;
/// `[hdc, hcolorspace]`: SetColorSpace; the previous one.
pub const SELECT_COLOR_SPACE: u64 = 89;
/// `[hcolorspace, out*, size]`: GetLogColorSpaceW.
pub const COLOR_SPACE_DATA: u64 = 90;
/// `[hcolorspace]`: DeleteColorSpace.
pub const DELETE_COLOR_SPACE: u64 = 91;

/// [`META_FILE`]'s operations. `enh` is 1 for an HENHMETAFILE.
pub mod meta_file {
    /// A handle for the metafile whose bits gdi32 keeps at `a`.
    pub const CREATE: u64 = 0;
    /// The address handle `a` stands for.
    pub const GET: u64 = 1;
    /// As [`GET`]; the handle goes.
    pub const DELETE: u64 = 2;
}

/// [`PATH`]'s operations.
pub mod path {
    pub const BEGIN: u64 = 0;
    pub const END: u64 = 1;
    pub const ABORT: u64 = 2;
    pub const CLOSE_FIGURE: u64 = 3;
    pub const FLATTEN: u64 = 4;
    pub const WIDEN: u64 = 5;
    pub const STROKE: u64 = 6;
    pub const FILL: u64 = 7;
    pub const STROKE_AND_FILL: u64 = 8;
    /// PathToRegion: the region.
    pub const TO_REGION: u64 = 9;
    /// SelectClipPath with the mode `a`.
    pub const SELECT_CLIP: u64 = 10;
}

/// More [`GDI_TEXT`](super::GDI_TEXT) selectors (P10, D1310), continuing
/// [`gdi_text`](super::gdi_text)'s.
pub mod text {
    /// `[hdc, first, count, codes*, out*, kind]`: the widths of `count`
    /// characters from `first` on, or of the UTF-16 units or glyph indices
    /// at `codes`; `kind` is made of the `WIDTH_*` bits.
    pub const CHAR_WIDTHS: u64 = 10;
    /// The numbers are glyph indices.
    pub const WIDTH_GLYPHS: u64 = 1;
    /// ABC structures; else one advance width each.
    pub const WIDTH_ABC: u64 = 2;
    /// FLOATs; else integers.
    pub const WIDTH_FLOAT: u64 = 4;
    /// `[hdc, count, pairs*]`: GetKerningPairsW: the pairs there are, or
    /// with a buffer those copied.
    pub const KERNING: u64 = 11;
    /// `[hdc, table, offset, buffer*, size]`: GetFontData.
    pub const FONT_DATA: u64 = 12;
    /// `[hdc, set*]`: GetFontUnicodeRanges.
    pub const UNICODE_RANGES: u64 = 13;
    /// `[hdc, buffer*, capacity]`: GetTextFaceW: the units there are with
    /// the terminator, or those copied.
    pub const FACE: u64 = 14;
    /// `[hdc, signature*]`: GetTextCharsetInfo.
    pub const CHARSET: u64 = 15;
    /// `[data*, size, count*]`: AddFontMemResourceEx's handle.
    pub const ADD_MEMORY: u64 = 16;
    /// `[handle]`: RemoveFontMemResourceEx.
    pub const REMOVE_MEMORY: u64 = 17;
    /// `[path*, units, flags, data*, size]`: AddFontResourceExW's file by
    /// its full name of `units` UTF-16 units, for [`REMOVE_FILE`]; the
    /// number of faces.
    pub const ADD_FILE: u64 = 18;
    /// `[path*, units, flags]`: RemoveFontResourceExW.
    pub const REMOVE_FILE: u64 = 19;
    /// `[hdc, glyphs*, count, max_extent, fit*, dx*, size*]`:
    /// GetTextExtentExPointI.
    pub const EXTENT_GLYPHS: u64 = 20;
    /// `[hdc, info*]`: GetCharWidthInfo: three LONGs (D1404).
    pub const WIDTH_INFO: u64 = 21;
}
