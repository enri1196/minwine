# D372. M9 Task 26: the comctl32 guest DLL, image lists and the common-control versions

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D398, D434, D440
- **Superseded by:** —

**Context.** D365 adds a `comctl32.dll` guest DLL at preferred base
`0x3FF8_1100_0000` with the functions the targets import:
`InitCommonControlsEx`, `CreatePropertySheetPageW`, sixteen `ImageList_*`
functions, and `_TrackMouseEvent` as a forwarder once Task 28 has
`TrackMouseEvent`. Native run r3 of `m9_focus_probe` (run 44389690549)
loaded version 5 (`System32\comctl32.dll`) and version 6 (through an
activation context with a Common-Controls 6.0 manifest) and ran the same
`cc-*` lines in both.

**Decision.**
- *One DLL, two behaviours.* minwine ships one `comctl32.dll`. It behaves as
  version 6 (DllGetVersion 6.16) for a process whose manifest depends on
  `Microsoft.Windows.Common-Controls` 6.0.0.0, as the targets' manifests do
  (read with the DPI settings at process start, D339), and as version 5
  (5.82) otherwise; the differences r3 shows follow that choice (the image
  layout below, InitCommonControlsEx's error). A process that activates a
  version 6 context at run time without a manifest gets version 5: minwine
  loads one copy per process, and the diagnostics say so.
- *InitCommonControlsEx* checks `dwSize` (anything but 8 fails with no error,
  `cc-init-bad-size 0 12345`), registers the window classes of each family
  asked for that minwine implements, and returns TRUE when all of them
  registered or were already registered (version 6 leaves
  ERROR_CLASS_ALREADY_EXISTS, 1410, as r3 does), and accepts unknown bits
  (`cc-init-unknown-class 1`). *This task implements no common-control
  window class* (D365's scope is the imported functions); a family that
  has no implementation makes InitCommonControlsEx return FALSE with
  ERROR_NOT_SUPPORTED and a diagnostic naming the family, so a program that
  checks sees it and CreateWindowEx of such a class fails with
  ERROR_CANNOT_FIND_WND_CLASS (1407). Which classes the targets need is
  recorded when they reach them (Task 47).
- *Image lists* are guest objects in comctl32 built on gdi32: one image
  bitmap and one mask bitmap (ILC_MASK), with ILC_COLOR* depths. Images sit
  in a grid: version 5 in one row (image 1 at (16, 0) for 16-pixel images,
  `cc-il-imageinfo-rect 16,0,32,16`), version 6 in one column (image 1 at
  (0, 16)). ImageList_Add adds as many images as the bitmap is wide
  (`cc-il-add-two-wide`, first index 0), AddMasked makes the mask from the
  colour, ReplaceIcon with -1 appends and returns the new index, an index
  out of range returns -1; GetIcon makes an icon object (D369) of the image
  size with hot spot at its centre (`cc-il-geticon-info`); SetIconSize
  empties the list; Remove(-1) empties it; Draw uses the mask with ILD_*
  styles; a bad index or list answers FALSE with no error, Destroy(NULL)
  FALSE, a zero size at creation 0. The drag functions (BeginDrag,
  DragEnter, DragMove, DragShowNolock, EndDrag) keep one drag image per
  process, drawn into the window it was entered for over a saved copy of
  the area it covers, which is put back when it moves or hides (DragMove
  after EndDrag is FALSE).
- *CreatePropertySheetPageW* copies the PROPSHEETPAGEW (sizes of the V1 to
  V4 forms; any other size fails, `cc-psp-create-bad-size 0`), calls its
  PSPCB_ADDREF callback when PSP_USECALLBACK asks, and returns a page
  handle; DestroyPropertySheetPage calls PSPCB_RELEASE and frees it. The
  property sheet itself (PropertySheetW) is not imported by the targets and
  is not added.
- *_TrackMouseEvent* is exported only once Task 28 implements
  `TrackMouseEvent`, as a forwarder to it; until then the import keeps its
  logging thunk (D365).
- The DLL follows the guest DLL rules: no_std Rust, `unsafe` only in
  `ptr.rs` and `imports.rs`, its base and size recorded in `docs/abi.md`.

**Rules out:** registering a common-control class whose window procedure
is a stub; Wine or ReactOS comctl32 code (D1); two comctl32 copies in one
process.
