# D814. Shader caches and the Fossilize layer under Steam's launch (amends D804)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D948
- **Superseded by:** —

**Decision.** When Steam launches a game through the tool (D813), the
shader caches go to Steam's per-game folder, `STEAM_COMPAT_SHADER_PATH`
(`steamapps/shadercache/<appid>`). Steam's Fossilize layer stays as
Steam's launch environment set it, so Steam's shader pre-caching
records the game's pipelines as it does under Proton. D804's restore of
the Steam client's in-process changes to the environment still holds.
A plain `minwine run --steam` outside Steam's launch keeps D804 in full,
with the layer switched off and nothing written under the Steam root.

## The caches

| Cache | Where, under Steam's launch | How |
|---|---|---|
| Mesa (RADV and the rest) | `<shader path>/mesa_shader_cache_sf/` | `MESA_SHADER_CACHE_DIR=<shader path>` and `MESA_DISK_CACHE_SINGLE_FILE=1`, unless the launch already names a Mesa cache |
| Fossilize | `<shader path>/fozpipelinesv6/` | Steam's own `ENABLE_VK_LAYER_VALVE_steam_fossilize_1` and `STEAM_FOSSILIZE_DUMP_PATH`, left as set |
| DXVK 3.2.1 | `<shader path>/DXVK_shader_cache/` | guest `DXVK_SHADER_CACHE_PATH` |
| vkd3d-proton 3.2 | `<shader path>/vkd3d-proton/` | guest `VKD3D_SHADER_CACHE_PATH` |

- **The single-file Mesa cache** is the layout Steam's shader manager
  reads. After run c3 its `shader_log.txt` crawled
  `mesa_shader_cache_sf` and `fozpipelinesv6` in that folder. It is
  also where Proton's runs of God of War left a RADV cache. A throwaway
  run (c4) created `mesa_shader_cache_sf/405914c324f649b15dbc885156d98638/`,
  the same bucket as the existing RADV cache that Steam's log names, so
  the existing cache is shared. Run c3 still used Mesa's multi-file
  cache. Its `mesa_shader_cache/` (176 MB, 34,081 files) is left in the
  game's shader folder.
- **DXVK** keeps no state cache any more. `DXVK_STATE_CACHE_PATH` got
  nothing in runs c1 and c2. Its own cache, by default in the prefix's
  `AppData/Local/dxvk`, moves with `DXVK_SHADER_CACHE_PATH` (a name
  found in the staged `d3d11.dll`'s strings).
- **The directory names** `DXVK_shader_cache` and `vkd3d-proton` are
  minwine's. Steam's own names cover Mesa, Fossilize and the older DXVK
  state cache.
- **Without `STEAM_COMPAT_SHADER_PATH`**, DXVK and vkd3d-proton keep
  their defaults inside the prefix, and Mesa keeps the user's own cache.

## The Fossilize layer

- **D804 switched it off** for `minwine run --steam`
  (`DISABLE_VK_LAYER_VALVE_steam_fossilize_1=1`). The Steam client turns
  it on in the process's environment, and its recordings would land in
  Steam's folder, which D804 kept read-only.
- **Under Steam's launch** the user allows writes to the shader folder
  (D812). Steam's pre-caching is what the user gets under Proton: Steam
  pre-compiles or downloads the game's pipelines and replays them. So
  the switch stays off.
- **The mechanism:** the entry point sets `MINWINE_STEAM_LAUNCH=1` for
  the run, and `sys::steam::Client::open` then leaves
  `DISABLE_VK_LAYER_VALVE_steam_fossilize_1` alone.
- **D804's record-and-restore** of the environment is unchanged. Steam's
  launch values are now the recorded baseline, so they stand, and
  whatever the client changes in-process is still put back.
- **Run c3** wrote `fozpipelinesv6/steamapprun_pipeline_cache.<hash>.1.foz`
  (185 MB), at the path Steam named.

## Rules out

- Writing caches into the game's install folder, which Steam owns.
- Leaving the layer on for launches outside Steam: D804 stands there.

## Files

- `crates/sys/src/steam.rs` (`Client::open`), `crates/cli/src/compat.rs`.
