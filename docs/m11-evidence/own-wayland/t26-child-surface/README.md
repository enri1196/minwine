# T26: games on a child surface, tried

2026-12-31, at 51c64360 with `trial.patch`. In minwine's own windows a Vulkan surface gets the window's
own `wl_surface` (D754). Wine gives the driver a child surface instead: a subsurface over the window's, which
the driver commits alone. The patch does that with `MINWINE_VULKAN_CHILD=1`.

`frame_times.c` presents a cleared image as fast as it may for 5 seconds in each case. "Titles" sets the
window's title every 20 ms meanwhile; "resized" sizes the window too, with a new swapchain for each size. Release
build, software Vulkan (lavapipe), headless compositors at 1280x800 and 60 Hz, no graphics card.

Mean, and in brackets the 99th percentile, in milliseconds:

| case | sway 1.12 own | child | KWin own | child | Mutter own | child | gamescope 3.17.4 own | child |
|---|---|---|---|---|---|---|---|---|
| window, FIFO | 16.19 (16.5) | 16.23 (16.5) | 50.84 (51.3) | 50.84 (51.0) | 17.80 (33.3) | 17.86 (33.1) | 16.86 (17.2) | 16.88 (17.0) |
| window, MAILBOX | 0.15 (0.2) | 0.15 (0.2) | 0.15 (0.2) | 0.15 (0.2) | 0.58 (1.2) | 0.58 (1.2) | 0.16 (0.3) | **4.17 (15.9)** |
| FIFO, titles | 16.24 (16.5) | 16.28 (16.5) | 50.92 (51.3) | 50.80 (51.3) | 17.79 (33.2) | 17.86 (33.1) | 16.67 (17.0) | 16.67 (16.9) |
| FIFO, resized | 10.97 (17.0) | 10.91 (16.8) | 50.68 (298) | 49.86 (247) | 16.66 (64) | 16.34 (78) | 11.13 (17.2) | 11.12 (17.2) |
| fullscreen, FIFO | 16.07 (16.4) | 16.08 (16.3) | 50.67 (51.5) | 50.71 (51.7) | 17.85 (33.1) | 17.86 (33.3) | 16.67 (16.9) | 16.67 (16.9) |
| fullscreen, MAILBOX | 0.15 (0.2) | 0.16 (0.2) | 0.24 (0.3) | 0.24 (0.3) | 1.29 (4.0) | 1.34 (2.8) | 0.24 (0.3) | **4.15 (15.3)** |

- Under gamescope a child is limited to about 240 frames a second at 60 Hz, four for each frame of
  gamescope's. A second run gave the same (4.17 and 4.16 ms against 0.15 and 0.24). Why was not looked into; it fits
  buffers that it gives back once a frame.
- KWin's 50 ms are its headless mode's, or the software driver's: they are the same both ways.
- The compositor's CPU time is within 8% both ways under sway, KWin and Mutter.
- `m11_vulkan_fullscreen` (100 times fullscreen and back) passes both ways under sway, KWin and Mutter, and so do
  `m10_vulkan_window`, `m10_vulkan_fifo_hidden`, `m11_gdi_vulkan_handover` and `m11_vulkan_shared_window` under sway.

Not measured: a real graphics card, and with it direct scan-out.

The user chose the window's own surface (2026-12-31). D754 stays as it is.
