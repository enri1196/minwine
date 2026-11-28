# D429. M9 Task 28: the pointer path from SDL to the queues, coordinates, the wheel and double clicks (amends D342, D399, D406)

- **Status:** active
- **Recorded:** 2026-11-24
- **Milestone:** M9
- **Amended by:** D442
- **Superseded by:** —

**Decision.** SDL's pointer events travel as owned values from `sys`
through the platform to the runtime. The runtime turns each one into a
*pointer record* in the input list of the thread that owns the window
under the pointer, or the capture window's thread. The record holds the
point in the canonical view, the buttons, the time and the extra
information. The receiving thread completes it when it retrieves it: hit
testing, activation and WM_SETCURSOR happen there (D430), as in Windows,
where the receiving thread does that work. The main thread therefore
never waits for a guest. Coordinates are converted once, from SDL's
logical window units through D340's views. Moves and wheel turns
coalesce as on Windows. Double clicks follow Windows' rectangle, time and
class-style rules. The rules come from native probe runs r1 to r3 of
`m9_mouse_probe`: `docs/m9-evidence/task28-mouse-probe-r1-windows` (run
45485029659), `-r2-windows` (run 45486723669) and `-r3-windows` (run
45488491093), on Windows Server 2025 build 26100. Each SendInput family
there checked that its injected input reached the probe's own window
(`sic-ok 1`).

**Decision: what crosses the layers.** Every value is owned; no SDL or
Wayland pointer crosses.
- `sys` turns SDL's mouse events into `WindowEvent` variants:
  - `PointerMotion { id, x, y, dx, dy, relative }`;
  - `PointerButton { id, button, down, x, y }`;
  - `PointerWheel { id, x, y, wheel_x, wheel_y }`;
  - `PointerFocus { id, inside }`, from SDL_EVENT_WINDOW_MOUSE_ENTER and
    LEAVE;
  - `Pointers(count)`, from mouse added and removed.

  Positions and deltas are fixed point with 8 fractional bits.
  - `dx` and `dy` are SDL's `xrel` and `yrel`.
  - `relative` is set when the window is in SDL relative mode. Only then
    are the deltas the relative pointer's unaccelerated ones
    (`SDL_waylandevents.c` 1184 to 1200).
  - Wheel values are thousandths of a notch.
  - `button` is Windows' order: left, right, middle, X1, X2. SDL's
    buttons 1 to 5 are left, middle, right, X1, X2.
  - An event's `which` of `SDL_TOUCH_MOUSEID` or `SDL_PEN_MOUSEID`
    marks touch or pen in a `source` field.
- `sys` sets two hints before video starts.
  `SDL_HINT_MOUSE_EMULATE_WARP_WITH_RELATIVE` is 0, because minwine
  decides when relative mode starts (D428, D432).
  `SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH` is 1: the click that activates a
  window is delivered on Windows (r3 `t-click-activates-b`).
- The platform passes these events through unchanged. The runtime's
  `post_events` feeds them to a new NT-layer module, `nt_layer::mouse`
  (the cursor, the pointer records, double clicks, TrackMouseEvent's
  state), as `nt_layer::keys` takes keys.

**Decision: coordinates, once.**
- SDL's point is in the toplevel's logical units, measured from its SDL
  window. minwine maps it to the toplevel's frame pixels:
  - by the toplevel's native size over its logical size (the inverse of
    `popup_offset` and D418's area);
  - in a fullscreen window whose frame keeps its aspect (D342's fit),
    through the same centred rectangle `sys::sdl::Owner::present`
    computes, with the black borders mapped to the nearest frame edge.

  The frame pixel plus the native rectangle's place gives a point in the
  toplevel's view (D340).
- *The canonical point.* The cursor is kept in the physical view.
  Conversions to a thread's view use `Topology::point`. A point converted
  down from the physical view and back is exact (D340). The fraction is
  kept for raw input only (D431); messages use whole pixels, rounded down.
- *Messages.* A client message's lParam is `MAKELPARAM` of the client
  point in the receiving window's view. A screen-coordinate message
  (WM_NC*, WM_MOUSEWHEEL, WM_MOUSEHWHEEL, WM_CONTEXTMENU, WM_NCHITTEST)
  carries the screen point in the receiving thread's view.
  - Both are signed 16-bit values. On 64-bit Windows the lParam is
    sign-extended from 32 bits: r2 `capture-negative-lparam`
    0xffffffffffecffe2 for (-30, -20).
  - MSG.pt is the screen point in the retrieving thread's view.

**Decision: the input list** (amends D406).
- Pointer records join the key messages in a thread's input list, in
  arrival order. Their QS bits:
  - motion sets QS_MOUSEMOVE (0x2; r1 `move-status` 0x20002);
  - buttons and the wheel set QS_MOUSEBUTTON (0x4; r1
    `click-status-down` 0x40004).

  Retrieval filters, PM_QS_* and MsgWait treat them as Windows treats
  them, after completion gives each one its message (D430).
- *Moves coalesce.* A motion record replaces the newest motion record
  not yet completed, if nothing came after it. r1 `move-coalesced-count`:
  three moves became one WM_MOUSEMOVE at the newest point.
- *Wheel turns coalesce.* A wheel record adds to the newest wheel record
  of the same axis if nothing came after it (r1 `t-wheel-fractions-a`:
  30 and 30 became one WM_MOUSEWHEEL of 60; `wheel-three-count 1` with
  360).
- *The message clock* is GetTickCount's, read when the platform delivers
  the event (D427). SDL's timestamps are not used.

**Decision: the message point and extra information** (amends D399).
- A posted message's MSG.pt is the cursor at the time it was posted (r1
  and r2 `posted-pt`: the point before a later move). PostMessage,
  PostThreadMessage and every host post stamp it. D399's drop targets
  then see real points.
