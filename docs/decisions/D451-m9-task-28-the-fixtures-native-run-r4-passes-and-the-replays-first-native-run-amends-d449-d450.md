# D451. M9 Task 28: the fixture's native run r4 passes, and the replay's first native run (amends D449, D450)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Run 45818635579 from 5eed4c7, on Windows Server 2025, ran
two cases on Windows:
- **m9_mouse_raw: fixture run r4.** It printed `m9 mouse raw: pass` and
  exited 0. All 16 families matched probe run r5 under D447 to D450's
  rules. It is filed in docs/m9-evidence/task28-mouse-raw-r4-windows, with
  the probe's own run in `probe/`.
- **m9_mouse_controls: its first native run (controls r1).** Five of its
  six groups passed: buttons, edits, combo, scroll bars and DoDragDrop. It
  exited 2, both failures in `lists`:
  - `ls-drag-below-hold-cursel`: 7, where the check wants 11;
  - `ls-drag-below-hold-top`: 2, where the check wants 6.

  It is filed in docs/m9-evidence/task28-mouse-controls-r1-windows.

**Why the list differed.** The replay sends a WM_MOUSEMOVE below the list
and holds for 1.5 s without moving the cursor. Windows' auto-scroll
followed the real cursor: it scrolled from the press, then stopped at
item 7 with top index 2. That is where the runner's cursor lay over the
list. Under real input (probe r5 `t-ls-drag-below-hold`), the cursor is
where the last move was, and the list scrolled to its end: cursel 11 and
top 6.

**Decision: the replay puts the cursor where the move is.**
- Before the hold, the replay calls SetCursorPos to the point below the
  list that its WM_MOUSEMOVE carries.
- It restores the cursor after the hold.
- The expected values stay r5's: 11 and 12 minus the rows shown.

**What minwine does.** minwine's list auto-scroll follows the last mouse
message's point, not the cursor. Under real input the two are the same
point. Under the replay, minwine's SetCursorPos may be refused (D432: it
warps only over the surface the pointer is over), and the result is
still r5's.

**Not reproduced:** Windows' auto-scroll reading the cursor when no mouse
message brought it there. No target was seen to move the cursor away
from its last mouse message during a drag.

**Evidence for the cases.**
- m9_mouse_raw's `windows-evidence` now names fixture run r4.
- m9_mouse_controls gets its line once a native run passes with this
  change.

**Amends D449** (the replay's auto-scroll case) **and D450** (m9_mouse_raw's
evidence).

**Rules out:** dropping the check; expecting the runner's cursor-dependent
7 and 2.
