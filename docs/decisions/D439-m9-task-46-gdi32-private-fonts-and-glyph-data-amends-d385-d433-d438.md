# D439. M9 Task 46: gdi32's private fonts and glyph data (amends D385, D433, D438)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D1310, D1404
- **Superseded by:** —

gdi32 now exports AddFontResourceExW, GetGlyphIndicesW, GetGlyphOutlineW
and GetOutlineTextMetricsW. OpenTTD imports all four statically
(`target/m9/left-behind/targets-missing.tsv`), so each ended the process
through its logging thunk; D438 left them for "a later text batch".

**Context.** The user's rule for this work (2026-11-25): functions that
earlier tasks left out are implemented now; functions that a pending task
or a later milestone owns stay with it. No task owns these four rows (they
were post-M9 by the catch-all), so they go under Task 46 as D438's did.
`api/scope.txt` plans them M9 (`plan gdi32.dll ... M9` after D438's line),
`docs/m9-scope-rules.tsv`'s `t46-gdi` rule gains the four names (one gdi32
rule for the task, rather than a second one), and `docs/m9-api-scope.tsv`
is regenerated with `docs/m9-ledger.awk`.

**AddFontResourceExW** (Learn, AddFontResourceExW).
- gdi32 reads the file itself through ntdll (RtlDosPathNameToNtPathName_U,
  NtOpenFile for reading with FILE_SHARE_READ, NtQueryInformationFile,
  NtReadFile), so the guest path is resolved by the NT file layer like any
  other open, and hands the bytes to the host's font engine (GDI_TEXT
  selector 6). The value is the number of fonts added: 1 for a TrueType or
  OpenType file, one per face for a collection (2 for the test's .ttc), 0
  for a missing file, a file that is no font, a NULL name, or a file over
  256 MiB. Learn: "No extended error information is available", so no
  error code is set.
- The faces join the engine's font database: CreateFontIndirect realizes
  them, and fonts realized before are realized afresh. A face name that
  names an added face picks among the added faces (the slant asked for
  first, then the nearest weight), so "the private font will be chosen"
  over an installed one of the same name (Learn, FR_PRIVATE).
- FR_NOT_ENUM keeps the faces out of EnumFontFamilies (Learn: "no
  process, including the process that called AddFontResourceEx, can
  enumerate this font"). Wine 11.22 enumerates them; the self-checking
  case holds minwine to Learn.
- The same file added again answers its faces again without loading them
  twice. `res` is not checked (Learn says only "Reserved. Must be zero";
  Wine 11.22 adds the font with a non-NULL `res`), nor are unknown `fl`
  bits (Wine 11.22 accepts 0x100).
- *Declared limits.* Every added font lasts as long as the process: an
  `fl` without FR_PRIVATE, which on Windows makes the font available to the
  whole session, adds it to this process only. Only what fontdb reads is a
  font: TrueType, OpenType (CFF too) and their collections; .fon, .fnt,
  .fot, Type 1 (.pfm/.pfb, .mmm) and Learn's `a.pfm|a.pfb` lists add
  nothing. Windows' search of the Fonts folder for a bare name is not
  done.
- *RemoveFontResourceExW is not added.* Its inverse is not trivial: it
  names the file again, so the font would have to be found by path or read
  again; no target imports it.

**GetGlyphIndicesW** (Learn, GetGlyphIndicesW). Each of the `c` UTF-16
units is looked up in the realized face's cmap (one index per unit, as the
function's WORD buffer has `c` entries). A unit the face lacks is 0xFFFF
with GGI_MARK_NONEXISTING_GLYPHS, else the default glyph: the glyph of
tmDefaultChar, else glyph 0 (Learn says nothing; Wine 11.22 answers 0 for
the test font, whose cmap has no U+001F). The value is the count; a bad DC
is GDI_ERROR. No font linking: the face's own cmap only.

**GetGlyphOutlineW** (Learn, GetGlyphOutlineW, GLYPHMETRICS, MAT2,
TTPOLYGONHEADER, TTPOLYCURVE).
- *The glyph.* uChar through the face's cmap, the default glyph (as above)
  when missing, or with GGO_GLYPH_INDEX a glyph index; an index past the
  face's glyphs is GDI_ERROR (Wine 11.22 the same). A missing character
  takes the face's own default glyph, never another font's (Wine draws it
  from a fallback font; Windows' font linking applies only to the faces
  its registry links, which a private face is not).
- *The outline.* skrifa's, at the em size the font was realized at,
  hinted by the font's own instructions through skrifa's TrueType (or CFF)
  interpreter, unhinted with GGO_UNHINTED or when the font has none. There
  is no automatic hinting: Windows' rasterizer runs a font's instructions
  or none. A simulated italic (an italic asked of an upright face) slants
  the outline by 14 degrees, as cosmic-text slants it for text output
  (D385), so GetGlyphOutline and ExtTextOut agree; the angle is not
  Windows' (not documented). The MAT2 then maps (x, y) to (eM11 x + eM21 y,
  eM12 x + eM22 y), Learn's 2-by-2 matrix.
- *GLYPHMETRICS* (device units). The black box is the smallest rectangle of
  whole pixels holding the outline's points (control points included,
  coordinates rounded to 16.16 first), its origin the box's top-left with
  y up from the baseline. A glyph with no outline (the space) has a 1x1
  box at (0, 0) (what Wine 11.22 answers, and the box size Windows is
  known to report for whitespace; from memory, not from Learn). gmCellIncX
  and gmCellIncY are the advance, rounded to whole pixels, through the
  MAT2, y negated (device y grows downwards): a quarter turn gives (0, -11)
  for an 11-pixel advance, as Wine 11.22 answers. The rounded advance is
  the one D385's layout accumulates, so the increments of a string add up
  to GetTextExtentPoint32W's width.
