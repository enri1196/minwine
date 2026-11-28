# D461. M9 Task 30: the system keyboard and mouse as DirectInput devices

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's DirectInput keyboard and mouse present what
native runs r2 and r3 of `m9_dinput_probe` show, field for field:
- enumeration and the device instances;
- capabilities and the object lists;
- the split between native and data-format offsets;
- data-format validation, cooperative levels and properties;
- the method answers that need no input.

The full tables, each value with its line name, are sections 4 to 8 and
13 of `docs/m9-evidence/task30-dinput-probe-digest.md`. That digest is
part of this decision; this entry states the rules and the choices
minwine makes where the runs say nothing. Input itself (buffers,
acquisition, focus) is D463's. This follows D459 and D460.

**Enumeration** (digest 4).
- *Order and types.* EnumDevices lists the mouse, then the keyboard, then
  the game controllers of D462.
  - DirectInput 8: the mouse is type 0x112 (DI8DEVTYPE_MOUSE with subtype
    UNKNOWN) and the keyboard 0x413 (KEYBOARD, PCENH).
  - Legacy objects: 0x102 and 0x403.
  - No HID bit, usage page and usage 0, guidFFDriver GUID_NULL.
  - guidInstance and guidProduct are `GUID_SysMouse` and
    `GUID_SysKeyboard`.
  - The names are `Mouse` and `Keyboard`. They are fixed English strings,
    as on the en-US runner; nothing in the runs shows them localized.
- *Aliases.* `DIEDFL_INCLUDEALIASES` adds the Em and Em2 aliases after
  each device. Their guidInstance is the alias GUID and their guidProduct
  the base device's.
- *Flags and filters.*
  - Valid flags: ATTACHEDONLY, FORCEFEEDBACK, INCLUDEALIASES,
    INCLUDEPHANTOMS, INCLUDEHIDDEN. Any other bit, an unknown type or a
    NULL callback is `E_INVALIDARG`, with no callback made.
  - FORCEFEEDBACK leaves out every device (D459 item 4: none has force
    feedback).
  - DI8DEVCLASS_DEVICE matches nothing.
- *The callback's structure.* It receives the full DIDEVICEINSTANCE,
  1100 bytes for W and 580 for A, even through a DirectX 3 object.
- *GetDeviceStatus:* `S_OK` for the two devices; `DI_NOTATTACHED` (1)
  for an Em/Em2 alias; `DIERR_DEVICENOTREG` for an unknown GUID;
  `E_POINTER` for NULL.
- *FindDevice:* as digest 4 shows for NULL, empty and unknown paths.
  minwine has no HID path that maps to these two devices; D462 says
  what it finds for pads.
- *EnumDevicesBySemantics* is out of scope (D459). It answers
  `E_INVALIDARG` for a NULL format or callback or bad flags, as r2 shows.
  For a valid format it answers `DIERR_UNSUPPORTED` (0x80004001) and
  logs a restriction line `directinput-action-mapping absent`, rather
  than Windows' mapping. ConfigureDevices answers `E_POINTER` for NULL
  arguments (r2) and `DIERR_UNSUPPORTED` otherwise; it never shows UI.
  BuildActionMap, SetActionMap and GetImageInfo give r2's answers for
  NULL arguments and `DIERR_UNSUPPORTED` otherwise. RunControlPanel
  answers `DIERR_UNSUPPORTED`.

**Devices and objects** (digest 5, 13.1, 13.2).
- *CreateDevice* serves the two GUIDs and their aliases (the alias is
  the instance GUID GetDeviceInfo reports). An unknown GUID, GUID_NULL or
  `GUID_Joystick` is `DIERR_DEVICENOTREG` with NULL; a NULL GUID or out
  pointer is `E_POINTER`.
