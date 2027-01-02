# D1031. M11: GDI frames on Wayland are presented through minwine's own wl_shm buffers on SDL's wl_surface (amends D237, D337, D340, D754, D947, D949, D1026)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** D1032, D1034, D1647
- **Superseded by:** —

**Decision.** A GDI frame no longer reaches the screen through
`SDL_GetWindowSurface` and `SDL_UpdateWindowSurfaceRects` (SDL's
`opengles2` window texture, D237). The SDL owner thread presents it itself:
a presenter in `crates/sys` (`sdl/shm_present`) copies the frame into a
`wl_shm` buffer of its own and attaches that buffer to the window's own
`wl_surface`, the one SDL made, with `attach`, `damage_buffer` and `commit`
as one step. It talks to the compositor through the libwayland-client SDL
already loaded (`dlsym`, D947's pattern, no new crate), on a private
`wl_event_queue`. No window ever gets a `wl_egl_window`, an `EGLSurface` or
an EGL display. So no EGL driver can put a `wp_linux_drm_syncobj_surface_v1`
on a window's surface, and D949's "Not covered" case (NVIDIA with explicit
sync) cannot arise. The user approved the plan and its answers on
2026-12-21 (`target/review31/wl-shm-presenter-plan.md`, Appendix C).

## What SDL keeps, what the presenter does

- SDL keeps everything it owns today: the roles (`xdg_toplevel`,
  `xdg_popup`, libdecor), configure and ack, the `attach(NULL)` of show and
  hide, the viewport, fractional scale, buffer scale, opaque region, alpha
  modifier and its own frame callbacks. The presenter only attaches,
  damages and commits.
- **No pending state is left behind.** A present is `attach(buffer, 0, 0)`,
  `damage_buffer`, `commit` and `wl_display_flush` in one call, with no SDL
  call in between. SDL's own pending state (a viewport destination after a
  configure, its full damage from `surface_frame_done`, its frame callback)
  rides on the next commit, as it rode on `eglSwapBuffers`; SDL's bare
  commits (fullscreen, maximize) re-commit the current buffer.
