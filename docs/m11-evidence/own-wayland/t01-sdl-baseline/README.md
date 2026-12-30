# T01: what SDL's windows cost, before the work starts

Recorded 2026-12-30 at f6e53aca (`feat/wayland-windowing`), release build, in a virtual machine with four
processors and no graphics card: Ubuntu 24.04, Linux 6.18, sway 1.9 headless and drawing in software. Task T01
of `docs/plans/wayland-without-sdl-tasks.md`.

## An idle program

`cargo xtask idle-window`, three readings of 10 s (`idle-window.txt`, `idle-window-metadata.txt`). Medians:

| program | wakeups/s, all threads | the main thread | CPU ms/s, all threads | the main thread |
|---|---:|---:|---:|---:|
| no window | 68 | 1 | 1.5 | 0.03 |
| a window | 195 | 124 | 4.4 | 3.3 |
| a window and a gamepad | 313 | 242 | 8.0 | 6.8 |

- **The main thread is the poll that the plan removes.** It wakes every 8 ms with a window and every 4 ms with
  an open gamepad, whether or not anything happens (`platform::service::Owner::interval`). The wakeups
  differ by less than 1 % between readings.
- **What is not SDL's:** `minwine-clock` wakes 63 times a second in every program, with or without a window.
  The new backend does not change that.
- The gamepad is a virtual one (D454). A real one adds the reading of its device.

## Start-up, drawing, message polling

`cargo xtask bench --engines minwine --samples 25`, on two processors, in a headless sway of 1920x1080
(`bench-report.md`, `bench-summary.tsv`). Median (interquartile range):

| workload | value |
|---|---:|
| `startup-entry`, launch to the entry point | 7.7 ms (1.6) |
| `gdi-window-present`, one operation | 358 us (21) |
| `peek-message-empty`, one operation | 699 ns (312) |

These numbers are for this machine only, and `peek-message-empty` spreads by 45 % here. T34 therefore
measures the old and the new build again, taking turns, on one machine.

## Frames

- `m10_gl_swap_interval_lavapipe` passes (`gl-swap-interval.txt`): at 60 Hz, 16.2 ms a frame, 100 of 100
  frames near it, and 0.6 ms a frame without waiting for the display.
- `m11_d3d9_fullscreen` and `m10_vulkan_window` pass. They check sizes and print no frame times.
- **Not measured:** frame times of a game on a graphics card. `cargo xtask targets run god-of-war-2018
  --engine minwine` records them, on a machine with the game. T34 needs that run.

minwine drew everything here with software drivers: lavapipe, and Mesa's Zink on it.
