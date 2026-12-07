# M9 Task 46 follow-up: GDI+ for SumatraPDF 3.6.1 (D744)

Runs of 2026-12-07 (UTC), on `master` at `beb4c1c0` with this
follow-up's working tree (each run's `metadata.json` names the commit and
the hash of the worktree's diff of tracked files). D744 records gdiplus.dll's
35 functions and, in §9, gdi32's CreateDIBSection over a file mapping.
Targets were run with `cargo xtask targets run sumatrapdf --engine
minwine` (the release engine, D741; D733's owned headless sway, null audio
drivers), each from fresh staging, after `cargo xtask guest-dlls
--release` and `cargo build --release -p cli`. Each copied run has its
`metadata.json`, `result.json` and each run's `stdout` and `stderr`,
unedited, under `targets/sumatrapdf/<run>/`.

## Rounds

| Round | Run | Stop before | Implemented | Result |
|---|---|---|---|---|
| 0 | step 4's `20261207T142145Z-minwine` | `GdiplusStartup` looked up in the absent gdiplus.dll | gdiplus.dll's 35 functions (D744 §1 to §7) | both runs exit 1 at start-up |
| 1 | `20261207T155008Z-minwine` | `bench`: "Error: failed to render page 1" to 3 (no `pagerender` line); `gui`: after `LoadArgs`, the crash handler starts (exit 127) | CreateDIBSection over a file mapping (D744 §9) | `bench` fails one check (`pagerender`), `gui` fails |
| 2 | `20261207T155654Z-minwine` (diagnostic build) | `gui`: after `LoadDocument`, `gdiplus.dll!GdipCreatePen1` is not found and the delay-load helper raises 0xC06D007F | nothing: outside the 35 (below) | `bench` **passes**; `gui` fails |
| final | `20261207T160205Z-minwine`, `20261207T160617Z-minwine` | as round 2 | (no diagnostics) | `bench` **passes**; `gui` fails |

