# D462. M9 Task 30: pads and joysticks as DirectInput game controllers

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D464
- **Superseded by:** —

**Decision.** DirectInput lists two kinds of game controller, after the
mouse and the keyboard (D461):
- every SDL-mapped pad (Task 29's XInput pads, in slot order), as
  Windows lists an XInput pad;
- every SDL joystick that has no gamepad mapping, as a generic HID
  joystick, in connection order.

Microsoft documents a pad's shape: Z for both triggers, ten buttons, a
hat, `IG_` in the path and no force feedback ("XInput and DirectInput
features"). No native run could show its exact values: the runner has no
controller (D459 item 6). Every value below is therefore either from
Microsoft's documentation or minwine's own rule, and is marked
unobserved. The rules of D461 that do not depend on the device kind
apply unchanged:
- the two offsets per object;
- data-format validation and matching;
- the property header checks;
- the answers for force feedback and action mapping.

**Identity** (unobserved; minwine's rules unless said).
- *dwDevType:*
  - a pad is `DI8DEVTYPE_GAMEPAD | DI8DEVTYPEGAMEPAD_STANDARD << 8 |
    DIDEVTYPE_HID` (0x10215), or 0x10804 (joystick, gamepad subtype,
    HID) for a legacy object;
  - a joystick is 0x10214 (`DI8DEVTYPE_JOYSTICK`, standard, HID), or
    0x10204 for a legacy object.
- *guidProduct* is DirectInput's documented HID form: Data1 is
  `vendor | product << 16`, Data2 and Data3 are 0, and Data4 is
  `00 00 'P' 'I' 'D' 'V' 'I' 'D'`. SDL reads ids from it.
- *guidInstance:* Data1 as guidProduct's, Data2 the device's ordinal
  among the connected devices with the same ids (0 first, in connection
  order), Data3 0, and Data4 `00 00 'M' 'I' 'N' 'W' 'N' 'E'`. A device
  plugged in the same order gets the same GUID in every run, and a
  replugged device gets its GUID back. An SDL instance id is never part
  of it.
- *Names:* tszInstanceName and tszProductName are SDL's name for the
  device. Usage page and usage are 1/5 for a pad and 1/4 for a joystick.
  guidFFDriver is GUID_NULL.
- *DIPROP_GUIDANDPATH:* the class GUID is GUID_DEVCLASS_HIDCLASS
  `{745A17A0-74D3-11D0-B6FE-00A0C90F57DA}`. The path is
  `\\?\hid#vid_<vvvv>&pid_<pppp>&ig_<nn>#minwine&<ordinal>&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}`
  for a pad (`nn` its XInput slot in hex, the documented `IG_` marker),
  and the same without `&ig_<nn>` for a joystick. The trailing GUID is
  GUID_DEVINTERFACE_HID.
- *Ids and names as properties:*
  - DIPROP_VIDPID is `vendor | product << 16`;
  - DIPROP_PRODUCTNAME and DIPROP_INSTANCENAME give SDL's name;
  - DIPROP_JOYSTICKID gives the device's index among the game
    controllers;
  - DIPROP_TYPENAME is `DIERR_UNSUPPORTED`.
- *FindDevice* with the HID class or interface GUID and a path equal
  (ignoring case) to a connected device's answers its guidInstance.
  Other paths answer `DIERR_DEVICENOTREG`.
- *GetDeviceStatus:* `S_OK` while the device is connected,
  `DI_NOTATTACHED` once a device known to the process has gone, and
  `DIERR_DEVICENOTREG` for a GUID never seen.

**Objects** (unobserved; minwine's rules). Native offsets follow
`c_dfDIJoystick2`'s layout, so a program using the standard joystick
formats sees the offsets it gave:
- axes X, Y, Z, Rx, Ry, Rz at 0 to 20 and the two sliders at 24 and 28;
- POVs at 32 to 44;
- buttons from 48.

Types and instances count per kind from 0: axes `DIDFT_ABSAXIS`, POVs
`DIDFT_POV`, buttons `DIDFT_PSHBUTTON`. Axes have the flag
`DIDOI_ASPECTPOSITION`. Names follow Windows' HID naming: `X Axis`,
`Y Axis`, `Z Axis`, `X Rotation`, `Y Rotation`, `Z Rotation`, `Slider`,
`Hat Switch`, `Button 0` and up. HID usages are filled in, so
`DIPH_BYUSAGE` works on game controllers:
- axes: page 1, usages 0x30 to 0x36;
- hat: page 1, usage 0x39;
- buttons: page 9, usages 1 and up.

EnumObjects lists the axes, then the POVs, then the buttons.

- *A pad* has five axes, one POV and ten buttons:

  | object | from (Task 29's SDL state) |
  |---|---|
  | X, Y | left stick; Y grows downward, as SDL reports it |
  | Rx, Ry | right stick |
  | Z | both triggers on one axis: centred at rest; the left trigger moves it toward the maximum and the right toward the minimum; both together cancel (Microsoft's documented behaviour; the direction is minwine's reading of it) |
  | POV 0 | the D-pad |
  | buttons 0 to 9 | A, B, X, Y, left shoulder, right shoulder, Back, Start, left stick, right stick |

  The Guide button is not an object, as on Windows.
- *A joystick* has SDL's first eight axes as X, Y, Z, Rx, Ry, Rz and the
  two sliders, in SDL's order; its first four hats as POVs; and its
  first 128 buttons. Anything beyond those is not presented, and a
  restriction line `directinput-joystick-objects truncated` says so once.

**Values** (Microsoft's documented property semantics; the mappings are
minwine's).
- *Axes.* An SDL axis value v (-32768 to 32767) maps linearly onto the
  axis's DIPROP_RANGE, by default 0 to 65535. The pad's Z uses
  `left - right` of the triggers (each 0 to 32767) in the same way.
  - DIPROP_DEADZONE and DIPROP_SATURATION (0 to 10000, defaults 0 and
    10000) apply as documented. Values within the dead zone around the
    centre read the centre; values beyond saturation read the end of the
    range; between them the scale is linear.
  - Set on the device, they apply to every axis.
  - DIPROP_RANGE can be set per axis or on the device; a minimum not
    below the maximum is `E_INVALIDARG`.
  - DIPROP_LOGICALRANGE and DIPROP_PHYSICALRANGE read -32768 to 32767.
  - DIPROP_GRANULARITY reads 1.
- *Axis mode.* DIPROP_AXISMODE reads absolute. Setting relative is
  `DI_PROPNOEFFECT`, as the keyboard answers for a mode it cannot have.
- *POVs* read hundredths of a degree clockwise from up: 0, 4500, ...,
  31500. A centred hat reads 0xFFFFFFFF (r2 showed that value for an
  unmapped POV).
- *Buttons* read 0x80 when pressed and 0 otherwise.

**Capabilities and the rest** (unobserved; minwine's rules).
- *GetCapabilities:*
  - flags `DIDC_ATTACHED` only: no force feedback (D459 item 4), not
    emulated, not polled;
  - the object counts above;
  - the force-feedback and revision fields 0.
- *Cooperative levels:* D461's rules, except that BACKGROUND with
  EXCLUSIVE is accepted. Microsoft refuses that combination only for
  the keyboard and mouse, and SDL uses it. Exclusivity has no further
  effect inside one process: r2 shows two exclusive devices of one kind
  acquiring together.
- *Poll* answers `DI_NOEFFECT` while acquired: the state refreshes at
  every pump (D454), without polling.
- *Force feedback:* the force-feedback and effect methods answer as on
  the keyboard. AUTOCENTER and FFLOAD are `DIERR_UNSUPPORTED`; FFGAIN
  reads 10000, as on the keyboard.

**Hotplug.** A device that disconnects keeps its objects. While it is
gone:
- reads of an acquired device are `DIERR_INPUTLOST`;
- Acquire is `DIERR_UNPLUGGED` (0x80040209);
- EnumDevices leaves it out, with or without `DIEDFL_ATTACHEDONLY`.

When the same device returns (the same guidInstance), the old object can
be acquired again. Its buffer then starts empty.

**XInput and DirectInput together.** A pad's DirectInput view and its
XInput slot read the same SDL state, so neither consumes the other's
input. XInputEnable(FALSE) leaves DirectInput alone, as on Windows. A pad
SDL has not mapped is never an XInput pad (D452), so it appears only
here.

**What this rules out.** Pads listed without `IG_`, which would make SDL
open them twice; instance GUIDs from SDL instance ids or random values;
force-feedback objects; joystick objects beyond DirectInput's
DIJOYSTATE2 layout; any value presented as observed on Windows.
