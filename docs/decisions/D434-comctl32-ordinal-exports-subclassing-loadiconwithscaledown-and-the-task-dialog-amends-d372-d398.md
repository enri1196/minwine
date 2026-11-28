# D434. comctl32: the ordinal exports, subclassing, LoadIconWithScaleDown and the task dialog (amends D372, D398)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D440, D441
- **Superseded by:** —

minwine's `comctl32.dll` exports, at Windows' ordinals, the seven
functions Notepad++ 8.9.9 and SumatraPDF 3.6.1 (two of D242's targets)
import by ordinal, and TaskDialog beside them: #17 InitCommonControls,
#344 TaskDialog, #345 TaskDialogIndirect, #381 LoadIconWithScaleDown,
#410 SetWindowSubclass, #411 GetWindowSubclass, #412 RemoveWindowSubclass
and #413 DefSubclassProc. They keep their names too. The subclass helpers
and LoadIconWithScaleDown follow Windows' documentation; InitCommonControls
says, as InitCommonControlsEx does, that minwine has no common-control
class yet; TaskDialogIndirect is a slice over user32's dialog manager.

**Context.**
- *What was missing.* D365 and D372 took comctl32's imports from the
  targets' import tables by name, and `exports.def` had no ordinal. Notepad++
  imports #17, #345, #381 and #410 to #413 by ordinal, SumatraPDF #345 and
  #410 to #413 (`x86_64-w64-mingw32-objdump -p` on
  `target/m9/task-22/targets/npp/x/notepad++.exe` and
  `.../sumatra/x/SumatraPDF-3.6.1-64.exe`). None of them existed, so the
  loader gave them logging thunks and InitCommonControls at Notepad++'s
  start would end the process. No other comctl32 import of the four
  targets or of `tests/corpus/bin` is by ordinal.
- *The ordinals.* The two programs' import tables give 17, 345, 381 and
  410 to 413; the Windows SDK's `comctl32.lib` puts TaskDialog at 344.
  llvm-mingw's `libcomctl32.a` (and mingw-w64's `.def`) imports these by
  name and gives no ordinal. Wine 11.22's version 6 comctl32 exports the
  same numbers (read with objdump as a cross-check only, D1); its version
  5 has 17 and 410 to 413 but no TaskDialog, TaskDialogIndirect or
  LoadIconWithScaleDown, as Windows' 5.82 has not.

**Decision: the exports.**
- The eight functions are `exports.def` lines `Name @N`, exported through
  assembly labels as oleaut32's are (D321, `docs/abi.md` "M9 COM").
- The other exports keep names only, with ordinals lld assigns (414 and
  up). No program in the target set or the corpus imports them by
  ordinal, and no list of Windows' ordinals for them is at hand. A program
  that needs one is the evidence to add it.
- TaskDialog is added beside TaskDialogIndirect: it is TaskDialogIndirect
  with its arguments in a TASKDIALOGCONFIG, and programs built with the
  SDK import it as #344. LoadIconMetric (#380) is not added: no target
  imports it.

**Decision: version 5.82.** One copy serves both versions (D372), so the
functions only version 6 has on Windows (TaskDialog, TaskDialogIndirect,
LoadIconWithScaleDown) are exported and work in a 5.82 process too. On
Windows such a process cannot import them (the loader refuses the
ordinal) and GetProcAddress answers NULL. A program that probes for them
to fall back to MessageBox gets the task dialog instead, which is better
than failing.

**Decision: InitCommonControls.** It is InitCommonControlsEx with
ICC_WIN95_CLASSES (0xFF): minwine has no class of those families yet, so
it writes the families' diagnostic line (D398, now naming its caller). It
has no result and leaves the last error alone.

**Decision: the subclass helpers.**
- *State.* A subclassed window has a header, a heap block named by its
  window property `CC32SubclassInfo`, and comctl32's master procedure as
  its window procedure, set with SetWindowLongPtrW (so the window is
  Unicode while subclassed, and the original procedure is reached with
  CallWindowProcW, which converts for an ANSI one). The header keeps its
  address; its entries are a separate block that grows.
