# D432. M9 Task 28: the cursor functions, relative mode, confinement, warping and the restriction rows (amends D369, D376)

- **Status:** active
- **Recorded:** 2026-11-24
- **Milestone:** M9
- **Amended by:** D995, D1647, D1653
- **Superseded by:** —

**Decision.** GetCursorPos, SetCursorPos, ClipCursor and their physical
variants answer and fail as native runs r1 and r2 show (D429's evidence).
Each turns into a compositor request through SDL only where Wayland has
one:
- a warp inside the surface the pointer is over (`wp_pointer_warp_v1`);
- a confinement inside the process's focused surface (pointer
  constraints);
- SDL relative mode (the relative pointer and a lock).

minwine enters and leaves relative mode by D428's rules. Like text input
(D418), it syncs the SDL state from the runtime when a window-bridge call
or a retrieval can have changed it. What Wayland cannot do is reported in
D376's format and never claimed.

**Decision: the cursor's position.**
- *GetCursorPos* answers the cursor in the caller's view (D340, D429). It
  is the last point SDL reported over the process's surfaces, or the
  point SetCursorPos or relative mode set.
  - Over another client it stays the last known point. The first query
    made while the pointer is outside the process's surfaces logs
    `restriction cursor-position-stale absent`.
  - A null pointer is FALSE with 998 (r1 `getcursorpos-null`); a bad one
    too (r1 `getcursorpos-bad-pointer 0 998`).
- *GetPhysicalCursorPos* and *SetPhysicalCursorPos* use the physical view
  (D340). Under the 96-dpi runner they equal the logical functions (r1
  `physical-vs-logical same`).
