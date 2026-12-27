# D1414. Metafiles in ole32

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1419, D1484
- **Superseded by:** —

gdi32 has metafiles since P11 (D1312, D1313), so ole32 uses them wherever
D1319 kept them as bytes or refused them: as media, in the data cache, as
static objects and as the pictures of icons. Decided by the agent that built
it. It amends D1319: "Caches", the static objects in it, and the first item of
"Left out"; and D1313, whose "Still open" names the clipboard's conversion.

The sources are Microsoft Learn, \[MS-OLEDS\], \[MS-WMF\] and the SDK headers.
*Inferred* means that no source states the rule; *known from Wine only* that a
program sees it under Wine and no page of Microsoft's was found. A native run
should settle both. No Wine code was copied.

## Media

- `OleDuplicateData` copies the `METAFILEPICT` block with the metafile it
  names, or the enhanced metafile. A block that is too short, or a handle that
  is no metafile's, is NULL.
- `ReleaseStgMedium` deletes the metafile and its block.
- Media do not reach another process: ole32 has no marshaling for them (D1319),
  and `CopyStgMedium` is urlmon.dll's, which minwine does not have.

## The data cache

- An entry holds a metafile's bytes, and for a Windows one the size its
  `METAFILEPICT` said. Each `GetData` makes a new handle of them.
- A view without a format takes the first of `CF_METAFILEPICT`,
  `CF_ENHMETAFILE`, `CF_DIB` and `CF_BITMAP` that the object gives (a Windows
  metafile before an enhanced one, and both before a bitmap: known from Wine
  only).
- A presentation stream has the metafile's records after the header of
  \[MS-OLEDS\] 2.3.4, and after a Windows one the 18 reserved bytes. A damaged
  metafile is loaded, kept, and saved as it was; what fails is `GetData` and
  `Draw` (inferred).
- A Windows metafile is played with the rectangle as its viewport; until it
  sets a window, that is the picture's size (inferred). A picture in units of
  a fixed size (`MM_LOMETRIC` and its like) becomes one in `MM_ANISOTROPIC`
  first, as a presentation has no field for its mapping mode (inferred).
- Drawn into a DC that records a Windows metafile, the picture is nested by its
  window records alone, which needs `lprcWBounds`: without it the answer is
  `VIEW_E_DRAW` (inferred).
- `pfnContinue` is called once, before the metafile is played, not between its
  records. FALSE ends `Draw` with `E_ABORT`: Learn's `DRAW_E_ABORT` is in no
  header (inferred).
- `GetColorSet` has no colours for a metafile (`S_FALSE`).

## Static objects

- `OleCreateStaticFromData` takes the format it is told, or the first of the
  list above. The classes are `CLSID_StaticMetafile` {00000315},
  `CLSID_StaticDib` {00000316} and `CLSID_Picture_EnhMetafile` {00000319}.
- `CONTENTS` is a bitmap file, a placeable Windows metafile (both as Learn has
  it at `OleSave`), or an enhanced metafile's own bytes (inferred). A load
  tells them by their first bytes.
- `OLERENDER_NONE` and `OLERENDER_ASIS` are `E_INVALIDARG`: a static object is
  only its picture (inferred).

## The picture of an icon

- `OleMetafilePictFromIconAndLabel` records the icon, the comment `IconOnly`,
  the label in the icon title's font, centred under it, and the file and index
  as two more comments. The block is `MM_ANISOTROPIC`. The order of the records
  is that of Microsoft's published `OLE2UI` library; the widths, the gap and
  the wrapping at the icon spacing are inferred. A label is cut after 260
  characters (inferred).
- The file and index are left out for index 0, as Learn says; Wine writes them.
- `OleGetIconOfClass` and `OleGetIconOfFile` take the registry's `DefaultIcon`,
  else the system's icon for a program (inferred), and "Document" as the label
  of a class without a name.

## user32's clipboard

- `CF_ENHMETAFILE` and `CF_METAFILEPICT` are each made from the other when a
  program asks (Learn, "Synthesized Clipboard Formats"), once, as the text
  formats are (D368). The size of a picture is the enhanced metafile's frame,
  and the other way round.
- `CloseClipboard` adds the made format after the program's own, in the order
  of the sources (the order among several is inferred).
- `EmptyClipboard` and a second `SetClipboardData` delete the metafile with
  its block.
- Both formats stay in the process (D1312).

## Left out

Colours of a metafile's palette (`GetColorSet`), and a packager, as in D1319.