- *The chain.* Entries are keyed by (callback, id). A new one goes on top
  and is called first; setting an installed one again changes its
  reference data, not its place. DefSubclassProc calls the next live entry
  below the current one, then the original procedure.
- *Frames.* Each message the master procedure gets opens a frame (the
  index to look below) on its stack, so a message sent during a message
  goes through the whole chain. The frame's index is put back after each
  call, so a callback that calls DefSubclassProc twice reaches the same
  next callback twice (Windows' behaviour here is not documented; Wine
  restores it too).
- *Changes during a message.* A callback removed while frames are open
  leaves a hole that is skipped and closed when the last frame ends; one
  added during a message is not called for that message.
- *Detaching.* With the last callback gone and no frame open, the original
  procedure comes back, unless another procedure was set over the master
  one; then the master procedure stays and passes messages on. After
  WM_NCDESTROY has gone through the chain, the callbacks left are dropped,
  the procedure put back and the header freed.
- *Arguments.* A NULL callback, a window that does not exist, or (Set and
  Remove) a window of another thread is FALSE: the documentation says the
  helpers cannot be used across threads. GetWindowSubclass answers 0 in
  `*pdwRefData` when it fails. DefSubclassProc outside any callback is the
  original procedure, and 0 for a window that is not subclassed.
- *Wine differs* in one case the tests check: it answers TRUE for
  SetWindowSubclass on a destroyed window. That case is in the
  self-checking case `cc_selfcheck`, not in goldens.

**Decision: LoadIconWithScaleDown.**
- *The choice.* As Windows documents: the smallest image that covers cx
  by cy, else the largest; the deepest colour among equal sizes
  (`controls::icons`, tested on the host). Wine 11.22 uses LoadImage's
  closest image instead (a 24 rather than a 48 for 32), so the case that
  checks this is self-checking (`cc_selfcheck`).
- *Sources.*
  - A module's RT_GROUP_ICON.
  - A `.ico` file, with no module and a name.
  - A system icon, with no module and an IDI_* ordinal: a new copy at cx
    by cy, not the shared icon.
  - The result is always a new icon the caller destroys.
- *PNG.* user32's CreateIconFromResourceEx does not decode PNG images yet,
  so the choice leaves them out (a 256-pixel image asked for at 64 gives
  the largest DIB, scaled up), with one diagnostic a process when a PNG
  image would have been taken.
- *Arguments.* NULL `phico` or name is E_INVALIDARG; otherwise `*phico` is
  NULL first. A size of 0 or less is 32 (SM_CXICON at 96 DPI). Errors are
  `HRESULT_FROM_WIN32(GetLastError())`: a module without the resource is
  0x80070714, a missing file 0x80070002 (as Wine answers, in the goldens).
- *Not covered by a test:* a module's own icon group. Test programs have
  no resources (guest-progs has no resource compiler step); the file path
  runs the same choice and CreateIconFromResourceEx.

**Decision: TaskDialogIndirect, the slice built.**
- *The dialog.* A modal `#32770` dialog from a template comctl32 builds,
  run by user32's DialogBoxIndirectParamW as MessageBox is (D397). Windows
  draws its own controls (DirectUI); minwine uses standard ones, laid out
  at WM_INITDIALOG:
  - the main icon (TD_WARNING_ICON, TD_ERROR_ICON and
    TD_INFORMATION_ICON as the system icons, a handle under
    TDF_USE_HICON_MAIN, or a resource);
  - the main instruction (a third larger, in blue), the content, the
    expanded information;
  - radio buttons, the verification check box;
  - push buttons, custom ones first and then the common ones (OK, Yes,
    No, Retry, Cancel, Close), right-aligned in a row;
  - the footer.
- *Text.* Strings may be resource ids of hInstance. With no title the
  caption is the program's file name. The text width is cxWidth when
  given, else the widest line between 260 and 460 pixels. Control ids are
  comctl32's own, mapped to the caller's button ids.
