# D1090. A FIFO present to a window that is not drawn does not reach the driver (amends D754, D1086, D1089)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1091, D1099, D1102
- **Superseded by:** —

**Decision.** With every FIFO present the runtime asks the compositor for a
frame callback of its own on the same commit. Before the next present of that
swapchain it waits for the callback, for 500 ms at most, or 50 ms when SDL has
the window hidden. When the callback does not come, the window is *not drawn*:
the driver does not get the present, whose semaphores and fences are served by
empty submissions, and the program gets `VK_ERROR_OUT_OF_DATE_KHR`. The
swapchain it then makes names `MAILBOX` to the driver where the program wrote
FIFO, and its frames go 50 ms apart. Once the window is drawn again, that
swapchain is out of date in turn and the next one is FIFO.

On a compositor with `wp_fifo_v1` nothing of this happens.

The user asked on 2026-12-23 for Direct3D's `Present(1)` not to freeze.

## Why

Without `wp_fifo_v1`, Mesa's driver waits at the start of a present, without a
limit, for the frame callback of the last FIFO present. [read: Mesa 26.1.1,
`src/vulkan/wsi/wsi_common_wayland.c`] A compositor sends none for a window that
it does not draw. A D3D11 or D3D12 program at `Present(1)` stopped there with its
message loop, so it could not even show its window again. [observed: sway 1.12,
RADV and lavapipe] The user's COSMIC 1.12.0 and sway 1.12 both lack the protocol.

This is in `vulkan-1.dll`'s engine and the window system, for every swapchain on a
Win32 window whose program names `FIFO`, `FIFO_RELAXED` or `FIFO_LATEST_READY`.
Nothing asks which program, API or driver it is, and DXVK, vkd3d-proton and Mesa
are not patched.

## What Windows does

- **Documented** (Microsoft's DXGI pages, from memory, not read again for this):
  `Present` may return `DXGI_STATUS_OCCLUDED` when the window's content is not
  visible, and a program may then stop drawing and test with
  `DXGI_PRESENT_TEST`.
- **Inferred, not observed:** that a flip-model `Present(1)` and a Windows driver's
  FIFO go on at some pace for a hidden or covered window. No native run was made.
  That a message loop there does not stop for good is the reason for this
  decision; the pace is not claimed to be Windows'.
- **minwine:** 20 frames a second, as OpenGL (D1089) and GDI windows have here
  (D1034). `Present` gives `S_OK` throughout, from DXVK's DXGI. [observed]

To a Vulkan program every answer is one the specification has. A FIFO swapchain
may become out of date at any present, and a present that fails so still waits for
its semaphores.

## How it works

1. `crates/sys/src/sdl/drawn.rs` holds the state of a window without its Wayland
   objects; `frame_pace.rs` asks for the callback and waits, on the presenting
   thread, with no lock held. `crates/vulkan/src/engine/fifo.rs` is the engine's
   part.
2. A drawn window goes at the driver's own FIFO. When the callback has come, the
   driver has its own too and does not wait, so the wait has only moved to just
   before the driver.
3. A swapchain made while the window is not drawn names `MAILBOX`, else
   `IMMEDIATE`. With neither it stays FIFO and its presents are dropped, 50 ms
   apart. The create info, the `VK_KHR_swapchain_maintenance1` mode list and the
   mode of a single present are translated alike.
4. It keeps one callback pending. Two in a row that come within 500 ms make the
   window drawn again. A compositor that gives a hidden window a callback now and
   then therefore does not make it change to and fro.
5. SDL showing a window that is not drawn drops the pending callback, so the next
   present asks anew at once.
6. `vkWaitForPresentKHR` and `vkWaitForPresent2KHR` wait in pieces of 500 ms, or
   50 for a window known not to be drawn, and look at the window in between. The
   second has no limit of its own in Mesa: DXVK with a frame latency of 1 stopped
   in it. The answer is `VK_ERROR_OUT_OF_DATE_KHR` for a FIFO swapchain, and
   success for one that stands in.
7. A present of several swapchains is dropped as a whole when one of their windows
   is not drawn.

**500 ms** is longer than a frame of a slow but visible game, and shorter than a
compositor's callback once a second for hidden windows (smithay's, from memory).

