# D744. M9 Task 46: gdiplus.dll, the 35 functions SumatraPDF 3.6.1 reaches (amends D335, D735, D743)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D746, D1623
- **Superseded by:** —

**Decision.** `gdiplus.dll` becomes a guest DLL and leaves D735's absent
list (amending D735 and D743, which listed it). It exports exactly the 35
flat-API functions of tiers A, B and C of the Task 46 step 4 scoping
analysis (`docs/m9-evidence/task46-step4/README.md`): what SumatraPDF
3.6.1's scripted runs reach at start-up, in each paint of its tab bar and
when it saves a start-page thumbnail. Every other gdiplus export stays
absent (D54, D735): a fail-closed thunk for a static import, NULL from
`GetProcAddress`; none is stubbed. The drawing is done on the host, in a
new host crate `crates/gdiplus` over `crates/gdi`'s surfaces, zeno
(anti-aliasing, D439), `crates/text` (D385, D439) and zune-png's encoder
(D441's pinned crate), reached through new selectors of the GDI bridge
operation `GDI_DC` (109), as gdi32's own drawing is (D438, D737). The
object bookkeeping (graphics, images, brushes, pens, fonts, string
formats) is the guest DLL's. Decided by the user on 2026-12-07: all 35
functions, tiers A, B and C.

Sources. "doc" means a Microsoft Learn page (retrieved 2026-12-07: the
GDI+ flat API pages and the C++ class pages they correspond to,
`GdiplusStartup`, `GdiplusStartupInput`, `GdiplusStartupOutput`,
`Status`, `PixelFormat`, `SmoothingMode`, `CompositingMode`,
`CompositingQuality`, `TextRenderingHint`, `Unit`, `PixelOffsetMode`,
`StringFormat::GenericDefault`, `StringFormatFlags`, `StringAlignment`,
`StringTrimming`, `ImageCodecInfo`, "Image File Format Constants",
`Bitmap::Bitmap(INT, INT, INT, PixelFormat, BYTE*)`,
`Bitmap::FromHBITMAP`, `Image::Save`). "inferred" means minwine's reading
where Learn is silent and no native run has shown Windows' answer; each is
listed so that a run can check it. No Wine or ReactOS code was read. No
native run was made (none is authorised for this follow-up).

## 1. The 35 functions

Read from SumatraPDF's source at tag `3.6.1rel` (`src/utils/ScopedWin.h`
`ScopedGdiPlus`, `src/mui/Mui.cpp` `GraphicsCacheEntry::Create` and
`InitGraphicsMode`, `src/wingui/TabsCtrl.cpp` `TabsCtrl::Paint`,
`src/FileThumbnails.cpp` `SaveThumbnail`, `src/utils/GdiPlusUtil.cpp`
`GetEncoderClsid`), through `gdiplus.h`'s C++ wrappers:

| Tier | Functions |
|---|---|
| A, every start (12) | `GdiplusStartup`, `GdiplusShutdown`, `GdipAlloc`, `GdipFree`, `GdipCreateBitmapFromScan0`, `GdipGetImageGraphicsContext`, `GdipSetCompositingQuality`, `GdipSetSmoothingMode`, `GdipSetTextRenderingHint`, `GdipSetPageUnit`, `GdipDeleteGraphics`, `GdipDisposeImage` |
| B, each tab-bar paint (19) | `GdipCreateFromHDC`, `GdipSetCompositingMode`, `GdipCreateSolidFill`, `GdipSetSolidFillColor`, `GdipFillRectangleI`, `GdipCreateFontFromLogfontA`, `GdipDeleteFont`, `GdipStringFormatGetGenericDefault`, `GdipCloneStringFormat`, `GdipSetStringFormatFlags`, `GdipSetStringFormatLineAlign`, `GdipSetStringFormatTrimming`, `GdipSetStringFormatAlign`, `GdipDrawString`, `GdipDeleteStringFormat`, `GdipDeleteBrush`, `GdipCreatePen2`, `GdipDrawLineI`, `GdipDeletePen` |
| C, thumbnail saving (4) | `GdipCreateBitmapFromHBITMAP`, `GdipGetImageEncodersSize`, `GdipGetImageEncoders`, `GdipSaveImageToFile` |

`GdipCreateFontFromDC` (the `Font(HDC, HFONT)` wrapper's fallback when
`GetObjectA` fails) is not among them and stays absent.

## 2. Objects and statuses