Rounds 1 and 2 needed diagnostics that minwine does not log in a normal
build; two temporary changes, not committed, were made for them:
- `20261207T155137Z-minwine` (round 1 again): ntdll logged every
  dispatched exception (`unhandled exception ...` lines then mean
  first-chance): the first is `0xC0000005 at 0x1401BCD02`, a store into
  the pixels of a DIB section whose `*ppvBits` was NULL. The code before
  it (SumatraPDF's executable, read with `llvm-objdump`) calls
  `CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0,
  size, NULL)` and `CreateDIBSection(NULL, bmi, DIB_RGB_COLORS, &bits,
  section, 0)` and does not check either result; D335 answered
  `hSection` with ERROR_NOT_SUPPORTED.
- `20261207T155654Z-minwine` and `20261207T155828Z-minwine`: the
  runtime also logged a failed `GetProcAddress` in gdiplus.dll
  (`TEMPDEBUG gdiplus.dll!GdipCreatePen1 not found`), and ntdll the
  executable's return addresses on the faulting stack; the first,
  `0x1401424DE`, follows the call at `0x1401424D8` through gdiplus's
  delay-load IAT slot of `GdipCreatePen1`.

## The bench run passes

From round 2 on, `bench` passes every check: page count 3, three
`pageload` and three `pagerender` lines, `Finished (in 8.81 ms):
fixture-a.pdf`, exit 1 (`20261207T160617Z-minwine`; the four runs after
the fix agree). Its stderr has only comctl32's line for the classes not
built yet.

## Where the GUI run stops: GdipCreatePen1, outside the 35

The function calling `GdipCreatePen1` (around `0x1401424D8`) references
the window class name `CustomCaption`, the strings `ColorizationColor`
and `Software\Microsoft\Windows\DWM`: it is `src/Caption.cpp` (tag
`3.6.1rel`), SumatraPDF's custom caption, which holds the tab bar in the
title bar. Its `DrawCaptionButton` draws the `CB_MENU` (hamburger)
button's three lines in every state with `Pen pen(color, width)` (the
`gdiplus.h` constructor from a `Color`, which calls `GdipCreatePen1`) and
`gfx.DrawLine` (DrawLineI). The step 4 analysis listed only
`GdipCreatePen2` (`Pen(&brush, width)`, the tab bar's close cross); the
caption's pen was missed. The other gdiplus calls in that function, by the
executable's call sites next to it, are all among the 35
(`GdipCreateFromHDC`, `GdipCreateSolidFill`, `GdipFillRectangleI`,
`GdipDrawLineI`, `GdipDeletePen`, `GdipDeleteBrush`,
`GdipDeleteGraphics`).

`GdipCreatePen1` is called from eight more places in the executable. By
the gdiplus calls next to each (a static reading, not observed), the ones
a further run could reach call, besides functions among the 35:
- `0x1401D197D` (`src/wingui/Wnd.cpp` `DrawCloseButton`, the sidebar's
  and notifications' close button): `GdipScaleWorldTransform`,
  `GdipTranslateWorldTransform`, `GdipFillEllipseI`,
  `GdipSetCompositingQuality`, `GdipSetSmoothingMode`, `GdipSetPageUnit`;
- `0x14013E6D3` and `0x14013E778` (`src/Canvas.cpp`
  `PaintCurrentEditAnnotationMark`, only with an annotation selected):
  `GdipCreateHatchBrush`, `GdipDrawRectangleI`, `GdipSetPenDashStyle`;
- `0x14018D2E9`: `GdipDrawRectangleI`;
- `0x14019A9B7`: paths (`GdipCreatePath`, `GdipAddPathRectangleI`,
  `GdipDrawPath`, `GdipFillPath`, `GdipWindingModeOutline`);
- `0x1401813E1`, `0x140181760`: `GdipDrawImageRectRect`,
  `GdipDrawLine`, `GdipGetImageWidth`, `GdipGetImageHeight`.

This is a tier conflict (the user's 2026-12-07 decision is the 35
functions, every other export absent), so the loop stops here for the
user's decision. The smallest step is `GdipCreatePen1` alone (a pen from
an ARGB colour, a width and a unit: the same object as `GdipCreatePen2`'s),
after which the next stop is unknown until a run.

**A diagnostic gap.** With gdiplus.dll present, a lookup of one of its
absent exports is not named in the log (D735's line covers absent DLLs
only), so a run shows only `unhandled exception 0xC06D007F at
0x3FF801019AEB` (kernelbase's RaiseException); the temporary build above
named it. A line for any failed lookup in a partly implemented DLL
(gdiplus, wininet, crypt32, wintrust, ...) would need its own decision.

## Native runs

None was made (none is authorised). A run on Windows would settle D744's
inferred rules: the encoder list's strings, flags and order and the
PNG's chunks and colour types; GdipDrawString's padding, line height and
pixel placement; the aliased fill and line pixels; SourceCopy's edge
pixels; the statuses of NULL and wrong-kind objects, GdipCreateFromHDC
of NULL, CreatePen2's units, GdiplusStartup's version 2 and repeated
start-ups; and CreateDIBSection's error for an unmappable section or a
misaligned offset.

## Checks

| Command | Exit |
|---|---|
| `cargo fmt --all`, and with `--manifest-path guest-dlls/Cargo.toml` | 0, 0 |
| `cargo clippy -p gdi -p gdiplus -p nt-types -p runtime -p xtask --all-targets -- -D warnings` | 0 |
| `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p gdiplus -p gdi32 -p guest-common -- -D warnings` | 0 |
| `cargo test -p gdi -p gdiplus -p nt-types -p runtime -p xtask` | 0 |
| `cargo xtask guest-dlls`, `check-guest-binaries`, `check-guest-unsafe` | 0, 0, 0 |
| `cargo xtask check-lints` | 0 |
| `cargo xtask api-status --check --strict` | 0 |
| `cargo xtask decisions --check` | 0 |
| `cargo xtask conformance gdi_draw gdi_draw_selfcheck gdi_display gdi_glyph gdi_glyph_selfcheck t46_dlls t46_step2 t46_trust t46_gdiplus png_icons png_icons_oracle m9_gdi` | 0 (all ok) |
| `cargo xtask conformance --repeat 3 t46_gdiplus` | 0 |

## Files

- `targets/sumatrapdf/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr}`.
