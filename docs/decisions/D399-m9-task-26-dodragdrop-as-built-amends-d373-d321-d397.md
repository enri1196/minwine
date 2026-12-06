# D399. M9 Task 26: DoDragDrop as built (amends D373, D321, D397)

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D429, D449, D725
- **Superseded by:** —

**Context.** Slice 8 builds D373's DoDragDrop in ole32. Compared with
native run r3 (run 44389690549), 20 of the 25 `dd-*` lines of
`m9_focus_probe` match. A demo drags onto a window of the dragging
thread: DragEnter, DragOver and Drop are called, with feedback after each
answer, and the result is DRAGDROP_S_DROP with the target's effect.

A reading of r3 that D373 did not make: r3's `dd-dodragdrop-trace-*`
lines are mostly not Windows' drag loop but the target under r3's real
cursor. The probe registered `dt` on its own window and posted mouse moves
to it, yet `dt` was never entered: Windows took the cursor's position, not
the posted lParam. That position was over another process's drop target,
very likely the console's. Its calls fill the traces:
- the data object's GetData and SetData;
- a second EnumFormatEtc;
- GiveFeedback with 0x1, 0x3 and 0x80000000;
- the drop's DRAGDROP_S_DROP.

What belongs to the loop is the start (EnumFormatEtc, QueryGetData), one
QueryContinueDrag per input, and the results and effects.

**Decision: the loop.**
- *Checks, in this order:*
  - a NULL data object or source is E_INVALIDARG;
  - a thread without OleInitialize is CO_E_NOTINITIALIZED;
  - in both cases the effect is left as it was.
- *The start.* The data object's EnumFormatEtc(DATADIR_GET) is asked,
  its enumerator released. Then QueryGetData of `DragImageBits`, the
  shell's drag-image format: r3 shows a QueryGetData there but not its
  format, so this one is minwine's choice.
- *The capture.* A hidden window of ole32's own class holds it during the
  drag.
- *Each message the thread retrieves:*
  - a mouse or key message is one QueryContinueDrag with Escape and the
    MK_* state (the mouse message's flags, Shift, Ctrl and Alt from key
    messages);
  - anything else is translated and dispatched;
  - WM_QUIT ends the drag (DRAGDROP_S_CANCEL) and is posted again.
- *On S_OK.*
  - The target is found at the message's cursor point (MSG.pt), as
    Windows takes the cursor: the window there, or its nearest ancestor,
    with an `OleDropTargetInterface` property.
  - A new target gets DragEnter (the old one DragLeave); the same target
    gets DragOver.
  - The effect is the target's answer within the allowed effects;
    DROPEFFECT_NONE with no target.
  - GiveFeedback follows each move.
- *The end.*
  - DRAGDROP_S_DROP over a target that accepted an effect calls Drop,
    and answers DRAGDROP_S_DROP with the drop's effect.
  - Otherwise the target gets DragLeave, and the answer is
    DRAGDROP_S_CANCEL with DROPEFFECT_NONE: D373 rules out a drop no
    target received.
  - Any other answer of the source ends the drag with that answer.
- *Until Task 28 delivers input,* a posted message carries no cursor
  point (0, 0). The probe's drags therefore find no target.

**Decision: targets of another thread.** A target registered by another
thread is not called yet. It counts as no target, and one diagnostic line
says so. Calling it in its apartment (D373) needs IDropTarget and
IDataObject marshaling, which D320's subset does not have. Same-thread
targets are what D373's in-toplevel targeting finds in practice: the
dragging thread's windows, children and popups.

**Decision: OleInitialize** (amends D321). The thread's first
OleInitialize answers S_OK even when COM was initialized on it before
(`dd-oleinitialize 0x0` after CoInitializeEx); a later one answers S_FALSE
(Task 21 run r3 `ole-initialize-again 0x1`). minwine answered
CoInitializeEx's S_FALSE.

**Decision: D397's show rule withdrawn** (amends D397).
- *The rule.* D397 asked the compositor for the focus when a window
  already the foreground window was shown under SWP_NOACTIVATE.
- *The trouble.* With it, `m9_dpi` failed in about one run in six, in its
  minimize and restore checks (`sw-place-minimize`,
  `sw-trace-restore-from`, `sw-pumped-restore-from-max`). Without it, the
  case passed twelve runs of twelve on the same desktop.
- *Why it goes.* It bought nothing: the message box still becomes the
  foreground window (`box-foreground-*`) through D397's other rule, a
  compositor focus on a thread's active window.
- *Now.* A show under SWP_NOACTIVATE never asks for the focus.
- *Caveat.* These runs had the user's screen locked; the lock screen
  holding the keyboard explains the focus churn seen in this slice and
  in 7d.

**Differences kept:**
- `dd-dodragdrop-drop`: CANCEL where r3's console target took the drop;
- the feedback effects and the target's calls in
  `dd-dodragdrop-trace-three-then-cancel` (r3's console target);
- the QueryInterface calls in r3's traces, which come from Windows' shell
  helpers and the console's target.

**Amends D373** (the target at the cursor point, the start's format, a
DROP with no accepting target, targets of other threads), **D321**
(OleInitialize's result) **and D397** (its show rule withdrawn).
