# D1034. M11: GDI presents on Wayland follow the window's frame callbacks (amends D1031)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

D1031's `wl_shm` presenter commits a window at most once per compositor
frame. With each commit it asks for a `wl_surface.frame` callback on its
own event queue, and the window's next commit waits until that callback is
done, or until 50 ms have passed since the commit, whichever comes first.
A present that waits is deferred through D1031's path, so the frame drawn
last goes with the next callback. The platform owner asks the backend
first and copies nothing for a window that waits. Nothing blocks: neither
the guest's GDI call nor the SDL owner thread. The user chose to do this
slice before the pull request on 2026-12-22, after S5's numbers, keeping it
only with a measured gain on `gdi-window-present` and no regression
elsewhere (plan Appendix C, answer 10).

## The rule

- **The callback.** `wl_surface.frame` is sent through the presenter's
  wrapper of SDL's surface, right before the `attach`, damage and `commit`
  it belongs to, so it is part of that commit and nothing is left pending
  on SDL's surface (D1031). wayland-backend 0.3.17 sends a request that
  makes an object through a proxy wrapper set on the presenter's queue
  (`send_request`, read in its source), so the callback and its `done` are
  the presenter's, never SDL's; the `WAYLAND_DEBUG` streams show them
  without a queue name, SDL's own frame callbacks on `{Default Queue}`.
- **The timeout: 50 ms, SDL's own.** SDL 3.4.20 waits for a frame callback
  before a GLES swap for at most `SDL_NS_PER_SECOND / 20`, "20hz, so we'll
  progress even if throttled to zero"
  (`src/video/wayland/SDL_waylandopengles.c`, `Wayland_GLES_SwapWindow`,
  line 148). A window the compositor does not draw (occluded, minimized,
  on another workspace) gets no callback; its presents go 50 ms apart at
  most. When the timeout passes, the old callback is dropped and the
  commit asks for a new one, so a callback the compositor lost costs one
  timeout, not a window paced at 20 a second for good.
- **What drops a pending callback.** Hiding the window (an unmapped
  surface is not drawn), a reset (minwine's show, SDL's `SHOWN`,
  `EXPOSED` and `PIXEL_SIZE_CHANGED` events, after which D1031 already
  commits the whole buffer), Vulkan taking the window and giving it back
  (D754), the window's destruction and the presenter's teardown. The next
  present after each goes at once. `wl_callback` has no request, so
  dropping one destroys only the proxy (wayland-backend's
  `Backend::destroy_object`); a `done` that still comes is discarded by
  libwayland. A `done` is `wl_callback`'s destructor event, so a callback
  that fired needs nothing more. None outlives the presenter, which is
  dropped before SDL disconnects the display (D1032).
- **The platform owner** calls `Backend::waiting(id)` before copying a
  window's frame (D741's snapshot). While it is true the frame stays dirty
  as it is (D426's first mark kept), the window joins the deferred set and
  is tried again after the next pump. `Presented::Deferred` from the
  presenter keeps its meaning (every buffer busy, or a callback still
  pending).
- **Windows** composes redirected GDI windows in DWM once per refresh, and
  a `BitBlt` never waits for that composition. This is the documented DWM
  model, not observed by a probe here; the rule follows it: drawing is
  never throttled, presentation is.

## Numbers

`docs/m11-evidence/shm-presenter/s7-pacing/` (README, interleaved logs,
perf, `WAYLAND_DEBUG`), owned headless sway (gles2, 1280x800), 25
interleaved rounds, CPUs 2 and 3, build A = 03df890d (unpaced), build B =
d16a8242 (this rule):

| workload | A median | B median |
|---|---:|---:|
| `gdi-window-present` ns-per-op | 129232.6 | 68485.4 |
| `gdi-window-present` minwine task-clock | 412 ms | 152 ms |
| `gdi-window-present` sway CPU | 0.22 s | 0.00 s |
| `gdi-bitblt` ns-per-op | 39397.6 | 39270.8 |
| `gdi-stretchdib-8bpp` ns-per-op | 93581.9 | 93418.5 |
| `peek-message-empty` ns-per-op | 173.3 | 169.8 |
| `startup-entry` launch to exit | 6899 us | 6937 us |

A run of `gdi-window-present` attaches 1584 buffers under A and 11 under
B; the SDL owner thread takes 852 M cycles under A and 27 M under B. S0's
GLES path was 83059.8 ns-per-op (S5), so the presenter is now faster than
the path it replaced. `cargo xtask bench` on B gives 68709.7 ns-per-op.

## Rejected

- **Deferral alone, the frame copied at each retry.** The presenter
  answers `Deferred`, but the platform owner has already copied the 4 MB
  frame for it: 70437.4 ns-per-op and 266 ms of minwine task-clock in the
  same interleaved run (mostly `memcpy`), against 68485.4 and 152 ms with
  `Backend::waiting`.
- **Waiting on the owner thread for the callback,** as SDL's GLES swap
  does. The owner pumps every window, audio and gamepads (D454, D467); one
  occluded window would stall them all for up to 50 ms per present.
- **Keeping the timed-out callback** (SDL's GLES swap keeps one
  outstanding callback and asks for the next only in its `done`). A
  callback the compositor never answers would then leave the window at 20
  presents a second; asking anew costs nothing. That a compositor loses a
  callback of a mapped surface is not observed, only guarded against.
- **Following SDL's own frame callback** (`surface_frame_done`). It is
  SDL's internal listener on SDL's queue; SDL 3.4.20 sends no event for it.
- **`wp_presentation`, `wp_fifo_v1` or `wp_commit_timing_v1`.** Not every
  compositor has them; `wl_surface.frame` is core protocol.

## Amends

- **D1031:** its "Pacing" paragraph ("Unchanged ... not paced") is replaced
  by this rule; `Presented::Deferred` also covers a pending frame callback.
