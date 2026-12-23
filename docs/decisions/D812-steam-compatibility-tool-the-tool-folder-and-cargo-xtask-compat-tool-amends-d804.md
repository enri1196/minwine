# D812. Steam compatibility tool: the tool folder and `cargo xtask compat-tool` (amends D804)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D821, D823, D980, D1082, D1088
- **Superseded by:** —

**Decision.** minwine becomes a Steam compatibility tool, the plan's M11
item "Steam compatibility tool (D444)". `cargo xtask compat-tool install`
writes `~/.local/share/Steam/compatibilitytools.d/minwine/`, a
self-contained copy of the release build. Steam lists it as "minwine"
for Windows games, after a restart. `uninstall` removes that folder and
nothing else, and `status` says whether the installed copy is the
checkout's current build. Choosing the tool for a game stays the user's
click, and minwine never edits Steam's configuration.

## The user's rules (2026-12-11)

The user wants minwine to replace Proton for their games, with audio
and the Steam integration working. On 2026-12-11 they allowed minwine
to write in exactly three places under `~/.local/share/Steam/`, the
places Proton uses:

- `compatibilitytools.d/minwine`, the tool (this entry);
- `steamapps/compatdata/<appid>`, the per-game folder Steam hands over
  (D813);
- `steamapps/shadercache/<appid>` (D814).

Everything else under the Steam root stays read-only. This amends D804's
"writes nothing under `~/.local/share/Steam/`" for launches by Steam
through the tool only. A plain `minwine run --steam` launched outside
Steam keeps D804's behaviour unchanged.

## The folder

| Path in the tool folder | From | What it is |
|---|---|---|
| `bin/minwine`, `bin/minwine-child` | `target/release/` | the binary and its application-child entry (D278), which must sit beside it |
| `guest/system32`, `guest/licenses` | `target/guest/` | the guest DLLs, DXVK 3.2.1 and vkd3d-proton 3.2, and vkd3d-proton's licence (D765) |
| `compatibilitytool.vdf` | written | internal name `minwine`, `install_path` `.`, `display_name` `minwine`, `from_oslist` `windows`, `to_oslist` `linux` |
| `toolmanifest.vdf` | written | `version` `2`, `commandline` `/bin/minwine steam-compat %verb%` |
| `minwine-tool.txt` | written | the marker: the commit built from (`+changes` when the tree differed) and the byte count |

The key names are taken from the two Proton builds installed on this
machine (Proton 11.0 and GE-Proton11-6, whose template comments explain
`install_path`). The file formats are Valve's; their contents here are
minwine's own.

- **A copy, not a link into the repository.** A game Steam launches uses
  the build that was installed. Rebuilding, `cargo clean` or switching
  commits in the checkout does not change it. `minwine run` finds its
  guest DLLs as `<binary>/../guest/system32` (the cli's
  `default_system32`), so the copy keeps the build's own layout. The
  entry point also passes that folder with `--system32`. The copy is
  built beside the folder and renamed into place, so a failed copy
  leaves the installed tool as it was. It is about 800 MB, mostly the
  guest DLLs.
- **No Steam Linux Runtime.** Proton's manifest has `require_tool_appid`
  (4183110 in Proton 11.0), which runs it inside a Steam Linux Runtime
  container. minwine's manifest has none, because minwine is built
  against the host's libraries: its own binary links only libc, libm
  and libgcc_s, and it opens the host's Vulkan, Wayland and PipeWire
  libraries at run time. It runs directly on the host. A Steam Linux
  Runtime build, which SteamOS and Flatpak Steam may need (plan risk
  table), is open.
- **No `use_sessions`, no `compatmanager_layer_name`.** These are
  Proton's manifest keys. What they change in Steam is not documented,
  and minwine needs neither for the launches recorded in D813.
- **Uninstall and reinstall** touch the folder only when the marker is
  in it. A `compatibilitytools.d/minwine` that is not minwine's is left
  alone, and install refuses to replace it.

## What the user does

1. Build and install: `cargo build --release -p cli`; if
   `target/guest/` is missing, `cargo xtask guest-dlls`,
   `cargo xtask dxvk-stage` and `cargo xtask vkd3d-stage`; then
   `cargo xtask compat-tool install`.
2. Restart Steam. Steam reads `compatibilitytools.d` when it starts.
3. In the game's Properties, under Compatibility, tick "Force the use
   of a specific Steam Play compatibility tool" and choose "minwine".
4. Press Play.

Back to Proton: choose a Proton build in the same list. minwine's
prefix stays in `compatdata/<appid>/minwine/` and Proton never reads it
(D813). `cargo xtask compat-tool uninstall` removes the tool. A game
that still has it selected then needs another tool chosen.

## Rules out

- Editing `config.vdf`, `localconfig.vdf` or any other Steam
  configuration to select the tool. Steam itself writes there when a
  game runs (D813's run record); minwine never does.
- Launching Steam or pressing Play from minwine's tooling. The first
  real in-Steam launch is the user's, on their display.

## Files

- `xtask/src/compattool.rs` (new), `xtask/src/main.rs` (the command
  and its help line).
