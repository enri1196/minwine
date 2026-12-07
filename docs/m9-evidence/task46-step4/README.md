# M9 Task 46 step 4: the trackbar class, then GDI+ absent and scoped

Runs of 2026-12-07 (UTC), on `master` at `c7d943f0` with step 4's working
tree (each run's `metadata.json` names the commit and the worktree diff's
hash). D743 records the trackbar class and gdiplus.dll's absent entry.
Targets were run with `cargo xtask targets run <id> --engine minwine`
(the release engine, the default since D741; D733's owned headless sway,
null audio drivers), each from fresh staging, after `cargo xtask
guest-dlls --release` and `cargo build --release -p cli`. Each copied run
has its `metadata.json`, `result.json` and each run's `stdout` and
`stderr`, unedited, under `targets/<id>/<run>/`.

## Notepad++ 8.9.9: rounds

| Round | Stop before | Implemented | Result (copied run) |
|---|---|---|---|
| 1 | exit 70: the Find dialog's `msctls_trackbar32` was not registered (step 3, round 8) | comctl32's trackbar class (D743) | **pass**: every check, the first instance exits 0 (`20261207T142050Z-minwine`) |

The Find dialog now opens: the search for "fixture" selects it, and
session.xml records fixture A's selection as `startPos="23" endPos="30"`
(step 3's round 8, whose dialog failed, had `startPos="8" endPos="8"`,
the caret after the typed text).

## Notepad++: the end state from fresh staging, three times

| Run | Verdict | First instance | Second instance | fixture-a.txt | session.xml |
|---|---|---|---|---|---|
| `20261207T142050Z-minwine` | pass | exit 0 | exit 0 after 20 ms | equals expected-a.txt (76 bytes) | lists A and B |
| `20261207T142109Z-minwine` | pass | exit 0 | exit 0 | equals expected-a.txt | lists A and B |
| `20261207T142113Z-minwine` | pass | exit 0 | exit 0 | equals expected-a.txt | lists A and B |

**DLL-detach hang.** None of the three runs hung: in each, the first
instance's files were collected about 110 ms after the runner's last
input (Alt+F4; `runs/edit/input.log` and the collected files' times),
well inside the script's 120 s. Step 3's two hangs followed exit 70's
exception recovery in debug builds with temporary log lines; that path no
longer runs. The hang is not reproduced, so its cause stays unknown.

stderr of each run (14 lines) holds only diagnostics: the SDL video
driver, `SystemParametersInfo` action 0x1020 (D343), one unmapped evdev
key, the app identity, and comctl32's lines for the classes still not
built (list view, header, tree view, up-down, progress, hot key, animate,
ComboBoxEx32).

## Chocolate Doom: the recheck

`20261207T142445Z-minwine`: pass, "timed 7117 gametics in 219 realtics
(1137.420044 fps)", exit 255 as the script expects (D741's release
engine; D741 recorded 220 realtics as the median of three).

## SumatraPDF 3.6.1 with gdiplus.dll absent

`20261207T142145Z-minwine`, both runs (`bench` and `gui`) end with exit
1 before any output. stderr has two lines each, in this order:

```
minwine[guest]: comctl32: InitCommonControlsEx: no window class yet for SysListView32 SysHeader32 SysTreeView32 msctls_updown32 msctls_progress32 msctls_hotkey32 SysAnimate32 SysDateTimePick32 SysMonthCal32 ComboBoxEx32 (D372, D440)
minwine[guest]: gdiplus.dll!GdiplusStartup was looked up in an absent DLL (D735): not found
```

So the only GDI+ function reached is `GdiplusStartup`, the first: its
delay-load lookup returns NULL, the delay-load helper raises its exception
(SumatraPDF installs no delay-load failure hook), and the crash handler
installed earlier in `WinMain` ends the process with exit 1
(`src/CrashHandler.cpp`, tag 3.6.1rel). This confirms, now observed,
step 3's reading from the source. The `gui` run's steps after
`wait-window` did not run.

## GDI+ in SumatraPDF 3.6.1: a scoping analysis

