# D824. A new top-level window stays where the program put it, borderless fullscreen is on the monitor it covers, and the primary monitor is the one at the origin (amends D340, D342)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D947, D950, D994
- **Superseded by:** —

**Decision.** On a desktop with more than one monitor, God of War (2018)
under minwine came up on the wrong monitor and in a window, where Proton
shows it borderless fullscreen on the primary one. Three rules change:

1. **The primary monitor is the output at the virtual desktop's origin.**
   SDL's own primary flag is used only when no output is at (0, 0).
2. **The compositor's first report of a window's output is not a move.**
   minwine places a new top-level window on the primary monitor, as
   Windows does. A Wayland compositor maps a toplevel wherever it likes
   (often on the focused output), and that first report no longer moves
   the window's record there. A later change of output is still a move by
   the user (D340) and still moves the record.
3. **Compositor fullscreen is on the monitor the window covers (D342).**
   A visible top-level window without `WS_CAPTION` or `WS_THICKFRAME`
   whose rectangle is exactly a monitor's, in its normal state, goes
   fullscreen on that monitor's output: minwine names the output to SDL,
   and the compositor's report of where it shows the window no longer
   moves the record while it is fullscreen. Before, the test used the
   output the compositor had reported, so a popup covering the primary
   monitor while mapped on another did not count. A top-level window
   without `WS_CAPTION` is shown without the compositor's decorations.

A diagnostic, `MINWINE_TRACE_WINDOWS`, records what a program does with
its top-level windows (docs/abi.md, "Window trace and output connectors").

## Windows' documented behaviour

- "The primary monitor contains the origin (0,0)" (Learn, *The Virtual
  Screen*). `MONITORINFOF_PRIMARY` marks it; `EnumDisplayMonitors` and
  `EnumDisplayDevices` say nothing about order.
- A window created with `CW_USEDEFAULT` opens on the primary monitor
  (inferred from Learn's `CreateWindowEx` and the D340 cascade, not
  observed on two monitors here: the GitHub Windows runner has one).

## What the game does (observed, two-output headless sway)

The user's layout, reproduced in an owned headless sway (D733) with two
outputs: `HEADLESS-1` 3840x2160 at 59.997 Hz at (0, 0) and `HEADLESS-2`
3440x1440 at 59.973 Hz at (3840, 336), windows floating, the focus on
`HEADLESS-2` (the case is `target/display-work/cases/desktop-probe.txt`,
not kept in the tree: it needs the user's monitors' connectors).

The trace of the run before the change:

| ms | event |
|---|---|
| 0 | `CreateWindowEx` on thread 12: style `0x04CF0000` (`WS_OVERLAPPEDWINDOW \| WS_CLIPSIBLINGS`), `CW_USEDEFAULT`, 1936x1119 |
| 1 | minwine shows it at (0, 0) on the primary monitor |
| 232 | sway reports it on `HEADLESS-2` (the focused output) |
| | minwine moved the record to (3840, 336) on `HEADLESS-2` |
| 20 201 | the game moves itself to its monitor's corner |
| 20 208 | the game sets style `0x14000000` (`WS_POPUP \| WS_VISIBLE`), extended `WS_EX_APPWINDOW`, and the rectangle (3840, 336)–(7280, 1776): `HEADLESS-2`'s |

So the game asks where its window is (`MonitorFromWindow`) and makes it
a borderless popup covering that monitor. Under the old rules it went
fullscreen on `HEADLESS-2`, with a 3440x1440 swapchain: the wrong
monitor. After the change, the same run keeps the record at (0, 0); the
game makes its popup cover `HEADLESS-1`'s 3840x2160, and minwine sends it
fullscreen to that output.

**Not reproduced:** the user's COSMIC session showed the game windowed
at 3440x1363 (a decorated window in the work area). sway honoured the
fullscreen request on the wrong output instead. Turning the decorations
off for popups and naming the output are the parts of the change aimed at
it; the user's own run is the test.

## Rules out

- **Placing a toplevel on Wayland.** `xdg_toplevel` has no position, and
  SDL refuses to move a toplevel. Only fullscreen names an output.
- **Copying Wine's winewayland tricks.** Its behaviour was read for
  reference only; nothing of it is reused.
- **A host mode change for exclusive fullscreen.** DXVK's
  `SetFullscreenState` makes the window a borderless popup over the
  output's rectangle (`enterFullscreenMode`), which rule 3 sends to that
  output. Mode changes stay emulated per process (D342).

## Files

- `crates/display/src/topology.rs`: the primary rule and its test.
- `crates/runtime/src/geometry.rs`: the fullscreen rule, the output named,
  decorations, the first report, the trace lines.
- `crates/nt-layer/src/windows.rs`: the window's fullscreen monitor,
  decorations and first-report state.
- `crates/platform/src/video.rs`, `crates/sys/src/sdl.rs`: fullscreen on a
  named display, `SDL_SetWindowBordered`.
- `crates/runtime/src/window_trace.rs`: the diagnostic.
- `xtask/src/sway.rs`, `xtask/src/target_run.rs`: more than one headless
  output (`compositor = <renderer> WxH[@Hz] WxH[@Hz]+X,Y ... [floating]
  [focus=<n>]`), the whole layout captured.
