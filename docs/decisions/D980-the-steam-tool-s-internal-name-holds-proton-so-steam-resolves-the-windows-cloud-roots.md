# D980. The Steam tool's internal name holds "proton", so Steam resolves the Windows Steam Cloud roots (amends D812, D877)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1658
- **Superseded by:** —

minwine's `compatibilitytool.vdf` gives the tool an internal name that
ends in `-proton-paths`: `minwine-proton-paths` for `cargo xtask
compat-tool install` and for a package's own folder, and
`minwine-<label>-proton-paths` for `compat-tool install-package`. The
display name stays `minwine` or `minwine <label>`, and the folder names
stay those of D812 and D877. With that name, Steam resolves a game's
Windows Steam Cloud roots (`WinMyDocuments`, `WinAppDataLocal`,
`WinSavedGames` and the others) under
`compatdata/<appid>/pfx/drive_c/users/steamuser`, the profile that
minwine shares under the steam-compat entry point (D816).

## Why

The Witcher 3 (292030) lost its saves under minwine: on 2026-12-16
Steam's Auto-Cloud moved its 43 save files out of
`pfx/drive_c/users/steamuser/My Documents/The Witcher 3/gamesaves` into
`userdata/<account>/292030/ac/` when the game was switched from a Proton
build to minwine ("AC force backup", `cloud_log.txt`). The restore that
followed resolved no root, and every later launch under minwine logged
"Unable to resolve path with root WinMyDocuments (2)" and "Skipping rule
0 because ResolvePath (WinMyDocuments, /The Witcher 3/gamesaves/)
failed". Clair Obscur (`WinAppDataLocal`) and app 2322010
(`WinSavedGames`) log the same.

**Observed** in the Steam client on this machine
(`linux64/steamclient.so`, disassembled, with its log strings):

- `CCompatManager::YldRegisterTool` logs "Registering tool %s, AppID %u"
  with the tool's internal name (the `compat_tools` key: the log lists
  `minwine`, `Proton-Wineland Latest`, `GE-Proton11-6-x86_64` and others),
  drops tools for another platform or whose name holds `arm64`, and then
  calls one function that sets the tool's Windows root paths.
- That function sets the roots, all relative to the game's compatdata
  folder, only when a case-insensitive search for `proton` in the tool's
  name succeeds: `/pfx/drive_c/users/steamuser/My Documents` (twice),
  `.../Local Settings/Application Data`, `.../Application Data`,
  `/pfx/drive_c/ProgramData`, `.../AppData/LocalLow`, `.../Saved Games`
  and `/pfx/drive_c/users/steamuser`. No other manifest key is consulted
  there: not `compatmanager_layer_name`, not `use_sessions`, not
  `commandline_getcompatpath`.
- minwine's `steam-compat.log` shows that Steam never sent
  `getcompatpath` or `getnativepath` to minwine for these games.

**Inferred**, not observed: the root numbers in the log (2, 3, 9) index
that path table, and Steam sets `STEAM_COMPAT_PROTON` in the tool's
environment for such names (the string sits next to a second `proton`
test). minwine reads neither.

So a Steam compatibility tool gets the Windows cloud roots only by its
name. No manifest key or verb asks Steam for them. minwine shares
exactly the folder those roots name (D816: `C:\Users\steamuser` is
`pfx/drive_c/users/steamuser`, and Proton's profile already holds the
`My Documents` link to `Documents`), so Steam's reading and writing land
where the game reads and writes.

## Consequences

- Steam sees the renamed tool as a new tool. A game or the global default
  that named `minwine` or `minwine-<label>` must choose it again
  (Properties, Compatibility); Steam's configuration is still never
  written by minwine (D812).
- When a game's tool changes to or from minwine, Steam runs its own
  "platform change" backup and restore, as it did on 2026-12-16; with the
  roots resolved, the restore puts the files back under `pfx/.../steamuser`.
- `cargo xtask package-check` fails a package whose
  `compatibilitytool.vdf` lacks the name.
- The package README says that Steam Cloud uses the shared folder and that
  an older build's games must choose the tool again.

## Rules out

- Copying or moving saves between Steam's `userdata` and a prefix: Steam
  does that, through its own Auto-Cloud.
- Answering verbs Steam does not send, or claiming a root minwine does not
  serve.
- A Proton name as the display name: Steam shows `minwine`.

## Open

- A game that has never run under Proton has no `pfx/` profile. Steam's
  roots then name folders that do not exist; if Steam's launch sync
  creates `pfx/.../steamuser/My Documents/...` as real folders, D816 shares
  that profile, which then lacks the `My Documents` link to `Documents`.
  Not seen yet; recorded for when it is.

## Files

- `xtask/src/compattool.rs` (`internal_name`, the VDF writers and their
  tests), `xtask/src/package.rs` (README paragraph, `package-check`).