Read from SumatraPDF's source at tag `3.6.1rel` (`src/`) and from the
executable's delay-import table (`llvm-readobj --coff-imports
SumatraPDF-3.6.1-64.exe`, SHA-256 `719f689b…c3d0` as the case verifies;
`sumatra-gdiplus-imports.txt` lists the 108 gdiplus.dll names it
delay-imports, all through the C++ wrappers of `gdiplus.h`, which call
the flat `Gdip*` API). No GDI+ function is implemented or stubbed in this
step.

**Is GdiplusStartup's failure fatal? Yes; there is no fallback.**
`WinMain` (`src/SumatraStartup.cpp`) constructs `ScopedGdiPlus
gdiPlus(true)` right after `InitAllCommonControls()`, for every command
line (the `-bench` run and the second instance included).
`ScopedGdiPlus` (`src/utils/ScopedWin.h`) sets
`SuppressBackgroundThread`, ignores `GdiplusStartup`'s status and then
calls `so.NotificationHook(&hookToken)` through the function pointer in
`GdiplusStartupOutput`, which GDI+ fills only on success; its destructor
calls `NotificationUnhook` and `GdiplusShutdown`. So:
- with gdiplus.dll absent, the delay load raises its exception (today's
  stop);
- with a `GdiplusStartup` that fails, the NULL `NotificationHook` is
  called and the process faults;
- the next call, `mui::Initialize()`, makes a GDI+ `Bitmap` and a
  `Graphics` on it at once (`src/mui/Mui.cpp`, `GraphicsCacheEntry::Create`:
  a measuring context for the UI thread).

**What SumatraPDF uses GDI+ for.** Not for the documents: PDF, XPS,
DjVu and comic pages are rendered by MuPDF (or DjVuLibre) into DIB
sections and shown with GDI. GDI+ is used for:
- *UI drawing with anti-aliasing and text:* the tab bar
  (`src/wingui/TabsCtrl.cpp`: tab backgrounds, the close cross, the
  titles with `DrawString` and ellipsis trimming), close buttons
  (`src/wingui/Wnd.cpp` `DrawCloseButton`: notifications, sidebar
  labels), notifications (`src/Notifications.cpp`), the selection
  (`src/Selection.cpp`), annotation edit marks (`src/Canvas.cpp`), the
  tabs-in-title-bar caption (`src/Caption.cpp`), and the mui widget layer
  (`src/mui/`: about and start page, text measuring and drawing).
- *Image decoding:* image documents and images inside e-books
  (`src/EngineImages.cpp`, `src/utils/GdiPlusUtil.cpp` `BitmapFromData`:
  BMP, GIF, JPEG, PNG, TIFF through `Bitmap::FromStream`, with frames,
  rotation and EXIF properties), and JPEG/JPX fallbacks
  (`src/FzImgReader.cpp`).
- *Image encoding:* the start page's thumbnails, saved as PNG with
  `Bitmap::Save` (`src/FileThumbnails.cpp` `SaveThumbnail`;
  `GetEncoderClsid` in `GdiPlusUtil.cpp`), and `-render` dumps
  (`src/EngineDump.cpp`).
- *E-book layout:* EPUB, FB2, MOBI and CHM text layout through mui's
  measuring (`src/HtmlFormatter.cpp`, `src/EngineEbook.cpp`).

**What the scripted runs reach** (`tests/targets/sumatrapdf/case.txt`;
defaults from `src/Settings.h`: `UseTabs` true, `ShowStartPage` true,
`RememberOpenedFiles` true), by the source; not instrumented beyond
`GdiplusStartup`:

| Tier | When | Flat functions (each in the import table) |
|---|---|---|
| A | every start (`bench`, `gui`, the second instance) and exit: `ScopedGdiPlus`, `mui::Initialize`/`Destroy` | `GdiplusStartup` (with the output's `NotificationHook`/`NotificationUnhook`), `GdiplusShutdown`, `GdipAlloc`, `GdipFree`, `GdipCreateBitmapFromScan0` (32bpp ARGB over the caller's buffer), `GdipGetImageGraphicsContext`, `GdipSetCompositingQuality`, `GdipSetSmoothingMode`, `GdipSetTextRenderingHint`, `GdipSetPageUnit`, `GdipDeleteGraphics`, `GdipDisposeImage` (12) |
| B | `gui`: each paint of the tab bar, which shows even one tab (`UseTabs`) | `GdipCreateFromHDC`, `GdipSetCompositingMode`, `GdipCreateSolidFill`, `GdipSetSolidFillColor`, `GdipFillRectangleI`, `GdipCreateFontFromLogfontA` (`Font(HDC, HFONT)`; `GdipCreateFontFromDC` if `GetObjectA` fails), `GdipDeleteFont`, `GdipStringFormatGetGenericDefault`, `GdipCloneStringFormat`, `GdipSetStringFormatFlags` (no wrap), `GdipSetStringFormatLineAlign` (centre), `GdipSetStringFormatTrimming` (ellipsis), `GdipSetStringFormatAlign` (right-to-left windows only), `GdipDrawString`, `GdipDeleteStringFormat`, `GdipDeleteBrush`, `GdipCreatePen2`, `GdipDrawLineI`, `GdipDeletePen` (19, with `GdipDeleteGraphics` from A) |
| C | `gui`: after each document loads, its start-page thumbnail (`ShowStartPage`) | `GdipCreateBitmapFromHBITMAP`, `GdipGetImageEncodersSize`, `GdipGetImageEncoders` (a PNG encoder entry, MIME `image/png`), `GdipSaveImageToFile`, `GdipDisposeImage` (4 new) |

Tier A alone is what `bench` needs (its rendering is MuPDF's; it prints
the times and exits). The `gui` run needs A, B and C. C's result is
ignored by SumatraPDF (`bmp.Save`'s status is not read), so a documented
failure status there would cost only the thumbnail file; a missing export
would still raise the delay-load exception. Not on the scripted paths:
image documents, e-books, the about and start pages, notifications
(shown only for errors, unsupported features or the page-info toggle),
selection and annotation drawing.

**What minwine already has.**
- `crates/gdi`: the DCs, bitmaps and DIB sections, blits, alpha
  blending, pens, brushes and shapes (aliased, as GDI draws them),
  clipping and mapping (D438), `GdiTransparentBlt` and `GdiGradientFill`
  (D737), all on the host.
- `crates/text`: LOGFONT realization, metrics, extents and text runs
  rendered as coverage masks through cosmic-text (D385, D439): the base of `DrawString`
  and `MeasureString`, whose `StringFormat` layout (alignment, line
  alignment, trimming with an ellipsis, no-wrap, ranges) is new.
- `zeno` 0.3.3 (D439): anti-aliased filling and stroking of transformed
  paths, the base of GDI+'s smoothing mode, pens and matrices.
- `zune-png` 0.5.2 (D441): PNG decoding; the pinned crate also has a PNG
  encoder (`zune_png::PngEncoder`, over `zune-inflate`'s deflate), unused
  so far, which `GdipSaveImageToFile`'s PNG encoder could use without a
  new dependency.
- Missing: the GDI+ object model (graphics state, world transforms,
  brushes, pens, string formats, fonts and families, images and
  bitmaps with their pixel formats and lock/unlock), compositing modes on
  32bpp ARGB, the codec list, and decoders for JPEG, GIF, TIFF and BMP
  (only image documents need them).

**Recommended minimal scope** (for the user's decision):
1. A new guest DLL `gdiplus.dll` (leaving `docs/absent-dlls.txt`),
   exporting tiers A, B and C: 35 functions, every other export absent
   as D735 has it. Tier A is object bookkeeping with no drawing
   (`GdiplusStartup` returning `Ok` with working `NotificationHook` and
   `NotificationUnhook`, since minwine has no GDI+ background thread);
   B is anti-aliased solid fills, a solid-brush pen's lines and one-line
   `DrawString` with ellipsis trimming on an HDC; C is PNG encoding of a
   DIB section.
2. The drawing on the host, in `crates/gdi` (or a host `gdiplus` crate
   beside it) over zeno and `crates/text`, reached through new selectors
   of the GDI bridge as gdi32's own drawing is (D438, D737), so that a GDI+
   `Graphics` on an HDC draws into the DC's own surface with its clipping
   and origin; a `Bitmap` over the caller's Scan0 buffer is written
   through guest memory.
3. Out of this scope, each `limit`ed or left absent: image decoding
   (image documents and e-books), paths and regions beyond what B uses,
   other encoders, `MeasureCharacterRanges`, metafiles. A self-checking
   case for the three tiers, and a native run to settle what Learn leaves
   open (tier C's encoder list contents, `DrawString`'s exact layout).

Options the user may weigh instead: tier A only (makes `bench` pass, the
`gui` run then stops at the first tab paint's `GdipCreateFromHDC`); or
tier C as documented failures (`GdipSaveImageToFile` answering
`NotImplemented`, no thumbnail file) if PNG encoding is to wait.

## Checks

`docs/m9-implementation-tasks.md`, Task 46's execution record (step 4),
lists the commands and their exit codes; their logs are in
`target/m9/task-46/step4/logs/`.

## Files

- `targets/<id>/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr}`.
- `sumatra-gdiplus-imports.txt`: the gdiplus.dll names in
  `SumatraPDF-3.6.1-64.exe`'s delay-import table, sorted (`llvm-readobj
  --coff-imports`).
