# D453. M9 Task 29: xinput1_4's exports, argument checks, disconnected answers and connected layouts

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D456
- **Superseded by:** —

**Decision.** minwine's `xinput1_4.dll` has Windows' export table shape and
answers every argument and disconnected case as native run r1 shows. The
connected answers, which r1 cannot show, follow Microsoft's documentation and
SDL's own reading of XInput, and are marked unobserved here. Each rule below
cites its r1 line or its source.

**Evidence.** Native probe run r1 (`tests/guest-progs/m9_xinput_probe.c`,
run 45830642271 from 7fe8298, Windows Server 2025 Datacenter 10.0.26100.33828,
exit 0, `observe done`, filed unedited as
`docs/m9-evidence/task29-xinput-probe-r1-windows`). No pad was attached and
no virtual-pad driver installed (D452 item 6).

**Exports (r1 `exports-xinput1_4`, `export-*`, `byordinal-*`).** The module
name is `XINPUT1_4.dll`, ordinal base 1, 109 function slots, 8 names:
`DllMain` 1, `XInputGetState` 2, `XInputSetState` 3, `XInputGetCapabilities`
4, `XInputEnable` 5, `XInputGetBatteryInformation` 7, `XInputGetKeystroke` 8,
`XInputGetAudioDeviceIds` 10; nameless 100, 101, 102, 103, 104, 108 and 109;
slots 6, 9 and 11 to 99 and 105 to 107 empty. minwine exports the seven named
functions at those ordinals and, nameless, 100 (`XInputGetStateEx`) and 108
(`XInputGetCapabilitiesEx`), the two SDL looks up (D452 item 3). Ordinals 101
to 104 and 109 (guide-button waits, power-off, bus information, unnamed) are
not exported: no target reaches them, and GetProcAddress answers NULL for
them as for any other absent ordinal (r1 `byordinal-121 0 182` is Windows'
error for a missing ordinal: ERROR_INVALID_ORDINAL). `DllMain` is not
exported by name (minwine's DLLs have no exported entry point, D11);
`check-guest-binaries` keeps the table equal to `exports.def`. Server 2025
also has `xinput9_1_0.dll` (5 exports) and `xinputuap.dll` (7 functions)
and no `xinput1_3.dll`; minwine ships neither alias until a target imports
it (D452 item 3).

**Argument order and errors** (r1 `getstate-*`, `caps-*`, `capsex-*`,
`setstate-*`, `battery-*`, `keystroke-*`, `audio-*`, `pointers`). Every
function checks, in this order, and leaves the last error alone when it
fails one:
1. the user index: anything but 0 to 3 is ERROR_BAD_ARGUMENTS (160),
   except `XUSER_INDEX_ANY` (255) for XInputGetKeystroke only;
2. for XInputGetCapabilities, the flags: only 0 and XINPUT_FLAG_GAMEPAD (1)
   pass, anything else 160 (`caps-0-0x2` to `0xffffffff`); for ordinal 108,
   its first argument must be 1 (else ERROR_INVALID_DATA, 13, `capsex-0-*`,
   `capsex-2-*`, `capsex-max-*`) and then the same flags rule
   (`capsex-flag2-0` 160);
3. a null output (or input, for XInputSetState) pointer: 160
   (`*-null-0`). XInputGetAudioDeviceIds needs both count pointers (160 with
   either null, `audio-null-counts`, `audio-null-all`); a null buffer with
   its count is accepted (`audio-null-buffers`, `audio-render-only`).
   XInputGetBatteryInformation accepts any device type (0, 1, 2, 255 alike).
   XInputGetKeystroke ignores its reserved argument.
A pointer that is not null is not touched before the pad is known: a bad
non-null pointer on a disconnected slot answers 1167 with no exception
(`getstate-bad-0`, `caps-bad-0`, `setstate-bad-0`). minwine never
dereferences a guest pointer it does not write, and writes through ntdll's
guarded path; a bad pointer on a connected slot raises the access violation
Windows' own write would (unobserved: r1 has no connected slot).

**Disconnected answers.** A valid slot with no pad is
ERROR_DEVICE_NOT_CONNECTED (1167) from every function, and writes nothing
(`getstate-0`, `caps-0-0x0`, `capsex-1-0`, `keystroke-0-0x0`, `audio-full-0`
all `cc`), except XInputGetBatteryInformation, which writes
BATTERY_TYPE_DISCONNECTED and BATTERY_LEVEL_EMPTY (`battery-0-0 1167 0
0000cccc`), and XInputGetAudioDeviceIds, which leaves the counts as they
were. XInputGetKeystroke with 255 and no pad is ERROR_EMPTY (4306,
`keystroke-255-0x0`). Windows sets the last error to 0 on these answers
(`getstate-0 1167 0`): a side effect of its device query, which minwine
reproduces (the last error is 0 after a 1167 or 4306 answer that queried a
slot) because a program may read it.

**XInputEnable** (`begin-enable`). It returns nothing and leaves the last
error alone. Any nonzero argument enables (`getstate-enable2-0` queries
again). While disabled, XInputGetState, ordinal 100, XInputGetCapabilities,
XInputSetState, XInputGetBatteryInformation and XInputGetKeystroke still
answer 1167 for an empty slot and 160 for a bad index, but query nothing
(the last error stays 12345). XInputGetAudioDeviceIds is not gated
(`audio-disabled` 1167 with the last error 0). For a connected pad while
disabled, Microsoft documents neutral state data (zero buttons, triggers and
sticks) and stopped vibration, with SetState's value kept and sent again on
enable; minwine does that (unobserved). The packet number while disabled
is minwine's choice: it does not move (unobserved).

**Connected layouts (Microsoft's documentation and SDL 3.4.20's reading;
unobserved).**
- XINPUT_STATE (16 bytes): dwPacketNumber, then XINPUT_GAMEPAD: wButtons,
  bLeftTrigger, bRightTrigger, sThumbLX, sThumbLY, sThumbRX, sThumbRY.
  XInputGetState writes all 16 bytes and answers ERROR_SUCCESS. The packet
  number changes when and only when the reported gamepad data change.
  Ordinal 100 writes the same 16 bytes with the Guide button as 0x0400
  (SDL's `XINPUT_GAMEPAD_GUIDE`); XInputGetState never sets 0x0400.
  Unused button bits (0x0800) stay 0.
- Buttons from SDL's positional gamepad buttons: D-pad up 0x1, down 0x2,
  left 0x4, right 0x8, start 0x10, back 0x20, left stick 0x40, right stick
  0x80, left shoulder 0x100, right shoulder 0x200, guide 0x400 (ordinal 100
  only), south 0x1000 (A), east 0x2000 (B), west 0x4000 (X), north 0x8000
  (Y). Extra SDL buttons (touchpad, misc, paddles) are not reported.
- Sticks: X as SDL gives it (-32768 to 32767); Y is SDL's value with its
  bits inverted (`!y`), the exact inverse of SDL's own XInput driver
  (`~sThumbLY`, `SDL_xinputjoystick.c` 339, 342), so full deflection up is
  32767 and down -32768 and both endpoints survive. A Y of exactly 0 stays
  0 (not -1), so a stick at rest reads 0 on both axes.
- Triggers: SDL's 0 to 32767 to 0 to 255 by `(v * 255 + 16383) / 32767`,
  so 0 is 0 and 32767 is 255.
- XINPUT_CAPABILITIES (20 bytes): Type XINPUT_DEVTYPE_GAMEPAD (1), SubType
  XINPUT_DEVSUBTYPE_GAMEPAD (1), Flags XINPUT_CAPS_FFB_SUPPORTED (0x1) only
  when SDL reports rumble for the pad and XINPUT_CAPS_WIRELESS (0x2) only
  when SDL reports a wireless connection; Gamepad with every reported button
  bit but guide (0xF3FF), both triggers 0xFF and every stick 0xFFC0 (the
  documented resolution form); Vibration 0xFFFF for each motor when rumble
  is supported, else 0. XINPUT_FLAG_GAMEPAD changes nothing for a gamepad.
  Ordinal 108's XINPUT_CAPABILITIES_EX (32 bytes) adds SDL's vendor id,
  product id and product version and two zero reserved fields (SDL's
  `SDL_XINPUT_CAPABILITIES_EX`).
- XINPUT_VIBRATION is input only (r1 `setstate-input-kept 1234 4321`).
- XINPUT_BATTERY_INFORMATION (2 bytes) for BATTERY_DEVTYPE_GAMEPAD: from
  SDL's power state, WIRED (1) for a wired pad, ALKALINE (2) or NIMH (3) are
  never claimed: a battery-powered pad is BATTERY_TYPE_UNKNOWN (0xFF) with a
  level from SDL's percentage (0 to 5 EMPTY, to 40 LOW, to 70 MEDIUM, else
  FULL); a wired pad is level FULL. BATTERY_DEVTYPE_HEADSET is
  BATTERY_TYPE_DISCONNECTED with ERROR_SUCCESS (no headset is reported).
- XInputGetAudioDeviceIds for a connected pad: ERROR_SUCCESS with both
  counts set to 0 and an empty string where a buffer of at least one unit
  is given (no pad headset is exposed).
- XInputGetKeystroke: XINPUT_KEYSTROKE (12 bytes: VirtualKey, Unicode 0,
  Flags, UserIndex, HidCode 0). The keys are VK_PAD_* 0x5800 to 0x5835 from
  the documented table: the fifteen buttons and, per stick, eight
  directions from a deflection past the documented dead zones
  (XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE 7849, RIGHT 8689) and the triggers
  past XINPUT_GAMEPAD_TRIGGER_THRESHOLD 30. Flags KEYDOWN 0x1, KEYUP 0x2 and
  REPEAT 0x4; a held key repeats first after 400 ms and then every 100 ms
  (minwine's choice, unobserved: Microsoft documents the flag, not the
  timing). Each slot keeps its own queue of up to 32 events, filled from
  state changes as they are pumped; 255 takes the oldest event of any slot.
  An empty queue on a connected slot is ERROR_EMPTY (4306).

**What this rules out.** Exporting the guide-button waits, power-off or bus
ordinals; named exports of the Ex functions; touching a non-null pointer
before the slot is known; reporting a headset, a battery chemistry or
vendor flags SDL does not report; a packet number that moves without a data
change.
