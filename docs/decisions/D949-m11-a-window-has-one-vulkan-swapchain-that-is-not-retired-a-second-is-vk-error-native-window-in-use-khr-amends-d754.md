# D949. M11: a window has one Vulkan swapchain that is not retired; a second is VK_ERROR_NATIVE_WINDOW_IN_USE_KHR (amends D754)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1026, D1031
- **Superseded by:** —

A window has at most one Vulkan swapchain that is not retired, whatever
the instance, device or surface it was made on. `vkCreateSwapchainKHR` and
`vkCreateSharedSwapchainsKHR` on a Win32 surface whose window already has
one return `VK_ERROR_NATIVE_WINDOW_IN_USE_KHR` before the host driver sees
the call, unless `oldSwapchain` is that swapchain (on the same device),
which the creation retires. The window is taken when the creation starts,
so two threads cannot both get it, and it is free again once the host
destroyed its swapchain (after `vkDestroySwapchainKHR` returns, not
before), once a creation fails (an `oldSwapchain` is retired even then),
or once the device goes. Surfaces stay as D754 has them: any number of
`VkSurfaceKHR`, from any number of instances, share a window's
acquisition.

## Why

D754 gives every Win32 surface of a window the same `wl_surface`, SDL's.
A Wayland Vulkan driver attaches its per-swapchain protocol objects to
that `wl_surface`, and some of them allow one per surface. Mesa 26.3's
RADV makes a `wp_linux_drm_syncobj_surface_v1` for each swapchain. A
second swapchain on the window, while the first lives, asks for a second
one, and the compositor ends the whole connection: SDL's display dies,
with every window of the process, and the driver answers
`VK_ERROR_SURFACE_LOST_KHR` or `VK_ERROR_OUT_OF_DATE_KHR` from then on.

- Observed on COSMIC with RADV (RX 9070 XT), 2026-12-17, with the first
  version of `tests/guest-progs/m11_vulkan_shared_window.c`: two
  instances, a surface and a swapchain on each on one window. The second
  swapchain's `get_surface` ended the connection ("the surface already
  has a syncobj_surface object associated"). With this rule the program
  passes and the syncobj surfaces alternate, one at a time, through the
  hand-over and an `oldSwapchain` rebuild. Evidence:
  `docs/m11-evidence/vulkan-shared-window/cosmic-radv-2026-12-17.txt`.
- A tester's report of Clair Obscur: Expedition 33 (KWin, NVIDIA 620,
  2026-12-16) shows the same protocol error ("surface already exists",
  then vkd3d-proton's `VK_ERROR_SURFACE_LOST_KHR` at swapchain creation),
  intermittently on a first launch. That run was not reproduced here and
  its WAYLAND_DEBUG stream was not recorded, so which second object NVIDIA
  asked for is not known (see "Not covered").

The rule is the Vulkan specification's (`vkCreateSwapchainKHR`: a native
window already associated with a swapchain gives
`VK_ERROR_NATIVE_WINDOW_IN_USE_KHR`; an `oldSwapchain` is retired even when
the creation fails). The native window is the `HWND`, so it holds across
instances. What Windows' drivers do was not observed (no native run): the
rule is taken from the specification, not from Windows. A program that
needs two swapchains on one window at once is outside the specification.
vkd3d-proton goes on after a failed swapchain creation (the tester's log
shows it querying the surface again).

## Consequences

- `crates/vulkan` keeps, per window token, the swapchain that is not
  retired (`State::presenting`), taken before the host call and recorded
  after it. The check costs a lock that the creation already took.
- Retirement through `oldSwapchain` is the host driver's: on the same
  `wl_surface` it already handles it (RADV destroys the retired
  swapchain's syncobj surface before it makes the new one).
- `tests/guest-progs/m11_vulkan_shared_window.c` and the conformance case
  `m11_vulkan_shared_window` (`oracle = no`, the same profiles as
  `m10_vulkan_window`) check the rule end to end; the engine's unit test
  `a_window_has_one_swapchain` checks it against the fake driver.

## Rejected

- **A `wl_subsurface` for each host surface.** It would let two
  swapchains present on one window, which the specification does not ask
  for, and it changes how every game presents: SDL's `wl_surface` would
  need a buffer of its own to stay mapped (SDL attaches none and detaches
  on every show), the subsurface a viewport following SDL's, and a
  compositor's direct scan-out may not take a subsurface.

## Not covered

- SDL's GDI framebuffer is an `opengles2` renderer (D237). Its EGL surface
  is made on the window's `wl_surface` and lives until the window is
  destroyed: `SDL_DestroyWindowSurface`, which the WSI acquisition calls,
  destroys the renderer but not the EGL surface. Mesa's EGL makes no
  syncobj surface, so nothing follows here. An EGL that makes one for its
  surface (inferred for NVIDIA's EGL Wayland platform, not observed) would
  still hold it when the first Vulkan swapchain asks for its own, and the
  connection would end the same way whenever a GDI frame was presented
  before the swapchain. Whether that is the tester's case needs a
  WAYLAND_DEBUG=client stream of a failing run on NVIDIA.
