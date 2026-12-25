# D428. M9 Task 28: scope, raw input, relative mode and the cursor contract

- **Status:** active
- **Recorded:** 2026-11-24
- **Milestone:** M9
- **Amended by:** D1208
- **Superseded by:** —

**Decision.** Task 28 covers its 18 ledger rows plus four rows the ledger
gave to others: `GetMessagePos` and `GetMessageExtraInfo` (from Task 23)
and `WindowFromPoint` and `ChildWindowFromPointEx` (from post-M9). Raw
input covers the mouse and the keyboard; other HID usages register and
report no device. minwine enters SDL's relative mouse mode on the patterns
below, and SetCursorPos warps only inside the surface that has the pointer.
`SendInput` and `mouse_event` stay post-M9. The user accepted these eight
recommendations on 2026-11-24, before any code. There is no standing
approval: each commit, push and native run is asked for in the chat.

**Context** (orientation on 2026-11-24, `master` at `9a8de4b`; notes in
`target/m9/task-28/task28-progress.md`):
- *The targets' imports,* regenerated per file from Task 22's copies with
  `x86_64-w64-mingw32-objdump -p` (`target/m9/task-28/mouse-imports.tsv`):
  - `chocolate-doom.exe` imports no user32 mouse function itself. It calls
    `SDL_SetRelativeMouseMode` and `SDL_WarpMouseInWindow` in its bundled
    `SDL2.dll`, which is SDL 2.32.8. That DLL imports ClipCursor,
    GetClipCursor, GetCursorPos, SetCursorPos, GetDoubleClickTime,
    GetMessageExtraInfo, RegisterRawInputDevices, GetRawInputData,
    GetRawInputDeviceInfoA, GetRawInputDeviceList, TrackMouseEvent and the
    capture functions. The bundle's `SDL3.dll` is loaded only by
    `libfluidsynth-3.dll`; it adds GetRawInputBuffer and GetMessagePos.
  - Notepad++ (`notepad++.exe`, `updater/GUP.exe`): GetCursorPos,
    GetDoubleClickTime, ShowCursor, TrackMouseEvent, `_TrackMouseEvent`,
    `mouse_event`, WindowFromPoint, ChildWindowFromPointEx, DragQueryPoint.
  - SumatraPDF: GetCursorPos, GetMessagePos, SendInput, WindowFromPoint,
    TrackMouseEvent. OpenTTD: SetCursorPos, ShowCursor, TrackMouseEvent.
- *The pinned SDL 3.4.20,* read for behaviour (`target/deps/`):
  - It has no raw device events. The relative pointer's unaccelerated
    deltas reach SDL's motion events only in relative mode, which SDL
    keeps only while the window also has the seat's keyboard focus
    (`SDL_waylandevents.c` 1184 to 1200, 3722 to 3745). Outside relative
    mode, `xrel` comes from accelerated absolute positions.
  - Relative mode is a pointer lock; `SDL_SetWindowMouseRect` is a
    confinement made only with input focus; both end on keyboard focus
    loss.
  - `SDL_CaptureMouse` is unsupported on Wayland. Motion outside the
    window reaches it only during the compositor's implicit grab while a
    button is held.
  - Warping uses `wp_pointer_warp_v1` on the surface that has the pointer.
    With `SDL_HINT_MOUSE_EMULATE_WARP_WITH_RELATIVE` (default on) SDL
    enters relative mode by itself after two centre warps within 30 ms
    with the cursor hidden.
  - The wheel arrives as notches (value120 / 120) or, for a touchpad, as
    continuous values / 10; the axis source is ignored.
  - SDL's click count uses its own clock and a 32-pixel radius.
- *The compositor* (COSMIC, `target/m9/task-27/compositor-globals.txt`)
  offers `zwp_relative_pointer_manager_v1`, `zwp_pointer_constraints_v1`,
  `wp_pointer_warp_v1` and `wp_cursor_shape_manager_v1`. minwine reaches
  them only through SDL (D376).

