# D1310. M11: gdi32's regions, paths, curves, palettes, bitmaps and fonts

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

gdi32 exports 122 more functions of package P10 (D1270), in both widths: transforms, regions and clipping, paths and curves, what a DC answers, palettes, bitmaps, pattern brushes, fonts that are added and removed, widths, kerning and spacing of text, and ANSI text. What a DC keeps for them is one field, `Dc::more` (`gdi::objects::ext::Extra`), which SaveDC copies like the rest. The host does the work behind new selectors of `GDI_DC` and `GDI_TEXT` (`docs/abi.md`); there is no new NT call.

Decided by the agent that built the package, and flagged for review in the pull request.

**Sources.** Learn and the SDK headers. No Wine or ReactOS source file was opened: Wine 11.23 was only run on our own programs, for the goldens. What it answers otherwise than Learn is in the self-checking case `m11_b_p10_checks` (D49). A rule known only from its answers is marked *(Wine)*. No native run was made: everything under "Inferred" is open.

**Rules.**

- *Regions.* A polygon's region has the pixels Polygon fills. SetRectRgn takes the corners in any order. ExtCreateRegion without a transform is the union of the rectangles; with one, each rectangle's corners are transformed. GetRegionData returns the bytes it used (Learn).
- *The size of a region.* A region a program makes from a shape has at most 2^20 rectangles (16 MiB), and making it looks at no more than 2^26 edges. More is NULL with `ERROR_NOT_ENOUGH_MEMORY`, found while the rows are made, equal rows being one rectangle from the start: a triangle 2^27 units high would else take gigabytes. This holds for CreatePolygonRgn, CreatePolyPolygonRgn, CreateRoundRectRgn, the elliptic regions, ExtCreateRegion, PathToRegion and SelectClipPath. CreateRoundRectRgn and the elliptic regions refuse coordinates outside CreateRectRgn's range with `ERROR_INVALID_PARAMETER`. Combining regions has the same limit of 2^20 rectangles, because two regions of 1500 columns and 1500 rows already make more than two million: `region::combine` stops as soon as its result passes it. The size of the limit is minwine's own and has not been observed on Windows.
  - A call that makes such a region for the program fails with `ERROR_NOT_ENOUGH_MEMORY` and changes nothing: CombineRgn, ExtSelectClipRgn, SelectClipPath, IntersectClipRect, ExcludeClipRect, SetMetaRgn, GetRandomRgn, ValidateRgn.
  - Drawing is not held to it. What a drawing makes lies on its surface, so its regions may have as many rectangles as the surface has pixels (`region::most_on`): the host holds a small multiple of what the program already has, and nothing that draws is refused for its clip, its visible region or its shape. This also holds for the visible region of a window's DC, for GetClipBox and for RectVisible. Shapes on a window DC are made as far as the window's frame goes, so one far larger than its window still draws; the frame is looked up for that only when the shape's extent has more than 2^20 pixels.
  - Only a DC without a surface, or a child window larger than any surface can be (2^34 pixels), still has the limit. GetDC, GetDCEx, GetWindowDC and BeginPaint then fail with `ERROR_NOT_ENOUGH_MEMORY`, and BeginPaint leaves the update region.
  - MaskBlt makes no region of its mask. Each pixel takes one of the two operations by its own mask pixel, so a checkerboard of any size draws. Both operations take the source as it was before the first of them drew, which matters when a DC is blitted onto itself; before, the second read what the first had drawn. That this is what Windows does is inferred.
  - An update region cannot refuse: past the limit it becomes its bounding rectangle, so more is painted again and nothing is missed. The area a window uncovers in its parent then becomes all it covered.
