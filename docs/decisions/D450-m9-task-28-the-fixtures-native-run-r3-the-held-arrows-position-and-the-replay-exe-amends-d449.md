# D450. M9 Task 28: the fixture's native run r3, the held arrow's position and the replay exe (amends D449)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D451
- **Superseded by:** —

**Context.** The m9_mouse_raw fixture's third native run (r3, run
45815365594 from ab5871c, on Windows Server 2025) was the first against
probe run r5. It is filed in docs/m9-evidence/task28-mouse-raw-r3-windows,
with the probe's own run from the same build in `probe/`. All 16 families
ran with SendInput, and 15 matched r5. One line differed:
- `sb-win-arrow-hold`: `W=7`, where r5 has `W=6`.

That line is the scroll position a window scroll bar's arrow reaches when
held for 700 ms. Its auto-repeat count, `sb-lines-win-arrow-hold`, passed
under D449's COUNTS rule, but the position follows the same timing.

**Decision: COUNTS covers the held arrow's position.**
- The state lines `sb-ctl-arrow-hold` and `sb-win-arrow-hold` follow
  COUNTS. Each count must be within half and twice r5's, and 0 stays 0.
- On a COUNTS line, a value that is not a count (`foc=P`) is compared
  exactly. Before this, COUNTS lines held counts only.

**Decision: the replay is an exe of its own.** The native runner starts
every program with no arguments (docs/m9-evidence/task13-windows/run.ps1),
so D449's `m9_mouse_raw.exe controls` could not have a native run.
- `tests/guest-progs/m9_mouse_controls.c` builds m9_mouse_raw.c with
  `M9_MOUSE_CONTROLS`, which runs the replay at start.
- Case m9_mouse_controls runs `m9_mouse_controls.exe` with no arguments.
- `m9_mouse_raw.exe controls` still runs the same replay.

The user chose this over teaching the runner arguments or giving the case
no native profile (2026-11-26).

**Evidence for the cases.** m9_mouse_raw keeps fixture run r2 as its
`windows-evidence` until a run against r5 passes. m9_mouse_controls gets
its line once its own native run passes.

**Amends D449** (the COUNTS rule and how the replay is built).

**Rules out:** leaving the held arrow's position out entirely (its 0 for
the bar not held is still checked); a runner change for one case.