**The user's answers (2026-11-24).**
1. *Scope.* The 18 rows (16 user32, comctl32 `_TrackMouseEvent`, the
   private `input-device-bridge`). Added by a scope rule:
   `GetMessagePos` and `GetMessageExtraInfo` (the message point and extra
   information are Task 28's in substance, as D405 moved TranslateMessage),
   and `WindowFromPoint` and `ChildWindowFromPointEx` (Task 26 built them;
   routing uses the same hit test). Left post-M9: `DragDetect` (no target
   imports it), shell32 `DragQueryPoint` (drops from other clients, D373),
   `SendInput` and `mouse_event` (answer 6). The private
   `input-device-bridge` row is closed by this task as window-bridge
   operation 107, at the close-out.
2. *Raw input.*
   - Mouse (usage page 1, usage 2) and keyboard (1, 6) registrations are
     served. RAWKEYBOARD comes from Task 27's key path (set-1 scan codes,
     the E0 and E1 prefixes, the virtual key, the message).
   - Other HID usages register as on Windows and report no device, so
     they never produce input.
   - GetRawInputDeviceList reports one mouse and one keyboard per seat
     (SDL has one mouse id per seat, not per physical device). Their
     names are minwine's own; no vendor or product id is invented.
   - `RIDEV_INPUTSINK` registers, and input still arrives only while the
     process has the focus. It stays documented `partial` with a
     restriction line at registration. The reason given: SDL2's raw-input
     joystick code is believed to register with it, so refusing it could
     break that code's start; to be checked before the decision on raw
     input is recorded.
3. *Relative mode.* minwine enters SDL relative mode for the foreground
   window when either:
   - a raw mouse is registered with `RIDEV_NOLEGACY` or
     `RIDEV_CAPTUREMOUSE`; or
   - the cursor is hidden over the window (ShowCursor below 0 or
     SetCursor(NULL)) while ClipCursor keeps it inside the client: SDL2's
     relative mode on Windows (raw input, a hidden cursor, ClipCursor).

   While it is on, WM_INPUT carries the unaccelerated deltas; GetCursorPos
   and WM_MOUSEMOVE follow a virtual cursor that the deltas move and
   SetCursorPos places, so a game that recentres works. It ends on focus
   loss, the window's destruction, `ClipCursor(NULL)`, the cursor shown
   again or the raw registration removed. ClipCursor with a visible
   cursor is pointer confinement to the part of the rectangle inside the
   window; GetClipCursor answers the rectangle the program set. minwine
   turns SDL's warp emulation off, so relative mode starts only by these
   rules.
4. *SetCursorPos.* Inside the window that has the pointer: a real warp
   through the compositor, TRUE. Elsewhere: FALSE with
   ERROR_ACCESS_DENIED (5), as Windows answers when its desktop does not
   hold the input, and a restriction line. Answering TRUE with only
   GetCursorPos's answer moved was ruled out as a false success.
5. *Wheel routing* follows the native probe. The expectation is Windows
   10 and 11's default (the window under the cursor); the compositor
   already sends the wheel only to the surface under the pointer.
6. *`SendInput` and `mouse_event`* stay post-M9, as D405 kept SendInput.
   Their imports keep the logging thunk.
7. *Native runs.* Each commit, push and workflow run is approved in the
   chat when it comes up. Before each injected mouse event the probe
   checks that its own window is the foreground window and that the point
   is inside one of its windows; otherwise it prints a refusal line once
   and sends nothing. It releases every button before destroying its
   windows (Task 27's runner shut down twice when injected keys reached
   the desktop).
8. *The physical desktop.* Two hands-on sessions with the screen
   unlocked: after the slices for messages, routing, the wheel and the
   cursor functions (clicks, double clicks, capture drags, wheel and
   touchpad, fractional scaling), and after the relative-mode slice
   (movement near edges, release on focus loss, Doom-style capture, the
   menus, controls and DoDragDrop by mouse).

**Consequences.** Later decisions settle, from the native probe: the
pointer path from SDL to the queues, routing and hit testing, activation
clicks, double clicks and the wheel, the raw-input records and their
lifetimes, relative mode and confinement as built, and the restriction
rows in D376's format.

**Rules out:** raw motion rebuilt from accelerated positions; a warp,
global position or background input presented as real when Wayland did
not provide it; input synthesized through uinput or a virtual pointer; a
success stub for anything in scope; Wine or ReactOS code or data (D1).
