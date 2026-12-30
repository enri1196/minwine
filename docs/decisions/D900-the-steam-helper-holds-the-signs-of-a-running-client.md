# D900. The steam.exe helper holds the signs of a running client: two named events, a hidden "Steam" window and the game's Apps key (amends D837)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D1028, D1638
- **Superseded by:** —

**Decision.** While the user's Linux Steam client runs, minwine's guest
`steam.exe` helper (D837) holds three more things for the game's whole run,
besides `ActiveProcess` and `InstallPath`:

1. **Two named events**, `Steam3Master_SharedMemLock` and
   `Global\Valve_SteamIPC_Class`. They are auto-reset and unsignalled, and
   their handles stay open until the helper exits.
2. **A hidden window**: class `vguiPopupWindow`, title "Steam", style
   `WS_POPUP` and never shown, at (40, 40) and 400 by 300. It runs on its
   own thread with a message loop, so sent messages are answered. The game
   starts once the window exists, or after 5 s if it was not made; a
   failure is logged and the game starts anyway.
3. **The game's `Apps` key**: `HKCU\Software\Valve\Steam\Apps\<SteamAppId>`,
   with `Installed` 1, `Running` 1 and `Updating` 0 (`REG_DWORD`). It is
   not volatile. `Running` goes back to 0 when the game exits. The app id
   is the guest's `SteamAppId`, which the CLI always sets under Steam
   (`crates/cli/src/compat.rs`). With no valid app id, the key is skipped.

Without a client the helper still writes and holds none of this, so a game
finds no Steam, as on Windows. The user chose to build all three into the
helper on 2026-12-15.

**Context.** Clair Obscur: Expedition 33 (app 1903340) stops in its
SteamStub with "Application load error D:0000065432" and exit code 68
(`'D'`) under minwine 0.0.0-nvidia (commit `696ea82`). It does so on two
users' machines, also with a fresh prefix. The stub accepts Valve's signed
client through D790's export redirect. The launch log has no `steam:` line
and no "not implemented" line. So the stub fails a check that minwine
answers with an ordinary error, not one through the bridge. No Proton or
Wine change was made for this game's start-up: its Proton issue (#8626) and
the Proton changelog mention none, and the game is Steam Deck Verified on
stock Proton. What stock Proton gives every game and minwine did not is
what its `steam.exe` sets up before the game starts. Read for behaviour
only, never copied (Proton 9.0, `steam_helper/steam.cpp`):
- the events `Steam3Master_SharedMemLock` and `Global\Valve_SteamIPC_Class`;
- a thread with a hidden `vguiPopupWindow` popup titled "Steam" and a
  message loop;
- `ActiveProcess\pid`;
- `Apps\<appid>` with `Installed`, `Running` and `Updating`;
- `HKCU\Software\Valve\Steam\language`.

Which of these the stub checks is not known. Status `D` is not documented
anywhere found. This entry adds all of them but `language`, so that one
test run on the users' side covers them. If the game still stops at `D`,
the next step is a trace of the failing calls, not more guessing.

**Why minwine can.** The game is the helper's child, another process.
Named events are shared by every process of a prefix (D532). `FindWindow`
and `GetWindowThreadProcessId` see other processes' top-level windows
through the prefix's window table (D538). A message-only window would not
do, because `FindWindow` skips those in every process (D543).
A parent/child pair run under minwine with a headless compositor confirms
the first two: the child opens both events and finds the parent's hidden
"Steam" window as a window of another process.

**Consequences.**
- The helper imports user32 as well as kernelbase. Its window connects
  the helper to the Wayland compositor, as every top-level window does in
  minwine (`Video::Create`), but it is never shown. Proton's helper window
  does the same through Wine's display driver.
- `cargo xtask steam-check`'s probe (`tests/guest-progs/m11_steam_init.c`)
  prints three new first lines, `steam-events`, `steam-window` and
  `app-running`, checked from the game's side. It needs a running Steam
  client, so it is a manual check and is not in CI.
- `Apps\<appid>` stays in the prefix's registry after the run, with
  `Running` 0, as the Windows client leaves it.

**Rules out.**
- `language`. Proton takes it from the client (`GetSteamUILanguage`), and
  the helper does not load the client. A guessed value could change a
  game's language. A later entry can add it through the Steam extension.
- Holding any of this without a running client.
- A shown or visible window.
