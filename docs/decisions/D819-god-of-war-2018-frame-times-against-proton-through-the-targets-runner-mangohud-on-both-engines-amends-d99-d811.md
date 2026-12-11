# D819. God of War (2018) frame times against Proton, through the targets runner, MangoHud on both engines (amends D99, D811)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M10
- **Amended by:** D820, D822, D826
- **Superseded by:** —

**Decision.** The plan's M10 exit compares frame times against Proton. For
God of War (2018), the D3D11 target-set game (D811), the comparison runs
through D99's existing target runner, `cargo xtask targets run`, with a
case file. There is no second runner.

- **One workload for both engines:** the idle 3D main menu.
- **One measurement for both:** MangoHud's log mode, as a host Vulkan
  layer.
- **Proton:** the user's own build, used in place, with a throwaway
  compatdata.

On this workload minwine holds the game's frame cap as Proton does, but
with wider frame-time spread. The evidence is in
`docs/m10-evidence/god-of-war-2018-frametimes/`.

## The runner (amends D99)

`xtask/src/target_run.rs` gains what a local Steam game needs.

**Case keys:**

- `installed = <dir under steamapps/common>`:
  - only for `availability = local-only` targets;
  - the folder is used in place, never copied, and the manifest's
    artifact hash is checked;
  - every launch runs in launch.sh's namespace: the folder read-only,
    the host's input and sound devices hidden (`/dev/input`,
    `/dev/bus/usb`, `/run/udev`, `/dev/snd`, each `/dev/hidraw*`), and
    the program run as the user's uid.
- `blank = <path>`: an empty read-only file over the given path. Used for
  the Crashpad handler and uploader, D790 option A.
- `steam-app = <appid>`:
  - minwine runs `run --steam`;
  - Proton uses `waitforexitandrun`, with Steam's per-game variables and
    the real Steam root as `STEAM_COMPAT_CLIENT_INSTALL_PATH` (read
    only);
  - the run is `not-run` without a running Steam client. The runner
    never starts Steam.
- `audio = private-sink`:
  - D815's owned PipeWire instance, shared with the owned sway's runtime
    directory;
  - minwine uses it as `MINWINE_AUDIO_ENV` does;
  - Proton reaches it through winealsa and pipewire-alsa, with winepulse
    off.
  - It is needed because God of War under Proton crashes in Wine's winmm
    when Wine has no audio driver (pilot x1). With the key, both engines
    get the same sound path.
- `compositor = pixman|gles2 <W>x<H>`: GLES2, so the game's Vulkan
  swapchain can be shown.
