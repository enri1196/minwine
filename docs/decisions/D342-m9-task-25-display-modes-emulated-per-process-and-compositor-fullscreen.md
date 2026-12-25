# D342. M9 Task 25: display modes emulated per process, and compositor fullscreen

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D429, D726, D824, D825, D1205
- **Superseded by:** —

**Context.** A Wayland client cannot change an output's mode. The user
chose (2026-11-16) to emulate a mode a program asks for within its
process. Native probe run r2 of `m9_dpi_probe` measured
EnumDisplaySettings and ChangeDisplaySettings on Windows Server 2025, and
a real change to 800 by 600 and back.

**Decision.**
- *Modes.* EnumDisplaySettings lists, per monitor, the usual sizes up to
  the output's pixel size and that size, all 32 bpp at the output's
  refresh rate, ordered by size (Windows lists 32 bpp only, run r2).
  ENUM_CURRENT_SETTINGS is the current (emulated or native) mode with
  dmFields 0x207C00A0 and the monitor's position, ENUM_REGISTRY_SETTINGS
  the output's own mode; a listed mode has dmFields 0x7C0080. dmSize is
  188 (W), 220 (ExW) and 124 (A); dmDeviceName is "CDD" for the current
  and registry modes and "cdd" for listed ones, as Windows' canonical
  display driver writes. A device name other than `\\.\DISPLAYn` fails.
- *ChangeDisplaySettings(Ex)* (cds-*): CDS_TEST validates only; a NULL
  DEVMODE returns to the output's mode; dmFields 0 changes nothing; a size,
  depth or refresh rate not listed, or a dmSize short of
  dmDisplayFrequency, is DISP_CHANGE_BADMODE; a window handle, an unknown
  device, CDS_ENABLE_UNSAFE_MODES or CDS_DISABLE_UNSAFE_MODES is
  DISP_CHANGE_BADPARAM; other unknown flags are DISP_CHANGE_FAILED with
  ERROR_INVALID_PARAMETER. A change makes the monitor look the new size in
  every view of this process (its work area keeps the reserved edges'
  pixels; GetSystemMetrics, GetMonitorInfo, EnumDisplaySettings and
  GetDeviceCaps follow), and every window gets WM_DISPLAYCHANGE (the
  calling thread's before the function returns). The output's real mode
  never changes, no other process sees the change, and it ends with the
  process; the registry mode stays the output's.
- *Fullscreen* is compositor fullscreen (SDL_SetWindowFullscreen with the
  desktop mode): a visible window without caption or sizing border whose
  rectangle covers its monitor, in its normal state, enters it; leaving
  that rectangle leaves it. While fullscreen the compositor's size does
  not change the window's client. On a monitor in an emulated mode the
  frame (the mode's size) is presented scaled to the output keeping its
  aspect, centred on black.
- *What is not claimed.* No hardware mode, refresh rate or depth changes;
  no exclusive fullscreen, VRR or direct scanout (M10 and Task 43 own
  those capabilities). The status rows of ChangeDisplaySettings(Ex) stay
  `partial`. Mouse coordinates in a letterboxed fullscreen window map
  through the same fit (Task 28).

**Rules out:** asking the compositor for a mode change; reporting a mode
change as a device effect; a second process seeing an emulated mode.
