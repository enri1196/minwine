# D463. M9 Task 30: the DirectInput input path, buffers, acquisition, focus, exclusive modes and window-bridge operation 113

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** DirectInput's devices live in a safe host model,
`nt_layer::dinput`, under the desktop state (`Desktop`) that already
holds raw input. It is fed from the same events that make window messages
and raw input: nothing is decoded twice. The guest DLLs (D460) reach it
through a new window-bridge operation, DINPUT (113). Immediate state,
buffered records, sequence numbers, overflow, event notification,
acquisition, focus loss and the exclusive modes follow native runs r2 and
r3 (digest sections 9 and 13 of
`docs/m9-evidence/task30-dinput-probe-digest.md`). A non-exclusive mouse
reports pointer deltas, as the user chose on 2026-11-26. This follows
D459 to D462.

**The model** (`nt_layer::dinput`, host-tested against `VecMemory`, no
SDL). It holds a per-process table of devices. Each device has an id
packing a slot and a generation, checked on every call, and:
- its kind (keyboard, mouse, pad, joystick);
- whether it belongs to a legacy object (D460);
- its data format, as the matched objects with their format offsets
  (D461);
- its cooperative window and flags, its acquisition state, its buffer
  and BUFFERSIZE, its overflow flag, its notification event;
- the per-object properties (range, dead zone, saturation, APPDATA);
- its immediate state.

One **sequence counter** serves the whole process (r2
`dm-interleave k+0 m+1 k+2 m+3`). Every keyboard or mouse event takes a
number, whether or not a device records it: dropped, flushed and absent
objects still consume numbers. The X and Y records of one pointer event
share a number. A pad's or joystick's changed state takes one number per
pump.

**Feeding** (runtime, on the input paths that exist).
- *Keyboard and mouse:* at `runtime::rawinput::deliver`, which every key
  and pointer event already reaches. The model gets each event before raw
  input does.
  - A key's object is its DIK code: the set-1 scan code, with 0x80 for
    an E0 key; Pause is 0xC5. A key with no scan code makes no record
    (r2: a virtual-key-only key gave none). Auto-repeats make no record:
    DirectInput reports changes.
  - The mouse's buttons, its wheel (Z, ±120 per notch from SDL's 120ths)
    and its motion are recorded as below.
- *Pads:* at Task 29's pad waker (D454). Each pump's whole state is
  compared with the device's last one, and each object that changed makes
  a record.
- *Joysticks:* the same, from new joystick records (below).
- *Time stamps* are the event's message time (GetTickCount's clock), or
  the pump time for pads and joysticks.

**Mouse motion.**
- *Exclusive, acquired, foreground:* the mouse uses SDL relative mode
  and records SDL's unaccelerated deltas, with fractions carried, as
  Task 28's raw mouse does (D428 item 3, D431).