- *GetCapabilities* accepts dwSize 24 and 44 only (`E_INVALIDARG`
  otherwise, nothing written) and writes exactly dwSize bytes:
  - flags `DIDC_ATTACHED | DIDC_EMULATED` (0x5);
  - keyboard: 0 axes, 128 buttons, 0 POVs;
  - mouse: 3 axes, 5 buttons, 0 POVs;
  - the force-feedback and revision fields 0.
- *GetDeviceInfo* accepts the current and DirectX 3 sizes of its
  character set only (W 1100 and 1080, A 580 and 560).
- *The mouse's objects:*

  | object | dwOfs | dwType | flags | name |
  |---|---|---|---|---|
  | X axis | 0 | 0x001 (relative axis) | 0x100 | `X-axis` |
  | Y axis | 4 | 0x101 | 0x100 | `Y-axis` |
  | Z axis | 8 | 0x201 | 0x100 | `Wheel` |
  | buttons 0 to 4 | 12 to 16 | 0x304 to 0x704 (push button) | 0 | `Button 0` to `Button 4` |

- *The keyboard's objects:* one `GUID_Key` push button per DIK code in
  digest 5's list of 127, in ascending order. dwOfs is the DIK code,
  dwType is `(DIK << 8) | 0x04`, the flags and every other field are 0.
  A legacy (DirectX 3 or 7) keyboard lists 128: the same objects plus
  DIK 0x73 at index 86 (digest 13.2).
- *Key names* are digest 5's en-US names (`Esc`, `Ctrl`, `Num 7`, `F15`
  for 0x7E, and so on). They come from minwine's keyboard layout tables
  where those give the same text (D407), and from a table in the
  DirectInput host module otherwise. They are not translated for other
  layouts.
- *Two offsets per object.* Each object has a native offset, which
  EnumObjects and GetObjectInfo report as dwOfs whatever the data format.
  It also has a format offset, which every `DIPH_BYOFFSET` lookup
  (GetObjectInfo, GetProperty, SetProperty), GetDeviceData's records and
  GetDeviceState's layout use. Details:
  - Before SetDataFormat, a lookup by offset finds nothing
    (`DIERR_OBJECTNOTFOUND`).
  - An object the format leaves out is still listed, with its native
    offset, but has no format offset, and its input makes no record and
    no state change (digest 13.1).
  - `DIPH_BYID` uses the dwType from EnumObjects. Absent ids are
    `DIERR_OBJECTNOTFOUND`.
  - `DIPH_BYUSAGE` is `DIERR_UNSUPPORTED` on these two devices.
- *EnumObjects filters:* `DIDFT_ALIAS` and `DIDFT_VENDORDEFINED` do not
  filter. The bits r2 refused (0x20 and 0x40000000) are `E_INVALIDARG`.
  Absolute axis mode does not change the mouse's object types.
- *The answers that need no input* are digest 5's table:
  - Poll is `DIERR_NOTACQUIRED` when not acquired, `DI_NOEFFECT` when
    acquired;
  - SendDeviceData is `DIERR_NOTACQUIRED` when not acquired, and
    `E_NOTIMPL` with the count set to 0 when acquired;
  - GetForceFeedbackState is `E_NOTIMPL` and writes 0;
  - SendForceFeedbackCommand, CreateEffect (output NULL) and Escape are
    `E_NOTIMPL`;
  - EnumEffects and EnumCreatedEffectObjects are `S_OK` with no
    callback;
  - GetEffectInfo is `DIERR_DEVICENOTREG`.

**Data formats** (digest 6).
- *Validation*, in this order:
  - a NULL format or a NULL object array with a nonzero count is
    `E_POINTER`;
  - a dwSize other than 32, a dwObjSize other than 24, a dwDataSize not
    a multiple of 4, or flags other than 0, `DIDF_ABSAXIS` or
    `DIDF_RELAXIS` is `E_INVALIDARG`;
  - each object must fit inside dwDataSize: a button takes 1 byte, an
    axis or POV 4. Axes and POVs must be 4-aligned only when they match
    a required object; an optional axis at offset 1 is accepted on the
    keyboard (r2 `fmt-kbd-axis-unaligned`).
