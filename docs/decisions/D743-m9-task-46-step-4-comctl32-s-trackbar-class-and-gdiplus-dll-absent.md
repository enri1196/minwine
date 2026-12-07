# D743. M9 Task 46 step 4: comctl32's trackbar class, and gdiplus.dll absent (amends D440, D735)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D744
- **Superseded by:** —

**Decision.** comctl32 gains the `msctls_trackbar32` window class, in
D440's style: registered with ICC_BAR_CLASSES (and by
InitCommonControls) as an application global class, with the documented
TBM_* messages, TBS_* styles, WM_HSCROLL/WM_VSCROLL notifications with the
TB_* codes, NM_CUSTOMDRAW, TRBN_THUMBPOSCHANGING, NM_RELEASEDCAPTURE,
keyboard and mouse interaction and the classic look. And `gdiplus.dll`
joins D735's absent-DLL list, so that SumatraPDF's delay-loaded GDI+
calls are named in the run's log instead of failing on a missing file.
Both decided by the user on 2026-12-07 after Task 46 step 3: the
trackbar to be implemented now; GDI+ to be made absent first, SumatraPDF
run, and the GDI+ scope analysed without implementing any of it (the
analysis is in `docs/m9-evidence/task46-step4/README.md`; the user decides
the scope next).

Sources. "doc" means a Microsoft Learn page, read from the
MicrosoftDocs `win32` repository on 2026-12-07 (`desktop-src/Controls`:
"About Trackbar Controls", "Trackbar Control Styles", each TBM_* page,
WM_HSCROLL (trackbar), NM_CUSTOMDRAW (trackbar), NM_RELEASEDCAPTURE
(trackbar), TRBN_THUMBPOSCHANGING). "inferred" means minwine's choice where
Learn is silent and no native run has shown Windows' answer; each is
listed so that a run can check it. No Wine or ReactOS code was read. No
native run was made (none is authorised for this step).

## What stopped Notepad++

Task 46 step 3 (D740, round 8) found that Notepad++ 8.9.9's Find dialog
template has an `msctls_trackbar32` control (its transparency slider,
`IDC_PERCENTAGE_SLIDER`), which minwine's comctl32 did not register, so
`CreateDialogParam` failed, Notepad++ threw, recovered and exited 70.

