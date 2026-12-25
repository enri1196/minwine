# D448. M9 Task 28: the m9_mouse_raw fixture's native run r1 and the system's mouse moves (amends D447)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D1208
- **Superseded by:** —

**Context.** The fixture's first native run is r1: run 45788996679 from
d0a8fe2, on Windows Server 2025. It is filed in
docs/m9-evidence/task28-mouse-raw-r1-windows. The probe's own run from the
same build is in that folder's `probe/`. On Windows, SendInput exists, so
all ten families ran against r4 with the guard: `si-check` ok and no
`sendinput-refused` line. The condition lines show both conditions false:
`warp moved` and `clip set`.

Seven families matched r4 line for line: basics, track, rawinfo,
si-check, wheel, capture and rawsi. Six lines differed, in `clicks`,
`menubar` and `popupmenu`:
- `t-dbl-outside-rect-y`, `t-dbl-other-button-between` and `t-dbl-child`;
- `mm-click-file-click-b`, `pmm-click-b` and `pmm-hover-sub-click-s2`.

Every difference is a mouse move the system made: a window's
WM_MOUSEMOVE, with the WM_NCHITTEST and the WM_SETCURSOR(…, WM_MOUSEMOVE)
before it. One appeared, moved or went away against r4:
- after a click;
- when the window under the cursor changed (B after a menu ended);
- when a menu loop ended over the client.

The rest of each trace matched r4, in order and parameters. The probe
moves the pointer only with absolute SendInput moves to fixed points.
These are Windows' own synthesized moves, and their timing against the
injected events varies between runs.

**Decision: MOVES.** In the traces of injected input (keys `t-*`, `mm-*`
and `pmm-*`), the fixture leaves out three kinds of item:
- `X.move:…`;
- `X.nchit:…`;
- `X.setcur:…,0x200`.

Everything else in those traces is still compared: presses, releases,
double clicks, activation, parent notification, capture, the menu loop's
messages and the raw records. With this rule, the six r1 lines match r4.

Under minwine these families are absent (SendInput is post-M9, D428), so
MOVES changes no minwine verdict today. It applies to the native-windows
profile, and to minwine once SendInput exists.

**Evidence for the case.** The case keeps no `windows-evidence` line
until a native run of the fixture passes with MOVES.

**Amends D447** (a rule added to the fixture).

**Rules out:** dropping the moves from every trace (basics and track
keep theirs); comparing a family's lines as unordered sets.
