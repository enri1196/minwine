# D410. M9 Task 27: input contexts, the imm32 guest DLL, composition from SDL and the candidate area (amends D394)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D417, D418, D419, D1654
- **Superseded by:** —

**Decision.** A new guest DLL, `imm32.dll`, gives the IMM functions over
input contexts the host keeps: one default context per thread, shared by
its windows, and contexts a program creates and associates. Composition
comes from the input method on the desktop through SDL's text-input-v3
path: SDL's editing and commit events become WM_IME_STARTCOMPOSITION,
WM_IME_COMPOSITION and WM_IME_ENDCOMPOSITION on the focus window, with the
composition and result strings in UTF-16 and SDL's positions converted from
code points to UTF-16 units. SDL's text input runs while the focus window
has a context, and the candidate area follows the context's forms or the
caret, converted to the toplevel's logical units. What needs Windows' text
services (TSF), IME UI windows and candidate lists is unsupported and
reported. The answers of the functions are the `imm` family of
`m9_keyboard_probe`, runs r1 and r2
(`docs/m9-evidence/task27-keyboard-probe-r1-windows`, run 45009438854;
`-r2-windows`, run 45009912990), by line.

**Context.** The runner has no CJK input method, yet Windows answered as if
one were there: its text services emulate IMM for every layout. ImmIsIME
was TRUE, ImmGetProperty gave a version 0x40000 and properties 0x90000
(IME_PROP_UNICODE | IME_PROP_AT_CARET), ImmSetCompositionStringW started a
composition and closing the context delivered it (`imm-compstr-trace`,
`imm-open-set-0-trace`), and a default IME window existed. The pinned SDL
3.4.20 reports a preedit (SDL_EVENT_TEXT_EDITING: text, start and length in
code points, SDL converting text-input-v3's byte offsets), a commit
(SDL_EVENT_TEXT_INPUT) and takes a text input area in window coordinates;
through text-input-v3 the input method draws its own candidate window and
SDL receives no candidate list. COSMIC offers text-input-v3 and
input-method-v2 (D405); the user installs fcitx5 with Pinyin for the
physical runs.

**Decision: contexts** (r2 `imm-*`).
- ImmGetContext gives the context associated with the window: by default
  the window's thread's default context, the same for all its windows
  (`imm-getcontext-b same`), also when asked from another thread
  (`imm-other-thread-from-here same`). NULL and the desktop window give 0
  with error 0, a bad window 0 and ERROR_INVALID_WINDOW_HANDLE (1400).
  ImmReleaseContext returns TRUE, whatever it is given.
- A new or default context starts as r2's `imm-ictx`: closed, conversion
  0x1, sentence 0x8, font height 16 face `System`, no composition form, the
  first candidate form unset (index 0xFFFFFFFF).
- ImmCreateContext makes one (window 0); ImmAssociateContext returns the
  previous context and associates the new one, NULL removing it
  (ImmGetContext then gives 0); a bad window gives NULL and 1400, a bad
  context NULL and ERROR_INVALID_HANDLE (6). ImmAssociateContextEx with
  flags 0 and no context removes it, IACE_DEFAULT restores the default,
  IACE_CHILDREN and IACE_IGNORENOCONTEXT are accepted, unknown flags too,
  all returning TRUE. An association change sends the focused window
  WM_IME_SETCONTEXT(0) then (1) with ISC_SHOWUIALL 0xC000000F
  (`imm-associate-trace`).
- ImmDestroyContext destroys a created context (TRUE); again or NULL gives
  FALSE and 6; the default context cannot be destroyed (FALSE, last error
  left alone).
- ImmLockIMC gives a snapshot of the INPUTCONTEXT in imm32's memory, filled
  from the host at the first lock and released at the last unlock;
  ImmGetIMCLockCount counts the locks. NULL gives NULL, 0 and FALSE with the
  last error left alone. Programs read it; an IME writing into it is
  unsupported.

**Decision: the stored state** (r2 `imm-*`), each change sending
WM_IME_NOTIFY to the context's window as on Windows:
- the composition form: ImmSetCompositionWindow keeps style, point and
  rectangle as given, unknown styles included (`imm-compwin-after-*`),
  IMN_SETCOMPOSITIONWINDOW (0x0B); ImmGetCompositionWindow fails until one
  was set;
- the candidate forms 0 to 3: IMN_SETCANDIDATEPOS (9) with lParam bit
  `index`; index 4 or more FALSE, last error left alone; a form never set
  gives FALSE;
- the font: IMN_SETCOMPOSITIONFONT (0x0A); the open status:
  IMN_SETOPENSTATUS (8); the conversion: IMN_SETCONVERSIONMODE (6) when the
  conversion changes (`imm-conv-set-trace`), and IMN_SETSENTENCEMODE (7)
  when the sentence changes (documented; the runs did not change it); the
  status window: IMN_SETSTATUSWINDOWPOS (0x0C), ImmGetStatusWindowPos
  failing until it was set;
- a NULL context gives FALSE and ERROR_INVALID_HANDLE (6) for the
  composition and candidate setters (`imm-compwin-null-ctx`,
  `imm-candwin-null-ctx`); the other functions with a NULL context answer
  FALSE or 0, the last error as the runs show it where they tried it.

**Decision: composition from SDL.**
- *Starting.* A non-empty `Editing` event with no composition sends
  WM_IME_STARTCOMPOSITION(0, 0).
- *Updating.* Each `Editing` event stores the composition string as UTF-16,
  its cursor (SDL's start, code points converted to UTF-16 units),
  attributes (ATTR_INPUT, and ATTR_TARGET_CONVERTED over SDL's selected
  range), one clause, and the first unit that changed, then sends
  WM_IME_COMPOSITION(the last character of the string, GCS_COMPSTR |
  GCS_COMPATTR | GCS_COMPCLAUSE | GCS_CURSORPOS | GCS_DELTASTART, 0x1B8 as
  r2 `imm-compstr-trace`).
- *Result.* An empty `Editing` event followed by a `Text` event that no key
  made (SDL's order for a commit) stores the result string and sends
  WM_IME_COMPOSITION(its first character, GCS_RESULTSTR | GCS_RESULTCLAUSE
  | GCS_RESULTREADCLAUSE, 0x1C00 as r2 `imm-open-set-0-trace`), then
  WM_IME_ENDCOMPOSITION. DefWindowProc's WM_IME_COMPOSITION with a result
  sends WM_IME_CHAR for each UTF-16 unit, surrogates one by one, and
  DefWindowProc's WM_IME_CHAR posts WM_CHAR (r2 `dp-imechar-*`,
  `imm-open-set-0-trace`).
- *A commit with no composition* (an input method that commits at once)
  sends the start, the result and the end in that order.
- *Cancel.* An empty `Editing` event with no `Text` after it sends
  WM_IME_COMPOSITION(0, 0) and WM_IME_ENDCOMPOSITION.
- ImmGetCompositionString answers from the stored strings in bytes, UTF-16
  for W and the system code page for A (D408); with no composition every
  index gives 0, an unknown index IMM_ERROR_GENERAL (-2), a NULL context 0
  with the last error left alone.
- ImmNotifyIME(NI_COMPOSITIONSTR, CPS_COMPLETE or CPS_CANCEL) clears SDL's
  composition (SDL_ClearComposition) and ends the composition here, with
  the composition string as the result for CPS_COMPLETE; both return TRUE.
  Other actions return FALSE.
- *Delivery.* The host queues composition events for the focus window's
  thread and posts it the private message **0x7FFF_000A** (IME); user32
  takes the pending events through window-bridge operation **106 IMM** and
  sends the messages in order, as it sends activation plans.

**Decision: text input and the candidate area.**
- The platform service gains `TextInput { id, on }` (SDL_StartTextInput,
  SDL_StopTextInput) and `TextArea { id, rect, cursor }`
  (SDL_SetTextInputArea). SDL's text input is on for the toplevel holding
  the keyboard while the foreground state's focus window has a context,
  and off otherwise. SDL's text that a key made is not delivered as text
  (D407), so text input being on changes nothing for typing.
- The area is the focus window's first candidate form when set
  (CFS_CANDIDATEPOS's point, CFS_EXCLUDE's rectangle), else its composition
  form (CFS_POINT's point, CFS_RECT's rectangle), else its caret (D369), in
  the window's client coordinates, converted to the toplevel's logical
  units through D340's views (the client in its own DPI view, then the 96
  dpi view of the toplevel's monitor). A point becomes a rectangle one
  pixel wide and as tall as the caret, or the font's height, or 16. It is
  sent again when the forms, the caret or the focus change.

**Decision: answers without an engine.** ImmIsIME is TRUE for a loaded
layout and FALSE for a bad one; ImmGetProperty gives IGP_GETIMEVERSION
0x40000 and IGP_PROPERTY 0x90000, 0 for the other indexes (r2
`imm-property`); ImmGetIMEFileNameA and ImmEscapeW give 0 with the last
error left alone (`imm-imefilename`, `imm-escape-query`).

**The imm32 guest DLL.** Preferred base **0x3FF8_1200_0000** (the next
slot, `docs/abi.md`), added to the guest DLL checks. It exports the 37
`ime-imm32` rows and ImmGetIMEFileNameA and ImmEscapeW (D405), imports
ntdll and kernelbase, and reaches the host through the window bridge (call
83) as user32 does.

**The Edit control** (amends D394): on WM_SETFOCUS and when its caret moves
it sets its context's composition form to the caret (CFS_POINT), which
sends the IMN_SETCOMPOSITIONWINDOW D394 left as a difference; WM_IME_CHAR
reaches it as WM_CHAR through DefWindowProc.

**The restriction rows** (D376's format):

| Windows behaviour | Category | What minwine does | Decision |
|---|---|---|---|
| Text services (TSF, ITfThreadMgr) | Windows-local, not provided | No msctf; IMM answers as above | D410 |
| Candidate lists | Absent (protocol) | The input method draws its own window; ImmGetCandidateList(Count) give 0 | D410 |
| IME UI windows (the default IME window, status and composition windows) | Windows-local, not provided | ImmGetDefaultIMEWnd gives NULL; ISC_SHOW* flags change nothing | D410 |
| Setting or editing the composition string, reconversion | Absent (protocol) | ImmSetCompositionString gives FALSE; IMR_RECONVERTSTRING is never sent | D410 |
| Conversion lists, word registration, soft keyboard, ImmEscape | Windows-local, not provided | 0 or FALSE | D410 |

**Differences kept.** Windows' text services compose even with no input
method (r2 `imm-setcompstr 1`), ImmGetCandidateListCountW reported 144
bytes, and ImmGetDefaultIMEWnd gave a window of class `IME`; minwine has no
such engine and answers as above.

**Rules out:** a success stub for the unsupported functions; drawing a
candidate window of our own; positions in UTF-8 bytes or code points
handed to programs; text input left on for a window without a context.
