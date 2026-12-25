# D1310. M11: gdi32's regions, paths, curves, palettes, bitmaps and fonts

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

gdi32 exports 95 more functions of package P10 (D1270), in both widths: regions and clipping, paths and curves, what a DC answers, palettes, bitmaps, pattern brushes, fonts that are added and removed, and ANSI text. What a DC keeps for them is one field, `Dc::more` (`gdi::objects::ext::Extra`), which SaveDC copies like the rest. The host does the work behind new selectors of `GDI_DC` and `GDI_TEXT` (`docs/abi.md`); there is no new NT call.

Decided by the agent that built the package, and flagged for review in the pull request.

**Sources.** Learn and the SDK headers. No Wine or ReactOS source file was opened: Wine 11.23 was only run on our own programs, for the goldens. What it answers otherwise than Learn is in the self-checking case `m11_b_p10_checks` (D49). A rule known only from its answers is marked *(Wine)*. No native run was made: everything under "Inferred" is open.

**Rules.**

- *Regions.* A polygon's region has the pixels Polygon fills. SetRectRgn takes the corners in any order. ExtCreateRegion without a transform is the union of the rectangles; with one, each rectangle's corners are transformed. GetRegionData returns `dwCount` when the buffer is large enough (Learn).
- *Clipping.* SetMetaRgn's region is a second bound beside the clip region; both hold for every drawing function. GetRandomRgn's SYSRGN is in screen coordinates.
- *Paths.* While a path is open, the line, curve and shape functions add figures to it and draw nothing. FlattenPath cuts curves to within 0.25 of a pixel; WidenPath is the outline of the selected pen's stroke; both sets of points are minwine's own. Text in an open path fails with `ERROR_NOT_SUPPORTED` and the restriction `gdi-text-path`, rather than being drawn or lost.
- *Curves.* ArcTo and AngleArc draw the line from the current position to their start. PolyDraw leaves the current position at the start of a figure it closes.
- *PlgBlt* takes the source pixel under each destination pixel's centre, whatever the stretch mode. A mask bit of 1 copies the source (Learn).
- *Palettes* change no pixels, because every surface is true colour (D438). GetSystemPaletteUse is SYSPAL_ERROR.
- *SetColorAdjustment* keeps and reports its values; HALFTONE stretching does not apply them (restriction `gdi-color-adjustment`).
- *Brushes.* CreateDIBPatternBrush(Pt) copies the DIB. GetObject reports the style BS_DIBPATTERN *(Wine)*, and CreateBrushIndirect takes BS_DIBPATTERN and BS_DIBPATTERNPT.
- *Added fonts.* A file stays until each AddFontResourceEx of it is undone with the same flags (Learn), found by its full path without regard to case. A font from memory is never enumerated (Learn; Wine enumerates it). A font that is still selected goes at once, and the DC draws in another from then on; Learn keeps it until no DC uses it, so the RemoveFont functions are `partial`.
- *GetFontData* with the table 0 gives the selected face's own font in a collection, and `ttcf` the whole file (Learn).
- *GetTextFaceA* counts without the NUL when it fills a buffer, and GetTextFaceW with it *(Wine)*.
- *ANSI text* is converted with the process's ANSI code page. The code page of the DC's font (Learn) needs the table of character sets that master has, and follows with it.

**A recording DC.** Every line, curve and shape function asks `Gdi::to_path` before it draws. A metafile's DC (P11) has its place there, beside `Extra::path`.

**Left for the part on top of master's mapping code** (D1200 there): LPtoDP, ModifyWorldTransform, GetWorldTransform, GetTransform, CombineTransform; GetCharWidth and GetCharWidth32 (A, W), GetCharWidthFloat (A, W), GetCharWidthI, GetCharABCWidths (A, W, I), GetCharABCWidthsFloat (A, W, I); GetKerningPairs (with A and W); GetTextExtentPointI, GetTextExtentExPointI; Get and SetTextCharacterExtra, SetTextJustification; CreateFontIndirectExA. They need the mapping's scale or the fonts created under it. Text in paths goes with them.

**Not done, because they are undocumented or cannot be answered.** BeginGdiRendering, EndGdiRendering, DwmCreatedBitmapRemotingOutput, CreateScaledCompatibleBitmap, CreateDCExW and SetMagicColors have no page on Learn that says what they take and return. GetProcAddress answers NULL for them.

**Inferred, for a native run to settle.**

- `ERROR_INVALID_HANDLE` for a handle that is none or of another type, `ERROR_NOACCESS` for a bad pointer, and `ERROR_INVALID_PARAMETER` for ExtCreateRegion's sizes and CreatePolygonRgn's mode.
- An elliptic region has CreateRoundRectRgn's rounding. An empty rectangle is in no region (Wine: TRUE). OffsetClipRgn without a clip region is SIMPLEREGION (Wine: NULLREGION).
- The order of the points a shape puts in a path *(Wine)*, FlattenPath's tolerance, WidenPath's outlines, and what drawing adds to GetBoundsRect.
- GetColorAdjustment works on a memory DC (Wine: fails). UpdateColors is TRUE. GetAspectRatioFilterEx is 0, 0 and TRUE. EnumObjects answers 0 without a call, Learn's answer for too many objects. CreateIC's DC can be drawn on.
- GetFontData gives the bytes there are when the request passes a table's end.

**Earlier decisions.** D438 left paths out. D439 left RemoveFontResourceEx out and kept every added font for the process; D1139 left RemoveFontResource out. An `fl` without FR_PRIVATE still adds a font to this process only (D439).
