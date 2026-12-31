# D335. M9 Task 24: gdi32, the clear/blit subset, its objects and declared limits

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D385, D438, D744, D1320, D1468
- **Superseded by:** —

**Decision.** A new original `gdi32.dll` (base `0x3FF8_0F00_0000`, imports
ntdll only) exports the clear/blit subset; its objects and pixels are the
host's, in the new safe crate `crates/gdi`, reached through the private
window bridge (call 83, operations 44 to 62, `docs/abi.md`). user32's
FillRect uses the same table; user32 does not import gdi32.

**Breadth (the user's call, 2026-11-16).** The 27 ledger rows; PatBlt (named
by the task text) and CreateRectRgn (GetUpdateRgn needs a region); and what
SDL2/SDL3's GDI framebuffer and cursor code reach: GetDIBits (SDL's format
query), CreateBitmap, GetObjectA. OpenTTD's 8-bit palette path
(SetDIBColorTable, CreatePalette, SelectPalette, RealizePalette), text,
fonts, pens, paths and clipping functions stay missing exports. The
selected targets' gdi32 imports were read from the copies Task 22
downloaded (no download).

**Objects.** Handles are `uniq << 24 | type << 16 | index` with Windows' type
numbers and 0x80 for stock objects. Stock objects 0 to 21 exist except 9:
brushes, pens and fonts as GetObject describes them on Windows (their bytes
recorded from run r2), DEFAULT_PALETTE (20 entries), object 20 (GetObject
fails with ERROR_INSUFFICIENT_BUFFER) and the 1x1 monochrome bitmap (21),
which every memory DC starts with and every zero-sized bitmap request
returns. A DIB section's bits are guest memory: the host checks the
BITMAPINFO, gdi32 commits the pages, and gets them back to release when
the section goes; a section DeleteObject dooms while selected goes when
deselected, and the SelectObject that deselects it returns the stock
bitmap (runs r1 to r3). A deleted selected brush goes at once and the DC
keeps drawing with its colour. DDBs are host memory with word-aligned
rows; CreateBitmap rounds planes x bits up to 1, 4, 8, 16, 24 or 32;
CreateCompatibleBitmap is monochrome for a memory DC holding a monochrome
bitmap, else 32 bpp. GetObject answers BITMAP (32 bytes), DIBSECTION (104,
for a buffer that large) and brush/pen sizes as run r1 measured, including
0 for a buffer smaller than BITMAP. GetDeviceCaps answers Windows' constant
capabilities of a 32 bpp display at 96 dpi and the primary display's size
and refresh rate from SDL (Task 25 owns DPI and monitor topology). Error
codes follow the native runs line by line (`gdi::objects` cites them).

**Supported formats.** Sources and destinations of 1, 4 and 8 bpp with a
colour table, 16 bpp (5-5-5 BI_RGB and any BI_BITFIELDS masks), 24 bpp,
32 bpp (BI_RGB, which BI_BITFIELDS 0xFF0000/0xFF00/0xFF equals) and
monochrome DDBs; BITMAPINFOHEADER and its larger forms (V4 and V5 succeed
with ERROR_INVALID_PARAMETER set, as on Windows). Raster rules are D338's.

**Declared limits.** Each fails visibly or is a stated fixture rule:
- colour matching into a 256-entry colour table (BitBlt into an 8 bpp DIB)
  takes the nearest entry, first on a tie; Windows' matching differs (run
  r2, to-8: 6 of 18 pixels, white to index 0). 1 and 4 bpp tables, brushes
  and monochrome DIBs match Windows exactly;
- GetDIBits does not write 4 or 8 bpp (ERROR_NOT_SUPPORTED): Windows'
  default-table matching differs the same way (getdibits-17);
- the screen DC (GetDC(NULL)) answers device caps and serves as a
  CreateCompatible* reference, but drawing on it or reading from it fails
  with ERROR_NOT_SUPPORTED: a Wayland client cannot draw on or read the
  screen;
- CreateDIBSection over a file mapping (`hSection`) is ERROR_NOT_SUPPORTED;
- no SetBkColor/SetTextColor (monochrome conversions use black and white),
  SetStretchBltMode (BLACKONWHITE only), SetBrushOrgEx, mapping modes or
  viewport origins; PALETTEINDEX and PALETTERGB colours use their low 24
  bits; no GDI batching (GdiFlush is not exported).

**Rules out:** a guest-side GDI object table (user32 and gdi32 share the
host's); success stubs for text or palette functions; Wine's gdi32.
