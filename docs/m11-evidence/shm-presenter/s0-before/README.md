# D1028 S0: the GDI presentation before the wl_shm presenter

Recorded 2026-12-21 on the S0 build: master 95cdc6f9 (SDL 3.4.20 with PR 31's
patch, `SDL_HINT_FRAMEBUFFER_ACCELERATION=opengles2`, D237) plus S0's test
and xtask changes, which do not touch the runtime.

Host: CachyOS, Linux 7.3.9, AMD RX 9070 XT (Navi 48), Mesa 26.3.2 RADV,
wayland 1.26.0, cosmic-comp 1.12.0 (nested, `m9-check --profile
nested-wayland --start-compositor`), sway 1.12 (headless, owned), grim 1.5.0.

## Benchmarks (`bench-report.md`, `bench-summary.tsv`)

An owned headless sway (`WLR_BACKENDS=headless`, `WLR_RENDERER=gles2`, one
1280x800 output, the configuration `xtask/src/sway.rs` writes), with
`XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY` naming only that instance:

    taskset -c 2,3 cargo xtask bench --engines minwine --samples 25 \
        gdi-window-present gdi-bitblt gdi-stretchdib-8bpp peek-message-empty startup-entry

| workload | metric | median (IQR) |
|---|---|---:|
| gdi-window-present | ns-per-op | 89247.1 (2229.4) |
| gdi-window-present | lifetime-ms | 413.994 (5.029) |
| gdi-bitblt | ns-per-op | 39064.3 (650.4) |
| gdi-stretchdib-8bpp | ns-per-op | 93570.1 (771.8) |
| peek-message-empty | ns-per-op | 171.655 (3.246) |
| startup-entry | entry-ms | 6.571 (0.427) |

`perf-stat.txt`: five pinned runs of `bench_gdi_window_present.exe` under
`perf stat -e task-clock,page-faults` (minwine's whole process), and the
headless sway's CPU per run from `/proc/<pid>/stat` (1 tick of 10 ms or
less: too small to compare). One `WAYLAND_DEBUG=client` run of the
workload made 640 `wl_surface.attach` + `commit` pairs, 655
`wl_display.sync` round trips (Mesa's EGL swap), three dmabuf buffers
(`zwp_linux_buffer_params_v1.create_immed`) and no `wl_shm` pool.

## The nested-wayland cases (plan §10.2)

All passed except: `m9_focus` (fails on this build too:
`box-foreground-okcancel-close` sees `other`, a compositor focus policy,
unrelated to presentation), and `m10_d3d11_window` / `m10_d3d12_window`
until `cargo xtask dxvk-stage` and `vkd3d-stage` staged their DLLs (then
both passed).

## The GDI -> Vulkan -> GDI round trip (plan §1.4)

`m11_gdi_vulkan_handover` passes (two rounds), but its stream
(`wayland-debug/m11_gdi_vulkan_handover.txt`, `counts.tsv`) shows plan
§1.4 confirmed: **each return to GDI after Vulkan destroys the window's
`wl_surface` and `xdg_toplevel` and makes new ones** (three
`wl_compositor.create_surface`, three `wl_surface.destroy`, three
`xdg_toplevel.destroy` for one window). Inferred from SDL 3.4.20's source,
not traced: the GLES2 renderer that `SDL_GetWindowSurface` creates again
calls `SDL_ReconfigureWindow` with `SDL_WINDOW_OPENGL`, which refuses a
window that already has a graphics flag and falls back to
`SDL_RecreateWindow`.

The first version of the program had a third round that destroyed the
`VkSurfaceKHR` before its swapchain (invalid use,
VUID-vkDestroySurfaceKHR-surface-01266). Mesa's WSI destroyed its event
queue with the swapchain's `wl_buffer`s still on it, and libwayland
aborted the process ("Tried to add event to destroyed queue",
`handover-invalid-order-abort.txt`). That happens inside the driver
whatever minwine does, so the round was dropped; D1028's hold of the
window is checked by the vulkan crate's unit tests instead.

## Pixels (plan §10.4)

`m11_gdi_pixels` under `m9-check`'s new `capture` step: an opaque
pattern window, a layered window with a colour key and constant alpha
over it, and an emulated 800x600 mode's fullscreen window letterboxed to
1066x800 at x 107. Three runs of this build gave identical grabs; their
hashes are in `pixels.sha256`. The PPM files (3 MB each) are kept out of
the repository; S5 compares the new build's grabs with them
(`m9-check ... --reference <this run's cases folder> m11_gdi_pixels`).

## WAYLAND_DEBUG streams (plan §10.3)

`wayland-debug/` holds the filtered client streams of `m9_window`,
`m9_shape`, `cc_tooltip` and `m11_gdi_vulkan_handover` (surface, buffer,
shm, dmabuf, syncobj and xdg lifetime lines), and `counts.tsv` the request
counts of the full streams. Every GDI frame is a dmabuf buffer from Mesa's
EGL; no `wl_shm` pool is made.