- *Formats.* GGO_METRICS answers 1 (Wine 11.22's value; Learn names only
  the failure). GGO_BITMAP is 1 bpp, a pixel at least half covered set;
  GGO_GRAY2/4/8_BITMAP a byte per pixel, the coverage scaled to 4, 16 or
  64 and rounded; rows from the top, DWORD-aligned (Learn). The coverage
  is zeno's, the rasterizer swash uses for text output, filling the
  transformed outline by the non-zero rule. GGO_NATIVE gives per contour a
  TTPOLYGONHEADER (TT_POLYGON_TYPE, the start point) and TTPOLYCURVE
  records of 16.16 points: consecutive lines in one TT_PRIM_LINE,
  consecutive quadratics whose shared on-curve point is the midpoint of
  their controls in one TT_PRIM_QSPLINE (its points the off-curve controls
  and the last on-curve point), cubics (CFF) in TT_PRIM_CSPLINE; the
  closing segment back to the start is implicit (Wine 11.22's records for
  the test glyphs, which Learn's "the starting point of each curve is the
  last point of the previous curve" allows). GGO_BEZIER turns each
  quadratic into its exact cubic, the controls two thirds of the way to
  the quadratic's control; Wine 11.22's cubics are another approximation
  (its control for the test arch is at 6.83 where the exact one is 6.67),
  and Windows' are not documented.
- *Sizes and errors.* A NULL buffer or a zero size answers the size
  needed (0 for a glyph with no bits). GDI_ERROR, with no error code, for
  a NULL MAT2, a format with any bit beyond the seven formats and
  GGO_GLYPH_INDEX and GGO_UNHINTED (0x40 included), a buffer smaller than
  needed, and a buffer offered for a glyph with no bits: Wine 11.22's
  answers, recorded in the golden. Learn's MAT2 is not optional, but it
  does not say what a NULL one returns; Windows' answer was not observed.
  A NULL GLYPHMETRICS pointer is accepted (Wine 11.22 the same). A bad DC
  is GDI_ERROR with ERROR_INVALID_HANDLE.

**GetOutlineTextMetricsW** (Learn, GetOutlineTextMetricsW,
OUTLINETEXTMETRICW).
- The 232-byte structure (x64 layout), then the four names as
  NUL-terminated UTF-16, each name member holding its offset from the
  structure's start: family (name ID 1), style (2), face (4, the full
  name) and full (3, the unique identifier: Learn's "unique for the font
  and often contains a version number"). The names are placed in the order
  family, style, face, full, which is Wine 11.22's; Windows' order was not
  observed. otmSize is the whole, strings included.
- otmTextMetrics is GetTextMetricsW's TEXTMETRICW (D385's rules, so
  tmMaxCharWidth stays hhea's advanceWidthMax where Wine 11.22 answers the
  font box's width). PANOSE, fsType and fsSelection come from OS/2,
  fsSelection with the italic and bold bits of the font as realized,
  simulated or not (Wine 11.22's answer: 0x61 for a simulated bold italic
  of a Regular face). The caret slope is hhea's; the italic angle post's,
  in tenths of a degree; otmEMSquare head's units per em; otmusMinimumPPEM
  head's lowestRecPPEM (Learn: "the smallest recommended size", where Wine
  11.22 answers 0). Ascent, descent, line gap, cap and x heights,
  sub/superscript sizes and offsets and the strikeout come from OS/2, the
  font box from head, the Mac metrics from hhea, the underscore from post,
  each scaled from font units to the realized em and rounded.
