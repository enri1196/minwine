# D1404. What a native run changed in calendars, formats, scripts and gdi32

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1418
- **Superseded by:** —

minwine follows what run 51923981536 (r1) showed of Windows in kernel32's calendars, formats and scripts (D1279, D1280), in IsTextUnicode (D1277, D1281) and in gdi32's regions, paths, shapes, bitmaps, objects and text (D1310, and D385, D438, D439, D905 and D1200 before it). Where the run and Learn disagree, the run holds. Whatever this entry calls *inferred* was not shown by the run.

Decided by the agent that compared the run with minwine, and flagged for review in the pull request.

**Evidence.** `docs/m11-evidence/base-api-waves/r1`: the probes `gdi` and `text` and the cases `m11_b_p06_*` and `m11_b_p10_*`, in both widths. The run was made on a server edition in a virtual machine, as an administrator. Its version numbers, its fonts and its locale data are not copied. `m11_b_p10_checks` ended there before it wrote anything, so **nothing that only that program checks is confirmed**. No Wine source was opened for this entry; the agent had read parts of Wine's gdi32 and win32u in an earlier review and took nothing from them.

## Calendars (amends D1279)

- GetCalendarDaysInMonth and IsCalendarLeapMonth take the calendar, the month, the year and the era; IsCalendarLeapDay takes the day before the month. D1279 had inferred other prototypes. A wrong count of arguments moves the stack of a 32-bit caller. That IsCalendarLeapDay's day comes before its month is inferred.
- A date outside a calendar is `ERROR_DATE_OUT_OF_RANGE` (288), an era that Japan lacks too. A year may go past the end of its Japanese era. The day of the week has to be right, except in the Hijri calendar, which takes the day as it is given: 30 of a month of 29 days is the day after.
- A SYSTEMTIME before 1601 is refused; its error is inferred.
- AdjustCalendarDate with a unit other than years, months, weeks and days is FALSE and sets no error.
- GetCalendarDateFormatEx answers TRUE, not a length.
- en-US has two calendars. That the second is CAL_GREGORIAN_US is inferred.
- The Persian calendar (22) and Um Al Qura (23) are still missing. Um Al Qura needs a table, a new source of data that the user decides on.

## Formats (amends D1279 and D1280)

- The enumerations give the lists and the order of r1: the default format first, then the others, then those of the second calendar. The invariant locale's long dates, months and short times are still those of Learn's samples.
- GetCalendarInfoEx does not look at `lpReserved`.
- GetDurationFormatEx: the largest unit in the picture takes the whole duration, wherever it stands. A field has at least as many digits as letters, and a fraction is cut off. Flags are `ERROR_INVALID_FLAGS`, not D1280's `ERROR_INVALID_PARAMETER`. Of a SYSTEMTIME only the time of day counts.

## Scripts and versions (amends D1279 and D1280)

- GetStringScripts lists the common script and the inherited one first, then the others by name. That the inherited one stands second is inferred.
- VerifyScripts is FALSE with ERROR_SUCCESS. IsNLSDefinedString leaves the last error for an undefined character, and no characters are `ERROR_INVALID_PARAMETER`.
- IsValidNLSVersion answers the version's number, not TRUE.

## IsTextUnicode (amends D1277 and D1281)

- A byte order mark settles every test. Reversed text is never Unicode. `IS_TEXT_UNICODE_ASCII16` needs the terminator and text without blanks and control characters. Text that is too short sets two tests.
- The factor of the statistical test lies between 1.6 and 1.8 by the samples. minwine's value there is fitted, not observed.

## Text (amends D1310, D385, D439 and D1200)

- **Kerning.** TextOut, ExtTextOut and the extent functions do not kern: an extent is the sum of the characters' own widths. DrawText and GetCharacterPlacement kern, by the font's `GPOS`. GetFontLanguageInfo says `GCP_USEKERNING` for such a font. The option `gdi_text::KERNED` carries the difference to the host (`docs/abi.md`).
- **Ligatures.** Text that is not kerned makes no ligatures either. This is inferred from the widths; r1 has no "fi".
- **Spacing.** SetTextCharacterExtra is added to `lpDx`. An extra that would leave a character narrower than nothing is ignored. SetTextJustification's space is shared out in each text for itself, in sixteenths of a pixel, halves rounded up. There is no running error term, neither Learn's nor D1310's, so drawing one text does not change the next.
- **Extents.** The ends past the last character that fits are not written. No text is 0 by 0.
- **Widths.** GetCharWidthFloat gives a sixteenth of the width. The ABC functions take a character past 0xFFFF; that its low 16 bits count is inferred. A glyph past the last is glyph 0.
- **Kerning pairs.** GetKerningPairs fills a buffer that is too short, and gives one pair for each pair of glyphs. A buffer for 0 pairs is `ERROR_INVALID_PARAMETER`.
- **GetCharWidthInfo** is a new export, which no page of Learn describes. It writes three LONGs, by their values the least left bearing, the least right bearing and the least width. That meaning is inferred.
- **Missing font files.** AddFontResource of a file that is not there is `ERROR_FILE_NOT_FOUND`.
- **Text in a path** has one background rectangle for the whole text, not one for each character. A figure is closed by a line to its start. ETO_OPAQUE's rectangle is recorded, and text with ETO_CLIPPED is not recorded at all. This is what the restriction `gdi-text-path-rect` of D1310 left open.