- GetMessagePos and GetMessageTime answer for the thread's last
  retrieved message, as they do now; GetMessagePos packs its point in the
  thread's view.
- GetMessageExtraInfo answers the last retrieved input message's extra
  information:
  - 0 for the mouse;
  - Windows' pen signature 0xFF515700 for SDL's pen-synthesized events;
  - 0xFF515780 for touch-synthesized events (the signature with the
    touch bit);
  - 0 for every key.

**Decision: the buttons' key state** (amends D406).
- Removing a button message updates the input state's key array as a key
  does. VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1 and VK_XBUTTON2
  go down and toggle on each press. r1: `click-keystate-before-get 0`,
  `-after-noremove 0`, `-after-remove -127`, `-after-up 1`.
- The asynchronous state follows SDL's event at once (r1
  `click-async-before-get 1`).
- A button held when the process loses the pointer is released in the
  asynchronous state, as keys are on focus loss.
- wParam's MK_* flags come from the buttons as they are after the event:
  - MK_LBUTTON 1, MK_RBUTTON 2, MK_SHIFT 4, MK_CONTROL 8, MK_MBUTTON
    0x10, MK_XBUTTON1 0x20, MK_XBUTTON2 0x40;
  - an up carries the other buttons only: r1 `t-click-left-held-right`
    rup 0x1;
  - Shift and Ctrl are read from the receiving state's key array;
  - an X button's message carries XBUTTON1 or XBUTTON2 in the high word
    (r1 xdown 0x10020, xup 0x10000).

**Decision: the wheel.**
- *Units.* WHEEL_DELTA is 120. A notch is 120, and a fraction keeps its
  part. A per-window residual carries what is below one unit, so a
  touchpad's small steps add up exactly.
- *Direction.* Up (away from the user) and right are positive (r1
  `t-hwheel-right-a` 0x780000). SDL's values are taken as SDL gives them,
  so the compositor's natural-scrolling setting applies, as Windows'
  touchpad setting applies before an application sees the wheel. SDL
  cannot tell a wheel from a touchpad (D428); both are wheel deltas.
- *The message.* The high word of wParam is the signed delta and the low
  word the MK_* flags; lParam is the screen point.
- *Routing.* The wheel goes to the window under the pointer, a child
  first. DefWindowProc passes an unhandled wheel from a child to its
  parent with the same lParam (r1 `t-wheel-over-child-focus-a`). It goes
  to an inactive window of the process (`t-wheel-over-b-focus-a`), and
  under another window's capture it still goes to the window under the
  pointer (`t-wheel-over-b-capture-a`). This is SPI_GETMOUSEWHEELROUTING
  2, Windows 10 and 11's default and the runner's (r1
  `spi-mousewheelrouting 1 2 0`). SystemParametersInfo answers 2.
- SM_MOUSEWHEELPRESENT is 1 and SM_MOUSEHORIZONTALWHEELPRESENT 1 while
  SDL has a mouse: horizontal axis events can come from any wl_pointer.
  SPI_GETWHEELSCROLLLINES and SPI_GETWHEELSCROLLCHARS answer 3, Windows'
  defaults (r1).

**Decision: double clicks.**
- *The rule.* A press becomes WM_xBUTTONDBLCLK (or WM_NCxBUTTONDBLCLK)
  when all of these hold:
  - the previous press was the same button, on the same window;
  - it came less than GetDoubleClickTime earlier;
  - the new point lies in the rectangle centred on the previous one,
    `[x - cx/2, x - cx/2 + cx)` by `[y - cy/2, y - cy/2 + cy)`, with
    SM_CXDOUBLECLK and SM_CYDOUBLECLK (4).

  The window's class must have CS_DBLCLKS; otherwise the press stays a
  press (r3 `t-dbl-b-no-class-style`).
  - The rectangle is half open: r2's moves of 1, -1 and -2 make double
    clicks, a move of 2 does not.
  - After a double click, the next press starts again (r1 `t-triple-a`).
  - Another button's press in between cancels the pair (r1
    `t-dbl-other-button-between`), and so does a press on another window
    (`t-dbl-child-then-parent`).
  - Times are the message clock's; points are in the receiving thread's
    view.
- *The setting.* GetDoubleClickTime starts at 500. SetDoubleClickTime(0)
  sets 500, a value over 5000 sets 5000, and any other value is kept as
  given, 50 included (r1 `dblclk-*`). The setting is the process's: the
  process cannot change other programs' setting, and does not pretend to.
  SDL's own click count (its clock, a 32-pixel radius) is not used.

**Amends D342** (mouse coordinates through the fullscreen fit), **D399**
(posted messages carry the cursor point, so drop targets are found) and
**D406** (the input list holds pointer records; QS_MOUSEMOVE and
QS_MOUSEBUTTON; the buttons' key state).

**Rules out:** scaling a coordinate twice; SDL's click count or event
timestamps in messages; hit testing or WM_NCHITTEST on the main thread;
raw deltas taken from absolute positions (D431).
