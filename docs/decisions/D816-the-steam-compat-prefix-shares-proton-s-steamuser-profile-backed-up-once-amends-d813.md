# D816. The steam-compat prefix shares Proton's steamuser profile, backed up once (amends D813)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D1658
- **Superseded by:** —

**Decision.** Under the steam-compat entry point (D813), the prefix user
is `steamuser`, as under Proton. minwine's `C:\Users\steamuser` is
Proton's profile, `compatdata/<appid>/pfx/drive_c/users/steamuser`.
This applies to that entry point only, at the user's request ("Share user
folders"). With it, a game finds the saves it made under Proton, and
Steam's AutoCloud paths resolve to the folder the game uses.

- **The user:** the entry point passes `minwine run --user steamuser`.
  `--user NAME` is a new `minwine run` option that names the prefix user
  (default `$USER`, as before).
- **The link:** the profile is a host link in minwine's prefix,
  `minwine/drive_c/Users/steamuser`, pointing to
  `../../../pfx/drive_c/users/steamuser`. Nothing is copied into
  minwine's prefix.
  - The target is relative, so the link survives a move of the library.
  - minwine's file layer follows host links (D389).
  - The registry's `ProfileList\<SID>\ProfileImagePath` and the shell
    folders say `C:\Users\steamuser`, as for any prefix user.
- **The rest of `pfx/` is never read or written:** that is `system.reg`,
  `user.reg`, `drive_c/windows`, `Program Files` and everything else.
  minwine's registry, system files, logs and locks stay in `minwine/`.
- **The prefix does not add folders to a linked profile.** The profile
  was made by Proton's installation and keeps the folders it has. The
  prefix still makes the `Default` user's folders and the common ones.
  If `AppData\Local\Temp` is missing, minwine makes it there, because
  `TEMP` names it (D326).
- **Backup first.** Before a shared launch, if
  `minwine/backup/steamuser-backed-up` is missing, the profile is copied
  to `minwine/backup/steamuser-<date>/` (UTC date, or `-2` and on if the
  name is taken).
  - Folders and files keep their permissions, modification times and
    access times. Links are copied as links; their own times are not
    kept.
  - The copy is made under `.partial` and renamed when complete, so a
    backup that stopped half-way is never taken for one.
  - Then the marker is written, holding the backup's name.
  - `steam-compat.log` records the backup.
  - It is made once per game. Removing the marker makes the next launch
    back up again.
  - If the backup fails, the launch stops.
- **One launch at a time:** `minwine/profile.lock` is held exclusively
  while the profile is set up.

## When the profile is not shared

