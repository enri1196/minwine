# D1089. SwapBuffers at a swap interval of 1 waits for the compositor's frame callback (amends D754, D1086)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1090, D1091, D1099, D1468
- **Superseded by:** —

**Decision.** gdi32's `SwapBuffers` reads the program's swap interval. At 1, on
a window that a Vulkan swapchain presents, it asks the runtime to wait until
the compositor drew the window's last frame (its `wl_surface.frame` callback),
for 50 ms at most, and then swaps with the interval at 0, so that Mesa's own
wait is off meanwhile. The swapchain does not wait: it is `MAILBOX` while its
frames are paced this way, where the host has that mode. Every other interval
is Mesa's.

On 2026-12-23 the user approved the first form of this (B below). It could
freeze a window that is not shown, so the main session chose this form (P)
instead and informed the user.

## Why

Mesa's WGL times interval 1, the default, with a sleep. [read:
`src/gallium/frontends/wgl/stw_framebuffer.c`, `wait_swap_interval`: 1.75
periods less the time since the last swap; `stw_device.c`, `get_refresh_rate`:
the refresh taken as 30 to 120 Hz] The factor assumes a present that waits too.
Zink's swapchain is `IMMEDIATE`, so frames took two periods and nothing by
turns. No patch to Mesa (D546) means that its wait can only be set aside from
outside, through `WGL_EXT_swap_control`, for the length of the swap.

## The forms measured

Mean and standard deviation of a frame at interval 1, in ms, on the RX 9070 XT
(RADV) and on lavapipe, under a headless sway 1.12. That compositor counts in
whole milliseconds: 16, 6 and 4 are its real periods. [observed]

| | today | A: FIFO alone | B: FIFO, Mesa's wait off | P, RADV | P, lavapipe |
|---|---|---|---|---|---|
| 60 Hz | 14.86 / 14.73 | 16.04 / 0.35 | 16.05 / 0.09 | 16.06 / 0.06 | 16.01 / 0.02 |
| 144 Hz | 7.65 / 7.56 | 7.65 / 7.54 | 6.03 / 0.06 | 6.04 / 0.07 | 6.01 / 0.01 |
| 240 Hz | 7.65 / 7.52 | 7.66 / 7.55 | 4.03 / 0.08 | 4.03 / 0.15 | 4.00 / 0.02 |
| unknown | 29.48 / 29.30 | 29.43 / 29.28 | 16.05 / 0.03 | 16.08 / 0.06 | 16.02 / 0.08 |
| window hidden or covered | as shown | not measured | **no frame until it is shown** | 50.07 / 0.16 | 50.06 / 0.04 |

- **A**, the plan's design, is even at 60 Hz only. Above, or with the refresh
  unknown, Mesa's sleep is longer than a period and nothing corrects it. The
  plan's 6.03 ms at 144 Hz came from the order in which the prototype started.
- **B** is even, but Mesa's Vulkan driver waits for the frame callback without a
  limit when the compositor has no `wp_fifo_v1`. [read: Mesa's
  `src/vulkan/wsi/wsi_common_wayland.c`; observed: a program stopped in
  `SwapBuffers` for as long as its window was hidden, covered or on another
  workspace]
- **P** never blocks in the driver. A window that is not drawn goes on at 20
  frames a second, as SDL's own OpenGL ES swaps do and GDI's windows here
  (D1034).
- A timer in gdi32, the plan's fallback, was not built: it is not tied to the
  display.

Frames heavy for the graphics card, RADV: with 10.9 ms of work at 144 Hz a frame
takes 10.9 ms, and with 17.9 ms at 60 Hz 17.1, about the work itself: the wait
does not round them up to whole periods. A `glFlush` before the wait gained
nothing.

## How it works

1. `SwapBuffers` finds `wglGetSwapIntervalEXT` and `wglSwapIntervalEXT` once per
   loaded `opengl32.dll`. Without them, and at any interval but 1, it is a plain
   call of `wglSwapBuffers`.
2. At 1 it asks window operation 121 (`docs/abi.md`) to wait. The runtime does
   so when the window's swapchain belongs to a device known to present
   SwapBuffers' frames. A device becomes known after a swap that succeeded with
   the interval left alone; that first swap has Mesa's wait.
3. The interval is 0 for the length of the swap and 1 after the last swap under
   way, whether it succeeds, fails or raises an exception. One that the program
   sets meanwhile stays.
4. For a known device `IMMEDIATE` is as if the host lacked it, so D1086 gives
   `MAILBOX`. A swapchain made before that is `VK_ERROR_OUT_OF_DATE_KHR` once,
   as after a resize, and Zink makes another.
5. The first swap at interval 0 after that makes the device ordinary again:
   `IMMEDIATE` is back, by one new swapchain. **Interval 0 keeps D1086's rule,
   so OpenGL can tear where the compositor allows it.**

The callback, the limit and what ends a wait (`crates/sys/src/sdl/frame_pace.rs`)
know nothing of OpenGL: any window that a Vulkan surface holds can use them.
The wait is on the program's thread with no lock held. Hiding, showing,
resizing or giving back the window ends it.

