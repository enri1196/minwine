# D599. M9 Task 51: dwmapi's attribute set is 10.0.26100's, from run r1: Windows 11's attributes accepted, 8 and 15 refused (amends D437)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D606, D1506
- **Superseded by:** —

**Decision.** `DwmSetWindowAttribute` accepts and refuses the attributes
10.0.26100 does, as native run r1 of `m9_version_probe` (run 46490587453,
`windows-2025`, 10.0.26100.33828,
`docs/m9-evidence/task51-version-r1-windows/`) shows by setting each
attribute 0 to 48 to a zero DWORD on a top-level window (`dwm-attribute <id>
... set4-zero=<hr>`). D437 read Windows 10's set from documentation, with no
native run; r1 is the first evidence and it differs:

- **Accepted (S_OK):** 2, 3, 4, 6, 7, 10, 11, 12, 13, 16, 17, 19, 20, 33,
  34, 35, 36, 38, 39. New against D437: 17 (USE_HOSTBACKDROPBRUSH), 33
  (WINDOW_CORNER_PREFERENCE), 34 to 36 (BORDER_COLOR, CAPTION_COLOR,
  TEXT_COLOR), 38 (SYSTEMBACKDROP_TYPE) and 39, which the SDK headers
  minwine builds with (llvm-mingw's `dwmapi.h`) do not name.
- **Refused with E_INVALIDARG:** 0, 1, 8 (FLIP3D_POLICY), 14, 15
  (FREEZE_REPRESENTATION), 18, 21 to 32, 37 (VISIBLE_FRAME_BORDER_THICKNESS,
  which DwmGetWindowAttribute reads: `get4=0x0 value=0x1`), 41 to 48. 8 and
  15 were settable in D437.
- **Refused with `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)` (0x8007007A):**
  5 (CAPTION_BUTTON_BOUNDS), 9 (EXTENDED_FRAME_BOUNDS) and 40, for a DWORD.
  The first two are RECTs (16 bytes, the probe's `get16=0x0`), so minwine
  answers this below 16 bytes; 40's size is not known beyond being more
  than 4 bytes (`get4=0x8007007a`), so minwine answers it below 5 bytes and
  E_INVALIDARG otherwise, which is not observed.

**What the new attributes do under minwine.** As for D437's: the
compositor draws the window frame (D341) and no Wayland protocol sets its
corners or colours or gives a window a backdrop material, so any value
other than the attribute's default is S_OK with a D376 restriction line,
once per process and row:
- 33 and 34 to 36 under `dwm-frame-rendering`; the colours' default is
  `DWMWA_COLOR_DEFAULT` (0xFFFFFFFF), so 0 (black) is a request and
  logs, unlike the BOOL and enumeration attributes, whose default is 0;
- 17 and 38 under a new row, `dwm-backdrop` (Absent (protocol): "no
  protocol gives a window a backdrop material behind its surface"), which
  amends D376's table;
- 39, whose meaning minwine does not know, takes 0 (r1) and answers
  E_NOTIMPL with a diagnostic for anything else, as DWMWA_CLOAK does, rather
  than claim an effect.
The ranges of 33 (0 to 3) and 38 (0 to 4) are the SDK enumerations'
(`DWMWCP_*`, `DWMSBT_*`); like D437's ranges for 2, they are not observed.
The colours take any value. Sizes other than 4 stay E_INVALIDARG (D437's
reading).

**What waits.** `DwmGetColorizationColor` keeps D437's 0xC40078D7, not
opaque. r1 answers 0xE3006FC4, opaque (`dwm-colorization-color hr=0x0
color=0xe3006fc4 opaque=1`), which is the colour of the runner's Server
2025 profile; a profile's colour is not a build value, so the client run
(D594) settles it. `DwmGetWindowAttribute` is still not implemented; r1's
`get4`/`get16` answers are recorded for it.

**Amends.** D437 (the settable set, the sizes and the restriction rows
above) and, through D437, D376 (the `dwm-backdrop` row).

**Tests.** `controls::tests::dwm_attributes` checks every attribute 0 to 48
against r1's `set4-zero` answers; the self-checking `dwm_attrs` case
follows (Windows 11 attributes, 8 and 15 refused, the three too-small
answers).

**Rules out.** Storing attributes nothing reads; claiming a backdrop,
corner or colour effect minwine cannot draw; a name for attribute 39 taken
from anything but a header minwine builds with.
