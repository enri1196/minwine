# D1034 S7: GDI presents paced on the window's frame callbacks

Recorded 2026-12-22 on the S7 build: branch `wl-shm-presenter` at d16a8242
(build B), against 03df890d (build A: the S4-S6 presenter, unpaced, SDL
without OpenGL ES, D1033). Same host as S0 and S5: CachyOS, Linux 7.3.9,
Ryzen 7 9800X3D, RX 9070 XT, Mesa 26.3.2, sway 1.12 headless and owned,
cosmic-comp 1.12.0 nested (`m9-check`). Both builds are release builds of
`cli` with the same guest DLLs (`target/guest/system32`); a third binary,
D, is S7 without the platform's no-copy wait (`Backend::waiting`), kept
only for the comparison below.

## Method (as S5)

An owned headless sway (`WLR_BACKENDS=headless`, `WLR_RENDERER=gles2`,
`WLR_LIBINPUT_NO_DEVICES=1`, one 1280x800 output, the configuration
`xtask/src/sway.rs` writes), its own `XDG_RUNTIME_DIR`, and minwine run
directly as `cargo xtask bench` runs it (`minwine run --prefix <prefix>
--system32 target/guest/system32 --work-dir <dir> <exe>`), pinned with
`taskset -c 2,3`, under `perf stat -e task-clock,page-faults`, with sway's
`utime + stime` read from `/proc/<pid>/stat` around each run. One warmup
round, then 25 rounds, each round running the builds one after the other
(A, B and D for `gdi-window-present`; A and B for the others). Startup is
launch to exit without a display, as S5's `interleaved-startup.txt`.

## Interleaved results (`interleaved-*.txt`, `interleaved-summary.txt`)

| workload | metric | A (03df890d) median (IQR) | B (d16a8242) median (IQR) |
|---|---|---:|---:|
| gdi-window-present | ns-per-op | 129232.6 (15890.0) | 68485.4 (991.5) |
| gdi-window-present | minwine task-clock ms | 412 (61) | 152 (3) |
| gdi-window-present | sway CPU ticks (1/100 s) | 22 (5) | 0 (0) |
| gdi-window-present | page faults | 8623 | 7723 |
| gdi-bitblt | ns-per-op | 39397.6 (304.4) | 39270.8 (412.5) |
| gdi-stretchdib-8bpp | ns-per-op | 93581.9 (488.4) | 93418.5 (246.2) |
| peek-message-empty | ns-per-op | 173.3 (5.8) | 169.8 (3.4) |
| startup-entry | launch to exit, us | 6899 (560) | 6937 (173) |

`gdi-window-present` is 47% faster per operation than the unpaced
presenter and 18% faster than S0's GLES path (83059.8 ns, S5's
`interleaved-window-present.txt`). The memory-DC workloads and startup do
not move beyond noise.

**Presents per run** (`window-present-protocol.txt`, one
`WAYLAND_DEBUG=client` run each): A attaches 1584 buffers for the 2000
operations, all with full damage; B attaches 11, each with a frame
callback the presenter asked for on its own queue. The compositor drew
about one frame per 16.7 ms, and the frame drawn last went with each.

**Owner thread** (`perf-threads.txt`, `perf record -e cycles`, one run
each): `minwine` (the SDL owner thread) 852 M cycles before, 27 M after;
the guest thread 823 M before, 726 M after.

## The rejected variant D: deferral only

D paces the commits the same way but lets the platform owner copy the
frame (the 4 MB snapshot, D741) at every retry, only for the presenter to
answer `Deferred`. Interleaved with A and B: 70437.4 ns-per-op (IQR
1050.6), minwine task-clock 266 ms (IQR 6). Most of D's owner time was
`memcpy` (`perf report` of a separate run: libc's copy is about 43% of
the process's samples). B asks the backend first (`Backend::waiting`) and
copies nothing while the window waits: 152 ms.

## `cargo xtask bench` (`bench-report.md`, `bench-summary.tsv`)

Run on d16a8242 under the same sway, as S0 and S5 ran it
(`taskset -c 2,3 cargo xtask bench --engines minwine --samples 25
gdi-window-present gdi-bitblt gdi-stretchdib-8bpp peek-message-empty
startup-entry`): `gdi-window-present` 68709.7 ns-per-op (IQR 1025.8)
against S5's 132653.2 (21015.0) and S0's 89247.1 (2229.4); lifetime
352.650 ms against 480.530 and 413.994. The other workloads match S5's.

## WAYLAND_DEBUG streams (`wayland-debug/`)

The four cases S0 and S5 filed, run with build B under the owned sway,
filtered as S5 did plus the `wl_surface.frame` requests and the `done`
events of the presenter's callbacks. `counts.tsv` counts the full
streams; `counts-before.tsv` counts build A's streams of the same cases
under the same sway.

- Every presenter commit is preceded by `wl_surface.frame` through the
  presenter's wrapper (no queue name), and its `done` arrives on the
  presenter's queue (no queue name). SDL's own frame requests stay on
  `{Default Queue}`.
- `m11_gdi_vulkan_handover`: after each Vulkan release the first shm
  commit goes at once with a new callback; no `done` of a callback asked
  before the hold is waited for (the hold dropped it). Mesa's commits on
  `{mesa vk display queue}` ask for their own callbacks, as before.
- `cc_tooltip`: the whole program takes 26 ms of protocol time, and sway
  sends no `done` in it, to SDL's callback either; the windows are
  destroyed with the presenter's callbacks pending (4 asked, 0 done),
  nothing is sent for them, and the connection ends cleanly. Two commits
  0.1 ms apart on one surface are the present after the show and one
  after a reset that dropped the pending callback (SDL's `SHOWN` or
  `EXPOSED` event; which one is inferred, not traced).
- No protocol error in any stream.

## The nested-wayland cases (`m9-check-nested-wayland.txt`, `pixels-nested.txt`)

`m9-check --profile nested-wayland --start-compositor` on d16a8242 with
the 19 cases of the last S6-era run (all passed then) plus `m9_focus`:
17 of the 19 pass, `m11_gdi_vulkan_handover` included. `m9_focus` fails
as on the S0 build (a compositor focus policy, S0's README).
`m11_gdi_pixels` failed its comparison with the S6-era run's grabs
(`--reference`): `fit` is identical, `opaque` and `layered` differ only
in cosmic-comp's decorations (shadows, at most 4 levels, and up to 21
where the layered window's shadow falls on the window beneath). Two more
runs of the case on d16a8242 show the decorations vary from run to run on
the same build: the third run is byte-identical to the first (the case
passes against it), and the second run's `opaque` grab is byte-identical
to the S6-era reference. The window contents are identical in every grab.
Why cosmic-comp's shadows differ between runs (focus or timing at grab
time) is not traced [inferred].