**Where the wait is.** It is before the swap, in the thread that called
`SwapBuffers`, and not in `vkQueuePresentKHR`: Zink presents from a thread of
its own [read: `zink_kopper.c`, `kopper_present` on the flush queue], so a wait
there would not hold the program back. Mesa's own wait is in the same place. It
costs one gate call for each swap at interval 1, and lets every swap decide for
itself: no interval is stored in the runtime.

## What does not change

- What the program's queries answer. The interval that a program reads is its
  own, but for the last limit below.
- Direct3D and Vulkan. DXVK, vkd3d-proton and a program's own Vulkan never call
  `SwapBuffers`. DXVK on one window with OpenGL keeps its own mode; which of the
  two gets the window is D949's rule.
- Newer Wayland protocols. The host driver uses `wp_fifo_v1`,
  `wp_commit_timing_v1` and `wp_tearing_control_v1` itself where a compositor
  has them [read: `wsi_common_wayland.c`; not observed but for tearing control,
  which sway has], so Direct3D and Vulkan need nothing here. P stays as it is on
  such a compositor: with `MAILBOX` the driver does not use `wp_fifo_v1`, and
  the frame callback is core Wayland. It does not switch to the driver's FIFO
  there, so that there is one way of pacing.

## Cost

`SwapBuffers` over an OpenGL that does nothing, before and after: 288 and 299 to
316 ns at intervals 0 and 2; 288 and 495 ns at interval 1 on a window without a
swapchain, which is two gate calls.

## Limits

- **Intervals of 2 and up** keep Mesa's wait and stay uneven. A frame callback
  comes once per commit, so n callbacks for one frame do not fall out of this.
  A negative interval is refused by Mesa.
- **`wglSwapLayerBuffers` and `opengl32.dll`'s own `wglSwapBuffers`** pass gdi32
  by and keep Mesa's behaviour.
- **A program that changes between 0 and 1 for every swap** gets a new swapchain
  each time. 120 such pairs of frames took 3.2 ms a pair.
- **Two windows swapped by one thread**, one of them not shown: both go at 20
  frames a second. Shown side by side they go at the display's rate.
- **After a window is shown** sway answers every commit at once for about 8 ms,
  and the swaps in that time are not held back; when the window was resized from
  outside again and again, for 27 ms. [observed]
- **The interval is one value for the process in Mesa.** While a paced swap is
  under way, another thread that reads it sees 0, a 0 it sets is lost, and a
  swap that it makes on a window without a swapchain does not wait.
- **A present that is stuck in the driver when its window is hidden** is not
  kept out of the hide. See the end of the next section.

## Hiding a window while the driver commits

SDL hides or shows a window in several requests, on its own thread. A commit of
the driver's among them, on another, is a protocol error, and the compositor
closes the connection ("xdg_surface has never been configured"). [observed] The
fault is older than this decision and concerns every program that presents with
Vulkan. This decision's pacing made it frequent on lavapipe, where the paced
frame is drawn just when the window is hidden.

So a present and a hide or show of the same window now take turns
(`crates/sys/src/sdl/present_gate.rs`). While SDL hides or shows a window, new
`vkQueuePresentKHR` calls that name a swapchain of it wait. Before that, SDL's
thread waits for the calls under way on that window, for 50 ms at most. Presents
of other windows are never held.

Runs that lost the connection or did not end, under the same sway at 144 Hz:

| | before D1089 | D1089 without the turns | with them |
|---|---|---|---|
| OpenGL, hidden once after 40 swaps, RADV | 1 of 25 | 0 of 25 | 0 of 40 |
| the same, lavapipe | 1 of 25 | 17 of 25 | 0 of 40 |
| D3D11, `Present(0)`, hidden and shown 40 times, RADV | 4 of 4 | 10 of 10 | 0 of 10 |
| the same, lavapipe | 4 of 4 | 10 of 10 | 0 of 10 |

- **Every present takes part.** `vkQueuePresentKHR` is always served by the
  gate, never called directly (D827, D830; the unit test `direct_commands`), and
  it is the only call in which Mesa's driver commits. [read:
  `wsi_common_wayland.c`, Mesa 26.1.1] A driver that commits from a thread of
  its own would not be covered; NVIDIA's was not looked at.
- **No deadlock.** SDL's thread waits for a present for 50 ms at most. A present
  waits before it enters the driver, holding nothing, for one call of SDL's, in
  which SDL waits for the compositor only.
- **What it costs.** A present took 2.4 us before and after (median, RADV); DXVK
  frames at `Present(0)` and `Present(1)` are the same.

What else SDL's thread does to a window's role [read: SDL 3.4.20,
`SDL_waylandwindow.c`]:

- **`DestroyWindow`** on a window that a surface holds is a hide, so it is
  covered. The native window goes only after its last swapchain (D761, D1031),
  when nothing can present it. The end of the process hides every window first.
- **Fullscreen, maximize, minimize, size, title bar and opacity** keep the role.
- **A title bar that the compositor refuses.** When a compositor answers that a
  mapped window must draw its own decorations, SDL hides the window and shows it
  again with libdecor, while it reads events. That is not covered: nothing tells
  beforehand, and holding every present during every read of events costs more
  than it gives. At a window's first show it happens inside the show, which is
  covered.

**The one present that is not kept out.** Without `wp_fifo_v1` the driver waits
inside a FIFO present, for as long as its window is not drawn. SDL's thread stops
waiting for it after 50 ms. That Direct3D programs hang there is a fault of its
own.
