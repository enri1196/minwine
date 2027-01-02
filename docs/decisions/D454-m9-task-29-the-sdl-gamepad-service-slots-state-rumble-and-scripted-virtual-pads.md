# D454. M9 Task 29: the SDL gamepad service, slots, state, rumble and scripted virtual pads

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D457, D458, D817, D943, D1655
- **Superseded by:** —

**Decision.** SDL's gamepad subsystem runs on the original main thread,
started on demand by a process's first XInput call, and its events become
owned pad records. The runtime keeps the XInput view (slots, state,
packet numbers, keystrokes, vibration) in a safe `nt_layer::gamepad`
model under its own lock, reached through a new window-bridge operation
GAMEPAD (112) that, like POWER (D436), gives the calling thread no message
queue. Rumble goes back to SDL as commands. Deterministic tests attach SDL
virtual gamepads from a script that advances one step per
`XInputEnable(TRUE)`, so the fixture uses Windows APIs only. This follows
D452 (scope) and D453 (the guest-visible rules).

**The host side (`sys`, `platform`).**
- *Start.* `sys::sdl::Owner` gains a gamepad part, started once by a
  platform command on the original main thread: it sets
  `SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS` to 1 (D452 item 5), adds the
  pinned SDL_GameControllerDB's Linux mappings with `SDL_AddGamepadMapping`
  (API priority: above SDL's built-in table, below the user's
  `SDL_GAMECONTROLLERCONFIG`, `SDL_gamepad.c` 94 to 96), and calls
  `SDL_InitSubSystem(SDL_INIT_GAMEPAD)`. It needs no video and no display:
  a console program gets pads. The command answers after a first pump, so
  the pads present at start are in their slots before the first XInput
  call returns. A failure (no udev, no SDL joystick support) is logged once
  as `restriction gamepads-unavailable` and every slot reads disconnected.
- *Pumping.* Once the gamepad part is on, the main loop pumps at least
  every 4 ms while a pad is open and every 8 ms otherwise, with or without
  video, so the state a program reads is at most about one pump old. The
  pump turns SDL's `GAMEPAD_ADDED`, `REMOVED`, `REMAPPED`, `AXIS_MOTION`,
  `BUTTON_DOWN`/`UP` and `JOYSTICK_BATTERY_UPDATED` events into owned
  records: an added pad with its SDL instance id, name, vendor, product,
  version, wireless flag, rumble capability and power state; a removed pad;
  and, at most once per pad per pump, its whole state (the fifteen XInput
  buttons from SDL's positional buttons and the six axes) read after the
  events. No SDL pointer leaves `sys`.
- *Rumble.* A `Rumble { instance, low, high }` command calls
  `SDL_RumbleGamepad`. SDL bounds a rumble's duration, so a nonzero setting
  is sent with SDL's longest duration and sent again by the runtime before
  it ends, until the program changes it; zero stops it at once. Trigger
  rumble is not used (D452).

**The runtime model (`nt_layer::gamepad`, host-tested, no SDL).**
- *Slots.* An added pad takes the lowest free slot 0 to 3; a fifth pad
  waits for a free slot in arrival order. A removed pad frees its slot at
  once; its record, keystroke queue and vibration go. An SDL instance id is
  only a key into the model; it is never a slot, and a pad that comes back
  is a new connection that takes the lowest free slot again.
- *State.* D453's conversion from the record; the packet number is a
  per-slot counter that moves only when the converted XINPUT_GAMEPAD (with
  the Guide bit, so ordinal 100 sees a change GetState does not report as
  data) differs from the last one. It starts at 1 for a new connection.
- *Keystrokes.* D453's VK_PAD_* events from consecutive states, with the
  repeat timing from the runtime's monotonic clock at each read.
- *Enable.* The process-wide flag of XInputEnable (D453): while off, reads
  of a connected slot give neutral data and the vibration is stopped on the
  host but kept in the model and sent again at enable.
- *Shutdown.* At process exit, a pad's removal and XInputEnable(FALSE)
  every nonzero vibration is stopped (`Rumble` 0, 0) before SDL closes the
  pad.

**The guest side.** `guest-dlls/xinput1_4` (preferred base
`0x3FF8_1600_0000`, next after dbghelp) checks D453's arguments itself
(index, flags, null pointers) and leaves every other answer to the
operation, whose selectors are STATE, STATE_EX, SET_STATE, CAPS, CAPS_EX,
BATTERY, KEYSTROKE, AUDIO and ENABLE. The operation writes outputs through
guarded guest memory, so a bad pointer is an access violation in the
caller, never a host fault (invariant 2). It imports ntdll and kernelbase
only.

**Scripted virtual pads (tests only).** When the environment names a
script in `MINWINE_TEST_GAMEPADS` at process start, the gamepad part also
reads it. Each line is a step: attach a virtual gamepad (SDL's virtual
joystick, type gamepad, with given name, vendor, product, wireless and
rumble support and a rumble callback that records the last values), set a
button or axis, detach, or check the last rumble values. Every
`XInputEnable(TRUE)` the program makes, besides enabling as usual,
applies the next step synchronously (through the main thread, followed by
a pump) before it returns; a program that never calls it gets the pads of
the steps before the first sync only. A failed check is logged as
`gamepad-test FAIL <line>` and the conformance case requires none. On
Windows the same fixture's calls are harmless: XInputEnable(TRUE) only
enables. Without the variable nothing is read and no virtual pad exists.

**What this rules out.** Any input path below SDL; per-thread or per-window
pad state; a round trip to the main thread on XInputGetState; slots keyed
by SDL instance ids; leaving a motor running after the program, the pad or
the process is gone; a test-only export or private guest ABI for the
fixture.
