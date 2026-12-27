# D1200. M11 WoW64: gdi32's extents, placement and ANSI functions (amends D385, D438)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1241, D1404, D1418
- **Superseded by:** —

**Decision.** gdi32 exports, in both widths, the 22 functions that BioShock, Batman: Arkham City, DXSETUP and the libraries beside them import and minwine lacked. A device context now has window and viewport extents a program can set, and text is drawn at the size the mapping gives it. Everything here follows Microsoft's documentation; no Windows run was made for it.

## Extents

- `SetWindowExtEx`, `SetViewportExtEx`, `ScaleWindowExtEx` and `ScaleViewportExtEx` change the extents in `MM_ISOTROPIC` and `MM_ANISOTROPIC`. In every other mapping mode they succeed and change nothing, as documented. The call always gives the previous extents back.
- `MM_ISOTROPIC` shrinks the viewport's longer axis until a logical unit is as long along x as along y.
- Drawing, regions, clipping and `LPtoDP` already went through D438's mapping, so they needed no change.
- Text did not: `ExtTextOut` drew at the font's pixel size under any mapping. Now the font's height follows the vertical scale, the advances follow the horizontal one, and a mask is stretched when the two differ. Under a mapping of one pixel to a unit nothing changes.
- usp10 still measures in pixels, the limit D752 names.

## The ANSI functions

- Names and strings convert with the process's code page, as `GetTextFaceA` and `ExtTextOutA` do.
- `GetOutlineTextMetricsA` puts the four names after the fixed part (212 bytes in 32-bit code, 232 in 64-bit code) and gives their offsets.
- `TranslateCharsetInfo` works from a table of the documented character sets, code pages and signature bits. `TCI_SRCLOCALE` is refused with ERROR_NOT_SUPPORTED.

## Devices without printers

`Escape` and `ExtEscape` return 0, the documented answer for an escape the device does not implement; `QUERYESCSUPPORT` is among them. minwine has no printer driver. `CreateDCA` opens the display as `CreateDCW` does.

## Character placement

`GetCharacterPlacement` gives one glyph for each character, in order, with the font's advances. That is right for the scripts whose `GetFontLanguageInfo` is 0. `GCP_JUSTIFY` is refused with ERROR_NOT_SUPPORTED. `ExtTextOut` still refuses `ETO_GLYPH_INDEX` (D385), so the glyphs cannot be drawn by index.

## Inferred

- An extent or a factor of zero is ERROR_INVALID_PARAMETER.
- A scaled extent that comes out as zero is kept at one unit.
- With several signature bits set, `TCI_SRCFONTSIG` takes the lowest.
- `PtVisible` returns -1 for a handle that is no device context.
- `GetObjectType` sets ERROR_INVALID_HANDLE for a dead handle.

## Coverage

`m11_gdi_ansi` and `m11_wow64_gdi_ansi` (self-checking), and unit tests in `gdi`, `text` and `nt-types`.
