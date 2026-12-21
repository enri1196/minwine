# D1033. M11: SDL is built without OpenGL ES and without PR 31's patch (supersedes D237, D1026; amends D225, D497)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The pinned SDL 3.4.20 is configured with `-DSDL_OPENGLES=OFF` (with
`SDL_OPENGL`, `SDL_VULKAN` and `SDL_X11` already off), and `sdl-build`
applies only D497's PipeWire patch. PR 31's patch
(`xtask/patches/sdl-3.4.20-wayland-release-egl-on-surface-destroy.patch`,
D1026) and its pin in `SDL_PATCHES` are removed. minwine no longer sets
`SDL_HINT_FRAMEBUFFER_ACCELERATION`, and `Owner::wsi_acquire` no longer
destroys an SDL window surface, because no window has one. CI stops
installing `libgles-dev`; `libegl-dev` stays, since SDL's Wayland configure
asks pkg-config for `egl` (`cmake/sdlchecks.cmake` of the pinned tree).

## Context

D237 turned GLES on so that `SDL_GetWindowSurface` had a texture renderer on
Wayland, and every GDI frame went through SDL's GLES2 renderer and an EGL
surface on the window's `wl_surface`. D1026 patched SDL so that destroying
that framebuffer also released its EGL surface, because NVIDIA's EGL with
explicit sync left a `wp_linux_drm_syncobj_surface_v1` on the surface and the
first Vulkan swapchain then ended the connection (pull request 31).

Since D1031 (amended by D1032) GDI frames go through minwine's own `wl_shm`
buffers on SDL's `wl_surface`. From that slice on, no code path creates an
SDL window texture, so the patched branch never runs and no EGL surface is
made for any window. The S5 protocol streams
(`docs/m11-evidence/shm-presenter/s5-after/wayland-debug/`) show no
`mesa egl` queue, no dmabuf for GDI frames and no syncobj object. The user
chose, on 2026-12-21, that there is no GLES fallback: the presenter fails
visibly (plan Appendix C, answer 2), and this cleanup is slice S6 of that
plan.

## Consequences

- An accidental `SDL_GetWindowSurface` or `SDL_CreateRenderer` with GLES
  now fails ("No hardware accelerated renderers available"
  [inferred from SDL's source, not run]) instead of silently bringing EGL
  back onto a window.
- SDL's GLES2 renderer, its EGL code and the run-time use of `libEGL` and
  `libGLESv2` are gone from the static library. SDL's Wayland loader still
  loads `libwayland-egl.so.1` [inferred from SDL's source]; it makes no EGL
  surface.
- D1026's NVIDIA case is covered by D1031 instead, without patching SDL.
  That is inferred from the Mesa streams: the NVIDIA run (Clair Obscur on
  KWin with explicit sync, and `m11_gdi_vulkan_handover`) still needs the
  pull request 31 contributor, and has not been made.
- The SDL patch list is back to D497's one patch. `sdl-build` makes a fresh
  patched tree (its stamp names the patch set) and cleans `sdl3-sys`.

## Rules out

- A GLES (or desktop OpenGL) path for GDI frames, kept as a fallback or
  behind an environment variable.
- Patching SDL for EGL behaviour that minwine no longer uses.

Supersedes D237 and D1026 (both moved to `archive/`). Amends D225 (the SDL
build options) and D497 (the patch list).
