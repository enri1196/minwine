# D438. M9 Task 46: gdi32's DC state, mapping, clipping, pens, shapes, palettes and the display DC (amends D335, D376, D437)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D439, D1200, D1310, D1312, D1404
- **Superseded by:** —

gdi32 now exports the 49 functions of DC state, coordinate mapping,
regions and clipping, pens and shapes, hatch and pattern brushes, single
pixels and DIB colour tables, alpha blending, palettes and the display DC
that D335 left out and the selected targets import statically (each ended
the process through its logging thunk), plus SetPolyFillMode. Every
drawing operation, the existing ones included (PatBlt, user32's FillRect,
BitBlt, StretchBlt, SetDIBitsToDevice, StretchDIBits and D385's
ExtTextOut), now maps logical coordinates to the DC's device coordinates
and draws within the DC's clip region as well as the window's visible and
paint regions. uxtheme's DrawThemeParentBackground and buffered animation,
which D437 left partial for want of DC origins, use them.

**Context.** The user's rule for this work (2026-11-25): functions that
earlier tasks left out are implemented now; functions that a pending task
or a later milestone owns stay with it. D335 (Task 24) declared pens,
paths, palettes, clipping and most DC state outside its subset; no
pending task owns them, so their rows go under Task 46 as D435's and
D437's did. The imports, from `target/m9/left-behind/targets-missing.tsv`
(npp Notepad++ 8.9.9, sumatra SumatraPDF 3.6.1, doom Chocolate Doom's
SDL2, openttd OpenTTD):

| Functions | Imported by |
|---|---|
| SaveDC, RestoreDC, SetROP2, SetStretchBltMode, SetBrushOrgEx, CreatePatternBrush, Polygon, Polyline, MoveToEx, LineTo, RoundRect, Ellipse, ExcludeClipRect, IntersectClipRect, SelectClipRgn, GetClipRgn, CreateRectRgnIndirect, SetDIBits | npp, sumatra |
| GetROP2, SetDCBrushColor, OffsetWindowOrgEx, SetWindowOrgEx, DPtoLP, ExtCreatePen, CreateHatchBrush, RectVisible, GetPixel, GdiAlphaBlend | npp |
| SetGraphicsMode, SetLayout, SetViewportOrgEx, SetWorldTransform, ExtSelectClipRgn, GetClipBox, CreateRoundRectRgn, GetDIBColorTable | sumatra |
| CombineRgn | doom, npp |
| CreatePen, Rectangle | doom, npp, sumatra |
| CreateDCW | doom, sumatra |
| SetPixel, GetDeviceGammaRamp, SetDeviceGammaRamp, GetICMProfileW | doom |
| CreatePalette, SelectPalette, RealizePalette | openttd |
| SetMapMode, SetDIBColorTable | openttd, sumatra |

