# M9 Task 25: physical Wayland evidence

Captured 2026-11-16 on the user's desktop with the user present: COSMIC
(Wayland) on two outputs, DP-1 (3840x2160, primary, scale changed for these
runs and restored to 100% afterwards) and DP-2 (1920x1080 at 80%, 77 DPI,
left of DP-1). The scale runs used the build of the commit that files this
directory; the drag, live rescale and hotplug runs used the builds in
between, each one only without the fixes that came after it (said below).
`outputs*.kdl` are `cosmic-randr list --kdl` at the time (serial numbers
removed).

## Scales: `dp1-100`, `dp1-125`, `dp1-150`, `dp1-175`, `dp1-200`

DP-1 at 100, 125, 150, 175 and 200% (96, 120, 144, 168, 192 DPI), set with
`cosmic-randr mode DP-1 3840 2160 --scale <s>`. For each scale:

- `m9-check.txt`: `cargo xtask m9-check --profile physical-desktop
  --allow-physical-desktop m9_dpi`, pass at every scale (the native probe
  comparison under the fixture's rules, including SYSDPI and SYSCTX for the
  system DPI, and the live checks: monitors, frames, resize, views,
  fullscreen with restore). `dp1-200/m9_dpi.stdout` is the last run's
  output.
- `watch-u.log`, `watch-s.log`, `watch-p.log`: `m9_dpi.exe watch 7 u|s|p`,
  one window per awareness (unaware red, system aware green, per monitor v2
  blue, a black line every 10 client pixels), each window's client size in
  its own context and its monitor's DPI.
- `capture.txt` and `crop-*.png`: COSMIC screenshots (`cosmic-screenshot
  --interactive=false`) of each watch window checked by
  `tools/dpi/capture_check.py`, pass at every scale. The screenshot is in
  logical units, so the checks are: an unaware client's 96-DPI size is its
  logical size (the compositor scales the logical buffer); a system-aware
  client is `cw * 96 / system DPI`; a per-monitor client is `cw * 96 /
  monitor DPI`, its buffer in output pixels (grid spacing 8 at 125%, 6.67 at
  150%, 5.71 at 175%, 5 at 200%: a logical buffer would show 10).

## Mixed outputs: `mixed-drag`

`m9_dpi.exe watch 150` on DP-1 at 200% (192 DPI); the user dragged the
per-monitor-v2 window to DP-2 (77 DPI) and back, and the unaware window to
DP-2. `watch.log`: on DP-2 the window keeps its 420x320 pixels and its
rectangle moves onto DP-2's (-420,140), WM_DPICHANGED 77 suggests 168x128
(420 * 77 / 192), the program takes it (client 154x95); back on DP-1,
WM_DPICHANGED 192 suggests 419x319 (client 393x248). The user saw the
window keep its apparent size. (Build without the two later fixes: the
WM_DPICHANGED for a monitor's own scale change and the no-op of stale DPI
work; neither applies to a drag.)

`mixed-drag-before-fix`: the three earlier drags that found the bugs fixed
in this commit (the suggested size not scaled because the window's DPI was
updated before its WM_DPICHANGED; the record left on DP-1; the move work
run in the thread's unaware context and taking SDL's new pixel size as a
resize).

## Monitor scale change while running: `scale-change-live`

`m9_dpi.exe watch 25` with DP-1 changed from 200% to 150% and back by
`cosmic-randr` while it ran: WM_DPICHANGED 144 (suggested 315x240) then 192
(420x320) to the per-monitor window, WM_DISPLAYCHANGE to all three, the
monitor list following; the unaware and system-aware windows keep their
DPI. (Build without the no-op of stale DPI work.)

## Hotplug: `hotplug`

`m9_dpi.exe watch 240`; the user dragged the per-monitor window to DP-2,
unplugged DP-2's cable, waited, plugged it back. All three windows
survived. With DP-2 gone COSMIC put DP-1 at 100% by itself: the window
moved to DP-1 with WM_DPICHANGED 96, WM_DISPLAYCHANGE went to every window
and the monitor list had one monitor; with DP-2 back COSMIC restored DP-1 to
200%: WM_DPICHANGED 192 (suggested 418x320) and the two monitors again.
This run still showed one duplicate WM_DPICHANGED 96 when the window's move
and DP-1's rescale raced; the commit makes such queued work a no-op when
the window is at its monitor's DPI already (the runtime test
`a_window_on_another_output_moves_then_changes_dpi`). `before-fix`: the
first hotplug run, before WM_DPICHANGED was sent for a monitor's own scale
change (none came when DP-1 returned to 200%).
