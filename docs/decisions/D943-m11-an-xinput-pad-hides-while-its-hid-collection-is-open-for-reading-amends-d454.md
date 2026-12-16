# D943. M11: an XInput pad hides while its HID collection is open for reading (amends D454)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

While the process holds a handle opened with read access to the HID
collection of a pad that SDL also gives XInput, XInput reports that pad
disconnected (`ERROR_DEVICE_NOT_CONNECTED`) and its vibration stops. It
returns when the last such handle closes. A handle opened with access 0
does not hide it. Only XInput changes: DirectInput still lists the pad
(D462). One diagnostic line is logged each way:

- `xinput: pad vvvv:pppp hidden while its HID collection is open for reading (D943)`
- `xinput: pad vvvv:pppp returned: its HID collection's reading handles closed (D943)`

The user made this call on 2026-12-16, and asked that the pad be matched to
its hidraw node robustly.

## Why

With D940 a DualSense appears twice: as an XInput pad (SDL, D454) and as a
HID device. A game that drives it through HID, such as Clair Obscur's Sony
library, would also read the same pad through XInput and act on each
press twice. On Windows the XInput pad does not exist for a DualSense at
all. Hiding it only while the game reads the HID collection keeps XInput
working for every other program and for a game that never opens the HID
device.

## How the pad and the device are matched

The NT layer keeps the rule's state, `hid::Twins`, shared with the
runtime's gamepad model. The runtime reports each SDL pad with a key: its
sysfs HID device (from `SDL_GetGamepadPath`'s hidraw node), vendor, product
and serial (`SDL_GetGamepadSerial`). Each reading handle carries the same
key for its device. A pad is hidden when a reading device matches it at
the best level available:

1. the same sysfs HID device;
2. the same vendor, product and serial (case and separators ignored);
3. the same vendor and product, only when exactly one pad and one open
   device of that model are at the best level.

A pad that matches nothing stays visible.

## Notes

- The log line goes through the guest diagnostics line writer, not
  `Runtime::log`. The rule changes under the NT-layer lock, and
  `Runtime::log` takes it.
- Lock order: the NT layer, or the gamepad model, before `Twins`. No log
  call is made under `Twins`' lock.
- Case `m11_hid_scripted` checks the rule with an SDL virtual pad and a
  scripted HID device of the same model (level 3). The nt-layer unit tests
  check levels 1 to 3 and the slot answers.

## Rules out

- Hiding the pad from DirectInput too, or hiding it whenever a HID
  collection exists.
- Hiding on an open with access 0 (a program that only queries attributes).