**Scope.** `api/scope.txt` plans the 50 functions M9 (`plan gdi32.dll
... M9`, after Task 24's line); `docs/m9-scope-rules.tsv` gains
`t46-gdi` (owner T46, family `target-blockers`), and
`docs/m9-api-scope.tsv` is regenerated with `docs/m9-ledger.awk`.
SetPolyFillMode is not imported by any target; it is added because
Polygon's two fill modes cannot be asked for without it. Left missing,
with their owners: WGL (ChoosePixelFormat, DescribePixelFormat,
GetPixelFormat, SetPixelFormat, SwapBuffers; OpenGL is M10,
`docs/plan.md`); printing (StartDocW, EndDoc, StartPage, EndPage,
AbortDoc; "Later (not scheduled)"); AddFontResourceExW,
GetGlyphIndicesW, GetGlyphOutlineW and GetOutlineTextMetricsW (a later
text batch); paths, metafiles and every other gdi32 export.

**DC state** (`gdi::objects::dc`). SaveDC copies the whole state (selected
objects, colours, modes, mapping, clip region, current position, brush
origin) and answers the new count; RestoreDC takes a level counted from 1
or back from the last, drops it and the later ones, keeps the DC's kind
(a window DC's place and paint region), and selects a memory DC's saved
bitmap back when it can. SetROP2, SetStretchBltMode and SetPolyFillMode
refuse an unknown mode with ERROR_INVALID_PARAMETER; SetGraphicsMode an
unknown mode with no error code, and GM_COMPATIBLE while the world
transform is not the identity (Learn, SetGraphicsMode). SetLayout keeps
and answers the layout; SetDCBrushColor sets what the stock DC_BRUSH
draws with (DC_PEN draws black). A bad DC is ERROR_INVALID_HANDLE where
Wine 11.22 and the documented returns agree (SetROP2, SaveDC, RestoreDC,
SetDCBrushColor's CLR_INVALID, SetLayout's GDI_ERROR, LineTo, the
shapes, IntersectClipRect and ExcludeClipRect) and no error code for
GetPixel, GetClipBox, GetClipRgn and RectVisible.

**Coordinates** (`gdi::xform`). Learn's spaces: the world transform
(GM_ADVANCED only; a transform without an inverse is refused, no error
code), then `device = (page - window origin) * viewport extent / window
extent + viewport origin`. SetMapMode sets the extents: one to one for
MM_TEXT; from the display's HORZSIZE/VERTSIZE millimetres and pixels, y
up, for the metric, English and twips modes; MM_ISOTROPIC and
MM_ANISOTROPIC keep the extents (MM_ISOTROPIC from MM_TEXT starts at
MM_LOMETRIC's). A whole-unit translation (MM_TEXT with origins, the usual
case) maps exactly; anything else is rounded to nearest, halves away from
zero. A drawing call maps its rectangle's corners: PatBlt and FillRect a
rectangle (a parallelogram under rotation or shear); BitBlt both DCs'
rectangles, stretching when the device extents then differ;
SetDIBitsToDevice its origin only (its extents are the DIB's pixels);
StretchDIBits and StretchBlt their destination corners; ExtTextOut its
point and rectangle.

**Regions and clipping.** The clip region is in device units (Learn,
SelectClipRgn) and is met with the window's visible region and BeginPaint's
update region when drawing. SelectClipRgn and ExtSelectClipRgn copy the
region; ExtSelectClipRgn with no clip region combines with the whole
surface; NULL with RGN_COPY removes the clip and answers SIMPLEREGION,
with another mode ERROR. IntersectClipRect and ExcludeClipRect take a
logical rectangle. GetClipBox answers the type and bounds of what can be
drawn, in logical units; GetClipRgn 1 with the region copied, 0 without a
clip, -1 for a bad DC or region; RectVisible TRUE or FALSE. CombineRgn's
five modes; an unknown mode or a handle that is not a region is ERROR
with no error code (Wine 11.22's answers; Learn names only the value).
CreateRoundRectRgn's region is RoundRect's shape one pixel short on the
right and bottom, which is what Wine 11.22 makes (its box for
`1,1,14,10` is `1,1,13,9`); Windows' exact corner pixels were not
observed.

**Pens and shapes** (`gdi::raster`, `gdi::objects::shapes`). Shapes are
rasterized in device coordinates into a region and painted through the
clip with the ROP2 as a ROP3 whose pattern is the pen or brush colour, so
every ROP2 applies, to brushes too (Learn, SetROP2); an outline's pixels
are left out of the fill so each pixel meets the ROP once.
- *Cosmetic lines* step along the major axis and leave out the last point
  (Learn, LineTo); on the minor axis the nearest pixel, a tie going to the
  smaller coordinate, which is what Wine 11.22's DIB engine draws for
  every direction tested (`gdi_draw`'s 15 lines). Polyline's segments
  each leave out their end, so only its last point is missing; Polygon
  closes. The dash styles are 18/6 (PS_DASH), 3/3 (PS_DOT), 9/6/3/6 and
  9/3/3/3/3/3 pixels, restarting with each call, gaps in the background
  colour when OPAQUE (Learn, SetBkMode); PS_ALTERNATE is 1/1 and
  PS_USERSTYLE its entries in pixels.
- *Filled areas* take the pixels inside, a left or top edge in and a
  right or bottom edge out: Polygon by ALTERNATE (even-odd) or WINDING.
  Rectangle is the polygon through its corners with the right and bottom
  pulled in by one in GM_COMPATIBLE, so a one-pixel pen leaves out the
  right and bottom edges and a NULL pen fills one pixel less each way
  (Learn, Rectangle); GM_ADVANCED keeps them (Learn, SetGraphicsMode).
  Ellipse and RoundRect are the pixels within the shape through the
  outermost pixels, half a pixel beyond; a one-pixel outline is the
  shape's 4-connected boundary. RoundRect's corners match Wine 11.22's;
  its ellipses are a little fuller at the poles. Under a rotation or
  shear a rectangle becomes its parallelogram.
- *Wide pens*: CreatePen wider than one device pixel is geometric with
  round ends and joins; ExtCreatePen's PS_GEOMETRIC pens take flat,
  square or round ends and bevel, miter (limit 10) or round joins. The
  outline is the union of the segments' rectangles, ends and joins,
  centred on the path; PS_INSIDEFRAME pulls it inside a shape's bounds. A
  geometric width is scaled by the mapping's mean axis scale.
- *CreatePen* stores a style past PS_INSIDEFRAME as PS_SOLID and a
  negative width as its size (Wine 11.22's answers); GetObject answers
  LOGPEN. *ExtCreatePen* follows Learn's rules (a cosmetic pen is one
  unit wide with a solid brush, PS_ALTERNATE is cosmetic only, style
  entries come with PS_USERSTYLE only), each refusal
  ERROR_INVALID_PARAMETER; its handle has Windows' extended-pen type
  (0x50) and GetObject answers EXTLOGPEN up to its entries (28 bytes plus
  4 per entry; a smaller buffer gets 0). NULL_PEN draws nothing; stock
  pens draw.

**Brushes.** CreateHatchBrush takes HS_HORIZONTAL to HS_DIAGCROSS (another
style is NULL, no error code); the 8x8 hatches are in Wine 11.22's phase
(the horizontal line on row 3, the vertical on column 4), the background
the background colour in OPAQUE mode and untouched in TRANSPARENT.
CreatePatternBrush copies the bitmap (so it may then go, Wine 11.22 the
same); a monochrome bitmap's 0 bits draw in the text colour and 1 bits in
the background colour (Learn, CreatePatternBrush); GetObject answers
BS_PATTERN, colour 0 and the bitmap's handle. Hatches and patterns repeat
from the brush origin in device units (Learn, SetBrushOrgEx).

**Pixels and DIBs.** GetPixel answers the COLORREF, CLR_INVALID outside the
clip or the surface (Learn; Wine 11.22 ignores the clip); SetPixel the
colour stored (a 5-5-5 pixel's expanded value) or -1 (Learn; Wine answers
0). SetDIBits draws the scans into the bitmap as SetDIBitsToDevice at its
origin would, rows from the top as GetDIBits reads them, and answers the
scans. Get/SetDIBColorTable work on the 1, 4 or 8 bpp DIB section
selected in a memory DC (all 2^n entries; 0 for anything else); the new
table is what later blits read. SetStretchBltMode's modes shrink by AND,
OR, one pixel of the group, or (HALFTONE) the group's average.

**Blending.** GdiAlphaBlend applies Learn's BLENDFUNCTION formulas to 8-bit
channels, alpha included: constant alpha mixes source and destination;
AC_SRC_ALPHA (a premultiplied 32 bpp source) adds the source scaled by
SourceConstantAlpha/255 to the destination scaled by one less the scaled
source alpha; quotients are rounded to nearest. A stretch maps as
COLORONCOLOR (Learn). A blend operation other than AC_SRC_OVER, flags,
an AlphaFormat other than 0 or AC_SRC_ALPHA, a negative extent, a source
rectangle outside the source surface, a per-pixel blend from a source
that is not 32 bpp, or overlapping rectangles in one bitmap are
ERROR_INVALID_PARAMETER (Learn names the conditions; Wine 11.22 accepts an
unknown blend operation).

**Palettes.** On a device without a system palette (RASTERCAPS lacks
RC_PALETTE) a logical palette describes colours only. CreatePalette keeps
the entries (palVersion is not checked, zero entries allowed, as Wine
11.22); SelectPalette answers the previous palette (NULL, no error code,
for one that is not a palette), and the selected palette resolves the
DC's PALETTEINDEX colours and DIB_PAL_COLORS tables (Learn, BITMAPINFO;
Wine 11.22 reads another entry); RealizePalette answers 0, no system
palette entry having changed.

**The display DC.** CreateDCW makes a DC of the display for the driver
"DISPLAY" (any case) or a monitor's device name `\\.\DISPLAYn` (driver
NULL); deleted with DeleteDC, it answers device caps and cannot be drawn
on, as GetDC(NULL)'s (D335). Any other driver or device names a printer
that does not exist: NULL with ERROR_INVALID_PRINTER_NAME, D438's choice
(Windows' code for a missing printer was not observed; Wine answers
ERROR_MOD_NOT_FOUND and accepts any `\\.\DISPLAYn`). GetDeviceGammaRamp
answers the identity ramp, `i * 257` per channel (what Wine 11.22 answers;
SDL treats it as no correction), and ERROR_INVALID_PARAMETER for a memory
DC. SetDeviceGammaRamp is FALSE, as when Windows' driver refuses a ramp:
core Wayland has no protocol to set an output's gamma (wlroots'
privileged gamma-control is neither standard nor in SDL), logged once as
the restriction `display-gamma`. GetICMProfileW answers the profile
Windows 10 associates with a display that has none of its own,
`C:\Windows\system32\spool\drivers\color\sRGB Color Space Profile.icm`
(68 characters and the NUL), chosen over FALSE because Learn documents no
"no profile" answer and programs open the path or ignore it; Learn's
sizing holds: a NULL name is TRUE with the size, a short buffer FALSE with
ERROR_INSUFFICIENT_BUFFER and the size (Wine fails the NULL name). The
file itself is not in the prefix.

**Restriction rows (amends D376).** Logged as `restriction <row-id>
<category>: <detail>`:

| Windows behaviour | Category | What minwine does | Row |
|---|---|---|---|
| Display gamma ramps | Absent (protocol) | SetDeviceGammaRamp is FALSE; GetDeviceGammaRamp the identity | `display-gamma` |

SetLayout(LAYOUT_RTL) logs `gdi-rtl-layout` (absent, as D385's
`text-updatecp`): a limit of this implementation, not of Wayland.

**The uxtheme fix (amends D437).** DrawThemeParentBackground now hands the
parent the child's own DC, as Windows does: SaveDC, IntersectClipRect to
the rectangle when one is given, OffsetWindowOrgEx by the child's place in
the parent, WM_ERASEBKGND and WM_PRINTCLIENT(PRF_CLIENT), RestoreDC. The
parent sees the child's DC and state, and a child partly left of or above
its parent's client area is drawn whole. BeginBufferedAnimation's buffer
is the target rectangle's size, its DC's viewport origin putting the
rectangle's top-left at the buffer's, so a rectangle left of or above the
DC's origin is buffered; BP_PAINTPARAMS' excluded rectangle (through
ExcludeClipRect) and blend function (through GdiAlphaBlend) are applied
by EndBufferedAnimation's copy instead of refusing the buffer.
`controls::theme` loses `parent_area` and the BeforeOrigin and Unsupported
refusals.

**The bridge.** Operation 109 (`GDI_DC`, selectors in
`nt_types::window::gdi_dc`, `docs/abi.md`) carries every new function;
STATE, GET_CLIP, PIXEL and REALIZE set bit 32 in a successful value so
that 0 is a failure. gdi32 reads the structures a function only reads
(RECT, LOGBRUSH), so a bad pointer faults in the caller as on Windows.

**Tests.** Goldens from Wine 11.22: `gdi_draw` (state values and errors,
origins and the world transform, regions and clipping, cosmetic lines and
styles, Rectangle and Polygon with one-pixel, NULL and DC pens and
brushes, ROP2, pattern brushes and their origin, pixels, SetDIBits, colour
tables, GdiAlphaBlend's exact cases, palettes, pens' validation): lines
where Wine agrees with Learn's rules, and the line tie rule and dash
lengths, which Learn does not give. Self-checking: `gdi_draw_selfcheck`
(ellipses, rounded rectangles, wide pens, hatches' structure,
CreateRoundRectRgn, rotation, GM_ADVANCED, MM_LOMETRIC, stretch modes,
blending within one unit, and the Learn rules Wine breaks: GM_COMPATIBLE
under a transform, GetPixel's clip, SetPixel's -1, DIB_PAL_COLORS),
`gdi_display` (the display DC, gamma, GetICMProfileW, a window DC's clip
meeting BeginPaint's region; needs a display), and `ux_selfcheck`'s new
checks for the uxtheme fix. Host: `gdi::objects`, `gdi::raster`,
`gdi::xform`, `controls::tests::themes`. No native run backs these cases.

**Declared limits.**
- LAYOUT_RTL is kept and reported but nothing is mirrored.
- Under a rotation or shear, blits, text, Ellipse and RoundRect use the
  transformed rectangle's bounds; fonts are not scaled by any mapping.
- Wide (geometric) dashed pens draw solid; a geometric pen with a hatched
  or pattern brush draws solid in lbColor (black for BS_PATTERN); Ellipse
  and RoundRect outlines are solid whatever the style.
- HALFTONE averages the shrunk pixels; Windows' halftone palette and
  pattern are not reproduced.
- No SetWindowExtEx, SetViewportExtEx, OffsetViewportOrgEx or the Get*
  forms (not imported by the targets).
- Solid brushes on monochrome bitmaps keep dithering from the surface's
  origin, not the brush origin.

**Amends.** D335: pens, palettes, clipping, the DC state and mapping it left
out are implemented, and its declared limits on SetStretchBltMode,
SetBrushOrgEx, mapping modes, viewport origins and PALETTEINDEX are lifted.
D376: the `display-gamma` row. D437: DrawThemeParentBackground and the
buffered animation, above.

**Left, not observed.** A native run of `gdi_draw_selfcheck` and
`gdi_display` would settle the ellipse and corner pixels, blending's
rounding, CreateRoundRectRgn's box, the missing printer's error code and
GetDeviceGammaRamp's default ramp.

**Rules out.** Success stubs for WGL, printing or the left-out text
functions; mirroring through anything but a real LAYOUT_RTL
implementation; a gamma ramp that pretends to apply; Wine's or ReactOS'
gdi32 code (D1).