| Situation | What happens |
|---|---|
| No Proton profile, or `pfx/.../steamuser` is not a directory (a link or a file) | The prefix makes its own `steamuser` profile, as before D816 |
| The prefix already has a `steamuser` directory of its own (made before Proton's) | It is kept; nothing is merged |
| minwine's link points at a Proton profile that is gone | minwine removes its own link (no data is lost) and the prefix makes its own profile |
| minwine's `C:\Users\steamuser` is a link to somewhere else | The launch stops |
| A prefix made before D816 for another user (its registry exists, and it has no `C:\Users\steamuser`) | It keeps that user and its own profile. The user's profile path is fixed in the registry when the profile is made, as on Windows (Learn, "Renaming user account doesn't change profile path"). The log says to move the prefix aside to share |

## Links that lead out of the profile

Wine can link profile folders (`Desktop`, `Documents`, `Music` and
others) into the host's home. Windows has nothing like this: a profile's
own reparse points are the compatibility junctions inside it, such as
`Application Data`, `My Documents` and `Local Settings\Application Data`.

How minwine checks:

- Before each shared launch, minwine walks the profile without following
  links.
- A target that exists is resolved through every link. A dangling one is
  resolved lexically from its link's directory.
- **A link inside the profile** is served as Windows serves the profile's
  junctions: it is followed.
- **A link to anywhere else stops the launch.** That includes the host's
  home, the rest of `pfx/` and dangling targets outside the profile. The
  log names each link.

Why the launch stops instead of the link being skipped or failed:

- On Windows, opening through a reparse point that no filter serves fails
  (`STATUS_IO_REPARSE_TAG_NOT_HANDLED`). minwine cannot do that for one
  link: its file layer follows host links, as the kernel does.
- Skipping the link would need the same file-layer support.
- Sharing anyway would give the game the user's real home.
- Stopping changes nothing, and the user can replace the link with a
  folder.

Proton's own profile for God of War has only the three junction links,
all inside it.

## Run s1: God of War (2018), 2026-12-11

The run used a stand-in for Steam's launch (`launch-compat.sh`, D813),
silent and headless, with the game folder read-only and a tool folder
staged under `target/compat-work`.

- **The prefix:** minwine's D813 test prefix, made earlier that day for
  the host user, was moved aside to `compatdata/1593500/minwine-d813-test`
  first. It holds minwine's own save from that day's runs and nothing of
  Proton's.
- **The profile before the run**, metadata only:
  - 36 folders and 2 files: `Saved Games\God of War\<id>\game.sav`,
    33554400 bytes from 2023-04-17, and Steam's `steam_autocloud.vdf`;
  - 33 MB;
  - the three junction links, none leading out.
- **The launch:** `steam-compat.log` recorded the backup to
  `minwine/backup/steamuser-2026-12-11` and the link.
  - The backup's `game.sav` keeps its 2023-04-17 modification time.
  - The marker reports nothing left out.
- **The main menu:**
  - It showed CONTINUE, LOAD GAME, NEW GAME, SETTINGS, NEW GAME+ and QUIT
    GAME (`compat-tool-frames/shared-profile-main-menu.png`).
  - With minwine's own fresh profile, the menu has only NEW GAME,
    SETTINGS and QUIT GAME (`main-menu.png`).
  - So the game read the Proton save, a finished game, since it offers
    NEW GAME+.
  - The game was ended at the main menu by its recorded PID. Nothing was
    loaded or saved.
- **`pfx/` before and after:** all 2178 entries listed with type, size,
  modification time, change time and mode. The two listings are
  identical, so not even the shared profile changed.
- **The save:** the SHA-256 of `game.sav` and of `steam_autocloud.vdf`
  are unchanged.
- **The rest of the Steam root:** changes appeared only in minwine's
  folders (`compatdata/1593500/minwine` and the moved test prefix) and
  the game's shader folder, plus Steam's own bookkeeping (D813's gap 3).
  Steam's logs, `localconfig.vdf`, `remotecache.vdf` and its game
  recording are Steam's normal behaviour for any running game. An
  unrelated download of another app was in progress.

## Open

- The file layer has no per-link reparse treatment. A future file-layer
  change could fail only an outward link
  (`STATUS_IO_REPARSE_TAG_NOT_HANDLED`) instead of stopping the launch.
- A Windows path derived from an open handle's host path (D295's share
  catalog keys host paths) names the file in `pfx/`. This does not affect
  the file's identity. A Windows name derived from it, as
  `GetFinalPathNameByHandle` would give, was not checked.
- The run did not reach a save, by design. A game's writes to the shared
  profile are expected to land in Proton's `steamuser`, since the link is
  followed by the same open path that the reads used. No run has shown
  such a write.

## Rules out

- Copying Proton's profile into minwine's prefix, or merging two
  profiles.
- Reading or writing any part of `pfx/` other than
  `drive_c/users/steamuser`.
- Following a profile link that leads out of the profile.

## Files

- `crates/cli/src/shared_profile.rs` (new), `crates/cli/src/compat.rs`,
  `crates/cli/src/main.rs` (`--user`, the usage text),
  `crates/cli/src/prefix.rs`.
- Evidence: `docs/m11-evidence/steam-layer/README.md` (section "Shared
  profile (D816)"),
  `docs/m11-evidence/steam-layer/compat-tool-frames/shared-profile-main-menu.png`.
