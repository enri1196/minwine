# God of War (2018): frame times under minwine and under Proton (D819)

The runs took place on 2026-12-11, through `cargo xtask targets run god-of-war-2018`, with the case `tests/targets/god-of-war-2018/case.txt`.

| Engine | Run directory (local, not committed) | DXVK |
|---|---|---|
| Proton: the user's proton-cachyos-slr, version `cachyos-11.0-20261015-slr`, used in place and read-only | `target/targets-run/god-of-war-2018/20261211T130407Z-proton` | v3.1.1-97-ga78a467 (Proton's build) |
| minwine: release build of 1b18a0cd plus this task's runner changes | `target/targets-run/god-of-war-2018/20261211T132625Z-minwine` | 3.2.1 (D762) |

## Workload

The 3D main menu, idle. The menu is the game's own real-time scene, with a fixed camera.

1. One warmup launch in a fresh prefix:
   - Return on the brightness screen (the default, 50);
   - Escape on the PlayStation data-collection dialog (Decline).
2. Five measured launches (m1 to m5) in the same prefix, with no input. MangoHud logs from 120 s to 180 s after it starts.

No save slot is loaded or written. Each engine gets its own prefix in its run directory, which is deleted afterwards.

## Conditions, the same on both sides

- **Display:** the runner's owned headless sway, GLES2, 1920x1080.
- **Sound:** D815's private sink.
- **Devices:** the host's input and sound devices hidden in the namespace.
- **Game folder:** read-only.
- **DXVK:** `DXVK_CONFIG=dxgi.syncInterval=0;dxgi.maxFrameRate=0`. DXVK's logs show the same swapchain on both sides: A2B10G10R10, IMMEDIATE, 1920x1080, 4 images, radv 26.3.1.
- **Game settings:** the game's first-run defaults on both sides. The profile's `game.sav` is binary, so it was not compared.
- **The cap:** the game caps its menu at 160 fps (6.25 ms). Both engines hold that cap: mean 159.996 fps on each.
- **Measurement:** MangoHud 0.8.4 log mode. MangoHud writes no log with `no_display`, so the HUD is on, FPS-only and fully transparent, on both sides.

## Results

The files:

- `proton-frametimes.tsv` and `minwine-frametimes.tsv`: per-run statistics.
- `compare-minwine-over-proton.txt`: the runner's comparison, B = minwine, A = Proton.
- `mangohud-summaries/`: MangoHud's own per-run summaries.
- `frames/`: the main menu at the start of m1, one per engine.

The raw CSVs (about 870 KB each) stay in the run directories.

| statistic (mean of m1..m5) | Proton | minwine | minwine / Proton |
|---|---|---|---|
| mean frame time | 6.250 ms | 6.250 ms | 1.000 |
| median | 6.248 ms | 6.243 ms | 0.999 |
| p95 | 6.469 ms | 6.989 ms | 1.080 |
| p99 | 6.731 ms | 7.330 ms | 1.089 |
| 1% low | 6.903 ms (144.9 fps) | 7.529 ms (132.8 fps) | 1.091 (as ms) |
| frame-time stdev | 0.153 ms | 0.435 ms | 2.84 |
| mean fps | 159.996 | 159.996 | 1.000 |
| CPU load (system, MangoHud) | 23.6 to 23.7 % | 28.6 % | |
| GPU load | 8 to 9 % | 7.6 to 7.9 % | |

Run-to-run spread is small. p95 stdev is 0.045 ms (Proton) and 0.013 ms (minwine).

## Isolation

- **compatdata/1593500:** its listing (path, size, mtime) was identical before and after the runs: 2344 entries.
- **shadercache/1593500:** 67 listing lines changed. Steam's `logs/shader_log.txt` shows the Steam client's own jobs at those times:
  - Shader Swarm downloads and `fossilize_replay` runs (13:09 to 13:31);
  - its processing when the game exits (every launch logs "AppID 1593500 exited").
  - One set, `mesa_shader_cache_sf/d001…` at 12:59:45, came as the first, crashed Proton pilot exited. It is not proven to be Steam's rather than that process's (D819).
- **The rest of the Steam root:** the files that changed are Steam's own (logs, appcache, htmlcache, config, userdata shader-hit caches, depot manifests) and its tool and game updates (other apps' common and compatdata folders, for apps this task never ran). They are attributed to Steam.
- **The user's PipeWire:** `pw-dump` showed 10 clients before and 10 after. `pw-mon` showed no client from the runs.
