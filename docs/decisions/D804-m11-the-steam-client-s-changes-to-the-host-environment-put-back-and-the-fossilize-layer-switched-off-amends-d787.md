# D804. M11: the Steam client's changes to the host environment put back, and the Fossilize layer switched off (amends D787)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D812, D814, D837, D851
- **Superseded by:** —

**Decision.** Decided by the user (slice 8 brief). It ends a breach of an
existing rule: minwine never writes under `~/.local/share/Steam/`.

## What happened (observed)

- The host `steamclient.so` (D787) runs inside minwine's process. When it
  initialises a game's session it changes the process environment.
- Run w1 of this slice logged 45 changed names in one batch, right after
  INIT. They include:
  - the Vulkan layer switches `ENABLE_VK_LAYER_VALVE_steam_fossilize_1`
    and `ENABLE_VK_LAYER_VALVE_steam_overlay_1`;
  - `STEAM_FOSSILIZE_DUMP_PATH` (and its read-only variant) and
    `FOSSILIZE_APPLICATION_INFO_FILTER_PATH`;
  - Mesa's cache variables (`MESA_*`), `__GL_SHADER_DISK_CACHE_*`,
    `AMD_VK_PIPELINE_CACHE_*` and `DXVK_STATE_CACHE_PATH`;
  - `STEAM_COMPAT_*`, `SteamAppUser`, `SteamGameId` and `LC_ALL`.
- From then on, the host Vulkan driver and the Fossilize layer wrote into
  `steamapps/shadercache/<app>/`:
  - GoW runs d3 (2026-12-10 20:44) and v2 (2026-12-11 07:47) wrote into
    1593500;
  - a Ragnarök run on 2026-12-10 (19:46) wrote into 2322010.

  The files are listed in `docs/m11-evidence/steam-layer/README.md`. They
  are left where they are: Steam owns that folder.

## How it works

- **Recording.** `sys::steam::Client::open` sets
  `DISABLE_VK_LAYER_VALVE_steam_fossilize_1=1` first. That is the
  `disable_environment` of the steamfossilize implicit layer manifest. It
  then records the whole process environment (`sys::hostenv::keep`), and
  only then loads the library.
- **Putting it back.** `sys::hostenv::restore` compares the environment
  with the record. It sets back every variable that was changed or
  removed, and unsets every one that was added: the whole difference, not
  a list of names. It runs:
  - after every `MinwineSteam` call (`steam::Engine::call`, through
    `Host::restore_environment`). Each name put back is logged once:
    `steam: the client changed the host environment's <name>; put back
    (D804)`;
  - right before `vkCreateInstance` and `vkCreateDevice`
    (`vulkan::Host::before_create`), so a driver that reads its cache
    variables at creation sees minwine's.
- **The caches** therefore go where they went before `--steam`:
  - Mesa's to its default or to `MESA_SHADER_CACHE_DIR` when the launch
    sets it;
  - DXVK's into the prefix (`AppData\Local\dxvk` under the user's
    profile, as runs w1 to w3 showed);
  - vkd3d-proton's to its default, as no variable of the client's stays
    set (not run under `--steam` in this slice).
- **Thread safety.** glibc's `setenv` and `unsetenv` take its environment
  lock, so a restore never interleaves with the library's own changes.
  `getenv` takes no lock. A restore replaces existing slots in place where
  it can. Only a variable the library removed is added back, which may grow
  the array. glibc never frees the strings `setenv` made, so a value
  another thread already read stays valid. A restore is cheap when nothing
  changed: it compares the `environ` pointers first.

## Evidence

GoW runs w1, w2 and w3 under `--steam`, listing the shadercache folders
read-only before and after:
- 1593500: newest entry 2026-12-11 07:47:37, 183 entries, before and after;
- 2322010: newest entry 2026-12-10 20:26:13, 191 entries, before and after;
- `find -newermt` over both from the start of w1 finds no file.

## Limits

- What the library reads from the environment during a call still sees
  its own values; minwine's are back once the call returns.
- A variable the library changes during a callback that minwine does not
  route through `MinwineSteam` is put back at the next call or Vulkan
  creation, not at once.

## Tests

- `sys::hostenv` `the_whole_delta_is_restored`: changed, added and removed
  names, over a fake environment.
- `sys::hostenv` `the_process_environment_reads_as_std_sees_it`.
- `steam` `the_clients_environment_changes_are_put_back_after_each_call`.

## Amends D787

D787's bridge loads `steamclient.so` into the process. This entry adds
that the environment the library changes is put back after each call, and
that the Fossilize layer is switched off.
