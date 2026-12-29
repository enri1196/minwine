# D813. The compatibility tool's entry point: Steam's verbs onto `minwine run --steam`, and a prefix beside Proton's

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D816, D866, D874, D1081, D1611
- **Superseded by:** —

**Decision.** `minwine steam-compat <verb> [args...]` is the command
Steam runs through the tool's manifest (D812). The verbs `run`,
`waitforexitandrun` and `runinprefix` start the program as `minwine run
--steam --console=none`. The prefix is `$STEAM_COMPAT_DATA_PATH/minwine`,
a subfolder of the per-game folder. Proton's `pfx/` beside it is never
read, moved or changed. The guest DLLs come from the tool's own
`guest/system32`.

## What Steam sends

Observed in Steam's own logs on this machine, read only:

- **A game launch** (`gameprocess_log.txt`, another game's launch under
  a Proton build):

  ```
  steam-launch-wrapper -- reaper SteamLaunch AppId=<id> -- <Steam Linux Runtime entry> --verb=waitforexitandrun -- <tool>/proton waitforexitandrun '<game>/<exe>' <launch options>
  ```

  Without `require_tool_appid` (D812) the runtime entry drops out, and
  Steam runs `<tool>/bin/minwine steam-compat waitforexitandrun
  '<game>/<exe>' ...`. That form is inferred from the manifest's
  `%verb%`. It is not yet observed for minwine.
- **Steam's install-script step**, run once when God of War was set up
  under Proton (`console_log.txt`, "1 step(s)"):

  ```
  ... reaper SteamLaunch AppId=1593500 Install=1 -- ... <tool>/proton run '<steam>/legacycompat/iscriptevaluator.exe' 'legacycompat\evaluatorscript_1593500.vdf'
  ```

What the verbs mean comes from Proton 11.0's `proton` script
(BSD-licensed, read for behaviour only, and none of its code is used).
The script exits with status 1 when `STEAM_COMPAT_DATA_PATH` is missing,
and with status 1 on an unknown verb ("Need a verb.").

| Verb | Proton | minwine |
|---|---|---|
| `run` | start the program | `minwine run --steam` |
| `waitforexitandrun` | `wineserver -w`, then start it | takes the folder's `session.lock` exclusively (every run holds it shared), then starts it. minwine has no wineserver; the lock is its stand-in for "the earlier runs in this prefix have ended" |
| `runinprefix` | `wine <args>` | as `run` |
| `getcompatpath` | `winepath -w` | the prefix's `drive_c` as `C:\`, anything else as `Z:\` (minwine's drive map, D97) |
| `getnativepath` | `winepath` | `C:` and `Z:` back to host paths, each component in the folder's own spelling, compared without case |
| `destroyprefix` | removes Proton's tracked prefix files | removes nothing, and logs that the prefix holds the game's saves |
| anything else | "Need a verb.", status 1 | error, status 1 |

## The environment

- **Required:** `STEAM_COMPAT_DATA_PATH`.
- **Passed into the guest, as Windows Steam gives them to the games it
  starts:** `SteamAppId`, `SteamGameId`, `SteamOverlayGameId`,
  `SteamClientLaunch` and `SteamEnv`, when set. `STEAM_COMPAT_APP_ID`
  stands in for a missing `SteamAppId`. This list is inferred: Proton
  passes the whole environment through Wine, while `minwine run` builds
  the guest's environment from `--env`. The variables that carry the
  account name are not passed.
- **Read by the host side:**
  - `STEAM_COMPAT_CLIENT_INSTALL_PATH` locates `steamclient.so` (D787's
    candidate list, unchanged).
  - `STEAM_COMPAT_SHADER_PATH` sets the shader caches (D814).
- **Host paths:** steam.sh saves the user's own paths as
  `SYSTEM_LD_LIBRARY_PATH` and `SYSTEM_PATH` before it adds its runtime
  (observed in `steam.sh`). When those are set, the run gets them back.
  Otherwise, `LD_LIBRARY_PATH` entries inside the Steam client's folder,
  or naming `steam-runtime` or `steamrt`, are dropped. That fallback is
  inferred from steam.sh's layout.
- **Not used yet:**
  - `STEAM_COMPAT_INSTALL_PATH`, `STEAM_COMPAT_LIBRARY_PATHS`,
    `STEAM_COMPAT_TOOL_PATHS` and `STEAM_COMPAT_MOUNTS`. Proton uses the
    first two to map the game's library onto a drive letter, and minwine
    reaches every path through `Z:`.
  - `LD_PRELOAD` (Steam's `gameoverlayrenderer.so`) is left as Steam
    set it, and the 32-bit copy fails to load with ld.so's usual
    message.
- **Logs:** each launch and its exit status (128 + signal for a signal)
  go to `<prefix>/steam-compat.log`. DXVK's logs go to `<prefix>/logs`.

## The per-game folder

- `compatdata/<appid>` may already hold Proton's `pfx/` with the user's
  saves. God of War and The Witcher 3 were played under Proton.
  minwine's prefix is its own subfolder, `minwine/`. Nothing in the
  entry point builds a path into `pfx/`.
- Saves stay where the game writes them inside minwine's prefix. God of
  War writes them to `Users/<user>/Saved Games/God of War/<id>/` there.
  Moving Proton's saves across is out of scope; it is a follow-up for
  the user to decide (see Steam Cloud below).

## Steam's install-script step

The installscript redistributables (Visual C++ 2012 to 2022, DirectX
June 2010, .NET 4.0 and 4.6, in `Steamworks Shared/_CommonRedist`) are
Microsoft installers: WiX bootstrappers and MSI packages started from
`.cmd` files. D444 places them with foreign code minwine loads
faithfully, but installers (MSI and the rest) are "Later" in the plan,
and minwine has no `cmd.exe`. The entry point therefore skips a launch
of `iscriptevaluator.exe` with status 0, logging:

```
run: skipped Steam's install-script step (<path>): minwine cannot run the redistributable installers yet, and brings its own CRT and Direct3D
```

- **For God of War:** Steam's log shows a 1-step script. The step is
  skipped, and the game needs none of it under minwine: run c3 reached
  gameplay with the step never run in minwine's prefix.
- Running the step the Windows way is open, for when minwine runs MSI.

## Steam Cloud (observed, open)

At the end of run c3, Steam tracked the `minwine run` process as the
game, through its own client connection. On exit it ran AutoCloud for
app 1593500 (`cloud_log.txt`).

- **What it did:** it resolved the save rule's root `WinSavedGames` to
  `compatdata/1593500/pfx/drive_c/users/steamuser/Saved Games`, Proton's
  prefix. It found Proton's save there and skipped it as unmodified. It
  uploaded nothing.
- **Consequences, for any game with Auto-Cloud:**
  - Saves made under minwine, in `compatdata/<appid>/minwine/`, are not
    synced to Steam Cloud.
  - Steam keeps syncing Proton's `pfx/` copy, which is Steam's own
    reading and writing, as under Proton.
- **Possible ways:** leave it so, point minwine's saved-games folder at
  Proton's, or copy saves across. The choice touches the user's saves
  and `pfx/`, so it is the user's.

## Rules out

- Creating, reading or deleting anything in `pfx/`. `destroyprefix`
  deletes nothing.
- Wine's behaviour as a target: the verbs follow Proton's interface, and
  the program runs under minwine as it does with `minwine run`.

## Files

- `crates/cli/src/compat.rs` (new), `crates/cli/src/main.rs` (the
  subcommand and its help).
- Evidence: `docs/m11-evidence/steam-layer/README.md`, section
  "Compatibility tool (D812 to D814)".
