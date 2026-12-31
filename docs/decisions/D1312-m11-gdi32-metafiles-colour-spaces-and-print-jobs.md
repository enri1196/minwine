# D1312. M11: gdi32's metafiles, colour spaces and print jobs (amends D385, D438)

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1313, D1418, D1468
- **Superseded by:** —

gdi32 records, plays, enumerates, converts, copies, reads and writes Windows metafiles (WMF) and enhanced metafiles (EMF), in both widths. It has logical colour spaces and colour management for a display whose profile is sRGB, and it answers the print functions as a system without a printer does. Text honours `TA_UPDATECP`. That is package P11 (D1270): 62 more exports, of which `GdiComment` is not in the ledger but is documented and is how comments get into an EMF.

Decided by the agent that built the package, and flagged for review in the pull request.

**Sources.** Learn, the SDK headers, and the published formats MS-WMF and MS-EMF for every record's layout. No Wine or ReactOS source file was opened. Wine 11.23 was only run on our own programs, to compare. Native run r1 (51923981536) shows `TA_UPDATECP` and the arc direction in `GM_ADVANCED`; nothing else here has been observed on Windows.

**How it is built.**

- `crates/metafile` (no_std, host-tested) reads and writes both formats: a record becomes an `Op`, and an `Op` a record of either format. It has no GDI calls and no unsafe code. Every size, offset and count is checked against the bytes there are.
- The host has a DC of kind "metafile": state, path, mapping, clip and what drawing covered, without a surface. gdi32 sends every call through one place (`record::call`). On such a DC the host does the state's part, and the call becomes a record. While no metafile is being recorded the cost is one load of a counter.
- A metafile is played through gdi32's own exported logic, so it plays on a window, into a bitmap and into another metafile as the calls that made it would. An EMF is placed by the world transform, so the DC's page mapping stays.
- A metafile's bytes are kept on the process heap behind a handle of the host's table. They are checked once, before there is a handle.
- user32 draws through the bridge and not through gdi32 (FillRect, DrawText, DrawIconEx, frames). On a metafile's DC those calls go to gdi32's functions, which record them.

**Rules.**