- Every function returns GDI+'s `Status` (doc): `Ok` 0, `GenericError`
  1, `InvalidParameter` 2, `OutOfMemory` 3, `NotImplemented` 6,
  `Win32Error` 7, `UnknownImageFormat` 13, `UnsupportedGdiplusVersion`
  17, `GdiplusNotInitialized` 18 are the ones used.
- A GDI+ object is a pointer to a block of the process heap that the DLL
  allocates; its first word is a tag naming its kind (graphics, image,
  solid brush, pen, font, string format). A NULL object or output
  pointer is `InvalidParameter` (doc for most functions' "must not be
  NULL"; the status inferred). A pointer to an object of another kind
  (the tag differs) is `InvalidParameter` (inferred); a pointer that is
  not readable faults in the caller, as any bad pointer does on Windows.
  Objects are not locked: GDI+'s `ObjectBusy` for concurrent use is not
  reported (inferred: not needed by any reached path).
- Creating an object while GDI+ is not started (no `GdiplusStartup`
  without its `GdiplusShutdown`) is `GdiplusNotInitialized` (doc: "the
  GDI+ API is not in an initialized state").
- `GdipAlloc(size)` is the process heap's block (NULL without memory, or
  when GDI+ is not started: inferred); `GdipFree(ptr)` frees it, NULL
  ignored. The C++ wrappers' `operator new`/`delete` use them.

## 3. Tier A: start-up and the bitmap graphics

- `GdiplusStartup(token, input, output)`: NULL `token` or `input`
  `InvalidParameter` (inferred). `input->GdiplusVersion` must be 1 (doc;
  `GdiplusStartupInput`); 2 (the `GdiplusStartupInputEx` of GDI+ 1.1)
  is accepted too, its extra `StartupParameters` ignored (inferred), any
  other `UnsupportedGdiplusVersion`. `SuppressBackgroundThread` TRUE
  with a NULL `output` is `InvalidParameter` (doc: "if ... FALSE, then
  this parameter can be NULL"). A non-NULL `output` receives the two
  hook functions whatever the flag says (inferred). The token is a
  nonzero value; each start counts once and `GdiplusShutdown(token)`
  takes one count back (inferred: Learn allows several start-ups but does
  not say they nest). The debug callback is never called (minwine has no
  GDI+ debug events). minwine runs no GDI+ background thread either way:
  its work (Windows' image decoding notifications and its
  `WM_SETTINGCHANGE` handling, inferred) has nothing to do here.
- `NotificationHook(ULONG_PTR *token)` stores a nonzero token and returns
  `Ok` (NULL token: `InvalidParameter`, inferred);
  `NotificationUnhook(token)` returns nothing. They are the DLL's own
  functions, not exports (doc: `GdiplusStartupOutput`).
- `GdipCreateBitmapFromScan0(width, height, stride, format, scan0,
  bitmap)`: width and height above 0 (else `InvalidParameter`). With a
  `scan0`, the bitmap is the caller's buffer, used in place and never
  freed by GDI+ (doc); `stride` must then be a nonzero multiple of 4
  (doc: "must be a multiple of four"; a negative stride is a bottom-up
  buffer, doc, accepted). With a NULL `scan0` GDI+ allocates zeroed
  memory with rows of the format's bytes rounded up to 4 and the stride
  argument is ignored (inferred). Formats: `PixelFormat32bppRGB`,
  `PixelFormat32bppARGB`, `PixelFormat32bppPARGB` and
  `PixelFormat24bppRGB`; any other is `NotImplemented` with the
  diagnostic `limit gdiplus-pixel-formats` (Windows supports more).
- `GdipGetImageGraphicsContext(image, graphics)`: a graphics drawing into
  the bitmap's memory, at 96 dpi (inferred: GDI+ gives a new bitmap the
  display's resolution, minwine's display is 96 dpi).
- `GdipCreateFromHDC(hdc, graphics)`: a graphics drawing into the DC's
  own surface (a window's client or a memory DC's bitmap) through its
  clip region, visible region and mapping at the time of each drawing
  call (inferred: Learn says only that the graphics is associated with
  the DC). NULL `hdc` is `OutOfMemory` (inferred, GDI+'s usual answer for
  a constructor's failure). Its resolution is the DC's `LOGPIXELSX`.
- The state setters keep the value and validate its range
  (`InvalidParameter` outside it): `GdipSetSmoothingMode` −1 refused,
  0 to 5 (Default, HighSpeed, HighQuality, None, AntiAlias,
  AntiAlias8x8; doc) of which HighQuality, AntiAlias and AntiAlias8x8
  anti-alias (doc); `GdipSetCompositingMode` 0 (SourceOver) and 1
  (SourceCopy); `GdipSetCompositingQuality` 0 to 4 (GammaCorrected is
  kept but minwine blends without gamma: `limit gdiplus-gamma`);
  `GdipSetTextRenderingHint` 0 to 5; `GdipSetPageUnit` 1 to 6 (UnitWorld
  0 refused: doc, "UnitWorld ... cannot be used as the page unit"
  inferred from the enumeration's remark). The defaults are SourceOver,
  Default, Default, SystemDefault and UnitDisplay (doc for each Get
  method's remarks or inferred).
- The page unit scales world coordinates to device pixels (doc: `Unit`):
  Display and Pixel 1, Point dpi/72, Inch dpi, Document dpi/300,
  Millimeter dpi/25.4 (UnitDisplay is a pixel on a display, doc). The
  world transform is the identity: no function setting it is exported.
- `GdipDeleteGraphics` frees the graphics; `GdipDisposeImage` frees the
  bitmap and, when GDI+ allocated it, its memory. A graphics outliving
  its bitmap is the caller's error, as on Windows.

## 4. Tier B: drawing

All three drawing functions go to the host with the graphics' target (a
DC, or a bitmap's address, stride, size and format) and state.

- **Pixel grid.** PixelOffsetMode is GDI+'s default, None: pixel centres
  have integer coordinates (doc, `PixelOffsetMode`), so the pixel (i, j)
  is the square from i − 0.5 to i + 0.5. Coverage is computed exactly for
  a rectangle (the product of its overlaps) and by zeno for any other
  polygon.
- **Anti-aliasing.** With an anti-aliasing smoothing mode a pixel's
  coverage (0 to 255) scales the colour's alpha; otherwise a pixel is
  drawn when at least half of it is covered (inferred: GDI+'s aliased
  sampling is not documented), at full alpha.
- **Compositing** (doc: `CompositingMode`). SourceOver blends the colour
  over the destination by alpha times coverage. SourceCopy replaces the
  destination with the colour, alpha included, where the coverage is
  full, and blends edge pixels toward it by their coverage (inferred). On
  a 32bppARGB bitmap the blend follows straight alpha
  (out_a = a + d_a(1 − a), out_c = (c a + d_c d_a (1 − a)) / out_a), on
  32bppPARGB premultiplied, on 32bppRGB, 24bppRGB and every DC surface
  the colour only, the alpha byte of a 32-bpp DC surface untouched (the
  last inferred). A DC surface of 16 bpp or less gets the colour encoded
  in its format (no dithering) and, for a palette or monochrome surface,
  the colour where the coverage is at least half (as D439's text).
- `GdipCreateSolidFill(argb, brush)`, `GdipSetSolidFillColor`,
  `GdipDeleteBrush` (doc).
- `GdipFillRectangleI(graphics, brush, x, y, w, h)`: the rectangle from
  (x, y) to (x + w, y + h); a width or height of 0 or less draws nothing
  and returns `Ok` (inferred). The brush must be a solid fill (the only
  kind that can be made).
- `GdipCreatePen2(brush, width, unit, pen)`: the brush's colour at the
  time (inferred: GDI+ copies the brush); unit World, Pixel, Point, Inch,
  Document or Millimeter (UnitDisplay refused, doc: "UnitDisplay ... is
  not valid for pens" inferred from `Pen::Pen`'s remarks), a negative
  width `InvalidParameter` (inferred). `GdipDeletePen`.
- `GdipDrawLineI(graphics, pen, x1, y1, x2, y2)`: the segment stroked
  with the pen's width in device pixels (World and the page unit scaled
  by the graphics, the others by the graphics' resolution), flat caps
  (doc: the default `LineCapFlat`), at least one device pixel wide
  (inferred: a thinner pen draws as one pixel). A zero-length line draws
  nothing (inferred).
- `GdipCreateFontFromLogfontA(hdc, logfont, font)`: the LOGFONTA kept as
  its LOGFONTW (the face name through the ANSI code page). Drawing
  realizes it as GDI realizes the same LOGFONT on the DC (D385), so a
  font made from an `HFONT` has GDI's pixel size (inferred: GDI+ maps the
  LOGFONT's height the GDI way on that DC); the page unit scales it.
  `GdipDeleteFont`.
- String formats (doc): `GdipStringFormatGetGenericDefault` answers
  GDI+'s one generic default format (no flags, Near and Near, trimming
  Character); `GdipDeleteStringFormat` on it returns `Ok` and keeps it
  (inferred). `GdipCloneStringFormat` copies a format.
  `GdipSetStringFormatFlags` keeps any flags; `GdipSetStringFormatAlign`
  and `GdipSetStringFormatLineAlign` take 0 to 2 (Near, Center, Far),
  `GdipSetStringFormatTrimming` 0 to 5; others `InvalidParameter`.
- `GdipDrawString(graphics, string, length, font, layoutRect, format,
  brush)`: `length` −1 means up to the NUL (doc). A NULL format is the
  generic default's settings (inferred). The text is laid out on one line
  by `crates/text` (shaping, advances), then:
  - its line is the font's height plus external leading (inferred);
  - the generic default format pads each line by one sixth of the em on
    each side (inferred: Learn does not state GDI+'s default padding);
  - with a layout rectangle of nonzero width, Alignment places the line
    at the rectangle's left plus the padding (Near), centred (Center) or
    at its right less the padding (Far), and the trimming fits it: with
    EllipsisCharacter (3) or EllipsisWord (4) or EllipsisPath (5) the
    longest prefix that fits with "…" (U+2026) after it is drawn, cut at a
    character for 3 and 5 and at a word for 4 (inferred: path trimming
    is not modelled, `limit gdiplus-ellipsis-path`); Character (1) and
    Word (2) drop what does not fit; None (0) draws it all, clipped;
  - LineAlignment places the line at the rectangle's top, centre or
    bottom (doc), when it has a nonzero height;
  - the text is clipped to the layout rectangle unless
    `StringFormatFlagsNoClip` (0x4000) is set (doc);
  - a rectangle of zero width and height places the text at its corner
    (doc: the rectangle is then a point);
  - the text rendering hint SingleBitPerPixel and
    SingleBitPerPixelGridFit draw where the glyph coverage is at least
    half; the others draw the coverage anti-aliased in grey (ClearType's
    subpixel rendering is not done: `limit gdiplus-cleartype`);
  - text that needs more than one line (a line break in it, or wider
    than the rectangle without `StringFormatFlagsNoWrap` (0x1000)) is
    `NotImplemented` and draws nothing, with the diagnostic
    `limit gdiplus-multiline`; `StringFormatFlagsDirectionRightToLeft`
    and vertical text likewise (`limit gdiplus-text-direction`).
- No font installed is `GenericError` with D385's `no-fonts` restriction.
  A host failure on a bad target is `GenericError`, a bad guest buffer
  `InvalidParameter` (inferred).

## 5. Tier C: the PNG encoder and saving

- `GdipCreateBitmapFromHBITMAP(hbm, hpal, bitmap)` copies the bitmap's
  pixels into GDI+-owned memory at creation (doc: `Bitmap::FromHBITMAP`
  says not to pass a bitmap selected into a DC; the copy inferred),
  through gdi32's `GetObjectW` and `GetDIBits` as 32 bpp top-down rows.
  The result is `PixelFormat32bppRGB` for a source of 16 bpp or more and
  for a palette or monochrome source too (inferred: GDI+ keeps no alpha
  from an HBITMAP); `hpal` is not used (minwine has no palette device).
  An `hbm` that is not a bitmap is `InvalidParameter` (inferred).
- The encoder list (`GdipGetImageEncodersSize`, `GdipGetImageEncoders`)
  holds one entry, PNG, since that is the only encoder minwine has:
  `Clsid` {557CF406-1A04-11D3-9A73-0000F81EF32E} (inferred: Windows'
  built-in PNG encoder's identifier, not on Learn), `FormatID`
  `ImageFormatPNG` {B96B3CAF-0728-11D3-9D7B-0000F81EF32E} (doc), codec
  name "Built-in PNG Codec", no DLL name, format description "PNG",
  extensions "*.PNG", MIME type "image/png", flags Encoder, Decoder,
  SupportBitmap and Builtin (0x10007), version 1, one 8-byte signature
  with an all-ones mask (inferred for the strings, flags and signature;
  `ImageCodecInfo` is doc). The 104-byte `ImageCodecInfo`, then its
  strings and signature bytes, in one buffer; the size reported is that
  total. Windows also lists BMP, JPEG, GIF and TIFF (`limit
  gdiplus-encoders`). `GdipGetImageEncoders` with a count or size other
  than the ones `GdipGetImageEncodersSize` answers is `GenericError`
  (inferred).
- `GdipSaveImageToFile(image, filename, clsid, params)`: an encoder
  identifier other than the PNG encoder's is `UnknownImageFormat`
  (inferred: minwine knows no other); encoder parameters are ignored (the
  PNG encoder takes none, inferred). The host encodes the bitmap
  (zune-png's `PngEncoder`): 32bppARGB as 8-bit RGBA (straight alpha),
  32bppPARGB as RGBA un-premultiplied, 32bppRGB and 24bppRGB as 8-bit
  RGB (inferred for the colour types Windows writes); the guest writes the
  bytes to the file with `CreateFileW(CREATE_ALWAYS)` and `WriteFile`. A
  file that cannot be created or written is `Win32Error` with the last
  error kept (inferred). The PNG has IHDR, IDAT and IEND only (Windows
  adds sRGB/gAMA chunks, inferred and not reproduced).

## 6. The bridge (`docs/abi.md`)

New `GDI_DC` selectors: `GP_FILL` (32), `GP_LINE` (33), `GP_STRING` (34)
and `GP_PNG` (35). The first three take a `GpTarget` block (a new
private structure in `nt_types::window`: the DC or the bitmap's address,
stride, size and format, and the graphics' smoothing mode, compositing
mode, text rendering hint and scale) that the host reads once;
`GP_STRING` also a `GpString` block (the string, its length, the
LOGFONTW, the layout rectangle and the format). `GP_PNG` answers the
encoded size and writes the bytes when the caller's buffer holds them.
They give the thread a message queue as every `GDI_DC` call does
(inferred difference: GDI+ drawing on a bitmap does not make a Windows
thread a GUI thread). gdiplus.dll's base is `0x3FF8_2600_0000`; it
imports ntdll, kernelbase and gdi32.

## 7. Ledger

`docs/absent-dlls.txt` loses `gdiplus.dll`; `api/scope.txt` plans the 35
M9 and keeps `plan gdiplus.dll * later`; the `absent-gdiplus` rule of
`docs/m9-scope-rules.tsv` is replaced by `t46-gdiplus` (owner T46, family
`target-blockers`) for the 35, the other exports falling to the
catch-all post-M9 rule. `api/status.txt` rows are `partial`.

## 8. What this rules out

Success stubs for any gdiplus export, image decoding (image documents and
e-books: their `GdipCreateBitmapFromStream` stays absent), other
encoders, paths, regions, matrices and world transforms, `MeasureString`,
metafiles, and any code from Wine's or ReactOS's gdiplus.

## 9. CreateDIBSection over a file mapping (amends D335)

With GDI+ present SumatraPDF's runs reach page rendering, which makes its
page bitmaps with `CreateDIBSection` over a pagefile-backed file mapping
(`CreateFileMappingW(INVALID_HANDLE_VALUE, ..., PAGE_READWRITE, ...)`)
and writes the pixels through `*ppvBits` without checking the result.
D335 declared `hSection` outside gdi32's subset (ERROR_NOT_SUPPORTED);
that answer left the `-bench` run's pages unrendered ("failed to render
page") and made the GUI run fault writing through a NULL pointer. As the
fix-and-rerun loop of this follow-up's brief asks, the stop is
implemented now, by Learn's rules (`CreateDIBSection`):
- With `hSection`, gdi32 maps a read-write view of the mapping
  (`NtMapViewOfSection`, `PAGE_READWRITE`, from the 64 KiB granularity
  below `dwOffset`) and the bits are at `dwOffset` in it; the host
  checks the BITMAPINFO as for any section. A mapping that cannot be
  mapped read-write (Learn: "Read-only DIB sections are not supported";
  "handles created by other means will cause CreateDIBSection to fail")
  and an offset that is not a multiple of 4 (Learn: "must be a multiple
  of the size of a DWORD") fail with NULL, `*ppvBits` NULL and
  ERROR_INVALID_PARAMETER (the code inferred).
- GetObject's DIBSECTION reports `dshSection` and `dsOffset` (Learn).
- DeleteObject unmaps the view when the bitmap goes; the mapping itself
  is the caller's to close (Learn's remarks). gdi32 keeps the views in a
  fixed table of 1,024; more at once fail with ERROR_NOT_ENOUGH_MEMORY
  (`limit gdi-section-views`).
