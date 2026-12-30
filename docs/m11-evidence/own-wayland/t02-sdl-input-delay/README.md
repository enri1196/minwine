# T02: how long input takes with SDL, before the work starts

Recorded 2026-12-30 at 7ef1cf7a (`feat/wayland-windowing`), release build, on the machine of T01: a virtual
machine with four processors and no graphics card, sway 1.9 headless. Task T02 of
`docs/plans/wayland-without-sdl-tasks.md`.

`cargo xtask input-delay`, twice: 200 keys, 200 buttons and 200 motions each (`r1-*`, `r2-*`). Milliseconds
from the virtual device's request until GetMessageW returned the message, run 1 / run 2:

| message | least | median | 99th percentile | most |
|---|---:|---:|---:|---:|
| WM_KEYDOWN | 0.62 / 0.44 | 4.65 / 4.65 | 8.75 / 8.58 | 8.78 / 8.62 |
| WM_INPUT, key | 0.59 / 0.44 | 4.65 / 4.64 | 8.75 / 8.58 | 8.78 / 8.62 |
| WM_LBUTTONDOWN | 0.62 / 0.47 | 4.80 / 4.65 | 8.74 / 8.63 | 8.77 / 8.77 |
| WM_INPUT, button | 0.58 / 0.47 | 4.73 / 4.65 | 8.69 / 8.61 | 8.72 / 8.77 |
| WM_MOUSEMOVE | 0.66 / 0.54 | 4.78 / 4.64 | 8.73 / 8.69 | 8.81 / 8.75 |
| WM_INPUT, motion | 0.62 / 0.52 | 4.75 / 4.59 | 8.73 / 8.69 | 8.78 / 8.71 |

- **The two runs agree:** medians and 99th percentiles differ by less than 0.2 ms.
- **The delay is the poll.** The times spread evenly from 0.5 to 8.7 ms, which is a wait of 0 to 8 ms for the
  main thread's next look (`platform::service::Owner::interval`) and about 0.5 ms for all the rest: sway, minwine,
  and the write that ends the measurement. A thread that sleeps until something arrives (T32) leaves the rest.
- **Not measured:** an open gamepad, which makes the poll 4 ms, and a real keyboard or mouse.
