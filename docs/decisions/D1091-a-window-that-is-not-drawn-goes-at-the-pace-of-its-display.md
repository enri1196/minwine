# D1091. A window that is not drawn goes at the pace of its display (amends D1089, D1090)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1102
- **Superseded by:** —

**Decision.** The frames of a window that the compositor does not draw go at the
refresh rate of the window's display, by a timer: those of a swapchain whose
program named a FIFO mode, and those of `SwapBuffers` at a swap interval of 1.
The rate is taken as 60 Hz when it is not known. This replaces the 20 frames a
second of D1089 and D1090. How a window is found not drawn stays as it was: 50 ms
without a frame callback for `SwapBuffers`, 500 ms for a FIFO present, at once
for a window that SDL has hidden.

For the first 100 ms after a show, frames are also no faster than that rate,
whatever the compositor answers.

GDI's windows keep D1034's rule.

## What Windows does

Native run 51442191743 (`docs/m10-evidence/opengl/`): Windows Server 2025, build
26100, no graphics card, Direct3D on WARP. **[observed]**, `Present(1)` for 0.7 s
in each state:

| | shown | never shown, hidden | covered, off the screen | minimized |
|---|---|---|---|---|
| D3D11, both flip effects, and D3D12 | 48 to 49 | 48 to 49 | 47 to 49 | 47 to 49 |
| D3D11, `DISCARD` and `SEQUENTIAL` | 45 to 47 | 24 to 26 | 47 to 48 | about 196,000 |

- With the flip effects a window that is not visible keeps the pace of a visible
  one, and `Present` and `DXGI_PRESENT_TEST` give `S_OK` throughout. After a show
  there is no burst.
- With the two copying effects a minimized window gets `DXGI_STATUS_OCCLUDED`
  at once, and a hidden one goes at about half the pace.
- A present to a destroyed window is `S_OK` at once.

- OpenGL with Mesa's DLLs beside the program, on lavapipe, at interval 1: 66 to 70
  swaps a second in every state. That pace is Mesa's own sleep, not Windows'.
  Windows' own software OpenGL has no swap interval and never waits.

**Not observed:** a graphics card with a driver of its own, for any of the APIs, and
a program's own Vulkan with FIFO. That these go on at the display's pace too is
**inferred** from Direct3D on WARP. On our side, COSMIC is not observed: the runs
below are under sway.

D1090 had the pace of a hidden window as unknown and claimed nothing about it.

## Why there was a burst after a show

D1089 and D1090 list it as a limit: up to 290 presents in the first 1.5 seconds
after a show. The cause is not the callbacks that piled up while the window was
hidden. Sway answers the callback of every commit at once for about 8 ms after
it maps a window, so some 130 frames went 0.06 ms apart. **[observed]** Each of
those callbacks is a true one, so the callback alone cannot pace that time. The
rate of the display does. 100 ms is ten times what was seen.

## How it works

- `crates/sys/src/sdl/drawn.rs`: a `Clock` per window has the period of its
  display and the time of the last frame. A frame that is late by less than a
  period does not delay the next one; after a longer pause the clock starts anew.
- SDL's owner thread tells the clock the refresh rate when the surface is made,
  and when the window changes its display or the display its mode.
- A swap keeps at most one callback pending, as a FIFO present does. Before, a
  hidden OpenGL window asked for another one every 50 ms.
- While a window is not drawn, `vkWaitForPresentKHR` looks at it every
  millisecond instead of every 50, or the wait would be the pace.

## Measured

Sway 1.12, headless, which counts in whole milliseconds. Presents in 1.5 s at
60 Hz, by turns before and after, RX 9070 XT (RADV) and lavapipe:

| D3D11, D3D12, Vulkan | before | after |
|---|---|---|
| hidden | 29 to 30 | 90 to 91 |
| the first 1.5 s after a show | 154 to 301 | 93 to 95 |
| covered, the first 1.5 s | 21 to 22 | 61 to 62 |
| covered, after that | 30 | 91 |

OpenGL in a second, after: shown 65, hidden 60 to 61, shown again 64, covered 59,
minimized and restored 63.

Mean frame of a visible window in ms, before and after:

| | 60 Hz | 144 Hz |
|---|---|---|
| D3D11 `Present(1)`, RADV | 16.044-16.056, 16.045-16.051 | 6.028-6.032, 6.027-6.038 |
| `SwapBuffers` at interval 1, RADV | 16.05-16.06, 16.04-16.05 | 6.03-6.04, 6.03-6.04 |
| `SwapBuffers` at interval 1, lavapipe | 16.01-16.02, 16.01 | 6.01, 6.01 |
| `SwapBuffers` at interval 0, RADV | 0.06-0.07, 0.06-0.07 | 0.06-0.07, 0.06-0.07 |

D3D11 hidden and shown 20 times at `Present(1)`, 40 times at `Present(0)`: no lost
connection and no hang in 12 and 15 runs on each driver.

## Limits

- **One frame of half a second** stays when a visible window is covered, or
  when it presents before the compositor drew it for the first time. That is
  the time D1090 waits before it calls a window not drawn. Windows has nothing
  like it. **[observed]**
- **At the end of the 100 ms** the pace passes from the clock to the callback, and
  one frame can come right after another. Seen once per show at 144 Hz, where
  sway's real period (6 ms) is shorter than the clock's (6.94).
- **The copying swap effects** go here like the flip effects: hidden at the full
  pace, minimized at the full pace with `S_OK`. The answer is DXVK's DXGI's, which
  is not patched. A program that waits for `DXGI_STATUS_OCCLUDED` does not get it.
- **D3D12** has now and then a frame of 33 ms at a hide or a show.

## Tests

Unit tests of the clock and both state machines. `m10_d3d11_present_hidden`,
`m10_d3d12_present_hidden`, `m10_vulkan_fifo_hidden` and `m10_gl_swap_interval` now
check the pace in every state: no faster than the display, and no slower than
nine tenths of it outside the half second above.

## Ruled out

- **A slower pace for hidden windows to save power:** it is not Windows', and a
  program that counts frames for its game time runs slowly.
- **Holding back a visible window beyond the 100 ms:** the callback is the better
  clock, since it follows the real display.