**`wp_fifo_v1`** is looked for once in a process, at the first FIFO present. There
the driver gives its presents to the compositor and does not wait for a callback.
[read, not observed: neither compositor here has it]

## A present to a destroyed window

The engine answers a present with `VK_ERROR_SURFACE_LOST_KHR` by itself once the
window is destroyed (D754). It did not signal the present's
`VK_KHR_swapchain_maintenance1` fence, nor wait for its semaphores, and DXVK waits
for that fence when it releases the swapchain. A D3D11 program that destroyed its
window, presented once more and released everything hung: 3 of 6 runs with a
visible window before this decision, on RADV. Such a present now does both.

## Measured

Mean frame in ms, by turns before and after, three runs each, sway 1.12 with a
headless output, which counts in whole milliseconds:

| | 60 Hz before | after | 144 Hz before | after |
|---|---|---|---|---|
| D3D11 `Present(1)`, RADV | 16.060-16.067 | 16.065-16.070 | 6.029-6.030 | 6.029-6.032 |
| D3D12 `Present(1)`, RADV | 16.044-16.057 | 16.050-16.068 | 6.029-6.031 | 6.029-6.030 |
| D3D11 `Present(1)`, lavapipe | 16.011-16.017 | 16.014-16.015 | 6.008-6.010 | 6.007-6.009 |
| D3D12 `Present(1)`, lavapipe | 16.014-16.018 | 16.016-16.018 | 6.008-6.011 | 6.008-6.011 |
| D3D11 `Present(0)`, RADV | 0.0275-0.0281 | 0.0277-0.0282 | 0.0276-0.0278 | 0.0278-0.0279 |
| D3D12 `Present(0)`, RADV | 0.0234-0.0236 | 0.0234-0.0236 | 0.0236-0.0237 | 0.0234-0.0237 |

- **Processor time** of a frame at `Present(1)`: 4 to 9 us more on RADV, of 65 to
  140; 0 to 17 on lavapipe, of 200 to 1,090. The spread between runs is as large.
- **`vkQueuePresentKHR` at `IMMEDIATE`:** 2.5 us before and after (median, RADV),
  the mean 50 ns more; 3.6 us on lavapipe.
- **Hidden:** 50 ms a frame. The first is up to 150 ms on D3D12.
- **Covered or on another workspace:** one frame of about 500 ms (550 at most seen),
  then 50 ms a frame. Shown again: the display's pace.
- **Hidden with `Present(1)`**, D3D11: before, the program froze in every run; after,
  in 0 of 12 on RADV and 0 of 12 on lavapipe. **Hidden and shown 20 times**: 10 of 10
  and 6 of 10 before, 0 of 12 and 0 of 12 after.

## Limits

- **One stall of half a second** when a visible window is covered or its workspace
  left. Nothing tells the runtime sooner: SDL is not told of it either.
- **After a show** sway answers every commit at once for a while, and up to 290
  frames went in the first 1.5 seconds.
- **A window whose compositor sends a callback less than twice a second** although
  it is visible is taken for one that is not drawn.
- **A commit of SDL's between the runtime's request and the driver's commit** can
  make the runtime's callback come before the driver's. If the window is hidden
  just then, the driver may still wait. It did not happen in any run.
- **A window that is minimized** is not covered by a run: sway does not minimize.
- **NVIDIA's driver** was not looked at. The mechanism does not depend on Mesa: a
  driver that does not wait loses nothing.

## Tests

Unit tests of the state, the pacing and the engine; cases
`m10_d3d11_present_hidden`, `m10_d3d12_present_hidden` and `m10_vulkan_fifo_hidden`:
never shown, shown, hidden, shown again, covered, uncovered, closed while hidden.
All pass on RADV and lavapipe.
