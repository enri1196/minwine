# T32: with minwine's windows the main thread sleeps

Recorded 2026-12-31 at 2d4d7991 (`feat/wayland-windowing`), release build, `MINWINE_WINDOWS=own`, on the machine
of T01 and T02: four virtual processors, no graphics card, sway 1.9 headless. Decision D1655.

## An idle program

`cargo xtask idle-window`, three readings of 10 s (`idle-window.txt`). Wakeups per second, medians; in
parentheses T01's with SDL:

| program | all threads | the main thread | CPU ms/s, all threads |
|---|---:|---:|---:|
| no window | 68 (68) | 1 (1) | 1.1 (1.5) |
| a window | 72 (195) | 1 (124) | 1.1 (4.4) |
| a window and a gamepad | 314 (313) | 243 (242) | 7.3 (8.0) |

- **An idle window no longer polls.** `minwine-wayland`, the thread that reads the connection, does not wake
  at all while nothing happens.
- **A gamepad still does,** every 4 ms, until the gamepads have a thread of their own (T39).

## Input

`cargo xtask input-delay`, twice (`r1-*`, `r2-*`). Milliseconds from the virtual device's request until
GetMessageW returned the message, run 1 / run 2; T02's runs with SDL in parentheses:

| message | median | 99th percentile | most |
|---|---:|---:|---:|
| WM_KEYDOWN | 0.65 / 0.59 (4.65 / 4.65) | 1.57 / 0.94 (8.75 / 8.58) | 2.97 / 1.06 (8.78 / 8.62) |
| WM_LBUTTONDOWN | 0.67 / 0.80 (4.80 / 4.65) | 0.94 / 1.12 (8.74 / 8.63) | 1.03 / 1.44 (8.77 / 8.77) |
| WM_MOUSEMOVE | 0.79 / 0.72 (4.78 / 4.64) | 1.08 / 1.02 (8.73 / 8.69) | 1.65 / 1.04 (8.81 / 8.75) |

The raw input messages are as fast (`r1-report.txt`, `r2-report.txt`). What T02 called the poll's part is gone.

## Cases

- 129 cases of windows, input, sound and graphics, run on headless sway with each backend: none does worse
  with minwine's windows.
- `cargo xtask m9-check --profile audio-loopback` with minwine's windows, PipeWire from an Arch chroot: all
  sound cases pass, hotplug included. `m11_wow64_xaudio2` started 33 ms over its limit once and passed twice
  alone. The profile's own check of its recorder, which runs no minwine, also starts outside its limits here.
- **Not measured:** a real keyboard, mouse or graphics card.
