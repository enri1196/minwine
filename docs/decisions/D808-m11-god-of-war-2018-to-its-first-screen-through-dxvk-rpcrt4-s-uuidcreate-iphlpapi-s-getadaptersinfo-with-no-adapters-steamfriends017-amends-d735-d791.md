# D808. M11: God of War (2018) to its first screen through DXVK: rpcrt4's UuidCreate, iphlpapi's GetAdaptersInfo with no adapters, SteamFriends017 (amends D735, D791)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D963, D1040, D1046
- **Superseded by:** —

**Decision.** Three gaps stopped God of War (2018) between D807 and its
first rendered screen. minwine fills each the smallest way its imports
allow.

## 1. rpcrt4.dll: UuidCreate

- **Observed:** run w4 stopped at `rpcrt4.dll!UuidCreate is not
  implemented`. The game imports only `UuidCreate` from rpcrt4
  (llvm-readobj).
- **Decision:** a guest `rpcrt4.dll` with that one export:
  - `RPC_S_OK` and a random UUID, version 4 with the RFC 4122 variant;
  - its bytes come from bcryptprimitives' `ProcessPrng` (D736);
  - a NULL pointer is `RPC_S_INVALID_ARG` (inferred).
- **Learn** says only that the UUID "cannot be traced to the ethernet
  address of the computer". That Windows produces version 4 is
  **inferred** from the UUIDs it hands out, not observed here.
- **Placement:** image base `0x3FF8_3600_0000`; it imports
  bcryptprimitives. rpcrt4 stays `synth` in `docs/known-dlls.txt`.

## 2. iphlpapi.dll: GetAdaptersInfo

- **Observed:** run w5 stopped at `iphlpapi.dll!GetAdaptersInfo is not
  implemented`. iphlpapi was an absent DLL (D735). The game imports only
  `GetAdaptersInfo` from it.
- **Decision:** a guest `iphlpapi.dll` with that one export:
  - it answers `ERROR_NO_DATA`, which Learn gives for "no adapter
    information exists for the local computer";
  - a NULL size pointer is `ERROR_INVALID_PARAMETER` (Learn);
  - `*SizePointer` is left as it was (inferred).
- iphlpapi leaves `docs/absent-dlls.txt`. Its other exports are absent as
  before: a static import binds to a fail-closed thunk, and
  `GetProcAddress` returns NULL.
- **`limit iphlpapi-adapters`:** minwine reports no network adapters.
  - The host's adapters, their hardware addresses among them, are not
    handed to a program.
  - A Windows machine with an adapter answers `ERROR_BUFFER_OVERFLOW` and
    the size it needs.
  - Reporting adapters is a later decision.
- **Placement:** image base `0x3FF8_3700_0000`; no imports.

## 3. SteamFriends017

- **Observed:** run w6 logged `steam: interface SteamFriends017 is not
  bridged yet (D787); the game gets NULL`, then the game's crash handler
  reported `0xC0000005`.
- **Decision:** `api/steam/interfaces.txt` describes `SteamFriends017`.
  - It has 76 slots, 0 to 75, all named from the flat exports of the
    game's `steam_api64.dll`. They are listed in the "flat slots" table
    (target/steam-layer/gow). There are no overloads, so the Linux slots
    are the same.
  - A `CSteamID` argument is an int. One returned is `sret-u64`.
  - `FriendGameInfo_t` has no padding, so both packings agree and
    `GetFriendGamePlayed` is forwarded.
  - Reads of the user's and friends' state are forwarded.
- **Left unbridged** (logged, return 0): what changes the account or
  reaches other people:
  - `SetPersonaName`;
  - rich presence (`SetRichPresence` and `ClearRichPresence`);
  - invites and played-with;
  - clan chat, friend messages and voice speaking.

  Also unbridged: the overlay, since the Steam overlay layer is not loaded
  (D804), and the overlay browser's protocol. Forwarding any of them is
  the user's decision.

## Result

- **Run w7** (200 s, headless sway) kept running until the launch's
  timeout. At 30, 60, 100, 150 and 195 s its frames show the game's
  first-run brightness screen ("HDR is not detected", Enable HDR Off,
  Brightness 50, DEFAULT and CONFIRM), drawn by Direct3D 11 through DXVK
  3.2.1.
- **Runs w8 and w9** pressed Return through a Wayland virtual keyboard
  (`wtype`; in w9 it was held for 4 s before each press). The screen did
  not move on. The game takes the keyboard through raw input
  (`RegisterRawInputDevices`, `GetRawInputData`). Whether the key reached
  minwine was not traced; that is the next step.
- **Logged in passing:**
  - `SteamController008` is not bridged, and the game gets NULL;
  - `SteamUtils010::GetIPCountry` is not bridged;
  - six callbacks have no layout yet (D788).

  The game did not stop on any of them.

## Tests

`conformance:m11_rpcrt4` covers:
- UuidCreate's status, version, variant, and that two calls differ;
- GetAdaptersInfo's NULL-size error and its status ("observe" line).

`cargo xtask steam-gen --check` covers the generated tables.
