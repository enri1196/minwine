# D940. M11: every hidraw device the user can open is passed through as Windows HID collections (amends D770)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine lists every `/dev/hidraw*` node that the user can open for reading
as Windows HID devices: one HID top-level collection per collection of the
node's report descriptor, enumerated through setupapi, opened by its device
path, and served by hid.dll and the `IOCTL_HID_*` codes (D941, D942). A node
whose open fails with permission denied is not listed. There is no
allow-list by vendor, usage or device class. The user made this call on
2026-12-16.

## Why

Clair Obscur: Expedition 33 runs Unreal Engine 5's WinDualShock plugin
over a statically linked Sony library. That library looks for the
DualSense through setupapi (`GUID_DEVINTERFACE_HID`) and hid.dll. Under
D770 no handle was a HID collection and setupapi listed only monitors, so
the game found nothing, fell back to XInput and showed generic glyphs. The
user's DualSense is a Bluetooth hidraw node (`0005:054C:0CE6`).

Windows lists every HID collection to every program, so passing through
every node the user can open is the Windows behaviour. Linux's permissions
decide what that is, as under Wine (minwine is not a sandbox, D89).

## Consequences

- D770's hid.dll answers for non-HID handles stay (D778's
  `ERROR_INVALID_PARAMETER` for a file); for a HID collection hid.dll now
  works.
- Keyboards and mice the user can open are listed too. As on Windows, their
  collections refuse read and write opens (D942), so a program cannot read
  keystrokes through them.
- A pad that is both an SDL gamepad and a listed HID collection could be
  seen twice by a game; D943 decides that.
- The scripted test devices (D944) replace the host's nodes, so tests never
  reach a real device.

## Rules out

- A per-device allow-list or a prompt.
- Changing host permissions (udev rules): a node the user cannot open stays
  unlisted, and `minwine doctor` does not change the host (D226).