- *SetCursorPos(x, y)* first clamps the point to the clip rectangle and
  then to the virtual screen (r1 `cursor-after-outside` at the bottom-left
  corner, `cursor-clipped-*`).
  - If the point is in the surface of a toplevel or popup the pointer is
    over, minwine warps there with `SDL_WarpMouseInWindow` (in that
    window's logical units, D429). The cursor takes the point at once,
    and a pointer record follows, so the window gets WM_MOUSEMOVE as on
    Windows (r1 `t-sic-abs`).
  - Elsewhere (another client's area, no pointer over the process) it is
    FALSE with ERROR_ACCESS_DENIED (5), the answer Windows gives when its
    desktop does not take the input (D428), and logs
    `restriction cursor-warp-outside absent` once.
  - In relative mode it moves the virtual cursor and succeeds (below).

**Decision: ClipCursor and GetClipCursor.**
- *Rules* (r1 and r2 `clip-*`):
  - `ClipCursor(NULL)` always succeeds and ends the clip.
  - A rectangle from a process none of whose windows is foreground is
    FALSE with ERROR_ACCESS_DENIED (r1: 0 5 before the probe had a
    window; r2 `clip-fg-*`: 1 0 in the foreground).
  - In the foreground:
    - a rectangle is cut to the virtual screen (`clip-fg-beyond`);
    - an inverted rectangle ends the clip, which then covers the virtual
      screen (`getclip-after-fg-inverted 0,0,1024,768`);
    - an empty rectangle is kept and pins the cursor at
      (min(max(x, left), right - 1), ...) (r1 `cursor-after-empty
      149,119`).
  - A bad pointer is FALSE with 998.
  - GetClipCursor answers the clip, or the virtual screen without one,
    in the caller's view. A null pointer is FALSE with 998.
- *Ends.* The clip is kept across activation changes inside the process
  and a window's destruction (r1 `clip-after-activate-other kept`,
  `clip-after-destroy-active kept`). It ends when the process loses the
  foreground: the native focus going to another client, or a minimize
  (`clip-after-minimize reset`).
- *Natively.* While the process has the native focus, the part of the
  clip inside the surface of the foreground window's toplevel becomes
  `SDL_SetWindowMouseRect`, a pointer confinement, in that window's
  logical units. The part outside every surface cannot be enforced. The
  first such clip logs `restriction clip-beyond-surface absent`, while
  GetClipCursor still answers the program's rectangle. SDL makes the
  confinement only with the keyboard focus and drops it on focus loss,
  which matches the clip's end above.

**Decision: relative mode** (D428's rules made precise).
- *On.* The foreground state's active toplevel enters
  `SDL_SetWindowRelativeMouseMode(true)` while the process holds the
  native focus and either:
  - a raw mouse is registered with RIDEV_NOLEGACY or RIDEV_CAPTUREMOUSE;
    or
  - the cursor is hidden over the window (ShowCursor below 0, or a null
    cursor, D369) and a clip lies inside that window's client.

  The second case is SDL2's relative mode on Windows, which Chocolate
  Doom's `SDL2.dll` uses: raw input, a hidden cursor, ClipCursor to the
  window.
- *While on:*
  - SDL hides the pointer, locks it and reports unaccelerated deltas.
  - Raw input gets them as relative records (D431).
  - The cursor becomes virtual: deltas move it, clamped to the clip, then
    to the virtual screen. SetCursorPos places it without a warp, so a
    game recentring it works.
  - WM_MOUSEMOVE follows the virtual cursor as a legacy message, unless
    RIDEV_NOLEGACY holds.
  - GetCursorPos answers the virtual cursor.
- *Off* when any condition fails: focus loss (SDL drops the lock and
  minwine ends the clip as above), the window's destruction or deactivation,
  `ClipCursor(NULL)`, the cursor shown again, the raw registration removed.
  SDL warps the pointer back to the virtual cursor's place when it leaves
  relative mode. A registration that holds across a focus loss turns
  relative mode on again when the focus returns. That restores the
  cursor policy on re-entry, as Task 28 asks.
- *The SDL commands.* The platform's video commands gain:
  - `RelativeMouse { id, on }`;
  - `MouseRect { id, rect }` (`None` clears);
  - `Warp { id, x, y }`.

  The runtime keeps what it last sent and sends only changes. It checks
  at operation 107's calls, at focus and window-lifetime operations, at
  ShowCursor and SetCursor, and at each retrieval, which follows native
  focus changes (D418's pattern). SDL's warp emulation is off (D429), so
  nothing else starts relative mode.

**Decision: ShowCursor and the cursor's shape** (amends D369).
ShowCursor keeps D369's per-process count starting at 0 (r1
`showcursor-*`). Its effect over the process's surfaces stays D369's.
The count now also feeds relative mode's condition.

**ABI.** Window-bridge operation **107 MOUSE** (the private
`input-device-bridge` row) has selectors for:
- pointer completion (COMPLETE, the POINTER retrieval record of D430);
- the cursor position (get and set, logical and physical) and the clip;
- the double-click time;
- TrackMouseEvent;
- raw-input registration, the device list and information, data and
  buffer reads.

They are listed in `docs/abi.md` with the implementation. No syscall and
no private message is needed: completion rides on retrieval, and posts
use real messages.

**The restriction rows** (D376's format, amends D376):

| Windows behaviour | Category | What minwine does | Decision |
|---|---|---|---|
| GetCursorPos while the pointer is over another client | Absent (protocol) | The last point seen over the process; `restriction cursor-position-stale` once | D432 |
| SetCursorPos outside the surface the pointer is over | Absent (protocol) | FALSE, ERROR_ACCESS_DENIED; `restriction cursor-warp-outside` once | D428, D432 |
| ClipCursor to an area outside the process's surfaces | Absent (protocol) | Confined to the part inside the foreground toplevel; GetClipCursor answers the program's rectangle; `restriction clip-beyond-surface` once | D432 |
| Capture of motion over other clients without a button held | Absent (protocol), as on Windows | Nothing delivered there; with a button held the compositor's implicit grab delivers | D430 |
| Background raw input (RIDEV_INPUTSINK, RIDEV_EXINPUTSINK) | Absent (protocol) | Registered; input only while the process has the focus; `restriction raw-input-background` once | D431 |
| Raw relative motion outside relative mode | Absent (SDL) | Absolute virtual-desktop records (MOUSE_MOVE_ABSOLUTE) | D431 |
| Per-device raw input, HID reports, device names | Absent (SDL) | One mouse and one keyboard per seat; HID usages register without devices | D431 |
| Wheel or touchpad source | Absent (SDL) | Both as wheel deltas | D429 |
| Mouse settings of other programs (double-click time, hover, speed) | Windows-local | Per process | D429, D430 |
| Synthetic input (SendInput, mouse_event) | Windows-local, post-M9 (D428) | Not exported | D428 |

**Telemetry.** The runtime may log the delay from SDL's event timestamp
to the message's retrieval, as an internal measure only. No figure is
presented as input-to-photon latency.

**Amends D369** (ShowCursor's count feeds relative mode) and **D376**
(the rows above).

**Rules out:** a warp, a global position or a confinement reported as
done when the compositor was not asked or could not; relative mode
started by SDL's heuristics; Wayland calls outside SDL (D376); pointer
acceleration applied by minwine.