- **The private queue.** The presenter's registry, `wl_shm`, pools, buffers
  and a proxy wrapper of SDL's `wl_surface` live on a queue made with
  `wl_display_create_queue`. SDL's dispatch never runs the presenter's
  listeners and the presenter never dispatches SDL's queue. It never reads
  the socket itself except for the two roundtrips at its start (the globals,
  then `wl_shm`'s formats): SDL's pump reads it, and the presenter
  dispatches its own queue without blocking after each pump and before each
  present.
- **Buffer size.** A buffer has `SDL_GetWindowSizeInPixels`' size, read at
  each present: the size SDL kept its EGL window at.
- **Formats.** An opaque window gets `XRGB8888`; a window made with
  `SDL_WINDOW_TRANSPARENT` (D443) gets `ARGB8888`, premultiplied as
  `wl_buffer` defines and as `Shape::argb` makes it. An opaque frame shown
  in a transparent window gets alpha 255, as the old XRGB to ARGB blit did.
  `fit` borders are opaque black.
- **Slots.** At most three buffers per window, each a sealed memfd
  (`F_SEAL_SHRINK`) mapped once, a `wl_shm_pool` and a `wl_buffer`. A slot
  is free, busy until `wl_buffer.release`, or retired. A free slot of the
  right size is reused, the one with the least to copy first; a pool large
  enough takes a new size without a new memfd; a larger size retires the
  slot. Each slot remembers which part of it is older than the frame
  (buffer age), and a present copies that part plus the dirty rectangle
  from the frame snapshot (D741), which always holds the whole frame.
- **Scaling.** The frame is placed and scaled as before (D340 nearest
  pixels, D342 `fit`), but the nearest mapping is computed over the whole
  frame, `src = (inc / 2 + d * inc) >> 16` with `inc = (frame << 16) /
  target`, SDL's own nearest formula: a partial present gives the pixels a
  whole present gives. The old partial scaled blits mapped each rectangle
  on its own and could differ by a pixel at their edges (inferred from
  SDL's code, not observed).
- **Deferral.** When all three buffers are busy, the present is deferred,
  not blocked: `Backend::present` answers `Presented::Deferred`, the
  platform owner marks the rectangle dirty again with its first time
  (D426's bound is not reset) and presents the window again at its next
  loop, after the next pump (8 ms at most). `Presented::Shown` and
  `Presented::Skipped` (hidden, held by Vulkan, zero size) are the other
  answers.
- **Pacing.** Unchanged: GDI presents were not paced on frame callbacks
  before (SDL set the EGL swap interval to 0) and are not now. Pacing would
  be a later decision with numbers (the plan's S7).

## Vulkan hand-over (amends D754, D949)

- **Acquire** no longer destroys an SDL framebuffer: none exists. The
  presenter suspends the window: its free buffers are destroyed, the one on
  screen stays until its release or until the window returns to GDI,
  whichever is first (`wl_buffer.release` is undefined once a syncobj
  surface exists, so the presenter never waits for it). Nothing is
  committed while the window is held; the last GDI frame stays on screen
  until the driver's first present.
- **Release** resumes it: remaining buffers are destroyed, the next present
  damages the whole buffer, and the runtime's existing whole-frame present
  (D754 "Release") commits fresh buffers.
- **The engine holds a window's release until the driver let go of every
  swapchain on it.** A program that destroys the `VkSurfaceKHR` before its
  swapchain (VUID-vkDestroySurfaceKHR-surface-01266) would otherwise give
  the window back to GDI while the driver may still keep its syncobj
  surface, and a `wl_shm` commit there is a protocol error
  (`unsupported_buffer`, `no_acquire_point`) that ends the connection. So
  `vkDestroySurfaceKHR` of a window that still has a swapchain (retired
  ones included) defers that release; `vkDestroySwapchainKHR` of the
  window's last swapchain, or `vkDestroyDevice` / `vkDestroyInstance`
  taking it, makes it, after the driver call. The user chose this on
  2026-12-21 (answer 4); "every swapchain" rather than "the presenting one"
  covers a retired swapchain that is still alive. That a driver keeps
  per-surface objects for the life of the swapchain is inferred (Mesa's WSI
  makes its syncobj surface per swapchain), not observed for NVIDIA.
- A window destroyed while held is still hidden and destroyed at its last
  release (D761); its presenter state goes before `SDL_DestroyWindow`.

## Failures (invariant 5)

- No GLES fallback: a presenter that cannot start (no libwayland symbol, no
  `wl_shm`, `argb8888` or `xrgb8888` not announced) fails every present
  with an error naming the cause, and the window never maps.
- `memfd`, `mmap`, a size that overflows and a proxy that cannot be made
  fail that present; a connection or protocol error is reported with
  `wl_display_get_error` and `wl_display_get_protocol_error`.
- The first failure of a window is reported (`WindowEvent::Error`, logged by
  the runtime); identical failures after it are counted, and the count is
  reported once when the window is destroyed. The user chose this
  (answer 7).

## Measurement

`gdi-window-present` is a new common workload: one operation is a whole
1280x800 32 bpp `BitBlt` from a DIB section to a shown window's DC and the
message retrieval that asks for the present. Without a display it draws to
a memory DC, as `peek-message-empty` falls back to a message-only window;
only a run with a display times presentation. The before numbers are
taken on the build with the GLES path, the after numbers interleaved with
it (CLAUDE.md "Performance work"); both are filed with this work.

## Amends

- **D237:** SDL's GLES texture renderer no longer presents GDI frames.
  SDL is still built with `SDL_OPENGLES=ON` until a following decision
  removes it.
- **D337, D340:** the presentation backend is the presenter; nearest
  scaling is computed over the whole frame.
- **D754:** "Acquire" suspends the presenter instead of destroying SDL's
  framebuffer; the engine holds a release until the window's swapchains
  are gone.
- **D947:** the raw-protocol table (`Wl`) moves to `sdl/wl.rs`, shared by
  the output order and the presenter.
- **D949:** its "Not covered" case is resolved by construction.
- **D1026:** its patch becomes dead code (no window texture is made); it
  is removed by the following cleanup decision.

## Rejected

- **Keeping the GLES path as a fallback** (the user's answer 2): it keeps
  D949's hazard and doubles what must be tested.
- **Keeping PR 31's patch as the fix.** It patches SDL's internals, and
  after a Vulkan release the next GDI present re-creates the renderer,
  which SDL's source suggests recreates the whole window (D1026
  "Consequences", inferred).
- **Building SDL with Vulkan (`SDL_VULKAN=ON`).** minwine never asks SDL
  for a Vulkan surface; the EGL surface came from the GDI path.
- **Blocking until a buffer is released.** The owner thread pumps every
  window; one window's slow compositor must not stall the others.
