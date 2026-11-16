# D343. M9 Task 25: system metrics, frames and SystemParametersInfo from native tables

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** GetSystemMetricsForDpi, AdjustWindowRectExForDpi and
SystemParametersInfoForDpi scale with the DPI by rules Microsoft does not
document exactly. Native probe run r3 of `m9_dpi_probe` (D339) measured
every metric at 20 DPIs from 72 to 480, the frames of 22 window shapes at
those DPIs and the non-client metrics.

**Decision.**
- *Metrics* (`display::metrics`, replayed against every run r3 line by
  `display::evidence`): the 32 DPI-scaled metrics take run r3's measured
  values at the measured DPIs and, between them, the formula their values
  fit (`MulDiv(base, dpi, 96) + add`; the caption and menu heights add a
  border; the frame is one scaled border plus 3; the minimum track height
  is the caption and both frames); cursor sizes step (32, 48, 64, 96,
  128); the minimum track width and the caption button width interpolate
  between measured DPIs; the menu check size is 15 away from the usual
  DPIs. Display metrics come from the caller's view (D340): the primary
  monitor, its work area less the caption (SM_CYFULLSCREEN), the virtual
  screen plus both frames and edges (SM_CXMAXTRACK), the work area plus
  both frames (SM_CXMAXIMIZED), the monitor count. GetSystemMetrics is at
  96 dpi for an unaware thread and at the system DPI otherwise.
  SM_MEDIACENTER is 0 with ERROR_FILE_NOT_FOUND, indices above 96 and
  ForDpi at 0 dpi are ERROR_INVALID_PARAMETER, index 93 (undocumented,
  varying on Windows) is 0.
- *Frames:* a caption or sizing border makes the side
  `SM_CXSIZEFRAME + SM_CXPADDEDBORDER`, one less without WS_BORDER or with
  WS_EX_STATICEDGE (without WS_EX_DLGMODALFRAME); otherwise WS_DLGFRAME or
  WS_EX_DLGMODALFRAME make it 3 and WS_BORDER 1; WS_EX_STATICEDGE alone 1;
  WS_EX_CLIENTEDGE adds 2; the top adds the caption (the small caption for
  tool windows) and a menu. AdjustWindowRectExForDpi at 0 dpi is
  ERROR_INVALID_PARAMETER with the RECT untouched.
- *SystemParametersInfo(ForDpi)* provides SPI_GETWORKAREA (not ForDpi:
  ERROR_INVALID_PARAMETER; a NULL pointer ERROR_NOACCESS),
  SPI_GETNONCLIENTMETRICS (cbSize 504 or 500 for W, 344 or 340 for A; any
  other size fails without an error), SPI_GETICONTITLELOGFONT and
  SPI_GETICONMETRICS, in Segoe UI. At a usual DPI (a multiple of 24 from
  96) every non-client metric scales; at any other only the border, the
  caption button width and the fonts other than the caption's do (run
  r3). Other actions are ERROR_NOT_SUPPORTED and logged.
- *GetDeviceCaps* (gdi32, D335) reports LOGPIXELSX/Y as the caller's
  metric DPI and HORZRES/VERTRES as the primary monitor in its view,
  DESKTOPHORZRES/VERTRES as its pixels.

**Rules out:** hand-written metric values without a native measurement;
other SystemParametersInfo actions answering success without doing them.
