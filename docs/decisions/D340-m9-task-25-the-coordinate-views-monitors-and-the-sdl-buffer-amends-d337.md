# D340. M9 Task 25: coordinate views, monitors and the SDL buffer (amends D337)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D824, D994, D1031
- **Superseded by:** —

**Context.** Windows programs see the desktop in coordinates that depend
on their DPI awareness; Wayland gives logical output positions and sizes
(one unit a 96-dpi pixel at the output's scale) and no global window
position. Task 25 asks for one module for the conversions, no double
scaling, monitor identity that survives a reordered output list, and no
fabricated compositor coordinates. The code is
`crates/display/src/topology.rs` and `crates/runtime/src/geometry.rs`.

**Decision.**
- *Views.* A per-monitor-aware thread sees **physical** coordinates: each
  monitor at its pixel size. An unaware thread sees the **96-dpi** view
  and a system-aware one the **system-DPI** view: each monitor at its pixel
  size scaled from its own DPI (96 times its scale, rounded) to the view's
  DPI. A window keeps its rectangle in the view of its own context;
  queries convert to the caller's view through the monitor that holds the
  point or shares the most area with the rectangle (MulDiv rounding,
  `display::dpi::scale`, the only scaling rule). A point inside a monitor
  stays inside it, so a round trip through a higher-DPI view is exact.
- *The synthetic virtual desktop.* In every view the primary monitor's
  top-left is (0, 0); outputs that touch in the compositor's logical
  layout touch here, the offset along the shared edge scaled by the
  neighbour's ratio; an output touching none goes right of the others.
  Work areas are the outputs' usable areas, their reserved edges scaled
  like the monitor. These are minwine's coordinates, consistent among
  themselves; they are not the compositor's global coordinates.
- *Window positions are minwine's record.* Wayland does not tell a client
  where its window is, nor let it choose. The rectangle a program sets is
  kept; the compositor reports which output shows the window, and when
  that output does not hold the rectangle the record moves onto it
  (offset kept, clamped, size kept), as geometry work for the window's
  thread (D341), as a dragged window is on Windows.
- *DPI changes* (desktop runs: drag, live rescale, hotplug). A per-monitor
  window shown on an output of another DPI, or on an output whose scale
  changes, gets WM_DPICHANGED after that move: the suggested rectangle
  keeps its top-left and scales its size from the DPI the window was at
  (kept until then) to the new one (WM_GETDPISCALEDSIZE first for per
  monitor v2). Work queued for a DPI the window has by the time it runs
  is dropped. The SDL window keeps its logical size meanwhile (its frame
  is scaled to it); a program that takes the suggestion is back at its
  logical size, one that does not keeps its pixels, as on Windows.
  Unaware and system-aware windows keep their DPI (the compositor scales
  them) and get WM_DISPLAYCHANGE only.
- *Identity.* An HMONITOR (`0x10000 | n`) lasts as long as its output
  (SDL's display id), whatever the order of SDL's list; the number of
  `\\.\DISPLAYn` stays with the output's name, so a reconnected output gets
  its number back (and a new HMONITOR, being a new monitor object).
- *DPI of a monitor:* 96 times its scale (SDL's pixel density), rounded.
  GetDpiForMonitor's effective and angular DPI are that; the raw DPI is
  ERROR_NOT_SUPPORTED with 0, as for a Windows display without a size
  (run r2), because minwine does not derive a physical size from a scale.
  GetScaleFactorForMonitor is the nearest DEVICE_SCALE_FACTOR (100 for a
  monitor that does not exist, S_OK, run r2).
- *The SDL window shows the client only* (D341). Its logical size is the
  client converted to the 96-dpi view on the window's monitor. An unaware
  window's buffer is in logical units and the compositor scales it (as
  Windows bitmap-stretches an unaware window); a system- or
  per-monitor-aware window asks for a buffer in output pixels
  (SDL_WINDOW_HIGH_PIXEL_DENSITY), so a per-monitor window's client is
  drawn 1:1. The frame (D337) is the client in the window's view; when the
  SDL surface's size differs (a system-aware window on another monitor's
  scale) the present scales it by nearest pixels. Scaling happens once.
- *Without a compositor* (no Wayland display) one stand-in monitor is
  reported, 1920 by 1080 at 100% and 60 Hz, so console programs that ask
  for metrics get Windows-shaped answers.

**Amends D337:** the surface-larger-than-window case becomes the
buffer-density rule above, and a fullscreen window of an emulated mode
keeps its aspect (D342).

**Rules out:** a second scaling of aware windows by the compositor;
millimetre sizes from scales; reporting compositor-global window
positions minwine does not have.
