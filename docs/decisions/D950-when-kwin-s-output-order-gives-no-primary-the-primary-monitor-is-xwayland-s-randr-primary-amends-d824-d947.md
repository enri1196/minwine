# D950. When KWin's output order gives no primary, the primary monitor is XWayland's RandR primary (amends D824, D947)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** When `kde_output_order_v1` (D947) names no primary that
matches one of SDL's displays, minwine's primary monitor is the X11 RandR
primary output the compositor gives Xwayland, read with one RandR query
while an Xwayland serving `DISPLAY` already runs. Only when neither
answers does D824's output at the compositor's origin apply. The order is
now: KWin's output order, XWayland's RandR primary, the output at the
origin (D824), SDL's primary, the first. The game's windows and SDL stay
on Wayland; the query opens no window.

The user chose this on 2026-12-17, after asking for a source of the
primary that is not KDE's alone, and accepted a one-off X11 query (no
window, RandR only) without moving SDL to X11.

## Why

- Wayland has no common protocol for the primary output. Compositors that
  keep one give it to Xwayland, for X11 programs, as RandR's primary
  output, by the output's name:
  - COSMIC: the output chosen in its settings, through
    `cosmic-output-management-unstable-v1` ("advertised as the primary
    output via randr to Xwayland"); `cosmic-randr list` shows it as
    "Xwayland primary". With one output (cosmic-comp 1.12) none is set.
  - KWin: `Xwayland::updatePrimary` sets the first output of its output
    order (read from KWin's source, `src/xwayland/xwayland.cpp`).
  - Mutter: `meta_xwayland_set_primary_output` sets the connector of its
    primary logical monitor (read from `src/wayland/meta-xwayland.c`).
  - wlroots compositors (sway): none found; the query then finds no
    primary.
- Xwayland 24.1 names its RandR outputs after the compositor's output
  names (`DP-1`, observed on COSMIC); older Xwayland names them
  `XWAYLAND<n>`.

## How

- `crates/sys` (`sdl/xwayland.rs`) opens `libxcb.so.1` and
  `libxcb-randr.so.0` with `dlopen` (no crate dependency, no link-time
  need), connects to `DISPLAY` with `xcb_connect`, sends RandR's
  `QueryVersion` (1.5) and `GetMonitors` (active monitors) on the screen's
  root, reads the monitors' names (`GetAtomName`), primary flags and
  positions, and disconnects. One request gives every monitor, so the
  position check below needs nothing more than `GetOutputPrimary`,
  `GetOutputInfo` and `GetCrtcInfo` would. Every reply is freed; any
  failure answers nothing.
- The primary is matched to SDL's display by its name as a `wl_output`
  name, through the `wl_output` descriptions that
  `sdl/output_order.rs` now reads whether or not KWin's global exists
  (D947's matching), else by a name in SDL's display name. A generic
  `XWAYLAND<n>` name, or a name that matches nothing, is matched by
  position, only when Xwayland's monitors sit exactly where SDL's
  displays do (a scaled X11 layout differs and answers nothing), and only
  when one display is there. More or fewer than one primary monitor
  answers nothing.
- The result travels as `compositor_primary`, as KWin's does (D947).

## Xwayland started on demand

KWin (`XwaylandLauncher`) and Mutter (its on-demand policy) listen on the
X11 sockets themselves and start Xwayland when a client connects. A
socket in `/tmp/.X11-unix` therefore does not show that Xwayland runs, and
connecting would start an X server for this query alone, delaying
minwine's start and leaving the server running. The query runs only when
`/proc` shows an `Xwayland` process whose arguments name `DISPLAY`'s
number (`:1`), as Mutter, KWin and COSMIC start it. When none runs, no
X11 program is running either, and the primary falls to D824's rule. On
this machine (COSMIC, one output) the scan takes about 1.1–1.4 ms and the
query about 0.5–0.8 ms, once at start and on each display event.

## Rules out

- Moving SDL or the game's windows to X11.
- Connecting to an X server that is not a running Xwayland: no query for
  a remote or real X server, none that would start Xwayland.
- Matching a scaled X11 layout by position: no answer is better than a
  wrong primary.
