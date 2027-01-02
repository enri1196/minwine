# D418. M9 Task 27: composition, text input and the candidate area as built (amends D410)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D1654
- **Superseded by:** —

**Decision.** D410's composition from SDL, its text input and candidate
area, ImmNotifyIME's end of a composition and the Edit control's
composition window are built as below. D410 decided the messages and
their parameters; this records where the work happens and the points it
left open. None of it is traced by a native run: the runner has no input
method, and SendInput cannot type through one. The physical runs with
fcitx5 Pinyin (D405) check it.

**Decision: the composition's path.**
- *Target.* The composition belongs to the foreground state's focus
  window and that window's context, taken when an SDL event arrives. A
  window with no context gets no composition (SDL's text input is off for
  it anyway). An event for another window while a composition runs first
  cancels the running one at its window.
- *The rules of D410* turn SDL's `Editing` and `Text` events into
  events queued per thread in `nt_layer::imm`: start, composition (with
  the context's strings as they are after it) and end.
  - *Commit or cancel.* An empty `Editing` waits until the end of the
    batch of SDL events it came in. A `Text` that no key made in that
    batch makes it a commit, and none makes it a cancel. text-input-v3
    delivers a commit's preedit change and its text in one `done` event,
    which SDL reports in one pump.
  - *Cursor and attributes.* SDL's `start` and `length` count code points
    and become UTF-16 positions. The cursor is `start`. ATTR_INPUT (0)
    marks every unit, and ATTR_TARGET_CONVERTED (1) the units of
    SDL's selected range when `length` is positive.
  - *Clauses and delta.* The clause array is [0, length], one clause.
    GCS_DELTASTART is the first unit that differs from the previous
    composition string.
- *Delivery.* After a batch that queued events, the host posts private
  message **0x7FFF_000A** (IME) to the target window's thread.
  user32 takes the events one by one through operation 106's **TAKE**
  (22) and sends them to the target window. A composition event puts its
  strings into the context as it is taken, so ImmGetCompositionString in
  its handler reads that event's strings, not a later one's.
- *A `Text` that a key made* stays dropped (D407): TranslateMessage gives
  its characters. Turning text input on makes SDL produce such text for
  every key, and it is told apart as D406 says (it follows its key-down
  in the same poll).

**Decision: ImmNotifyIME** (NI_COMPOSITIONSTR). With a composition
running in the context, operation 106's **END** (23) ends it in the
host:
- CPS_COMPLETE makes the composition string the result.
- CPS_CANCEL clears it.
- SDL's composition is cleared (SDL_ClearComposition on the toplevel).

imm32 then sends the context's window WM_IME_COMPOSITION: the result's
first unit and 0x1C00 for CPS_COMPLETE, (0, 0) for CPS_CANCEL. It sends
WM_IME_ENDCOMPOSITION after it. Without a composition nothing is sent,
and both still return TRUE (r2 `imm-notify-*`).

**Decision: text input and the area.**
- The platform's video commands gain:
  - `TextInput { id, on }`: SDL_StartTextInput or SDL_StopTextInput;
  - `TextArea { id, x, y, width, height, cursor }`:
    SDL_SetTextInputArea, in the toplevel's logical units;
  - `ClearComposition { id }`.
- *When it is checked.* The runtime compares the wanted state with the
  last one it sent, at each window-bridge call that can change it: focus
  operations, operation 106, the caret's operations, and message
  retrieval, which follows native focus changes. It sends only what
  changed. The wanted state is D410's: text input on for the toplevel
  of the foreground state's focus window while the process holds the
  keyboard and that window has a context, and off otherwise.
- *The area* is D410's choice of form or caret.
  - A point becomes a rectangle one unit wide and as tall as the caret,
    else the context font's height (its absolute value), else 16.
  - The cursor offset is 0.
  - The conversion follows TrackPopupMenu's popups (D386): the client
    point's offset from the toplevel's native surface, scaled by the
    toplevel's logical size over its native size.

**Decision: the Edit control** (D394's kept difference, r3
`ctl-edit-setfocus-trace`).
- On WM_SETFOCUS, once its caret exists, the control sets its context's
  composition font to its own font (the system font when it has none),
  which sends IMN_SETCOMPOSITIONFONT (10).
- Each time it places its caret while focused, it sets the composition
  form to CFS_POINT at the caret, which sends IMN_SETCOMPOSITIONWINDOW
  (11). On WM_SETFOCUS that lands between its drawing and EN_SETFOCUS, as
  r3 shows.
- IMN_PRIVATE (15) between them is Windows' text services' and stays a
  difference.
- user32 does this through operation 106 and sends the notifications
  itself, since user32 does not import imm32.

**ABI.** Operation 106 gains TAKE (22) `[record*]` and END (23) `[ctx,
complete]`, and private message 0x7FFF_000A takes D410's reservation;
listed in `docs/abi.md`.

**Amends D410:** where the work happens, the commit and cancel rule, the
area's conversion and the Edit's font notification.

**Rules out:** installing a composition's strings when SDL reports them
rather than when its message is taken; checking text input on a timer.
