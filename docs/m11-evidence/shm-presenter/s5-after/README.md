# D1031 S5: the GDI presentation through the wl_shm presenter

Recorded 2026-12-21 on the S4 build: branch `wl-shm-presenter` at 68924072
(the presenter over wayland-rs, D1032; SDL 3.4.20 still with PR 31's patch
and its GLES2 renderer built in, unused for GDI). Same host as S0
(`../s0-before/README.md`): CachyOS, Linux 7.3.9, RX 9070 XT, Mesa 26.3.2,
cosmic-comp 1.12.0 nested, sway 1.12 headless and owned, grim 1.5.0. The
S0 build was kept (`minwine`, `system32` and the bench programs) for the
interleaved runs.

## Pixels (plan §10.4, `pixels.sha256`)

- **Headless sway, pixman renderer, floating windows** (no decorations):
  `m11_gdi_pixels` run under the S0 build twice and the S4 build twice,
  grabbed with grim at the case's times (2.5 s, 5.5 s, 8.6 s). All four
  runs give the same three images: the opaque pattern, the layered window
  (colour key and constant alpha 200 through SDL's
  `wp_alpha_modifier_v1`) and the `fit` letterbox are byte-identical
  before and after.
- **Nested cosmic-comp** (`m9-check --profile nested-wayland
  --start-compositor --reference <S0 grabs> m11_gdi_pixels`): fails the
  byte comparison. `fit` is identical; `opaque` and `layered` differ only
  in what the compositor draws: the window shadows (at most 4 levels
  around the opaque window, at most 21 where the layered window's shadow
  falls on the window beneath), the border and the rounded corners'
  antialiasing (at most 3). Each window's content away from its corners
  is identical. The S4 grabs are stable over two runs. Why cosmic-comp
  draws its decorations differently around a `wl_shm` buffer than around
  an XRGB8888 dmabuf of the same size and format is not traced
  [inferred: its texture path for shm uploads differs]. The requests
  other than buffers are the same (`m9_window`'s stream, below).

## WAYLAND_DEBUG streams (plan §10.3, `wayland-debug/`)

The same four cases as S0, filtered the same way; `counts.tsv` beside
S0's:

- No GDI frame uses EGL any more: no `mesa egl` queue at all, no dmabuf
  for GDI frames, no `wp_linux_drm_syncobj` object. GDI frames are
  `wl_shm_pool.create_buffer` + `attach` + `damage_buffer` + `commit`,
  XRGB8888 for opaque windows and ARGB8888 for the transparent ones
  (`m9_shape`: 18 and 3 buffers).
- **Plan §1.4 is gone**: `m11_gdi_vulkan_handover` now keeps one
  `wl_surface` and one `xdg_toplevel` through two GDI -> Vulkan -> GDI
  rounds (S0: three of each). The stream shows the presenter's shm
  buffers, then Mesa's Vulkan dmabufs on the same surface, then shm again,
  with no error.
- `wl_display.sync` round trips drop (`m9_window` 15 -> 11, `m9_shape`
  99 -> 53, the handover 67 -> 35): Mesa's EGL swap no longer runs.
- `wl_buffer.release` arrives on the presenter's own queue (lines with no
  queue name), and the presenter's `wl_registry` and `wl_shm` (version 2,
  released at teardown) are separate from SDL's.
- No protocol error in any stream.

## Benchmarks (plan §10.5)

### `cargo xtask bench` (`bench-report.md`, `bench-summary.tsv`)

Run as in S0 (owned headless sway, gles2, `taskset -c 2,3`, 25 samples):

| workload | metric | S0 median (IQR) | S4 median (IQR) |
|---|---|---:|---:|
| gdi-window-present | ns-per-op | 89247.1 (2229.4) | 132653.2 (21015.0) |
| gdi-window-present | lifetime-ms | 413.994 (5.029) | 480.530 (41.424) |
| gdi-bitblt | ns-per-op | 39064.3 (650.4) | 39256.3 (402.7) |
| gdi-stretchdib-8bpp | ns-per-op | 93570.1 (771.8) | 94170.1 (1075.5) |
| peek-message-empty | ns-per-op | 171.655 (3.246) | 177.372 (2.600) |
| startup-entry | entry-ms | 6.571 (0.427) | 7.418 (0.894) |

The regression guards that draw into memory DCs move within noise. The
startup difference is not there when the builds are interleaved
(`interleaved-startup.txt`: 6.818 ms before, 6.736 ms after, medians of
25 pairs).

### Interleaved `gdi-window-present` (`interleaved-window-present.txt`)

25 pairs, S0 build then S4 build, one owned headless sway (gles2),
minwine pinned to CPUs 2 and 3:

| | S0 build | S4 build |
|---|---:|---:|
| ns-per-op, median (IQR) | 83059.8 (6792.7) | 140803 (9222) |
| minwine task-clock ms, median (IQR) | 332 (22) | 461 (40) |
| minwine page faults, median | 12242 | 8819 |
| sway CPU ticks (1/100 s), median | 0 | 25 |

**The workload got slower, by about 70%.** `WAYLAND_DEBUG=client` of one
run each: the S0 build made 640 presents for its 2000 operations, the S4
build 1596 (1594 of them full 1280x800 damage, three shm buffers in
rotation, every buffer released). `perf record -e cycles`
(`perf-threads.txt`, separate runs) puts the owner thread at about 790 M
cycles before and 1211 M after: about 1.23 M cycles per present before and
0.76 M after, the per-present drop plan §10.5 expected. But a present is
cheap now, so the owner presents two and a half times as often. That is
more frame copies (memcpy is most of the owner's samples), more CPU taken
from the guest thread on the two pinned CPUs, and a 4 MB shm upload in the
compositor per commit (sway's CPU goes from about 0 to 0.25 s a run). The
S0 path was paced by its own cost. Neither build paces on frame callbacks
(plan §3.6, "no presentation pacing", the user's answer 10: S7 only if S5's
numbers show a gain). These numbers are the case for S7: one commit per
compositor frame would cut the presents of a program that draws as fast
as it can to the display's rate. S7 is not taken here; it is the user's
call.

The end-to-end Chocolate Doom timedemo (plan §10.5) was not run: its
artifact is not on this host, and downloading it needs the user's yes.

## The nested-wayland cases (plan §10.2)

The S0 list on the S4 build: all pass but `m9_focus` (fails on the S0
build too) and `m11_gdi_pixels` (the compositor's decorations, above).
