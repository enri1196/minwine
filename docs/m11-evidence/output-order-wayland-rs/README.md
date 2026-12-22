# D1035: the KDE output order through wayland-rs

Recorded 2026-12-22 on branch `wl-shm-presenter`, base 26048c5e (build
"before": D947's hand-written libwayland bindings) and the same tree with
the D1035 port (build "after"). Host: CachyOS, Linux 7.3.9, sway 1.12,
cosmic-comp 1.12.0. Both builds are release builds of `cli` with the same
guest DLLs (`target/guest/system32`).

## WAYLAND_DEBUG streams (`gdi_display-before.txt`, `gdi_display-after.txt`)

An owned headless sway (`WLR_BACKENDS=headless`, `WLR_RENDERER=pixman`,
`WLR_LIBINPUT_NO_DEVICES=1`, `WLR_HEADLESS_OUTPUTS=2`, the configuration
`xtask/src/sway.rs` writes plus `output HEADLESS-2 mode 1024x768 position
1280 0 scale 1`), its own `XDG_RUNTIME_DIR`, and minwine run as `cargo
xtask bench` runs it (`minwine run --prefix <prefix> --system32
target/guest/system32 --work-dir <dir> gdi_draw.exe display`), with
`WAYLAND_DEBUG=client`. Both runs exit 0 with the same 19 lines of output.

The files keep the lines of queues without a name, which are the output
order's query and then the wl_shm presenter's. The `wl_registry.global`
lines are left out, and timestamps are removed.

- The query's requests are the same in both builds, in the same order and
  with the same object ids: `get_registry`, `sync`, `bind` of both
  `wl_output`s at version 4, `sync`, and both `release`s. None of them is
  on `{Default Queue}`. sway has no `kde_output_order_v1`, so nothing binds
  it.
- Only the callbacks' `done` serials differ (sway's counter).
- The three `discarded` lines only before are the presenter's frame and
  buffer events at teardown. Their timing is not this change's.

## The nested-wayland cases (`m9-check-nested-wayland.txt`)

The four display-enumerating cases of the profile pass with the after
build, as they passed in S7's run on d16a8242
(`docs/m11-evidence/shm-presenter/s7-pacing/m9-check-nested-wayland.txt`):
`gdi_display`, `m11_gdi_vulkan_handover`, `m9_dpi` and `m9_platform_video`.

## Not observed

No KDE compositor runs on this host, so `kde_output_order_v1` was not seen
on a real compositor through the new code. The unit tests in
`crates/sys/src/sdl/output_order.rs` cover that path against a test
compositor on a socket pair, through the real libwayland-client.
