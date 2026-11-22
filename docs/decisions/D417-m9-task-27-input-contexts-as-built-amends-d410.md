# D417. M9 Task 27: input contexts as built (amends D410)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** D410's input contexts, the imm32 DLL and DefWindowProc's IME
messages are built as below. The rules are the `imm-*` and `dp-ime*` lines
of `m9_keyboard_probe` runs r2 and r3
(`docs/m9-evidence/task27-keyboard-probe-r2-windows`, run 45009912990;
`-r3-windows`, run 45013710640), which agree apart from the runner's
noise: pointer values, a thread message `thr.0xc04e`/`0xc05d`, and
WM_IME_NOTIFY(IMN_PRIVATE, 0xF), which Windows' text services send and
minwine does not (D410's differences). Composition from SDL, text input
and the candidate area (D410) come in a later slice and are not decided
here.

**Decision: the last error** (r3 `imm-*`, each line `value error` after
SetLastError(12345)). D410 left it "as the runs show". The lines show
this pattern:
- An IMM function given a live context sets the last error to 0, whether
  it succeeds or not: ImmGetCompositionString, ImmSetCompositionStringW,
  the window, font, open, conversion and status getters and setters, and
  ImmGetCandidateList(Count) (`imm-compwin-get-initial 0 0`,
  `imm-open-get 0 0`, `imm-candwin-get-1-unset 0 0`). So do
  ImmNotifyIME, even with a NULL context (`imm-notify-null-ctx 0 0`),
  ImmCreateContext, ImmDestroyContext of a created context, and
  ImmAssociateContext(Ex) when they succeed.
- ImmGetContext sets 0 for NULL, for the desktop window and for a found
  context (`imm-getcontext-null 0x0 0`), and 1400 for a bad window.
- These leave the error alone:
  - ImmReleaseContext, ImmIsIME, ImmGetIMEFileNameA, ImmEscapeW,
    ImmGetConversionListW and ImmGetDefaultIMEWnd;
  - ImmDestroyContext of a default context;
  - ImmSetCandidateWindow with an index of 4 or more (`imm-candwin-set-4
    0 12345`);
  - ImmGetCompositionString with a NULL context;
  - ImmLockIMC, ImmUnlockIMC and ImmGetIMCLockCount with NULL.
- A NULL or dead context gives ERROR_INVALID_HANDLE (6) in the setters
  (D410), and in ImmDestroyContext and ImmAssociateContext.

**Decision: the details.**
- *INPUTCONTEXT.* `fdwInit` starts at 0xA (`imm-ictx init=0xa`).
  ImmSetStatusWindowPos adds 0x1, ImmSetCompositionWindow 0x10 and
  ImmSetCandidateWindow 0x40 (`imm-ictx-after init=0x5b`). A candidate
  form never set has index 0xFFFFFFFF. `hCompStr`, `hCandInfo`,
  `hGuideLine` and `hPrivate` are not NULL (r3 `compstr=1` and the
  others): they point to zeroed 64-byte blocks after the INPUTCONTEXT in
  the locked block, each starting with its size. `dwNumMsgBuf` is 0.
- *The locked block* is 608 bytes of imm32's heap. The host writes the
  INPUTCONTEXT into it at the first lock. While a lock lasts, the host
  rewrites it at every change of the context, so a locked context reads
  the current state. The last unlock frees it. Two threads locking at
  once share the first block, and the second frees its own.
- *A context's window* (`hWnd`, and where WM_IME_NOTIFY goes) is the last
  focus window, of the thread asking, whose context it is. It is
  refreshed when the context is locked or notifies. A context never
  focused has 0 (`imm-ictx-new hwnd=0`), and its changes notify nobody.
- *Notifications* follow each change D410 lists (IMN_SETCOMPOSITIONWINDOW
  0xB, IMN_SETCANDIDATEPOS 9 with bit `index`, IMN_SETCOMPOSITIONFONT
  0xA, IMN_SETSTATUSWINDOWPOS 0xC with lParam 0). IMN_SETOPENSTATUS (8),
  IMN_SETCONVERSIONMODE (6) and IMN_SETSENTENCEMODE (7) are sent only
  when the value changes (`imm-conv-set-trace`: one IMN 6 for a
  conversion change, none for the unchanged sentence).
- *ImmGetCandidateWindow* with an index of 4 or more returns TRUE and
  leaves the buffer alone (`imm-candwin-get-4 1 0`); ImmSetCandidateWindow
  refuses it (D410).
- *Associations.* ImmAssociateContext and ImmAssociateContextEx send
  WM_IME_SETCONTEXT(0) then (1), ISC_SHOWUIALL, to the calling thread's
  focus window when the call covers it. A call that changes nothing still
  sends the pair (`imm-associateex-trace`: six pairs for six calls).
  ImmAssociateContextEx:
  - IACE_DEFAULT (0x10) gives the window, and with IACE_CHILDREN (0x1)
    its descendants, their default context.
  - IACE_CHILDREN alone gives them the context, skipping, with
    IACE_IGNORENOCONTEXT (0x20), windows that have none.
  - Other flags, unknown ones included, associate the window alone.

  A context destroyed while associated leaves its windows with their
  default context (not traced).
- *ImmGetDefaultIMEWnd* gives NULL with the last error left alone (D410's
  difference; r3 `imm-default-wnd-null 0x1 0`).
- *ImmIsIME* is TRUE for an HKL in GetKeyboardLayoutList's list.
  ImmGetProperty gives D410's values for any HKL.
- *ImmGetCompositionString.* A single GCS_* flag picks an answer; another
  value is IMM_ERROR_GENERAL (-2). With a NULL buffer or a length of 0
  the size is returned, else what fits is copied and its size returned.
  GCS_CURSORPOS and GCS_DELTASTART return the value. The A form converts
  each UTF-16 unit to one byte of code page 1252 (D408: a surrogate is
  `?`), so lengths, attributes, clauses and positions are the same
  numbers in bytes.
- *ImmNotifyIME* accepts NI_COMPOSITIONSTR with CPS_COMPLETE or
  CPS_CANCEL (TRUE) and refuses the rest (FALSE). Ending a composition
  through it comes with the composition slice.
- *Thread and window ends.* A thread's default context goes with the
  thread, and a window's association goes with the window.

**Decision: DefWindowProc's IME messages** (r3 `dp-ime*`).
- WM_IME_CHAR posts WM_CHAR with the same wParam and lParam, a surrogate
  unit included (`dp-imechar-*`). WM_IME_KEYDOWN and WM_IME_KEYUP post
  WM_KEYDOWN and WM_KEYUP the same way (`dp-imekeydown-a`). The value is
  0 and the last error is left alone.
- WM_IME_COMPOSITION with GCS_RESULTSTR reads the result string of the
  window's context and sends WM_IME_CHAR for each UTF-16 unit, lParam 1
  (D410). With no result nothing is sent (`dp-imecomp-result`).
  WM_IME_COMPOSITION without a result, WM_IME_STARTCOMPOSITION,
  WM_IME_ENDCOMPOSITION, WM_IME_SETCONTEXT and WM_IME_NOTIFY send nothing.
  All of these return 0 with the last error 0 (`dp-imestart 0x0 0`).
- WM_IME_REQUEST, WM_IME_SELECT and WM_IME_CONTROL return 0 with the last
  error left alone (`dp-imerequest-*`, `dp-imeselect`, `dp-imecontrol`).
- DefWindowProcA handles them the same way: the posted messages carry the
  wParam as given.

**ABI.** Window-bridge operation **106 IMM**, its selectors listed in
`docs/abi.md`. imm32.dll is at **0x3FF8_1200_0000** and imports ntdll,
kernelbase and **user32**: it sends WM_IME_NOTIFY and WM_IME_SETCONTEXT
through SendMessageW, and asks GetFocus and IsChild whom an association
covers. This amends D410's import list.

**Differences kept.**
- The probe's other-thread context case and the default IME window's
  lines cannot match:
  - The other-thread case creates its window with HWND_MESSAGE, which
    minwine lacks (`imm-other-thread-own zero`).
  - minwine has no default IME window (D410).
- ImmSetCompositionStringW is FALSE, so `imm-compstr-trace` and
  `imm-open-set-0-trace` show no composition (D410).
- Windows' text services ask for the character position when a candidate
  form is set: WM_IME_REQUEST(IMR_QUERYCHARPOSITION, 6) twice in
  `imm-candwin-trace`. minwine has no such engine and sends none.
- ImmGetCandidateListCountW is 0, where the runner reported 144 bytes
  (D410).

**Amends D410:** the last-error rules, the details above, and imm32's
imports.

**Rules out:** keeping the lock count or the INPUTCONTEXT copy only in
imm32 (the host writes changes into the locked block).
