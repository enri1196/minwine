# D1014. God of War Ragnarok runs with SteamDeck=1 under --steam

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Under `--steam`, minwine sets the host environment variable `SteamDeck=1`
for God of War Ragnarok (Steam app 2322010) before it loads the user's
Linux Steam client. If the user has already set `SteamDeck`, their value
is kept. The per-game list is `steam_sys::app_environment`. This app is
its only entry. The user made the call on 2026-12-20.

Why: the game (GoWR.exe, read in a memory dump of the decrypted image)
calls `scePsPcInitialize` only when `ISteamUtils010::IsSteamRunningOnSteamDeck`
(slot 34, forwarded by D817) returns false. The Linux client returns true
when `SteamDeck=1` is in its process's environment. When the SDK runs,
its Wine path fails with `SCE_PSPC_ERROR_UNKOWN 0x8a800111`:
- under minwine;
- under Valve's Proton 11.0 too, with the SDK installed in a throwaway
  compatdata (relay trace in `target/gowr-work/runs/pr1`).

The Proton build that reaches the main menu on the user's machine sets
the same variable for this game. That build is Proton-CachyOS, through
protonfixes' `gamefixes-steam/2322010.py`: "Game needs SteamDeck=1 to
avoid PlayStation SDK install error". So this follows what the working
Linux route does. It is not Windows behaviour: on Windows the SDK runs
natively.

What the game does then:
- It skips the PS PC SDK and its AppMgr processes.
- It logs that it runs on a Steam Deck or Wine.
- It goes on to Steam auth (D1013) and NVIDIA Streamline.

Inferred, not observed: the variable affects nothing else the game does
through the Steam API, such as Deck-specific defaults. If it does, those
defaults are what Proton players get too.

Where it lives: Steam-specific code goes only in the Steam crates (the
"no Steam in core" rule), so the table is in `crates/steam-sys`. Neither
the runtime nor the CLI knows the app ID.

Ruled out:
- Exporting `wine_get_version` alone does not help. The SDK then takes its
  Wine path, which fails the same way.
- Setting `WINE=1` does not help either. The game's other check reads
  `getenv("WINE")` only through the same Steam utils object.
- A general `SteamDeck=1` for every game would change other games' paths.