- *Non-exclusive* (the user's choice, 2026-11-26): motion is the
  difference between successive pointer positions, in physical pixels,
  as the compositor has accelerated them. Windows gives a DirectInput
  mouse no motion for absolute input (r2 `dm-absinj-*`). On Wayland, a
  window without the pointer lock gets positions only, so a strict copy
  would leave such a mouse motionless.
  - The first non-exclusive acquire logs `restriction
    directinput-mouse-motion accelerated` once.
  - Motion is reported only while the pointer is over the process's
    surfaces (the compositor's implicit grab included), since that is
    when Wayland reports it.
- *State.* GetDeviceState's lX and lY are the deltas since the last
  GetDeviceState in relative axis mode (r2 `dm-two-state 5`). In
  absolute axis mode they are a running sum from 0 (Windows' starting
  value is arbitrary, r2 and r3 `dm-abs-*`). lZ follows the same rules.

**Buffers** (digest 9, 13.3).
- BUFFERSIZE N keeps the newest N − 1 records; BUFFERSIZE 1 keeps none.
  A record that does not fit drops the oldest and sets the overflow
  flag. The next GetDeviceData, with or without `DIGDD_PEEK`, answers
  `DI_BUFFEROVERFLOW` (1) and clears the flag.
- BUFFERSIZE 0 makes GetDeviceData `DIERR_NOTBUFFERED`, which is checked
  before acquisition.
- GetDeviceData's record size:
  - a DirectInput 8 device takes only 24 (`E_INVALIDARG` otherwise, the
    count untouched);
  - a legacy device takes only 16. Any other size answers `S_OK`, writes
    nothing and leaves the count (r3 `ld3-cb24-*`).
- GetDeviceData's other rules:
  - records come oldest first, at most the count asked for;
  - a count of 0 answers `S_OK` with 0;
  - a NULL buffer with INFINITE flushes, or with PEEK counts;
  - `uAppData` is the object's APPDATA, all ones by default.
- GetDeviceState wants exactly the format's size (`E_INVALIDARG`, nothing
  written, otherwise) and writes exactly that.
- *Notification:*
  - SetEventNotification refuses any handle while one is set
    (`DIERR_HANDLEEXISTS`) and is `DIERR_ACQUIRED` while acquired;
  - NULL clears; an invalid handle is `E_HANDLE`;
  - the event is set once per input event that reaches the device;
  - Acquire and Unacquire never set it.
  The model keeps a reference to the event object, not the handle.

**Acquisition and focus** (digest 9, 13.5).
- *Acquire:*
  - without a format: `E_INVALIDARG`;
  - when already acquired: `S_FALSE`;
  - a foreground device whose window is not the foreground window:
    `DIERR_OTHERAPPHASPRIO`;
  - an unplugged game controller: `DIERR_UNPLUGGED` (D462).
- *Unacquire* when not acquired (or lost): `S_FALSE`.
- *Locked while acquired:* SetDataFormat, SetCooperativeLevel,
  SetEventNotification and setting BUFFERSIZE answer `DIERR_ACQUIRED`.
- *Which events a device gets.* A foreground device records events while
  its cooperative window is the foreground window. A background keyboard
  or mouse records events while the process holds the keyboard focus or
  the pointer (D431's rule: no background input on Wayland). The first
  such acquire logs `restriction directinput-background absent`. Game
  controllers record events whatever the focus (D452 item 5).
- *Losing the device.* When a foreground device's window stops being
  the foreground window, or is destroyed, the device is lost:
  - reads and GetDeviceState answer `DIERR_INPUTLOST` until the next
    Acquire, even once the window is foreground again;
  - a failed Acquire turns it into `DIERR_NOTACQUIRED`;
  - a successful one resumes with the buffer as it was (r3 `dl-*`);
  - events in between are not recorded.
- *The end.* A device's last Release, its re-Initialize and the
  process's end unacquire it.

**Exclusive modes** (digest 9, 13.4; the user's cooperative-level rule,
D459 item 5).
- *Keyboard:* while a foreground exclusive keyboard is acquired, the
  process's legacy key messages stop: WM_KEYDOWN, WM_KEYUP, WM_CHAR and
  their SYS forms (r2 `dx-kbd-msgs-acquired 0`). This is what
  RIDEV_NOLEGACY does for raw input (D431). Key state still follows.
- *Mouse:* while a foreground exclusive mouse is acquired:
  - the window is in SDL relative mode and the cursor is hidden;
  - the process's legacy mouse messages stop;
  - GetCursorPos follows a virtual cursor, which starts at the centre of
    the window's rectangle (r3 `dx-mouse-acquired-cursor-rel
    window-centre`);
  - nothing is clipped.

  Unacquire, focus loss and the window's destruction end it: the cursor
  is shown and goes back where it was before the Acquire (r3
  `dx-mouse-unacquired-cursor-rel before`). Task 28's relative-mode
  rules (D428 item 3) apply otherwise.

**Window-bridge operation 113, DINPUT.** As GAMEPAD (112, D454), it gives
the calling thread no message queue. Its selectors cover:
- the list of devices (with their instance data) and creating, closing
  and re-initializing a device;
- the capabilities, object list and object information;
- the data format, the cooperative level, getting and setting a
  property;
- Acquire, Unacquire, Poll, the state and the records;
- the notification event and the device status.

`docs/abi.md` lists the selectors with their arguments. Outputs follow
xinput1_4's pointer design (D457): the operation writes into the DLL's
own buffer, and the DLL copies to the caller only when the answer writes,
so a bad caller pointer faults in the caller's thread. EnumDevices and
EnumObjects fetch the list first, then call the program's callback in the
guest, with no host lock held.

**The SDL side.**
- *Joysticks.* Task 29's gamepad part (`sys::sdl::gamepad`) also opens
  every joystick SDL reports that is not a gamepad (`SDL_IsGamepad`
  false). It produces owned records:
  - an added joystick with its instance id, name, ids and counts of
    axes, buttons and hats;
  - a removed joystick;
  - at most once per joystick per pump, its whole state (axes, button
    bits, hats).

  `nt_layer::gamepad` ignores them, so XInput never sees a joystick
  (D452).
- *Starting it.* The part starts at the first DirectInput call that may
  involve a game controller: EnumDevices for every device or for a game
  controller class or type, CreateDevice, GetDeviceStatus or FindDevice
  for a GUID that is not the keyboard's or the mouse's. It starts as
  D454 says.
- *Scripts.* D454's test script (`MINWINE_TEST_GAMEPADS`) gains a
  joystick step: an SDL virtual joystick with given counts and ids that
  is not a gamepad. It also gains a step setting a hat. Steps still
  advance one per `XInputEnable(TRUE)`, so the DirectInput fixture uses
  Windows APIs only and, on Windows, only enables XInput.

**What this rules out.** A second decoding of key or pointer events for
DirectInput; motion rebuilt for an exclusive mouse from accelerated
positions; keyboard or mouse input recorded in the background; a
foreground device that keeps recording after its window loses the
foreground; host locks held across program callbacks; any input path
below SDL.
