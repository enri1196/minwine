# D1026. M11: destroying SDL's window framebuffer releases its EGL surface, a second patch to the pinned SDL (amends D497, D949)

- **Status:** superseded
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** D1031
- **Superseded by:** D1033

SDL 3.4.20 is built with a second patch,
`xtask/patches/sdl-3.4.20-wayland-release-egl-on-surface-destroy.patch`,
applied after D497's. When `SDL_DestroyWindowSurface` tears down the
window's framebuffer (D237's `opengles2` texture renderer), the patch also
releases what that renderer left on the window's `wl_surface`: the
`EGLSurface`, the `wl_egl_window` and the GLES swap-interval frame
callback, its proxy wrapper and its event queue. The `wl_surface` and its
toplevel stay mapped. The window loses `SDL_WINDOW_OPENGL` and the GL
library reference that the renderer took. The user merged this from
pull request 31 (contributor agrumi) on 2026-12-21.

## Why

D949's "Not covered" named this case. `wsi_acquire` (D754) calls
`SDL_DestroyWindowSurface` before giving the `wl_surface` to Vulkan, but
upstream SDL keeps the renderer's `EGLSurface` until the window is
destroyed. NVIDIA's EGL Wayland platform with explicit sync holds a
`wp_linux_drm_syncobj_surface_v1` for that `EGLSurface`. So a window that
presented a GDI frame before its first swapchain asked for a second syncobj
surface, and the compositor closed the connection ("surface already
exists", then `VK_ERROR_SURFACE_LOST_KHR`). Clair Obscur: Expedition 33
hit this on KWin with NVIDIA 620.85.02 unless `__NV_DISABLE_EXPLICIT_SYNC=1`
was set.

What the contributor observed, as the pull request reports it (the stream
is not filed here): a `WAYLAND_DEBUG=client` stream before and after the
patch, and Expedition 33 in play on an RTX 5070 Ti under KWin with
explicit sync on. That NVIDIA's EGL makes the syncobj surface comes from
that stream. Mesa's EGL makes none, so RADV and other Mesa drivers see no
change in the protocol.

## How

- `SDL_DestroyWindowTexture` (`src/video/SDL_video.c`), after it frees the
  renderer: on a window with `SDL_WINDOW_OPENGL`, it drops the current GL
  context if it is this window's, then calls the video driver's
  `ReconfigureWindow` with no flags. On success it clears
  `SDL_WINDOW_OPENGL` and calls `SDL_GL_UnloadLibrary` once.
- `Wayland_ReconfigureWindow` (`src/video/wayland/SDL_waylandwindow.c`)
  takes no flags to mean "release EGL from the `wl_surface`": it destroys
  the objects listed above and makes one display roundtrip. Upstream
  never calls it with no flags.
- Only the Wayland driver implements `ReconfigureWindow`, and minwine
  always uses the Wayland driver, so no other path changes.
- GL load counts stay balanced. `SDL_DestroyWindow` and
  `SDL_RecreateWindow` read `SDL_WINDOW_OPENGL` after they have destroyed
  the window surface, so they see the cleared flag and do not unload a
  second time.

## Consequences

- When GDI presents again after the last Vulkan surface is released
  (D754 "Release"), the renderer must give the window
  `SDL_WINDOW_OPENGL` again. SDL's source suggests this does not go as
  on the first present (inferred, not run). SDL marks a Wayland window
  `SHOWN` only at its first frame callback (`SDL_waylandwindow.c:698`).
  `Wayland_ReconfigureWindow` refuses a `SHOWN` window, so
  `SDL_ReconfigureWindow` falls back to `SDL_RecreateWindow`. That hides
  the window, destroys its `wl_surface` and toplevel, and makes new ones,
  on every driver. The first present escapes this only because no frame
  has been committed yet. The contributor's test did not exercise this
  round trip from Vulkan back to GDI.
- Destroying a window that has a GDI framebuffer makes one more display
  roundtrip.
- The patch extends an upstream callback's contract (no flags). It must be
  checked again at every SDL update, as D497's patch is.

## Rejected

- **`__NV_DISABLE_EXPLICIT_SYNC=1` in the environment.** It turns off
  explicit sync for the whole process, and every Vulkan swapchain loses it.
- **Destroying and making the SDL window again at acquisition.** The new
  `wl_surface` would unmap the window and lose its toplevel state.
