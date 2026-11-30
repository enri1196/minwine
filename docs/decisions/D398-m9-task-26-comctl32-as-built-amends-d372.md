# D398. M9 Task 26: comctl32 as built (amends D372)

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D434, D598
- **Superseded by:** —

**Context.** Slice 7e builds D372's `comctl32.dll`. Compared with native
run r3 (run 44389690549), the `cc-*` lines of `m9_focus_probe` match, apart
from the differences D372 planned (listed at the end). A program with a
Common-Controls 6 manifest gets version 6, and a demo drew a masked image
list, its masks and a moving drag image.

**Decision: the DLL.**
- *Where it is.* A guest DLL at `0x3FF8_1100_0000`, importing from ntdll,
  kernelbase, user32 and gdi32. It exports:
  - InitCommonControlsEx and DllGetVersion;
  - the sixteen ImageList functions the targets import, and
    ImageList_GetImageCount;
  - CreatePropertySheetPageW and DestroyPropertySheetPage.
- *The version.* The DLL reads the process's own context
  (`PEB.ActivationContextData`, D314). A Common-Controls assembly of
  version 6 there makes it version 6; otherwise it is version 5. The
  answer is kept for the process.
- *DllGetVersion* answers 6.16 or 5.82, build 19041, DLLVER_PLATFORM_NT.
  A DLLVERSIONINFO2 also gets its packed version. Another size is
  E_INVALIDARG.
- *Rules on the host.* `controls::imagelist` holds the grid, growth,
  indexes, page sizes and the colour key, tested with r3's values.

**Decision: the diagnostics.** They are `MinwineLog` lines, which D66
caps at 64 a process.
- *Families with no classes.* InitCommonControlsEx writes one line per
  call, naming the families not named before. D372 had one per family.
- *An activated context.* When comctl32 runs under a context of the
  program's own that redirects it, and the process has no Common-Controls
  6 manifest, one line says so. The check runs at load and at the first
  DllGetVersion, InitCommonControlsEx or ImageList_Create: a program that
  loads comctl32 before activating its context reaches the same module
  without a new DLL_PROCESS_ATTACH (the probe's `cc-v6 same-as-v5`).

**Decision: image lists.**
- *Storage.*
  - A list is a heap block of state words. Its handle is valid while a
    table of live handles holds it, so a stale or foreign handle answers
    FALSE rather than faulting.
  - Its images are a top-down 32-bit DIB section, and its mask a 1-bit
    section with a black and white palette under ILC_MASK.
  - Images are 32 bits per pixel whatever ILC_COLOR* asks.
  - Version 5 lays the images out in one row, version 6 in one column.
  - The bitmaps grow by cGrow images.
- *Putting images in.*
  - Bitmaps and icons come into a cell through BitBlt and DrawIconEx.
  - Masks, the colour key and the blackening of masked pixels are worked
    on in the sections' memory. gdi's colour-to-monochrome conversion
    does not follow the source DC's background colour, so AddMasked does
    not rely on it.
- *Drawing.* ILD_NORMAL with a mask is SRCAND, then SRCPAINT. ILD_MASK
  draws the mask alone, and ILD_IMAGE the image alone. The blending,
  selection and overlay styles are not applied.
- *Last errors as r3 shows them.* ImageList_Add and every
  ImageList_ReplaceIcon end with ERROR_INVALID_HANDLE, even an
  out-of-range index (`cc-il-add-two-wide 0 6`, `cc-il-replaceicon-* 6`).
  ImageList_AddMasked and the others keep the caller's error. The cause
  is inside Windows' comctl32; minwine reproduces the observation.
- *Drag images.*
  - BeginDrag copies the image into a one-image list of the DLL's.
  - DragEnter draws it in the window's DC at window coordinates, over a
    saved copy of the pixels it covers.
  - DragMove and DragShowNolock put those pixels back and draw again.
  - DragEnter with no window (the screen) is FALSE with
    ERROR_NOT_SUPPORTED: gdi has no screen surface.

**Decision: property sheet pages.**
- *Creating one.* The page is a copy, of its V1 to V4 size, after an
  8-byte header, and the handle is the copy.
  - The title and header strings are copied when their flags ask and
    they are not resource ids.
  - PSP_USEREFPARENT counts on; PSP_USECALLBACK gets PSPCB_ADDREF.
- *Destroying one* gives PSPCB_RELEASE, the parent's count back, and
  frees the copy.

**Decision: a blit reading a child window's DC** (with D397's).
- *The bug.* A BitBlt or StretchBlt whose source was a window DC with an
  origin in its frame (a child, or a top-level window's whole-window DC)
  read the frame at the DC's own coordinates. It moved the destination
  area instead of the source.
- *What it broke.* ImageList_DragEnter saved nothing, and the drag left a
  black square where it started.
- *The fix.* gdi now moves the plan's source coordinates by the source
  DC's origin (`Plan::source_moved`). A host test covers it
  (`a_blit_from_a_child_dc_reads_at_the_childs_origin`).

**Decision: the ledger.**
- *Tier.* comctl32 is `later` (`api/scope.txt`).
- *Task 26's rows.* The 18 functions the targets import, other than
  `_TrackMouseEvent`, are Task 26's, M9-bounded like `DoDragDrop`.
- *`_TrackMouseEvent`* is Task 28's: D372 makes it a forwarder to Task
  28's TrackMouseEvent.
- *Task 41's rows.* `GetMUILanguage` and `InitMUILanguage` fall to Task 41
  by its rule for UI-language names.
- *The rest* is post-M9.

**Differences kept** (as D372 planned):
- `cc-v6`, `cc-v6-version` and `cc-v6-button-class`: one copy per process,
  so the probe's run-time version 6 context gets version 5;
- `cc-init` and `cc-class-*`: no common-control window class yet;
- `cc-trackmouseevent-query`: no `_TrackMouseEvent` until Task 28.

**Amends D372** (the diagnostics' form, the ImageList details above, the
image depth and the ledger rows).
