# D915. M11: SteamRemoteStorage016, SteamMatchmaking009, SteamMatchmakingServers002 and SteamNetworking006 bridged (amends D787, D788, D817)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1040, D1042, D1043, D1044, D1054, D1058
- **Superseded by:** —

The Steam bridge carries four more interface versions, every method of
each, forwarded to the user's Linux `steamclient.so` as the earlier ones
are (`api/steam/interfaces.txt`, regenerated with `cargo xtask
steam-gen`):

- `STEAMREMOTESTORAGE_INTERFACE_VERSION016` (Steam Cloud, 59 slots);
- `SteamMatchMaking009` (lobbies and favourite servers, 38);
- `SteamMatchMakingServers002` (the server browser, 17);
- `SteamNetworking006` (the old peer-to-peer and socket API, 22).

One method stays unbridged: `UGCDownloadToLocation`, whose location is a
Windows path the Linux client cannot use (paths are not converted, D788).
The user said yes on 2026-12-16 to bridging all four to the real client
as Steam does, Steam Cloud sync of the game's saves included.

## Why

Clair Obscur: Expedition 33 (app 1903340, Unreal Engine 5, Steamworks
v157 with SteamClient020) asks for these four right after init. Given
NULL for each (D787's "not bridged yet" lines), it read through a NULL
interface about 20 ms later and faulted. Real Steam never returns NULL
for them.

## Sources

- **Slots:** the flat exports of the game's own `steam_api64.dll`, all
  147 resolved (`docs/m11-evidence/steam-layer/clair-flat-slots.txt`,
  README section "Clair Obscur"). God of War Ragnarok's table agrees on
  every slot it resolves. No overloads, so the Linux slots are the same.
- **Signatures and callback members:** Valve's public API reference.
- **Callback ids:** the Steamworks callback numbers (the matchmaking base
  500, networking 1200, remote storage 1300, plus each callback's offset),
  as Proton's `lsteamclient` lists them (read for behaviour only, D787).
  These are inferred, not seen in a run yet. The engine's size check
  still applies: a callback that comes with another size than the table's
  is passed as the client laid it out, logged once (D788).
- **Packing evidence** from the game's `steam_api64.dll`:
  - its flat `CreateListenSocket` copies a 20-byte `SteamIPAddress_t` and
    passes its address;
  - its `gameserveritem_t` constructor puts the `CSteamID` at offset 364;
  - its `GetLobbyByIndex` passes a hidden return pointer.

  `lsteamclient`'s struct table declares `P2PSessionConnectFail_t` (a
  `CSteamID`, then a byte) with 1-byte packing.

## What the bridge gains

1. **Narrow arguments** (`bool`, `u8`, `u16`). MSVC sets only the low
   part of the register. The host passes the value zero-extended (a
   `bool` as 0 or 1), as a System V callee expects. Existing interfaces
   keep `int` for their few such arguments. Changing them is not this
   entry's.
2. **A struct by value** (`mem-<n>`, 17 to 64 bytes). The guest passes
   the address of its copy, which is MSVC's rule for a struct that is
   not 1, 2, 4 or 8 bytes. The host reads the bytes and lays the call out
   as System V does: the first five integers after `this` in registers,
   then the struct's eight-byte words and any later integers on the
   stack, in argument order. The registers are padded to five when the
   stack is used. The generator refuses a method whose System V slots
   exceed the generic caller's 14.
3. **The server browser's response objects.** Each
   `ISteamMatchmakingServers` request takes a game object the client
   calls back (`ISteamMatchmakingServerListResponse`, `...PingResponse`,
   `...PlayersResponse`, `...RulesResponse`). This follows D788's warning
   hooks:
   - The client gets a host object with a System V vtable of the same
     methods (`steam-sys`). Each call it makes is copied into a queue: a
     list call's request and int; the ping answer's 372-byte
     `gameserveritem_t`; a player's name, score and time; a rule and its
     value.
   - `Steam_BGetCallback` in the guest DLL drains the queue before and
     after it asks the client for a callback. It calls the game object's
     own method through its vtable, on the game's thread. A reference
     argument points into the DLL's 8-byte aligned buffer for the call. A
     player's time goes in `xmm3`, as MSVC passes a fourth `float`.
   - **Lifetimes:**
     - A list request's host object lives until `ReleaseRequest` (new
       conversion `release-request`).
     - A query's lives until its last call (the ping's answer or
       failure, the players' or rules' failure or completion) or until
       `CancelServerQuery` (`cancel-query`).
     - A release drops the calls still queued for the object, since the
       game may free its object then.
     - A failed request (0, or `HSERVERQUERY_INVALID`) frees the host
       object at once.
     - There are at most 1024 live host objects; past that, the request
       answers 0 without a call, logged once.

   `lsteamclient` handles these objects the same way (read for
   behaviour). The calls run a little later than under Windows' client,
   which calls them from inside its own callback pump: here they run at
   the next `Steam_BGetCallback`, which is the same pump.
4. **`GetLocalFileChange`** (`local-file-change`). The client may name a
   changed file by its host path (path type absolute, 1). That name means
   nothing to the game, so the method answers NULL for it, logged once.
   An API name passes as it is.
5. **`gameserveritem_t` is not converted.** Its members are 4-byte or
   smaller and its `CSteamID` sits at 364 on both sides, so
   `GetServerDetails`' pointer into the client passes as it is.

## Steam Cloud

`ISteamRemoteStorage` file names are API names, not paths. They are
relative names the client keeps in its own cloud folder, and may contain
`/`. They pass as they are (`str`). The bridge reads and writes no file
itself: the Linux client keeps the game's cloud files in its own storage
and syncs them as it does for any game, and nothing touches the prefix's
files. Auto-Cloud, which Steam runs on a game's own save folders outside
this API, is the client's business and is unchanged here.

## Callback layouts

There are 39 new callback and call-result structs (matchmaking 502 to
516, networking 1201 to 1203, remote storage 1307 to 1333). Their
layouts are computed by the generator's packing rule (Windows 8, Linux 4).
The ones whose layouts differ are converted by D788's converter; the
rest pass as they are.

The `steamid` member kind is now 1-byte aligned on both sides (from the
evidence above). This changes one existing layout:
`FriendRichPresenceUpdate_t` (336, D817) is 12 bytes on both sides. It
was 16 on Windows before: the members were already at the same offsets,
but a guest asking with 12 bytes no longer fails the size check.
`UserStatsReceived_t` (1101) keeps its layout.

The callbacks the table still lacks pass as the Linux client laid them
out, logged once per id ("has no layout in the description"). Among
them are those of interfaces not bridged yet (ISteamUGC, ISteamApps' DLC
callbacks, the newer networking interfaces), and ISteamUser's and
ISteamFriends' callbacks other than 304 and 336.

## Checks

- **Unit tests** in `steam`, `steam-abi`, `steam-sys` and the generator
  cover:
  - the argument marshalling and the stack layout, the latter checked
    against a real System V callee taking a 20-byte struct by value;
  - the response objects' queue and their lifetimes;
  - the response-call record;
  - the new layouts.
- **`cargo xtask steam-check`** (Spacewar, app 480, with Deadlock's
  `steam_api64.dll`) gains read-only lines for the four interfaces.
  These are a cloud file count, the favourite count, a P2P poll, and a
  LAN server-list request whose `RefreshComplete` must reach the
  program's own response object on its own thread. Its run on 2026-12-16
  against the user's running client passed every line. The ids it logged
  as having no layout were 1040011, 1040044, 1100035, 1100038 and
  1270006: client-internal ids outside the SDK's ranges, which no game
  registers for.
- **Not run against the game in this entry.**