- *Rules.*
  - No button at all gives an OK button.
  - The default button is nDefaultButton when it is a button, else the
    first.
  - The default radio button is nDefaultRadioButton when it is one, else
    the first unless TDF_NO_DEFAULT_RADIO_BUTTON. An explicit default is
    selected even under that flag, as Wine does.
  - The dialog can be cancelled (Escape, Alt+F4, the close box, as a click
    of IDCANCEL) with a Cancel button or TDF_ALLOW_DIALOG_CANCELLATION;
    otherwise the close command is greyed.
- *Notifications.*
  - TDN_DIALOG_CONSTRUCTED, then TDN_CREATED, before the dialog shows.
  - TDN_RADIO_BUTTON_CLICKED for the default radio button right after
    TDN_CREATED, as Wine 11.22 does, unless the dialog has ended or another
    radio button was chosen. Wine sends it even after the dialog has ended
    and resets the result to the default; minwine keeps the radio button
    chosen. No native run settles the order, and the case does not check
    it.
  - TDN_BUTTON_CLICKED, where only S_FALSE keeps the dialog open
    (Windows' documentation).
  - TDN_RADIO_BUTTON_CLICKED, TDN_VERIFICATION_CLICKED.
  - TDN_TIMER every 200 ms under TDF_CALLBACK_TIMER, with the time since
    creation or since the callback last answered S_FALSE.
  - TDN_HELP on WM_HELP, and TDN_DESTROYED at WM_DESTROY.
- *Messages.* TDM_CLICK_BUTTON, TDM_CLICK_RADIO_BUTTON,
  TDM_CLICK_VERIFICATION, TDM_ENABLE_BUTTON, TDM_ENABLE_RADIO_BUTTON,
  TDM_SET_ELEMENT_TEXT (laid out again), TDM_UPDATE_ELEMENT_TEXT and
  TDM_UPDATE_ICON for the main icon. A click of an id that is no button
  of the dialog, or of a disabled button, does nothing.
- *Results.* S_OK with the button, the radio button (0 for none) and the
  check box. A NULL configuration, a cbSize other than 160 (x64's packed
  TASKDIALOGCONFIG), or a count with no array is E_INVALIDARG with the
  outputs untouched.

**Decision: what is left of the task dialog.** Each of these writes one
diagnostic line a process when a program uses it:
- progress bars (TDF_SHOW_PROGRESS_BAR, the marquee, TDM_SET_PROGRESS_*):
  minwine has no progress control (D372);
- hyperlinks (TDF_ENABLE_HYPERLINKS): the text shows with the `<a>` markup
  left out, and TDN_HYPERLINK_CLICKED never comes;
- the expando button: the expanded information always shows, and
  TDN_EXPANDO_BUTTON_CLICKED never comes;
- page navigation (TDM_NAVIGATE_PAGE, TDN_NAVIGATED);
- the footer icon, the shield icon and TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE.

Command links (TDF_USE_COMMAND_LINKS) are push buttons, one a row,
labelled with their first line. The row is listed `partial` in
`api/status.txt`.

**Tests.**
- *The program.* `tests/guest-progs/cc_ordinals_v6.c` imports the eight
  functions by ordinal through `tests/guest-progs/comctl32_ord.def`
  (`NONAME`, checked with objdump). `cc_ordinals.exe` runs it under an
  external Common-Controls 6 manifest it writes, as the targets have one.
- *`cc_ordinals`* has goldens from Wine. The oracle runs Wine without a
  display, so the subclass checks use message-only windows. minwine has
  none yet (D420), so there the program falls back to hidden top-level
  windows, and the case needs a display.
- *`cc_selfcheck` and `cc_taskdialog`* are self-checking (D49): the first
  for what Wine does otherwise, the second because the dialog is a window
  the oracle's Wine cannot make. Their expected values are Windows'
  documentation, with no native run yet. Run under Wine 11.22 with a
  display, `cc_taskdialog` fails only on the radio button order above, and
  `cc_selfcheck` only on the scale-down choice and the destroyed window.

**Amends D372 and D398:** comctl32's exports (ordinals, eight functions,
the 5.82 rule above) and InitCommonControlsEx's diagnostic naming its
caller. Their other rules stand.

**Rules out:**
- stub exports for these functions;
- a second comctl32 copy for version 6 only;
- Wine's or ReactOS's comctl32 code (D1).
