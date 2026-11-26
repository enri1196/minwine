# D447. M9 Task 28: the m9_mouse_raw fixture and its rules (amends D430)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D448, D449
- **Superseded by:** —

**Context.** Task 28's fixture is `tests/guest-progs/m9_mouse_raw.c`, case
`tests/conformance/m9_mouse_raw`; the validation matrix names it
`m9_mouse_raw`. Like `m9_keyboard` (D420), it is self-checking. It runs
`m9_mouse_probe.exe` beside it and compares each line with the line of
the same name and occurrence in native run r4 (run 45704776404, from
5d88436), embedded unedited. r4 is the newest run, and its probe source
is today's, with every family. Task 28's validation also asks for an
"SDL-free raw-input exit fixture": the same program with `--no-display`,
case `tests/conformance/m9_mouse_raw_nodisplay` (D431's checks that need
no window and no input).

Under minwine the probe runs basics, track and rawinfo. Every later
family injects input through SendInput, which stays post-M9 (D428), so
the probe prints `family-absent <family> sendinput` for each of them.

**Decision: what every value leaves out.** Every value is compared as a
trace (its words, without `-`), and every trace leaves out the system
thread timers (`thr.0x113`). They are the runner's: r1 shows them
throughout, r2 to r4 none. Apart from them, r2, r3 and r4 print the same
basics, track and rawinfo lines, and r3 and r4 agree on every line both
have. Window and device handles print as relations, so they are already
stable. Nothing else is left out.

**Decision: the rules by line.**
- *SKIP: the differences the decisions keep.*
  - The horizontal wheel: `sm-mousehwheelpresent` and
    `ridi-mouse-hwheel-mouse` answer 1 while SDL has a mouse (D429, D431);
    the runner's mouse has none.
  - The current cursor at the start (`getcursor-start`): NULL in minwine
    (D380); the runner had one set.
