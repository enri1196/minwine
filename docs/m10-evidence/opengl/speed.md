# M10: OpenGL speed against Wine

Recorded 2026-12-24, slice 8 of `docs/zink-plan.md`. Everything here is **measured**
unless marked **inferred**.

## What was run

- **Workloads** (`tests/bench/README.md`): `gl-draws`, 4,800 small draws a frame with
  state changes, and `gl-frame`, 1,200 objects at 1920x1080 with lights and a filter
  pass. Swap interval 0, 60 warm-up frames, the last frame read back and checked.
- **Host:** Ryzen 7 9800X3D, RX 9070 XT, Linux 7.4.0, Mesa 26.3.3, governor
  `performance`. Sway 1.12, headless, 1920x1080, on the same card.
- **minwine:** commit 95eb43f8 with this slice's workloads and harness; its release
  build. Mesa 26.3.2's Zink, as shipped (D1087), on RADV.
- **Wine 11.23** (package 11.23-1.1, znver4 build) on its Wayland driver, in two ways:
  its own OpenGL, which is the host's radeonsi; and the same two Mesa DLLs that
  minwine ships in its System32, so Zink on RADV through Wine's Vulkan.
- **Proton:** not measured. The pinned GE-Proton11-7 is not on this machine.
- 25 samples for each engine and workload after 3 warm-ups, engines by turns, one run
  for each way of Wine. GL_RENDERER was recorded for each engine and names the RX
  9070 XT in all of them.

```sh
WLR_RENDER_DRM_DEVICE=/dev/dri/renderD128 cargo xtask bench \
    --engines minwine,wine --warmups 3 --samples 25 gl-draws gl-frame
```

The second run had `--wine` point to a script that copies the DLLs into the run's
prefix and sets `WINEDLLOVERRIDES=opengl32,libgallium_wgl=n` and
`GALLIUM_DRIVER=zink`. The summaries are `speed-wine-radeonsi.tsv` and
`speed-wine-zink.tsv`.

## Result

Median and interquartile range:

| | minwine, Zink | Wine, radeonsi | minwine, Zink | Wine, Zink |
|---|---|---|---|---|
| `gl-draws`, ns a draw | 797 (6) | **475** (6) | 797 (8) | 805 (16) |
| `gl-frame`, ms a frame | 0.732 (0.001) | 0.743 (0.001) | 0.733 (0.002) | 0.733 (0.001) |

- **Many small draws: minwine is slower.** A draw takes 1.68 times as long as with
  Wine on radeonsi: 3.8 ms for a frame of 4,800 draws in place of 2.3.
- **The graphics card at work: the same.** 1.5% in favour of minwine, which is the
  difference between RADV and radeonsi, not one between minwine and Wine.
- **With the same OpenGL the two engines are equal:** 1% on `gl-draws`, within the
  spread, and 0.03% on `gl-frame`. So the slower draws are the price of Zink (D546),
  not of minwine's own code.

**Checked again** with the committed workloads (`gl-draws` was edited after the runs
above): minwine and Wine on radeonsi, 10 samples after 2 warm-ups, commit 77ab282c.
`gl-draws` 797 (2) and 465 (3) ns, 1.71 times; `gl-frame` 0.731 (0.001) and 0.742
(0.001) ms.

## Where the time goes

`perf record -e cycles:u`, one run for each workload, from start to exit. The Mesa
DLLs have no symbols.

`gl-draws`, processor time in user mode by thread:

| | Zink's driver thread, 59% | the program's thread, 40% |
|---|---|---|
| Mesa's DLLs, and the program | 31% | 32% |
| RADV | 18.5% | 0.4% |
| the C library, mostly from RADV and Zink (**inferred**) | 5.7% | 0.4% |
| minwine's `vulkan-1.dll` | 3.7% | - |
| minwine's ntdll | 0.1% | 6.2% |
| the rest of minwine | - | 0.7% |

- Zink's thread is the busy one, so it sets the pace (**inferred** from the shares).
  Minwine has 6% of it: the thunks of `vulkan-1.dll` that go straight to the driver.
  A third of that is `vkGetDescriptorEXT`.
- ntdll on the program's thread is `RtlEnterCriticalSection` and
  `RtlLeaveCriticalSection`, uncontended.
- Calls through minwine's gate: about 3 submits, one acquire and one present a frame.
  They do not show.

`gl-frame` uses about 0.3 s of processor time for 360 frames in 0.66 s: the graphics
card sets the pace. The profile has the same parts, with the critical sections at 9%.

**No cheap gain was found in minwine.** Thunks that cost nothing would save at most 6%
of `gl-draws`.

## Limits

- One host with one graphics card. NVIDIA and Intel are not measured.
- Synthetic frames, no game. `gl-frame` at 0.7 ms is lighter than a game's frame.
- Start-up is not compared: `lifetime-ms` includes the programs' own waits.
- **Two graphics cards:** in a trial without `WLR_RENDER_DRM_DEVICE` the compositor took
  the processor's own graphics, Wine drew on that one, and `gl-frame` took 42 ms. That
  is not in the numbers. It shows why the renderer is recorded.