- A NULL buffer answers the size. A smaller buffer gets its first `cjCopy`
  bytes and the value `cjCopy` (Wine 11.22's answer for 100 bytes, for the
  structure alone and for two bytes short; Learn says nothing). A face
  without outlines (no glyf, CFF or CFF2 table) answers 0, as Learn's "for
  TrueType fonts" requires; so does a bad DC.

**Mapping (D438).** D438's limit stands: fonts are not scaled by any
mapping. The font is realized in pixels whatever the map mode or world
transform, GLYPHMETRICS is in those pixels (Learn's device units), and
OUTLINETEXTMETRICW reports the same values, which Windows would convert
to logical units. Under MM_TEXT without a world transform, the case every
target uses, they agree with Learn.

**The engine** (`crates/text`, new module `glyph`). The process's engine
keeps the added files and the faces hidden from enumeration; skrifa (in
cosmic-text's closure) reads the tables and draws the outlines; zeno
0.3.3 fills the bitmaps. zeno is swash's own rasterizer and is already in
`Cargo.lock` at that version through cosmic-text; it becomes a direct
dependency of `crates/text` so that a glyph's transformed outline can be
filled (swash's scaler takes no arbitrary matrix with the interpreter-only
hinting chosen above). It adds no package (`docs/dependencies.md` §1c).
ExtTextOut still renders through cosmic-text and swash, so for a font
with instructions its pixels may differ slightly from GetGlyphOutline's
bitmaps; the shapes, advances and metrics agree.

**The bridge.** GDI_TEXT (101) gains selectors 6 ADD_FONT, 7
GLYPH_INDICES, 8 GLYPH_OUTLINE (the MAT2 read by gdi32 in the caller and
passed as four 16.16 integers) and 9 OUTLINE_METRICS (`docs/abi.md`).
gdi32 imports NtOpenFile, NtQueryInformationFile, NtReadFile, NtClose,
RtlDosPathNameToNtPathName_U and RtlFreeUnicodeString from ntdll.

**The test fonts.** `tools/gdi/make_test_fonts.py` draws two fonts with
fontTools 4.68.0: "Minwine Test" (Regular: a square, an arch of two
quadratics through an implied on-curve point, a square frame of two
contours, an unmapped triangle, the space and .notdef) and the collection
"Minwine Pair" (Regular and Bold, whose squares differ in width). Every
coordinate and metric is a multiple of 64 units at 1024 units per em, so
at a 16-pixel em every point is a whole pixel and the outlines, black
boxes and metrics do not depend on the rasterizer or on rounding. The
glyphs are drawn here, so the fonts carry no third party's design or
licence; they are the repository's own. The cases carry copies
(`input =`), byte for byte what the script writes.

**Tests.**
- `gdi_glyph`, goldens from Wine 11.22: the fonts added and counted, a
  missing file and a file that is no font, glyph indices both ways,
  GLYPHMETRICS (the space's 1x1 box, glyph indices, GGO_UNHINTED, twice
  the size), every format's size, the GGO_NATIVE records (identity, twice
  the size, a quarter turn) and GGO_BEZIER for lines, OUTLINETEXTMETRICW's
  fields and names at two sizes and for the collection's bold face, the
  short-buffer copies and the error paths. Only outputs that do not depend
  on the rasterizer.
- `gdi_glyph_selfcheck` (`oracle = no`): where Wine differs from Learn
  (FR_NOT_ENUM, otmusMinimumPPEM) or Learn is silent and minwine chooses
  (the missing character's .notdef, the quarter turn's box that Wine
  wraps, GGO_BEZIER's exact cubics); the pixels of the bitmaps and gray
  levels for the whole-pixel shapes; and the private font in the rest of
  GDI: GetTextMetricsW equal to otmTextMetrics, the increments adding up
  to GetTextExtentPoint32W, ExtTextOutW drawing the private square, the
  collection's bold face, a simulated italic slanting.
- Host: `text::glyph::tests` (the same fonts, the same values, a face
  whose glyf table is renamed to stand for a bitmap-only face, and an
  installed hinted face whose every format must be well formed).

**Windows behaviour relied on, and its source.**

| Behaviour | Source |
|---|---|
| AddFontResourceExW's value, no extended error, FR_PRIVATE chosen over a public font, FR_NOT_ENUM never enumerated | Learn |
| `res` and unknown `fl` bits ignored; the same file added twice answers its count | Wine 11.22 observation |
| GGI_MARK_NONEXISTING_GLYPHS gives 0xFFFF; the value is the count | Learn |
| A missing unit without the flag gets the default glyph (glyph 0 here) | Wine 11.22 observation (the rule, tmDefaultChar's glyph, from memory) |
| GLYPHMETRICS in device units, the black box, the origin at its top-left | Learn |
| The space: 1x1 box at (0, 0), sizes 0, GDI_ERROR with a buffer | Wine 11.22 observation; the 1x1 box also from memory of Windows |
| MAT2 as a 2-by-2 matrix; DWORD-aligned rows; gray levels n² + 1 | Learn |
| gmCellIncY negated under a rotation | Wine 11.22 observation |
| GGO_METRICS answers 1; NULL MAT2, unknown bits, small buffers are GDI_ERROR without an error code; NULL GLYPHMETRICS accepted | Wine 11.22 observation |
| GGO_NATIVE's records and their implicit closing segment | Learn (format), Wine 11.22 observation (grouping, closure) |
| GGO_BEZIER as cubics | Learn ("cubic Bézier spline"); the exact conversion is minwine's |
| OUTLINETEXTMETRICW's members, logical units, the names as offsets, otmpFullName unique | Learn |
| The names' order, the short-buffer copy, fsSelection's simulated bits | Wine 11.22 observation |
| otmusMinimumPPEM is lowestRecPPEM | Learn's description with the OpenType head table |

**Declared limits.**
- Every added font is the process's, whatever `fl`; no Type 1, raster or
  .fot files; no `|` lists; no Fonts-folder search; no
  RemoveFontResourceExW.
- No simulated bold: a bold asked of a Regular face is drawn Regular,
  with its advances (Windows emboldens and widens by a pixel; Wine 11.22
  does too). A simulated italic slants by cosmic-text's 14 degrees.
- Hinting is the font's instructions through skrifa's interpreter, not
  Windows' rasterizer; for a hinted font the outlines and bitmaps may
  differ from Windows' by the hinting, and gray levels are coverage rather
  than Windows' supersampled counts.
- GGO_NATIVE merges quadratics only through implied (midpoint) on-curve
  points; an explicit on-curve point between two quadratics starts a new
  TT_PRIM_QSPLINE.
- The black box is the control-point box, which may exceed the curve's
  extent where a font puts off-curve points beyond it.
- Fonts are not scaled by the DC's mapping (D438's limit), and
  OUTLINETEXTMETRICW is in the realized font's pixels.

**Amends.** D385: the process's fonts now include those it adds, which a
face name chooses first, and realized fonts are realized again after an
add (the system fonts are still read once). D433: EnumFontFamilies lists
the added faces too, except those added with FR_NOT_ENUM. D438: the four
text functions its "Left missing" paragraph named are implemented.

**Left, not observed.** No native Windows run backs either case. One would
settle the NULL MAT2's answer and error code, the space's metrics,
GGO_METRICS' value, the names' order and the short-buffer copy, the
missing character's glyph, gmCellIncY's sign, fsSelection's simulated
bits, GGO_BEZIER's conversion and whether `res` is checked.

**Rules out.** Success stubs for these functions; FreeType or any C font
library; a font file of a third party in the repository; Wine's or
ReactOS' gdi32 or font code (D1).