## Curves and shapes (amends D1310 and D438)

- An arc is cut at the ellipse's quadrants, and its points lie on a grid of 1/16 of a pixel.
- In GM_ADVANCED the arc direction counts, and a transform that mirrors reverses it. Learn's SetGraphicsMode says otherwise.
- PolyDraw leaves the current position at the last point it was given, also after PT_CLOSEFIGURE.
- WidenPath works with a thin pen, as one unit wide.
- FlattenPath cuts a curve into equal steps. Their number is fitted to r1's curves.
- Elliptic regions and those of CreateRoundRectRgn are fitted to the six regions r1 shows.
- Shapes include their right and bottom edges in GM_ADVANCED, and stay so in GM_COMPATIBLE on a DC that has had a world transform. r1 shows this for ellipses, round rectangles, arcs, pies and chords. For Rectangle it is inferred, and so is the cause.
- A thin line lights the pixels whose diamond it leaves, where a diamond has only its lower and its right corner. The pixels of r1 agree with this. Which corners belong to it is fitted. Outlines of small ellipses had gaps before.
- PlgBlt with a mask smaller than the source fails with `ERROR_INVALID_PARAMETER`; D1310 repeated the mask. Turned, mirrored or skewed, it takes the source at a pixel's corner and not at its centre.
- StretchBlt without a source is `ERROR_INVALID_HANDLE`.

## Regions and clipping (amends D1310)

- An empty rectangle that lies inside a region is in it. IntersectClipRect answers COMPLEXREGION also for one rectangle.
- CombineRgn and ExtSelectClipRgn with an unknown mode are `ERROR_INVALID_PARAMETER`. CreatePolygonRgn sets no error for an unknown mode, but `ERROR_INVALID_PARAMETER` for one point. SetPolyFillMode takes any value.
- ExtCreateRegion does not look at the type, leaves out rectangles that are the wrong way round, and sets an error only for a size of 0.
- GetRandomRgn with an unknown index is 0 without an error, not -1. EqualRgn and GetRgnBox set no error for a handle that is none; PtInRegion sets `ERROR_INVALID_HANDLE`.
- SetBoundsRect's rectangle starts at 0, 0 on a new DC, and what LineTo adds includes its end.

## The DC and its objects (amends D1310 and D905)

- LPtoDP does not fail for a coordinate past 27 bits. ModifyWorldTransform's mode 4 sets the transform; any other unknown mode fails without an error.
- GetTransform's four numbers and what they mean, known only from Wine before, are confirmed. No other number works, and none sets an error.
- With no DC, GetStretchBltMode, GetPolyFillMode, GetGraphicsMode and GetArcDirection are 0 without an error; the layout and the colours are -1 with `ERROR_INVALID_PARAMETER`.
- EnumObjects calls back and answers what the callback answered last. That it goes through the 16 VGA colours, and for brushes also the six hatches, is inferred.
- An information context takes PatBlt and answers TRUE, and SetPixel fails on it. CreateDIBPatternBrushPt(NULL) and ResizePalette to 0 set no error. BS_DIBPATTERN8X8 is taken. UpdateColors is FALSE.
- **32-bit programs see fewer errors.** Several functions leave the last error alone under WoW64 where a 64-bit program gets one: the path functions, CombineRgn, ExtSelectClipRgn, GetRegionData, SetBitmapBits, PolyDraw, SetArcDirection and PtInRegion. minwine does the same.

## Consequences

- The cases hold what r1 showed. Lines where Wine answers otherwise are in self-checking programs and not in goldens. `m11_b_p10_checks` no longer passes pointers that end a program on Windows, writes unbuffered, and has still to pass there.
- These differences stay, with their cause unknown: text at a world scale of 0.4 is 20 units high, where Windows has 18; two points of a flattened ellipse are a pixel off; a round cap of WidenPath has 18 points, where Windows has 14.
- What a caller sees of TextOut with TA_UPDATECP, of metafiles and of printing belongs to P11's correction, not here.
- Further ANSI code pages, Um Al Qura's months and the Unicode version in which a character appeared would be new sources of data. They are not added without the user's word.
