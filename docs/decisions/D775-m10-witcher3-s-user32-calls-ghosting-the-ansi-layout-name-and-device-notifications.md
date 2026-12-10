# D775. M10: witcher3.exe's user32 calls: ghosting, the ANSI layout name and device notifications

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D781
- **Superseded by:** —

**Decision.** With D769 to D774 in place, launch 12 of The Witcher 3
stops at `user32!DisableProcessWindowsGhosting`. user32 gains it and the
two other functions `witcher3.exe` reaches on the same path:
`GetKeyboardLayoutNameA` and `RegisterDeviceNotificationW` with
`UnregisterDeviceNotification`.

These functions are imported but not provided, because the code that
calls them is never reached under minwine:
- `GetPointerType` and `GetPointerInfo`: `witcher3.exe` calls them only
  while it handles `WM_POINTERUPDATE`, `WM_POINTERDOWN` and
  `WM_POINTERUP` (0x245 to 0x247, read from its window procedure).
  minwine never sends pointer messages.
- REDGalaxy64's `GetProcessWindowStation`,
  `GetUserObjectInformationW(UOI_NAME)` and `WaitForInputIdle`. The first
  two are the CRT's check for an interactive window station before it
  shows an error box. The third is used when Galaxy starts another
  process.

## The functions

- **`DisableProcessWindowsGhosting`** has no parameters and returns
  nothing. Learn says it turns off ghosting "for the duration of the
  process". minwine has nothing to turn off: it has no hung-window
  detection and never puts a ghost window in place of one that stops
  pumping messages, so every process already behaves as if ghosting were
  off. The function leaves the last error as it was (inferred).
- **`GetKeyboardLayoutNameA`** returns the calling thread's KLID, the same
  string `GetKeyboardLayoutNameW` returns, as bytes: eight hex digits and
  the terminator (`KL_NAMELENGTH`). The host writes it as it writes W's
  units: the window bridge's `LAYOUT_NAME` selector takes a new `ansi`
  argument (docs/abi.md). A bad buffer is therefore the same FALSE with
  `ERROR_NOACCESS` that W gives (inferred for A).
- **`RegisterDeviceNotificationW`** returns a handle from a table of 256
  live registrations, as avrt does (D770). Wwise's motion plug-in in
  `witcher3.exe` registers its window with a 32-byte
  `DEV_BROADCAST_DEVICEINTERFACE_W` and
  `DEVICE_NOTIFY_ALL_INTERFACE_CLASSES`, and stores the handle without
  checking it.
  - What Learn documents: a filter starts with `DEV_BROADCAST_HDR`; its
    type is `DBT_DEVTYP_DEVICEINTERFACE` or `DBT_DEVTYP_HANDLE`, and port,
    volume and OEM filters fail; `DEVICE_NOTIFY_ALL_INTERFACE_CLASSES` is
    valid only with an interface filter.
  - The error codes are inferred, because Learn lists none:
    - flags other than those Learn names: `ERROR_INVALID_FLAGS`;
    - a service status handle: `ERROR_INVALID_HANDLE` (minwine runs no
      services, so there are none);
    - a recipient that is not a window: `ERROR_INVALID_WINDOW_HANDLE`;
    - a NULL filter, another filter type, an interface filter under 30
      bytes or a handle filter under 24 bytes: `ERROR_INVALID_DATA`.
- **`UnregisterDeviceNotification`** ends a live registration. Any other
  value is FALSE with `ERROR_INVALID_HANDLE` (inferred).

## What minwine leaves out

minwine models no device arrival or removal. setupapi and cfgmgr32
answer an empty device set and hid has no collections (D764, D770), so a
registration is never notified: no `WM_DEVICECHANGE` is sent, not even
`DBT_DEVNODES_CHANGED`. A program that rescans its pads on that message
never rescans. XInput's polling (D452) still sees pads as they come and
go.

## Native observation

`m10_witcher_imports` checks the contracts. It prints as "observe" lines
everything inferred above: the ghosting call's last error, the second
unregister, a bad window, flags 8, a volume filter, a handle filter with
every class, a 12-byte interface filter, and, last because Windows may
fault on them, `GetKeyboardLayoutNameA(NULL)` and a NULL filter. The
workflow is .github/workflows/m10-witcher-windows.yml.

## Under minwine (2026-12-10)

All the checks pass. The inferred answers are as listed above, and
`GetKeyboardLayoutNameA(NULL)` gives 0 with 998. The game gets past
these functions; launch 13 stops next at `shell32!SHCreateDirectoryExW`
(D776).
