# T34: SDL's windows and minwine's own, side by side

Recorded 2026-12-31 at 57abf468 (`feat/wayland-windowing`), one release build, on the machine of T01, T02 and
T32: four virtual processors, no graphics card, sway 1.9 headless. `MINWINE_WINDOWS` picks the backend, and the
two took turns. Task T34 of `docs/plans/wayland-without-sdl-tasks.md`, for the plan's section 8.

| question | SDL | own | |
|---|---:|---:|---|
| Key to `GetMessageW`, median | 4.5 ms | 0.6 to 0.7 ms | `delay-*`, twice 200 of each kind |
| the same, 99th percentile | 8.4 ms | 0.9 to 1.2 ms | |
| Button, median / 99th percentile | 4.6 / 8.6 ms | 0.6 / 0.8 to 1.5 ms | |
| Mouse motion, median / 99th percentile | 4.6 / 8.5 ms | 0.7 / 0.9 ms | |
| An idle window, wakeups per second | 195 | 72 | `idle-*`, four readings of 6 s |
| the same, CPU per second | 4.0 ms | 1.1 to 1.6 ms | |
| An idle window with a gamepad, wakeups per second | 315 | 314 | |
| the same, CPU per second | 6.8 to 7.0 ms | **7.7 to 8.5 ms** | worse, see below |
| Launch to the first picture sent | 12.8 ms (12.6 to 13.2) | 11.9 ms (11.6 to 12.5) | `first-picture.py`, 20 each |
| `startup-entry` (makes no window) | 7.7 ms | 7.8 ms | `bench.py`, 25 each |
| `gdi-window-present`, one operation | 339 us (334 to 347) | 342 us (337 to 347) | the same, within the spread |
| `peek-message-empty`, one operation | 534 ns (522 to 553) | 537 ns (528 to 555) | the same, within the spread |
| OpenGL at 60 Hz (Zink on lavapipe) | 16.2 ms, 100 of 100 even | 16.2 ms, 100 of 100 even | `frames.txt`, three runs each |
| OpenGL without waiting for the display | 0.23 ms | 0.23 ms | |
| `gl-draws`, a batch, median of five | 2.52 s | 2.43 s | |

- **One number is worse:** with an open gamepad the program takes about 1 ms of CPU more each second. The
  main thread still wakes every 4 ms for the pad (T32) and looks at minwine's own connection as well. T39 gives the
  pads their own thread and ends that; until then it is 0.1 % of one processor.
- **The protocol streams** (`protocol-*.txt`) of a program that shows a window and paints it: 94 requests with
  minwine's own windows, 137 with SDL's. Both acknowledge each configure before they commit for it, and both end
  without a protocol error.
- **Not measured here:** frame times on a graphics card (God of War on the user's machine), a real keyboard,
  mouse and pad, and the desktops of T35.
- `cargo xtask bench`, `idle-window` and `input-delay` rebuild the guest DLLs at each start, so they cannot take turns
  often. `bench.py`, `first-picture.py` and `frames.py` start the built programs themselves.
