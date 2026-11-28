# D452. M9 Task 29: scope, XInput exports, pads, mappings, background input and test devices

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 29 ships `xinput1_4.dll` with its seven ledger exports
and the two ordinal-only exports SDL looks up, 100 (`XInputGetStateEx`) and
108 (`XInputGetCapabilitiesEx`). Every gamepad SDL maps becomes an XInput pad.
SDL 3.4.20's built-in mapping table is used together with a pinned copy of
the community SDL_GameControllerDB. Pad state reaches the program whatever
the focus, as on Windows. Native evidence covers the disconnected and
error paths only; connected rules follow Microsoft's documentation, marked
unobserved. minwine's own deterministic tests drive SDL virtual joysticks.
XInputGetKeystroke is implemented. The user chose these eight answers on
2026-11-26, before any code. There is no standing approval: each commit,
push, native run and new download is asked for in the chat.

**Context** (orientation on 2026-11-26, `master` at `7ebb5b1`):
- *The ledger* gives Task 29 seven `xinput1_4.dll` rows (`XInputEnable`,
  `XInputGetAudioDeviceIds`, `XInputGetBatteryInformation`,
  `XInputGetCapabilities`, `XInputGetKeystroke`, `XInputGetState`,
  `XInputSetState`), all `missing`, through the `xinput` rule of
  `docs/m9-scope-rules.tsv`.
- *The targets.* None imports an XInput DLL statically. Chocolate Doom's
  bundled `SDL2.dll` and `SDL3.dll` (Task 22's copies) load
  `XInput1_4.dll`, then `XInput1_3.dll`, then `XInput9_1_0.dll` at run
  time. The pinned SDL 3.4.20 source (`src/core/windows/SDL_xinput.c`)
  takes ordinal 100 before `XInputGetState`, then `XInputSetState`,
  `XInputGetCapabilities`, ordinal 108 and `XInputGetBatteryInformation`.
- *The pinned SDL build* has the joystick, haptic, HIDAPI, HIDAPI joystick
  and libudev parts on (`target/deps/sdl3-build/CMakeCache.txt`). On Linux
  its HIDAPI Steam Controller driver is on by default. SDL drops pad events
  while none of its windows has the focus unless
  `SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS` is set.

**The user's answers (2026-11-26).**
1. *Controllers for the hands-on session:* a DualSense and a Steam
   Controller, connected together for the two-pad and hotplug checks. No
   Xbox controller is available, so the physical session has no
   Xbox-type pad.
2. *Which pads.* Every gamepad SDL has a mapping for becomes an XInput
   pad, not only Xbox-type pads. This differs from Windows on purpose: on
   Windows a DualSense or a Steam Controller is not an XInput device
   without Steam Input. DirectInput's view of the same pads is Task 30's.
3. *Exports.* `xinput1_4.dll` exports the seven documented functions and
   ordinals 100 and 108, which have no name on Windows. `xinput1_3.dll` and
   `xinput9_1_0.dll` are not shipped until a selected target imports them
   (the task's rule). SDL loads `XInput1_4.dll` first, so the bundled SDLs
   need neither.
4. *Mappings.* SDL's built-in table plus a pinned copy of
   SDL_GameControllerDB (`gamecontrollerdb.txt`, zlib licence) at a fixed
   commit with its hash, and an xtask command that updates the pin
   reproducibly. `SDL_GAMECONTROLLERCONFIG` still overrides both, as SDL
   documents. The copy gets its own dependency decision when it is added
   (`claude.md` "Hard rules").
5. *Background input.* Pad state flows whatever the focus, as on Windows
   desktop XInput: SDL's background-events hint is set, and `XInputEnable`
   is the program's own gate. A program with no window gets input too.
6. *Native evidence for connected pads.* The user first chose a virtual
   Xbox 360 pad on the runner through the ViGEmBus driver. That route is
   closed: the ViGEmBus 1.22.0 installer refuses every Windows Server on
   purpose and its author declines server and cloud use (upstream issues
   153, 173 and 175; the repository is archived), Windows Server lacks the
   Xbox pad driver, and the client-Windows runners are not available to
   this private repository. The user then chose (same day) disconnected
   evidence only: the runner probe observes the error and disconnected
   answers, the export table and the ordinals. Connected rules (packet
   numbers, capability values, keystroke repeats, the Guide bit) follow
   Microsoft's documentation, each marked unobserved in the design
   decisions, and the hands-on session checks them under minwine.
7. *minwine's deterministic tests* attach SDL virtual joysticks from a
   test-only script, so SDL's mapping, slot assignment and hotplug path
   run end to end in the conformance case. Nothing is injected below SDL.
8. *XInputGetKeystroke* is implemented: `VK_PAD_*` keystrokes derived from
   state changes, with Windows' repeat timing as the native runs show it
   (Microsoft's documentation where they do not).

**Taken by the agent within the task's instructions**, to be checked
against the native runs and recorded in the design decisions that follow:
- Slots 0 to 3 are assigned when a pad connects, the lowest free one
  first, and freed when it disconnects. An SDL instance id is never a
  slot, and a pad that comes back is a new connection.
- Rumble goes to `SDL_RumbleGamepad` with both motors and lasts until the
  program changes it. A zero setting, `XInputEnable(FALSE)`, a disconnect
  and the process's end stop it. Trigger rumble is not exposed: XInput has
  no call for it.
- Capabilities, battery and audio-device answers come from what SDL
  reports for the pad. No vendor value is invented; a pad without rumble
  does not claim force feedback.

**What this rules out.** Pads that SDL does not map, DirectInput views of
pads (Task 30), the older XInput DLL names before a target needs them, any
input path below SDL, and focus-gated pad input.