- *Matching objects.* Each format object is matched, in order, to the
  first unmatched device object that fits its GUID, type and instance.
  An object that matches nothing is `E_INVALIDARG`, unless it is
  `DIDFT_OPTIONAL`.
- *What is accepted.* A format with no objects. Two format objects at the
  same offset (both then write there, the later one last). The keyboard
  takes the joystick formats; the mouse takes every standard format.
- *While acquired*, SetDataFormat is `DIERR_ACQUIRED`. A device with no
  format refuses Acquire with `E_INVALIDARG`.
- *Joystick formats on the keyboard or mouse.* A POV the device lacks
  reads 0xFFFFFFFF in GetDeviceState; other unmatched bytes read 0. Format
  objects match device objects by GUID, type and instance, so a joystick
  format's X, Y and Z axes take the mouse's X, Y and wheel.

**Cooperative levels** (digest 7).
- *The flags* must be exactly one of FOREGROUND and BACKGROUND, plus
  exactly one of EXCLUSIVE and NONEXCLUSIVE, optionally plus NOWINKEY;
  anything else is `E_INVALIDARG`.
- *The window* must then be a live top-level window, of any thread of
  the process or the desktop window. A child or destroyed window is
  `E_HANDLE`. NULL is allowed only with BACKGROUND and NONEXCLUSIVE;
  otherwise it is `E_HANDLE`.
- *Unsupported combinations.* BACKGROUND with EXCLUSIVE is
  `DIERR_UNSUPPORTED` on both devices, and so is BACKGROUND with
  NOWINKEY on the keyboard. A failed call keeps the previous level.
- *Defaults and acquisition.* Before any call the level is background
  and non-exclusive: Acquire works without one (digest 6). While acquired, SetCooperativeLevel is
  `DIERR_ACQUIRED`.
- *NOWINKEY* is accepted and changes nothing under minwine: the
  compositor owns the Windows key, and r2 could not show its effect.

**Properties** (digest 8 and 13.1, from r3's clean names). Each property
is served as that table shows it on the device and on an object, before
and after a format, and while acquired. Highlights:
- BUFFERSIZE: default 0; any value accepted and read back.
- AXISMODE: the device reads 0 before a format and 1 after a
  `DIDF_RELAXIS` format; setting relative on the keyboard is
  `DI_PROPNOEFFECT`.
- The mouse: GRANULARITY 1 on X and Y and 120 on the wheel; RANGE
  LONG_MIN to LONG_MAX on the axes; neither on buttons.
- FFGAIN: reads 10000; settable on the device, even while acquired.
- DEADZONE, SATURATION and CALIBRATIONMODE: setting on the device is
  `S_OK` and changes nothing visible; getting is `DIERR_UNSUPPORTED`.
- KEYNAME and SCANCODE per key: SCANCODE is 0x1E for A (r2
  `pr-kbd-scancode-id-pre`). For an E0 key minwine answers the DIK code
  (the set-1 code with 0x80), which the runs did not probe.
- APPDATA per object: default all ones (`uAppData` in records); one value
  whether the object is addressed by offset or by id.
- USERNAME: `S_FALSE` with an empty string.
- INSTANCENAME, PRODUCTNAME, GUIDANDPATH, VIDPID and TYPENAME:
  unsupported or read-only on these two devices.
- The header checks: dwHeaderSize must be 16; dwSize must equal the
  property's structure; `DIPH_DEVICE` needs dwObj 0; dwHow must be one
  of the four. Any failure, or a NULL header, is `E_INVALIDARG`.
- Read-only properties are `DIERR_READONLY` (0x80070005). Unknown
  property numbers are `DIERR_UNSUPPORTED`.

**What this rules out.** Object lists, names or types from Wine or a
HID descriptor; a data format whose offsets EnumObjects reports; a
background exclusive keyboard or mouse; DirectInput's action mapping
presented as working.