- *NAMES: minwine's own device names* (D431). `ridi-name-chars-w-*`,
  `-chars-a-*`, `-w-result-*`, `-w-len-*` and `-small-size-*` are not
  compared with r4's numbers (104 and 127 characters, the runner's
  hardware). They are checked as relations, for each device: W above 4,
  A = 2W, the result W, the length W - 1, a short buffer's size W. The
  prefix (`\\?\`) and every other `ridi-*` line are compared exactly.
- *SESSION: the session's display* (D340). `sm-cmonitors` must equal the
  fixture's own GetSystemMetrics(SM_CMONITORS). `getclip-after-fg-inverted`,
  the virtual screen an inverted clip leaves (D432), must be `0,0,<cx>,<cy>`
  with the fixture's SM_CXVIRTUALSCREEN and SM_CYVIRTUALSCREEN; r4's
  runner had 1024 by 768.
- *WARP: the cursor the probe cannot move.* minwine warps only inside the
  surface the pointer is over (D428 item 4, D432). In basics the probe
  has no window yet, so its SetCursorPos answers FALSE with 5 (logging
  `restriction cursor-warp-outside`); in track, the session's pointer is
  wherever the user left it. When the probe's `setcursorpos-100` is
  `0 5`, these lines are not compared:
  - basics: `setcursorpos-100`, `cursor-after-100`,
    `setcursorpos-outside`, `cursor-after-outside`,
    `setphysicalcursorpos-120`, `cursor-after-physical-120`,
    `cursor-clipped-low`, `cursor-clipped-high`, `cursor-after-empty`;
  - track, for `tme` and `cctme`: the leaves and hovers that need the
    pointer where the probe put it, `t-*leave-outside`, `*-query-leave`,
    `t-*leave-a-to-b`, `*-query-after-leave`, `t-*leave-a-to-child`,
    `t-*hover-default`, `*-query-after-cancel`, `t-*after-cancel`,
    `t-*hover-0`.

  The other track lines (the errors, the requests' results, the query
  before any request and with a hover pending, the non-client leave and
  the desktop window) do not depend on the pointer and are compared. On
  Windows the warp succeeds, so a native run compares every line.
- *CLIP: the clip made before the probe has a window.* D432 refuses a
  rectangle from a process none of whose windows is foreground (5). r1
  to r4 show Windows taking that first rectangle (`clip-a 1 0`) and then
  refusing the next three in the same windowless state (`clip-inverted`,
  `clip-beyond`, `clip-a-again`: 0 5), so the runs do not show Windows'
  rule; D432's rule stands until a probe does. When the probe's `clip-a`
  is `0 5`, the lines that follow from that clip are not compared:
  `clip-a`, `getclip-after-a`, `clip-empty`, `getclip-after-empty`,
  `getclip-after-inverted`, `getclip-after-beyond-is-virtual-screen` (and
  the WARP lines that read the clipped cursor). `clip-inverted`,
  `clip-beyond`, `clip-a-again`, `clip-null` and every `clip-fg-*` line,
  made with the probe's windows in the foreground, are compared.
- *ABSENT: families not run.* A family the probe reports as
  `family-absent <family> sendinput` is not compared: its lines are r4's
  between `begin-<family>` and the next `begin-` (or `done`, which is
  always compared). The only `missing` line allowed is
  `missing-user32 SendInput`; any other line r4 lacks fails.
- *Repeated keys* are matched by occurrence: the n-th `buttons-at-end`
  with r4's n-th.

The fixture prints the two conditions by name (`warp outside-surface` or
`warp moved`, `clip refused-without-window` or `clip set`), since
m9-check refuses absolute values in output. Its other lines are
`FAIL probe <line> | want <r4 line>`, `probe <family>: ok|fail|absent` and
`m9 mouse raw: pass|fail`; the exit code is the failures (at most 255).

**What the triage fixed** (bugs against the decisions, found by comparing
the probe under minwine with r4):
- *SystemParametersInfo's mouse queries.* SPI_GETWHEELSCROLLLINES and
  SPI_GETWHEELSCROLLCHARS (3), SPI_GETMOUSEHOVERTIME (400),
  SPI_GETMOUSEHOVERWIDTH and SPI_GETMOUSEHOVERHEIGHT (4),
  SPI_GETMOUSESPEED (10), SPI_GETMOUSEWHEELROUTING (2), SPI_GETMOUSETRAILS
  and SPI_GETMOUSESONAR (0) and SPI_GETMOUSE (6, 10, 1) answered FALSE
  with ERROR_NOT_SUPPORTED, though D429 and D430 say they answer r1's
  table. The runtime's SPI operation now answers them; the hover values
  are TrackMouseEvent's. Their setters still answer ERROR_NOT_SUPPORTED:
  D430's "setting these changes the process's answers only" is not built
  yet, and no target was seen to set them.
- *TrackMouseEvent on the desktop window* answered 1400. r1 to r4 show
  TRUE with error 0 (`tme-desktop`, `cctme-desktop`).

**Amends D430** (TrackMouseEvent's errors): the desktop window
(GetDesktopWindow) is accepted, TRUE with error 0, though it belongs to
no thread of the process. minwine keeps no request for it: its leave and
hover could reach no procedure of the process, and the thread's own
request stays as it was. A missing or null window is still 1400. D430's
"another process's window is 1400" has no evidence beyond the desktop
window, which Windows accepts.

**Decision: the no-display case** (`m9_mouse_raw.exe --no-display`, case
`m9_mouse_raw_nodisplay`, profile `no-display`, the m9_com convention).
No window, no input, no display; each check against D431 and runs r1 to
r4. Groups:
- *devices:* GetRawInputDeviceList's size query, bad size (87), null
  count (998), short list (122 and the count), list (the count left as it
  was), at most one mouse and one keyboard and no HID device, non-zero
  distinct handles; for each device the name's size, its A size (twice),
  the read (its size, the `\\?\` prefix, the length W - 1), a short
  buffer (122 and the size), RID_DEVICE_INFO (32 bytes, the list's type,
  r1's mouse and keyboard values, not the horizontal wheel), a cbSize of
  0, a short size (122, 32), no preparsed data, a bad command (87); a bad,
  a null and an unknown device handle (6). The names are checked for
  their shape only (D431).
- *registration* without a window: every error D431 lists that needs no
  window (cbSize, null, count 0, RIDEV_INPUTSINK without a window,
  RIDEV_CAPTUREMOUSE alone and with RIDEV_NOLEGACY but no window,
  RIDEV_NOHOTKEYS and RIDEV_APPKEYS on the mouse, RIDEV_APPKEYS alone,
  unknown flags, usage page 0, usage 0, RIDEV_PAGEONLY with a usage, a
  window that does not exist), none of them leaving an entry; the
  accepted forms; the listing by usage page then usage (r4
  `reg-list-many`, registered in another order); one entry per pair; all
  or nothing; removal, again, and of a pair never registered (TRUE);
  GetRegisteredRawInputDevices' size query.
- *data:* GetRawInputData with a null, a garbage and two stale-shaped
  handles: -1 with 6 for the size query, a short read (the size left at
  8), RID_HEADER and an unknown command; -1 with 87 for a header size of
  16, which is checked before the handle (r4 `life-bad-header-size`,
  `life-bad-command`). GetRawInputBuffer: the empty query (0, size 0),
  the empty read, a bad header size and a null size (87); with a raw
  mouse registered and no window, still empty and no QS_RAWINPUT.

Output: `FAIL nodisplay <check> <got> | want <value>`, `nodisplay
<group>: ok|fail`, `m9 mouse raw nodisplay: pass|fail`; the exit code is
the failures.

**Decision: the hands-on mode** (`m9_mouse_raw.exe hands <seconds>`, for
D428 item 8's physical sessions; `hands 0` prints the usage only). A
window H with a child K (both CS_DBLCLKS). It logs, without checking:
moves, presses, releases and double clicks with the window, the point,
the MK_* flags and GetCursorPos; both wheels with each delta, whether it
is a fraction and the running sum in notches and 120ths; capture (a
press takes it until every button is up) and WM_CAPTURECHANGED;
WM_MOUSELEAVE and WM_MOUSEHOVER (TrackMouseEvent rearmed by a move);
WM_INPUT's mouse records (relative or absolute, the deltas, the button
flags, the wheel). Keys:
- C: Doom-style capture: a raw mouse registered to H, the cursor hidden,
  ClipCursor to the client (D432's second case: relative mode);
- N: a raw mouse with RIDEV_NOLEGACY (D432's first case, no legacy
  messages);
- W: SetCursorPos to the client's centre (a warp, or ERROR_ACCESS_DENIED);
- L: ClipCursor to the client's middle half (confinement);
- R: release everything; Escape: release and quit.

The user's pointer is never left locked, hidden or confined: WM_KILLFOCUS
ends the clip and shows the cursor (a raw registration is kept, so
relative mode can resume on return, as D432 asks; R removes it); R,
Escape, the window's destruction and the end of the time release
everything; a watchdog thread ends the process three seconds after the
time with the clip ended.

**Native runs.** None yet: the case has no `windows-evidence` line, as
`m9_keyboard` had none before its native run (D420). A native run would
build this fixture with the probe, run it on `windows-2025`, and file the
output under `docs/m9-evidence/task28-mouse-raw-r1-windows`. There user32
has SendInput, so every family runs and is compared with r4, under the
probe's SendInput guard; a run that shows another difference between
native runs (the window covering B in `clicks`, a refused SendInput)
gets a rule recorded in a later decision, as D420's native runs did.

**Profiles.** `nested-wayland` and `native-windows` are release profiles;
`physical-desktop` runs it too (no input is injected; pointer movement
during the run shows only in WARP lines, which are not compared). The
no-display case is `no-display` only.

**Rules out:** goldens; comparing a family that could not run; treating a
difference no decision keeps as noise; checking minwine's device names
against the runner's hardware.
