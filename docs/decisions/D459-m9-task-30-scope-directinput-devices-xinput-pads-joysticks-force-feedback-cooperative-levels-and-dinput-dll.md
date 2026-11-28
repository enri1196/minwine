# D459. M9 Task 30: scope, DirectInput devices, XInput pads, joysticks, force feedback, cooperative levels and dinput.dll

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 30 ships `dinput8.dll` and the legacy `dinput.dll`,
each with its creation function, `DllGetClassObject` and
`DllCanUnloadNow`, and registers their COM classes in the prefix so that
`CoCreateInstance` finds them. DirectInput serves the system keyboard,
the system mouse, every SDL-mapped pad (shown as Windows shows an XInput
pad) and every SDL joystick that has no gamepad mapping (as a generic
joystick). No device has force feedback. Keyboard and mouse cooperative
levels follow Task 28's raw-input rules. The native probe may inject
keyboard and mouse input into its own window. The user chose these eight
answers on 2026-11-26, before any code. There is no standing approval:
each commit, push, native run and download is asked for in the chat.

**Context** (orientation on 2026-11-26, `master` at `eb58aa4`):
- *The ledger* gives Task 30 three `dinput8.dll` rows (`DirectInput8Create`,
  `DllCanUnloadNow`, `DllGetClassObject`, rule `dinput8-basics`), all
  `missing`. `DllRegisterServer`, `DllUnregisterServer` and
  `GetdfDIJoystick` are post-M9 (rule `dinput8-post`). `dinput.dll` has no
  `tier` line in `api/scope.txt`, so it is not in the ledger.
- *The targets.* No target imports `dinput8.dll` or `dinput.dll`
  statically (Task 22's copies). Chocolate Doom's bundled `SDL2.dll` and
  `SDL3.dll` reach DirectInput at run time through
  `CoCreateInstance(CLSID_DirectInput8, IID_IDirectInput8W)` and
  `IDirectInput8::Initialize`. The pinned SDL 3.4.20 source
  (`src/joystick/windows/SDL_dinputjoystick.c`,
  `src/haptic/windows/SDL_dinputhaptic.c`) enumerates
  `DI8DEVCLASS_GAMECTRL` with `DIEDFL_ATTACHEDONLY`, reads
  `DIPROP_GUIDANDPATH`, `DIPROP_VIDPID` and `DIPROP_PRODUCTNAME`, and skips
  a device whose path contains `IG_` or whose ids are an Xbox pad's, since
  its XInput backend has that device. For the others it uses
  SetCooperativeLevel(EXCLUSIVE | BACKGROUND), its own data format,
  GetCapabilities, EnumObjects, `DIPROP_RANGE`, `DIPROP_DEADZONE`,
  `DIPROP_BUFFERSIZE`, Acquire, Poll, GetDeviceData, GetDeviceState and
  the force-feedback calls.

**The user's answers (2026-11-26).**
1. *Device kinds:* the keyboard, the mouse and game controllers. The
   keyboard and mouse come from Task 27's key path and Task 28's pointer
   path; the pads from Task 29's SDL gamepad service.
2. *XInput pads in DirectInput* (D452 item 2 left this to Task 30). Every
   SDL-mapped pad is an XInput pad under minwine, so DirectInput lists it
   as Windows lists an XInput pad, following Microsoft's documentation
   "XInput and DirectInput":
   - a game controller with the XInput HID layout: both triggers on one
     Z axis, ten buttons and a POV hat, no Guide button;
   - no force feedback;
   - the pad's real vendor and product ids;
   - `IG_` in its device path.

   SDL and other XInput-aware programs then skip it and use XInput, and
   programs that only know DirectInput still see the pad. No pad is
   presented twice to a program that follows Microsoft's rule.
3. *Joysticks without a gamepad mapping* (flight sticks, wheels, pedals),
   which XInput does not see (D452), are served as generic DirectInput
   joysticks: each SDL joystick's axes, buttons and hats become
   DirectInput objects. No such device is available for a physical test,
   so this path is tested with SDL virtual joysticks only, and its
   status says so.
4. *Force feedback: none.* No device has force-feedback objects or
   effects. `DIDC_FORCEFEEDBACK` is clear, and CreateEffect and the
   force-feedback commands fail as Windows answers for a device without
   force feedback. Rumble stays XInput's (Task 29).
5. *Cooperative levels* follow Task 28's raw-input rules (D428, D431):
   - foreground: data while the window has the focus;
   - an exclusive mouse uses SDL relative mode (a pointer lock with a
     hidden cursor), as a `RIDEV_NOLEGACY` raw mouse does;
   - an exclusive keyboard behaves as the native probe shows;
   - background is accepted as on Windows but delivers keyboard and mouse
     data only while the process has the focus, with a restriction line,
     as `RIDEV_INPUTSINK` (D431);
   - combinations Windows refuses fail with Windows' code;
   - pads deliver whatever the focus (D452 item 5).
6. *Native probe input.* The probe on the Windows runner may inject
   keyboard and mouse input with SendInput into its own foreground window,
   with Task 28's safeguards: it checks the foreground window and the
   point before each event, refuses once otherwise, and releases every key
   and button before it exits. Buffered and immediate data, sequence
   numbers, `DI_BUFFEROVERFLOW`, acquisition loss and the focus rules get
   native evidence. The runner has no game controller, so pad and joystick
   data rules follow Microsoft's documentation, marked unobserved.
7. *Hands-on session:* a DualSense, a Steam Controller, and the keyboard
   and mouse. No unmapped joystick is available.
8. *Exports and registration.*
   - `dinput8.dll`: `DirectInput8Create`, `DllCanUnloadNow`,
     `DllGetClassObject` (the ledger's three rows).
   - `dinput.dll`, added by the user: `DirectInputCreateA`,
     `DirectInputCreateW`, `DirectInputCreateEx`, `DllCanUnloadNow`,
     `DllGetClassObject`, for programs written for DirectInput 7 and
     before. It gets a `tier` line and a Task 30 scope rule, so the
     ledger gains its rows.
   - The classes `CLSID_DirectInput8` and `CLSID_DirectInputDevice8`
     (and the legacy `CLSID_DirectInput` and `CLSID_DirectInputDevice`)
     are registered in the prefix's `HKCR\CLSID` with `InprocServer32`
     naming the DLL, which is SDL's route (D319's lookup).
   - `DllRegisterServer`, `DllUnregisterServer` and `GetdfDIJoystick` stay
     post-M9 in both DLLs.

**Taken by the agent within the task's instructions**, to be checked
against the native runs and recorded in the design decisions that follow:
- One input stream per device kind feeds both immediate and buffered
  data: the keyboard and mouse records come from the same events as the
  window messages and raw input, and the pad records from Task 29's
  per-pump states. Nothing is decoded twice.
- Device instance GUIDs are minwine's own and stable: the system keyboard
  and mouse use `GUID_SysKeyboard` and `GUID_SysMouse` as on Windows; a
  pad's or joystick's instance GUID is derived from its ids and its
  order, never from an SDL instance id alone.
- The action-mapping methods (`EnumDevicesBySemantics`,
  `ConfigureDevices`, `BuildActionMap`, `SetActionMap`, `GetImageInfo`)
  are out of scope and fail visibly with the code the design decision
  names; the native probe records what Windows answers for them.

**What this rules out.** Force-feedback effects built on two-motor
rumble; keyboard or mouse input delivered in the background; a pad shown
twice in a form Microsoft's rule cannot tell apart; any input path below
SDL; joysticks presented as tested on real hardware.