- *A paint's DC and its update region* are taken under one lock, BeginPaint's and the erase's alike, and so are GetDCEx's. A window that another thread resized between the two would get a DC of the old size with an update region of the new one, and the area gained would be validated without being painted.
- *Clipping.* SetMetaRgn's region is a second bound beside the clip region; both hold for every drawing function. GetRandomRgn's SYSRGN is in screen coordinates.
- *Paths.* While a path is open, the line, curve and shape functions add figures to it and draw nothing. FlattenPath cuts curves to within 0.25 of a pixel; WidenPath is the outline of the selected pen's stroke; both sets of points are minwine's own. A path, and what its curves become, has at most 2^22 points (`ERROR_NOT_ENOUGH_MEMORY`). A closed path with nothing in it is no region: PathToRegion is NULL and SelectClipPath fails and leaves the clip as it was *(Wine)*.- *Text in a path* is the outlines of its glyphs, laid out as it would be drawn: with the DC's alignment, spacing and scale, and at lpDx's advances. In the OPAQUE background mode each glyph follows its character's cell as a rectangle (Learn, TextOut: "each character plus its character box"; Wine leaves the boxes out). A TrueType curve is the cubic one that is the same (Wine's control points are others). Text under a rotation stays level, as when it is drawn (D438), and text by glyph index is refused in a path as outside one (D385).
- *Transforms.* ModifyWorldTransform works only in GM_ADVANCED and takes Learn's three modes (Wine takes others, and GM_COMPATIBLE); a product that cannot be inverted is refused, as SetWorldTransform refuses it. GetTransform has no page on Learn: 0x203 is world to page, 0x304 page to device, 0x204 world to device and 0x402 device to world *(Wine)*.
- *Measuring and drawing* use one font: the DC's, realized as high as its mapping makes it (D1200). Extents, widths and kerning are that font's pixels in logical units, each rounded once. Extents were measured on a font as many pixels high as its logical height before, which gives other roundings than what was drawn. GetTextMetrics still answers that font's.
- *Widths.* A character the font lacks has the default character's width (Learn, GetCharWidth32), though text that has the character is drawn from another font. The DC's spacing is not part of a width. A and B of an ABC width are GetGlyphOutline's black box, and C is what is left of the advance. GetCharWidthFloat gives the width itself in logical units. Wine 11.23 gives a sixteenth of it, which no page of Learn mentions.
- *Kerning pairs* come from the font's `kern` table (format 0, horizontal), one for each character of a glyph. A buffer for fewer pairs than there are is an error (Learn; Wine fills it). At most 2^20 pairs are given. A font whose kerning is only in `GPOS` has none here, so the functions are `partial`.
- *Spacing.* SetTextCharacterExtra's space follows every character and SetTextJustification's is spread over the break characters, in what is drawn, measured, or recorded in a path. The last of GetTextExtentExPoint's ends is the text's width (Wine leaves the last character's extra out of it).
- *Curves.* ArcTo and AngleArc draw the line from the current position to their start. PolyDraw leaves the current position at the start of a figure it closes (Learn: "the ending point of the closing line"). With GM_ADVANCED the arc direction has no effect: arcs go counterclockwise in logical space and a transform that mirrors turns them around (Learn, SetGraphicsMode). Wine 11.23 follows the arc direction there.
- *PlgBlt* takes the source pixel under each destination pixel's centre, whatever the stretch mode. A mask bit of 1 copies the source, and a mask smaller than the source is repeated (Learn).
- *Palettes* change no pixels, because every surface is true colour (D438). GetSystemPaletteUse is SYSPAL_ERROR.
- *SetColorAdjustment* keeps and reports its values; HALFTONE stretching does not apply them (restriction `gdi-color-adjustment`).
- *Brushes.* CreateDIBPatternBrush(Pt) copies the DIB. With DIB_PAL_COLORS the brush keeps the indices and they go through the palette of the DC each time it draws (Learn). GetObject reports the style BS_DIBPATTERN *(Wine)*, and CreateBrushIndirect takes BS_DIBPATTERN and BS_DIBPATTERNPT.
- *Added fonts.* A file stays until each AddFontResourceEx of it is undone with the same flags (Learn), found by its full path without regard to case. A font from memory is never enumerated (Learn; Wine enumerates it). A font that is still selected goes at once, and the DC draws in another from then on; Learn keeps it until no DC uses it, so the RemoveFont functions are `partial`.
- *AddFontMemResourceEx* that cannot write its count adds nothing.
- *GetFontData* fails with an offset at or past the table's end (Learn). With the table 0 it gives the selected face's own font in a collection, and with `ttcf` the whole file (Learn).
- *GetTextFaceA* counts without the NUL when it fills a buffer, and GetTextFaceW with it *(Wine)*.
- *ANSI text* is converted with the process's ANSI code page. Learn has some of these functions use the code page of the DC's font. That is not done: the conversion tables here are 1252, 437, ASCII and UTF-8, and others would be a new source of data.

**A recording DC.** Every line, curve and shape function asks `Gdi::to_path` before it draws. A metafile's DC (P11) has its place there, beside `Extra::path`.

**Not done, because they are undocumented or cannot be answered.** BeginGdiRendering, EndGdiRendering, DwmCreatedBitmapRemotingOutput, CreateScaledCompatibleBitmap, CreateDCExW and SetMagicColors have no page on Learn that says what they take and return. GetProcAddress answers NULL for them.

**Inferred, for a native run to settle.**

- `ERROR_INVALID_HANDLE` for a handle that is none or of another type, `ERROR_NOACCESS` for a bad pointer, and `ERROR_INVALID_PARAMETER` for ExtCreateRegion's sizes and CreatePolygonRgn's mode.
- An elliptic region has CreateRoundRectRgn's rounding. An empty rectangle is in no region (Wine: TRUE). OffsetClipRgn without a clip region is SIMPLEREGION (Wine: NULLREGION).
- The order of the points a shape puts in a path *(Wine)*, FlattenPath's tolerance, WidenPath's outlines, and what drawing adds to GetBoundsRect.
- GetColorAdjustment works on a memory DC (Wine: fails). UpdateColors is TRUE. GetAspectRatioFilterEx is 0, 0 and TRUE. EnumObjects answers 0 without a call, Learn's answer for too many objects. CreateIC's DC can be drawn on.
- An empty path makes no region: known only from how Wine behaves.
- PolyDraw's current position after PT_CLOSEFIGURE is Learn's text, not observed.
- Arcs are cut into equal sweeps of at most a quarter, not at the ellipse's quadrants. GetPath shows it.
- WidenPath with a pen one pixel wide fails (Learn) with `ERROR_CAN_NOT_COMPLETE`; the code is inferred, as is that code from every path function without a path *(Wine)*.
- GetRandomRgn is -1 with `ERROR_INVALID_PARAMETER` for an unknown index, and 0 for a DC without a clip region: Learn has 0 for a NULL region and -1 for a failure, and describes only SYSRGN.
- With GM_ADVANCED, MM_TEXT's axes count as the unmirrored ones, so an arc in MM_LOMETRIC goes clockwise on the screen.
- The error of a region past the limit. The size of the limit, for regions a program makes and for combined ones, is minwine's own number, not one observed on Windows. Where a repeated PlgBlt mask starts: at `xMask`, `yMask`, wrapping in both directions.
- GetFontData gives the bytes there are when the request passes a table's end.
- GetCharWidthFloat: whether Windows gives the width or, as Wine, a sixteenth of it.
- Text in a path: that a cell comes before its glyph, the order of its corners, and that an underline and a strikeout are rectangles at the end. That ETO_OPAQUE's rectangle is not in the path and ETO_CLIPPED does not clip it (restriction `gdi-text-path-rect`).
- That lpDx's advances leave SetTextCharacterExtra's space out (Wine adds it). Learn calls lpDx the distance between the origins of neighbouring cells.
- That the pixels left over by SetTextJustification go one each to the first breaks, and that for GetTextExtentPointI the break character's glyph is a break. A glyph past the face's last is 0 wide.
- A range that ends before it starts, or past 0xFFFF (255 for the A functions), is `ERROR_INVALID_PARAMETER`. So are a kerning buffer that is too small and an unknown mode of ModifyWorldTransform.
- Characters that share a glyph have a kerning pair each (Wine: only one of them). GetKerningPairsA leaves out pairs with a character that is not one byte in the ANSI code page.
- GetCharABCWidthsFloatI is in no header: it takes GetCharABCWidthsI's arguments.

**What it costs to draw.** Every draw copies its DC, which now holds more. The open path is shared, not copied, and the accumulated bounds are looked at only when DCB_ENABLE is set. Regions of one rectangle each are intersected directly, and a polygon's equal rows are made once. On a window DC the look at the frame cost a LineTo some 10 ns, until it was left to large shapes: LineTo of six pixels 468 ns (474 without any look, 484 with it always), an ellipse of 100 by 80 filled 39 µs (41, 39), one of 1280 by 800 1.07 ms (1.22, 1.07). A MaskBlt of 64 by 64 through a disc takes 29 µs (51 by regions). In the `gdi` crate alone (release build, best of 15 rounds, three interleaved runs) a LineTo of a few pixels takes 186 ns (222 before P10), a 2 by 2 PatBlt 98 (109), a filled triangle 81 µs (169) and an ellipse 27 µs (32).

**Earlier decisions.** D438 left paths out. Its text functions, and D1200's, now measure as they draw. D439 left RemoveFontResourceEx out and kept every added font for the process; D1139 left RemoveFontResource out. An `fl` without FR_PRIVATE still adds a font to this process only (D439).