- *Recording.* The bounds are the box of what was drawn, in device units, within the clip. The frame is the caller's, or else the smallest that holds the bounds (Learn). A Windows metafile's DC takes the functions Learn lists for it; the others fail with `ERROR_NOT_SUPPORTED` (the code is inferred). An object is created in the metafile when it is first selected and deleted when the program deletes it. A pattern or bitmap is recorded as a DIB. An arc is recorded with the direction it has on the device: in `GM_ADVANCED` that is `SetArcDirection`'s in logical space, so a transform that mirrors turns it round (native run r1). D1310 says that the direction has no effect there; the drawing itself is package P10's to correct.
- *Text* is recorded with its advances, so that it takes the same room wherever it is played. Glyph indices are refused as they are when drawing (D385).
- *Playing.* A record that cannot be played is left out, the rest is played, and the function answers FALSE. `RestoreDC` in a metafile undoes only the metafile's own `SaveDC`. The DC is afterwards as it was, for an EMF; for a WMF the pen, brush, font and palette are, and the other settings stay as its records left them (inferred).
- *Enumerating.* The procedure gets the documented records and a handle table of the header's size, whose first entry is the EMF itself. `PlayEnhMetaFileRecord` and `PlayMetaFileRecord` work in it and with a table of the program's own. `EnumMetaFile` does not show `META_EOF` (known only from Wine).
- *Untrusted bytes.* Bits and files are refused with `ERROR_INVALID_DATA` when the header, a record's size or the end record is wrong. A number in a record is never taken for a handle or an address. A metafile inside a metafile is played once, by the comment's rules, never by recursion. A blit of two billion pixels costs what the bitmaps have: `gdi::blit::Plan` plans only what lies on the destination's surface and in the source (`Reach`); before, `BitBlt` and `PatBlt` with such a width allocated 4 bytes for each pixel of it. `Arc`, `Chord` and `Pie` look at the part of the sector their ellipse holds; on a DC without a clip, as a metafile's is, each took 150 ms.
- *Converting.* `SetWinMetaFileBits` plays the WMF into an EMF in the mapping mode of the METAFILEPICT, and keeps the WMF in it as the comment MS-EMF describes for that. `GetWinMetaFileBits` gives that WMF back when it was made for the same mapping mode and nothing changed since (the checksum). Otherwise it plays the EMF into a WMF: transforms are applied to the coordinates, curves and paths become polygons and lines, regions their rectangles, and what blends is drawn on white and stored as a bitmap. The picture's upper left corner is the origin (Learn). A scalable picture larger than 16 bits hold is made coarser. The EMF goes along in the WMF as the escapes MS-WMF has for it; that Windows writes them there is inferred.
- *Files.* `CreateEnhMetaFile` and `CreateMetaFile` make the file at once and write it when the metafile is closed. `DeleteEnhMetaFile` leaves it (Learn).
- *Colour.* The display's profile is sRGB, so with a DC whose colour space is sRGB too colour management changes no colour. `SetICMMode(ICM_ON)` succeeds for that pair, and every colour is in the gamut. Any other colour space, or a profile that is not the display's, would need a colour engine, which is not here: it fails with `ERROR_NOT_SUPPORTED`. Such a colour space can be made, read, selected with management off, and recorded.
- *Printing.* No printer and no spooler exist, and nothing is sent to the host's printers. `StartDoc`, `StartPage`, `EndPage`, `EndDoc`, `AbortDoc` and `SetAbortProc` answer `SP_ERROR`, and `ResetDC` NULL, with `ERROR_INVALID_HANDLE` (the code is inferred). `Escape` on a Windows metafile's DC is a record; elsewhere it and `ExtEscape` answer 0 (D1200).
- *`TA_UPDATECP`* (this replaces what D385 and D438 say of it): text begins at the current position, the call's x and y are ignored, and the position moves by the text's advance, `lpDx` included (native run r1). In a path it does the same (inferred). Under `TA_RIGHT` it moves back to where the text begins, and under `TA_CENTER` it stays: both known only from Wine 11.23's answers.
- *The clipboard.* A `METAFILEPICT` holds a handle, which no other process can use, so `CF_METAFILEPICT` and `CF_ENHMETAFILE` stay in the process that put them there, as `CF_BITMAP` does.

**Not done.**

- `IsValidEnhMetaRecord`, `IsValidEnhMetaRecordOffExt`, `DeviceCapabilitiesExA` and `DeviceCapabilitiesExW`: no page on Learn and no header says what they take or return. GetProcAddress answers NULL for them.
- `CreateScalableFontResourceA` and `W` are stubs: they fail with `ERROR_FILE_EXISTS` for a file that exists (Learn), else with `ERROR_CALL_NOT_IMPLEMENTED`. The layout of a font resource file is not published.
- `UpdateICMRegKey` installs no profile, and `SetICMProfile` takes the display's alone.
- EMF+ records are comments and stay so: the EMF records beside them are played. OpenGL records are not.

**Inferred, for a native run to settle.**

- The errors: `ERROR_INVALID_DATA` for bits that are no metafile, `ERROR_INSUFFICIENT_BUFFER` for a buffer that is too small, `ERROR_INVALID_PARAMETER` for a colour space that is none, and those named above.
- The frame's far edges are those of the last pixels. A frame rectangle whose sides are reversed counts as none.
- The records of an EMF find the state of a new DC. `SetDIBitsToDevice` keeps its share of the picture when the picture is scaled.
- Objects are recorded where they are selected; the DC brush and the DC pen as objects of their colour. An empty clip region is a record without data.
- `DeleteDC` on a metafile's DC discards the metafile.
- `SetWinMetaFileBits`: a zero extent, or the ratio of a negative one, is fitted to the reference device.
- That `GetWinMetaFileBits` gives a WMF back unchanged.

**What was found on the way.** Text drawn without `lpDx` joins letters ("fi") when the font has a ligature, and the same text with `lpDx`, as a metafile has it, does not. This is D385's shaping and stays; native run r1 shows that Windows' TextOut advances by the letters' own widths, which is package P10's to correct.