What Notepad++ uses, read from its source at tag v8.9.9:
- Styles: the Find dialog's slider is `TBS_BOTH | TBS_NOTICKS |
  TBS_TRANSPARENTBKGND | WS_TABSTOP` (`FindReplaceDlg.rc`); the
  preference dialog's seven sliders add `TBS_AUTOTICKS`
  (`preference.rc`).
- Messages: `TBM_SETRANGE` (20 to 200), `TBM_SETPOS`, `TBM_GETPOS`
  (`FindReplaceDlg.cpp`, `WordStyleDlg.cpp`, `UserDefineDialog.cpp`);
  `TBM_SETRANGEMIN`, `TBM_SETRANGEMAX`, `TBM_SETPAGESIZE`
  (`preferenceDlg.cpp`).
- Notifications: `WM_HSCROLL` whose lParam is the slider, then
  `TBM_GETPOS` (all of them).
- Custom draw: its dark mode answers `NM_CUSTOMDRAW`'s `CDDS_PREPAINT`
  with `CDRF_NOTIFYITEMDRAW` and paints `TBCD_THUMB` (checking
  `CDIS_SELECTED` and `IsWindowEnabled`) and `TBCD_CHANNEL` itself with
  `CDRF_SKIPDEFAULT` (`NppDarkMode.cpp`). In the light mode the script
  runs in, it answers `CDRF_DODEFAULT`.

## The class

Registration (amends D440). ICC_BAR_CLASSES registers the toolbar, the
status bar, the tooltip and now the trackbar, so InitCommonControlsEx
with ICC_BAR_CLASSES is TRUE; InitCommonControls registers it too (it is
an ICC_WIN95_CLASSES family's). CS_GLOBALCLASS, comctl32's instance, 8
window extra bytes and the block of D440. The logic is pure and
host-tested in `crates/controls` (`trackbar`), the window procedure and
drawing in `guest-dlls/comctl32/src/trackbar.rs`.

State and messages (doc unless marked):
- The range is 0 to 100 at creation (inferred: Learn's WM_CREATE row
  says "default values" without naming them), the line size 1 (doc), the
  tick frequency 1 (doc, TBM_SETTICFREQ), the position 0.
- The page size is a fifth of the range (inferred; Learn does not give the
  default), at least 1, computed again when the range changes; a
  TBM_SETPAGESIZE value holds until the next range change (inferred).
- TBM_SETRANGE (LOWORD the minimum, HIWORD the maximum, as unsigned
  16-bit values), TBM_SETRANGEMIN and TBM_SETRANGEMAX (32-bit) clamp the
  position into the new range (doc); a minimum above the maximum is kept
  as given (inferred). wParam TRUE redraws.
- TBM_SETPOS clamps to the range and sends nothing (doc: only
  TBM_SETPOSNOTIFY notifies); wParam FALSE still sets the value (doc).
  TBM_SETPOSNOTIFY sets it the same way and then sends WM_HSCROLL or
  WM_VSCROLL with TB_THUMBPOSITION and the position (doc for the message;
  the code is inferred). TBM_GETPOS, TBM_GETRANGEMIN, TBM_GETRANGEMAX.
- TBM_SETLINESIZE and TBM_SETPAGESIZE answer the previous value (doc);
  their Get forms.
- Tick marks (doc: "About Trackbar Controls", TBM_GETNUMTICS,
  TBM_GETPTICS, TBM_GETTICPOS): the trackbar keeps an array of the tick
  marks other than the first and last. TBM_SETTIC appends a position
  inside the range and answers TRUE, FALSE outside it (inferred); under
  TBS_AUTOTICKS the array is filled with min + k * frequency for each k
  that stays strictly between the minimum and the maximum, when the
  trackbar is created, the range changes or TBM_SETTICFREQ is sent
  (replacing the array; inferred: Learn's TBM_GETTICPOS illustration
  numbers the interior marks of 0..9 as 1..8). TBM_SETTICFREQ without
  TBS_AUTOTICKS is ignored (doc: "must have TBS_AUTOTICKS"; a frequency
  of 0 or less leaves no automatic marks, inferred). TBM_GETNUMTICS is 0
  under TBS_NOTICKS, else the array's length plus 2 (doc; Learn's
  formula "(max - min) / frequency + 2" counts the maximum once more
  when the frequency divides the range: the illustration is followed,
  inferred). TBM_GETTIC and TBM_GETTICPOS answer -1 for an index outside
  the array (doc). TBM_GETPTICS answers the array's address, valid until
  the marks change (doc), NULL when it is empty (inferred).
  TBM_CLEARTICS empties it (doc). At most 65,536 automatic marks are
  kept (`limit trackbar-tics`).
- The selection (doc): TBM_SETSEL, TBM_SETSELSTART and TBM_SETSELEND are
  ignored without TBS_ENABLESELRANGE; TBM_GETSELSTART and TBM_GETSELEND;
  TBM_CLEARSEL sets both to 0 (inferred) and redraws under wParam.
- TBM_GETTHUMBRECT and TBM_GETCHANNELRECT write client rectangles (doc).
  TBM_SETTHUMBLENGTH is ignored without TBS_FIXEDLENGTH (doc);
  TBM_GETTHUMBLENGTH answers the slider's length across the channel.
- Tooltips: TBS_TOOLTIPS makes the trackbar's own tooltip at creation
  (doc); while the slider is dragged it is a tracking tip showing the
  position beside the slider, on TBM_SETTIPSIDE's side (TBTS_TOP for a
  horizontal trackbar, TBTS_LEFT for a vertical one by default,
  inferred). TBM_SETTIPSIDE answers the previous side (doc).
  TBM_SETTOOLTIPS replaces the tooltip; TBM_GETTOOLTIPS answers NULL
  without TBS_TOOLTIPS (doc).
- Buddies (doc): TBM_SETBUDDY (wParam TRUE: left or above; FALSE: right
  or below) answers the previous buddy and TBM_GETBUDDY the current one.
  A buddy is moved beside the trackbar, centred on it across the
  channel's direction (inferred), when it is set and when the trackbar is
  sized.
- CCM_SETUNICODEFORMAT, CCM_GETUNICODEFORMAT (TBM_*UNICODEFORMAT) and
  CCM_GETVERSION as D440's classes answer them.

Notifications (doc: "Trackbar Notification Messages" and WM_HSCROLL
(trackbar)): WM_HSCROLL from a horizontal trackbar, WM_VSCROLL from a
TBS_VERT one, to the CREATESTRUCT parent, LOWORD(wParam) the code,
HIWORD the position for TB_THUMBTRACK and TB_THUMBPOSITION and 0
otherwise, lParam the trackbar.
- Keys (WM_KEYDOWN): VK_LEFT and VK_UP send TB_LINEUP (the position less
  the line size), VK_RIGHT and VK_DOWN TB_LINEDOWN, VK_PRIOR TB_PAGEUP,
  VK_NEXT TB_PAGEDOWN, VK_HOME TB_TOP (the minimum) and VK_END TB_BOTTOM
  (the maximum); under TBS_DOWNISLEFT VK_DOWN moves as VK_LEFT does and
  VK_UP as VK_RIGHT (doc, "down equal left and up equal right"). The
  position is clamped and the code is sent even when it does not move
  (inferred). WM_KEYUP of one of these keys sends TB_ENDTRACK (doc).
  WM_GETDLGCODE answers DLGC_WANTARROWS (doc).
- The mouse: a press sets the focus and the capture (doc). On the slider
  it starts a drag: each move to a new position sends TB_THUMBTRACK with
  it; the release sends TB_THUMBPOSITION and then TB_ENDTRACK (doc).
  Elsewhere in the client, before or after the slider along the channel,
  it sends TB_PAGEUP or TB_PAGEDOWN and moves a page, and repeats every
  100 ms while the button is held and the slider has not reached the
  cursor (doc: "sets a timer"; the interval and the stopping rule
  inferred); the release sends TB_ENDTRACK. Losing the capture
  (WM_CAPTURECHANGED) ends the same way (doc). The capture's release
  sends NM_RELEASEDCAPTURE after TB_ENDTRACK (doc for the notification,
  the order inferred). A disabled trackbar takes no keys or presses; a
  TBS_NOTHUMB one has no slider to drag, so a press pages (inferred).
- TBS_NOTIFYBEFOREMOVE (doc): before each move the user causes,
  TRBN_THUMBPOSCHANGING with NMTRBTHUMBPOSCHANGING (the new position and
  the TB_* code as nReason); a nonzero answer leaves the slider where it
  is, and then no WM_HSCROLL/WM_VSCROLL is sent for that move (inferred).
- TBS_REVERSED changes nothing (doc).

Drawing (the classic look; metrics inferred, no test checks them):
- The background: under TBS_TRANSPARENTBKGND the parent paints it
  through WM_PRINTCLIENT (doc; ctl.rs' `parent_background`, as
  D440's transparent toolbar); otherwise the parent is asked with
  WM_CTLCOLORSTATIC and its brush is used, the button face when it
  answers 0 (inferred: Learn says only "the current background colour").
- NM_CUSTOMDRAW (doc for the stages and item values): CDDS_PREPAINT for
  the client; under CDRF_NOTIFYITEMDRAW, CDDS_ITEMPREPAINT and (when
  asked) CDDS_ITEMPOSTPAINT for TBCD_CHANNEL, TBCD_TICS (unless
  TBS_NOTICKS) and TBCD_THUMB (unless TBS_NOTHUMB), in that order
  (inferred), each with its rectangle; the thumb's uItemState has
  CDIS_SELECTED while it is dragged, CDIS_DISABLED when the window is
  disabled and CDIS_FOCUS when it has the focus (inferred); CDRF_SKIPDEFAULT skips an item; CDDS_POSTPAINT when asked.
- The channel is a 4-pixel sunken groove from 8 pixels inside each end,
  its inside the highlight colour, with the selection range in the
  selection colour under TBS_ENABLESELRANGE. The slider is 11 pixels along
  the channel and at most 20 across it, the button face with a raised
  edge; it points toward its tick marks (down by default, up under
  TBS_TOP, right, or left under TBS_LEFT) unless TBS_BOTH. Tick marks are
  3-pixel lines on their side or sides, the first and last always; the
  selection's ends are small triangles under TBS_ENABLESELRANGE (doc).
  A focused trackbar has a focus rectangle.

Declared limits (no diagnostic unless named):
- `trackbar-tics`: at most 65,536 automatic tick marks.
- No themed drawing (D437), no hot tracking of the slider.
- WM_WININICHANGE does not recompute the slider's size (its size is fixed).
- A vertical trackbar is the horizontal layout turned through 90
  degrees: its minimum at the top.

## gdiplus.dll absent (amends D735)

`gdiplus.dll` is added to `docs/absent-dlls.txt`, with `tier gdiplus.dll
later` and a `plan gdiplus.dll * later` line in `api/scope.txt` and a
rule `absent-gdiplus` (owner POST, family `absent-dll`) in
`docs/m9-scope-rules.tsv`, as D735 does for each entry. D735 left
SumatraPDF's delay-loaded gdiplus off the list because a delay load does
not block loading; the user's 2026-12-07 decision adds it so that the
delay-load helper's `GetProcAddress` lookups are named by D735's log
line. No GDI+ function is implemented or stubbed.

## Where the programs end

The runs are in `docs/m9-evidence/task46-step4/README.md`.
- **Notepad++ 8.9.9** passes its script with the trackbar, in the first
  round: the Find dialog opens and finds the fixed string, the first
  instance exits 0, and three runs from fresh staging pass every check.
  None hung in DLL detach (step 3's two hangs followed exit 70's recovery
  in debug builds; that path no longer runs, and the hang was not
  reproduced).
- **SumatraPDF 3.6.1** with gdiplus.dll absent: both runs log
  `gdiplus.dll!GdiplusStartup was looked up in an absent DLL (D735): not
  found`, the first and only GDI+ lookup, and end with exit 1 through
  their crash handler. GDI+ is required at start-up (no fallback); the
  evidence README scopes the 35 functions the scripted paths reach, for
  the user's decision.
- **Chocolate Doom** still passes (219 realtics).

## What this rules out

Success stubs for any trackbar message or any GDI+ function. Wine's or
ReactOS's comctl32 code. Themed drawing before visual styles exist
(D437). Treating gdiplus.dll's entry as scope: the user decides GDI+'s
scope from the step 4 analysis.
