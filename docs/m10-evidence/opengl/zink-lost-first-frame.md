# Zink loses a cleared frame when the window outruns two swapchains

For a report to Mesa. Seen with Mesa 26.3.2 (Zink on Windows' WGL, run under
minwine on RADV, RX 9070 XT); the code is the same in main on 2026-12-24
(`src/gallium/drivers/zink/zink_kopper.c`, lines 772 and 1113).

**What happens.** One thread clears the back buffer and reads it back with
`glReadPixels`, while another resizes the window. The read sometimes gives black
in the first frame of the rendering thread.

**Why.** `zink_kopper_acquire` keeps `cswap = cdt->swapchain`, calls
`kopper_acquire`, and learns from `cswap != cdt->swapchain` whether the
swapchain was replaced. When the acquire replaces it twice, the first struct can be
freed in between and the third allocated at its address. The test then says that
nothing changed, the old size is kept for the clear, and the next acquire makes
another swapchain and drops the cleared image. `zink_kopper_acquire_readback` has
the same test. That the address is reused is inferred from the source; what
follows is measured.

- Vulkan traces of 1777 runs: each of the 315 failing runs has that sequence of
  swapchains, and none of the 1462 others.
- By turns with a private copy of the DLL without that branch: 195 of 1058 runs
  fail with the original, 0 of 1094 with the copy.

**Proposed fix** (not compiled): compare `cdt->swapchain_serial`, which
`update_swapchain` counts up, in both functions.

```c
   const uint32_t serial = cdt->swapchain_serial;   /* beside cswap; the field's own type */
   ...
-  if (cswap != cdt->swapchain) {
+  if (serial != cdt->swapchain_serial) {
```

[`zink-lost-first-frame.c`](zink-lost-first-frame.c) is the program. Its own check
allows for a size that changed during the frame, and passes in 336 of 336 runs; the
strict one, any black read, would have failed in 54 of them. minwine does not work
around this: Mesa's DLLs are used unmodified (D546).