- `host-env`, `check = timed-out` (a timeout is the run's valid end) and
  `check = output-line`.
- `frametimes = mangohud <start> <seconds>`:
  - MangoHud 0.8.4 as an implicit layer, with the user's MangoHud
    configuration replaced by an empty file;
  - the CSV's `frametime` column gives count, mean, median, p95, p99, the
    1% low, min, max, stdev and mean fps per run, written to
    `frametimes.tsv` and `result.json`.

**Proton:**

- `--proton <dir>` takes a Proton folder in place of the GE-Proton pin
  (D101). Its version, the script's hash and its DXVK version are
  recorded.
- Everything Proton writes stays in the run directory: compatdata, the
  shader path, logs, `XDG_CACHE_HOME`, Mesa's cache.
- `PROTONFIXES_DISABLE=1` and every `PROTON_*_UPGRADE` set to 0. The
  first pilot showed that proton-cachyos downloads an FSR4 DLL by
  default, into the compatdata.

**Comparison:** `targets frametimes-compare <runA> <runB>` prints the
per-run rows, each statistic's mean and stdev per engine, and B/A.

**MangoHud and `no_display` (observed with vkcube).** MangoHud writes no
log with `no_display`. The runner keeps the HUD on, FPS-only and fully
transparent: the same small overlay pass on both engines.

## The workload

The main menu after a fresh-prefix warmup:

- **Warmup:** a harmless key (D809), Return on the brightness screen (the
  default, 50), Escape on the PlayStation data-collection dialog
  (Decline).
- **Measured runs:** five in the same prefix, m1 to m5, with no input.
  MangoHud logs 60 s, from 120 s after it starts.

**Why this workload:**

- The menu is the game's real-time 3D scene with a fixed camera, and it
  needs no input.
- It needs no save, so the user's Proton save slots, now in the shared
  profile (D816), are never involved. Each engine's prefix is the run's
  own.
- Captures at the start and end of each window show the menu on both
  sides.

**Settings:**

- Both prefixes start empty, so both use the game's first-run defaults.
- DXVK's logs show the same swapchain on both sides: A2B10G10R10,
  IMMEDIATE, 1920x1080, 4 images, radv 26.3.1.
- DXVK's vsync and frame cap are off on both sides
  (`DXVK_CONFIG=dxgi.syncInterval=0;dxgi.maxFrameRate=0`).
- The profile's `game.sav` is binary, so it was not compared byte for
  byte.

**The game's cap (observed).** The game itself caps the menu at 160 fps.
At the brightness screen the same Proton setup ran at 447 fps. Both
engines hold the cap, so this workload measures frame pacing at a fixed
rate, not throughput.

## Results (mean of m1..m5)

| | Proton | minwine | minwine / Proton |
|---|---|---|---|
| mean frame time | 6.250 ms | 6.250 ms | 1.000 |
| median | 6.248 | 6.243 | 0.999 |
| p95 | 6.469 | 6.989 | 1.080 |
| p99 | 6.731 | 7.330 | 1.089 |
| 1% low | 6.903 ms (144.9 fps) | 7.529 ms (132.8 fps) | 1.091 |
| stdev of frame time | 0.153 | 0.435 | 2.84 |
| mean fps | 159.996 | 159.996 | 1.000 |

- **Run-to-run spread is small:** p95 stdev 0.045 ms under Proton and
  0.013 ms under minwine.
- **System CPU load (MangoHud):** 28.6 % under minwine against 23.6 % under
  Proton, on 16 threads. That is about 0.8 of a core more.
- **GPU load:** 8–9 % on both.

**Where minwine is slower (look only, inferred).**

- **Spread, not rate.** The frame-time histogram is wider: about 26 % of
  frames sit within 0.125 ms of 6.25 ms, against 60–78 % under Proton.
- **Lag-1 autocorrelation is negative on both** (about −0.33 under
  minwine, −0.41 to −0.59 under Proton). That is the signature of a
  frame limiter correcting each frame after a late one.
- **The leading hypothesis:** the precision of the waits in the game's
  limiter. That covers minwine's delays and timeouts, and the timer
  resolution the game asks for (D345, D391).
- **A second candidate:** the extra CPU in minwine's process. Its share in
  syscalls, the gateway and the Steam bridge was not measured.
- **Presentation is not the cause:** both use IMMEDIATE.
- **Not settled here.** A follow-up should trace the game's waits (which
  calls, with which timeouts) and compare them on both engines.

## Versions, and what is not equal

- **Proton:** proton-cachyos-slr `cachyos-11.0-20261015-slr`, the build the
  user's GoW prefix was made with. Its DXVK is v3.1.1-97-ga78a467.
- **minwine:** DXVK 3.2.1 (D762). The two DXVK builds differ, and neither
  can be swapped without patching.
- **The Steam Linux Runtime:** Proton runs without it, as `proton` run
  directly. Steam itself would launch this build inside SLR 4. Running it
  inside would make pressure-vessel write under Steam's root.
- **Environment:** minwine also gets the runner's offline proxy variables,
  and only Proton gets `XDG_CACHE_HOME`.

## Isolation

- **compatdata/1593500:** its listing (path, size, mtime) was identical
  before and after all runs.
- **shadercache/1593500:** 67 listing lines changed. Steam's
  `logs/shader_log.txt` shows its own jobs at those times:
  - Shader Swarm downloads and `fossilize_replay` runs;
  - its processing at each game exit. Steam registers each launch as the
    game running, because the game's SteamAPI connects through the bridge
    or lsteamclient.
  - One set, `mesa_shader_cache_sf/d001…` at 12:59:45, came as the first,
    crashed Proton pilot exited. That pilot ran before the runner existed.
    Whether Steam or that process wrote it is not proven.
  - Under Proton, the in-process Steam client library may point Mesa's
    cache at Steam's folder (D804's observation). Proton has no restore
    like minwine's.
  - The target "nothing changed in shadercache/1593500" is therefore not
    met as a directory state. Every change after the pilot is attributed
    to Steam's own jobs.
- **The rest of the Steam root:** Steam's own logs, caches, config and
  updates.
- **The user's PipeWire:** 10 clients before and after. `pw-mon` showed no
  client from the runs.

## Files

- **Runner:**
  - `xtask/src/target_run.rs`
  - `xtask/src/sway.rs` (`sway::Options`)
  - `xtask/src/targets.rs` (`frametimes-compare`)
  - `xtask/src/main.rs`
  - `xtask/src/bench.rs` (`quantile` shared)
  - `xtask/src/compattool.rs` (`steam_root` shared)
- **The case:** `tests/targets/god-of-war-2018/case.txt`.
- **The manifest:** `tests/targets/manifest.txt` (`proton`, `notes`).
- **Evidence:** `docs/m10-evidence/god-of-war-2018-frametimes/`.
