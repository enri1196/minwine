# D1488. M11: a drop target is looked for when the pointer comes to its window (amends D449, D1484)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `DoDragDrop` looks for the target of the window under the pointer when the pointer comes to that window, not at every turn. A target that is registered later for the same window is not entered. A target that was revoked meanwhile hears nothing when the pointer goes on, and its `DragLeave` when the drag ends: a drop over it is no `Drop`, and ends the drag `DRAGDROP_S_DROP` with no effect. So Windows does in run D14 (52182834466, `docs/m11-evidence/typed/D14`), in both widths.

**The fault that led here.** `DoDragDrop` found the next target, then called the last one's `DragLeave`, and took a reference to the next one only after that. A program that revokes the next window's target in that `DragLeave` had it called after its last `Release`. The next target is looked for after the `DragLeave` now, and has its reference before it is called. `drag-revokes-next` and `drag-replaces-next` of `m11_typed_ole32` show the fault on the DLL before.

**Inferred.**

- A revoked target hears no `DragOver`. The runs show only what it hears when the pointer goes on and at the end.
- A target that another one's `DragLeave` registers for the window the pointer comes to is entered. In run D14 the pointer had left the first window before it came to the second.

**What this rules out.** The pointer to a target from the window's property is not kept over a call into the program without a reference.
