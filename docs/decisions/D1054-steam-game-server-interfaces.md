# D1054. M11: the Steam game-server interfaces, and what a second pipe needs: a pipe's objects go with it, and only RunFrame runs the server browser's answers (amends D787, D915, D1037, D1044, D1046)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`SteamGameServer012`, `014` and `015` and `SteamGameServerStats001` are bridged, and every
method reaches the user's client. A game server has a pipe and a user of its own beside the
game's, so the bridge now also follows what the client does with pipes: when a game releases
one, the interface objects asked for on it are gone on both sides. This is slice S15 of
`docs/steam-bridge-plan.md`.

## The interfaces

| version | slots | forwarded | refused |
|---|---:|---:|---:|
| SteamGameServer012 | 44 | 44 | 0 |
| SteamGameServer014 | 44 | 44 | 0 |
| SteamGameServer015 | 44 | 44 | 0 |
| SteamGameServerStats001 | 10 | 10 | 0 |

- **Everything is forwarded**, by the user's answers of 2026-12-22 (Q11a to Q11c, Q11e, Q11f):
  a secure `InitGameServer`, `LogOn` with a token and `LogOnAnonymous`,
  `SetAdvertiseServerActive`, `AssociateWithClan`, and the stats a server writes for its
  players. This closes Q11a, which D1037 left open.
- **No special conversion.** The plan had `gs-init` and `gs-advertise` (C11), to apply an
  answer that changed the flags. The answer is to forward, so both are plain forwards.
- **`social`** (D1046: one log line, by name): `SetAdvertiseServerActive` and 012's
  `EnableHeartbeats`, `AssociateWithClan`, `SendUserConnectAndAuthenticate`,
  `SendUserDisconnect`, `BUpdateUserData` and `StoreUserStats`. `InitGameServer`, the logons
  and the `Set` methods of the stats publish nothing by themselves, so they are not marked.
- **What differs between the versions.** `GetPublicIP` gives a `u32` in 012 and a
  `SteamIPAddress_t` of 20 bytes since. 015's `GetAuthSessionTicket` has the identity as its
  fourth argument. The order is the same on both sides.
- **The stats** have the `Get` and `Set` overloads the other way round on Linux, as
  ISteamUserStats has (D790): observed in both clients' adapters.
- **Callbacks** 115, 201, 202, 203, 206 to 211, 1800 and 1801 are described. The sizes are those
  the Linux client posts (observed). `GSClientAchievementStatus_t` (206: 144 bytes on Windows,
  140 on Linux) and `GSReputation_t` (209: 40 and 32) are converted.
- The server's own instances of the other interfaces are the same versions, asked for with the
  server's user and pipe. They need nothing of their own.

## How a server starts

Observed in the `steam_api64.dll` of Steamworks v165 (`SteamInternal_GameServer_Init_V2`) and in
an older one: `ISteamClient::CreateLocalUser(&pipe, 3)` makes the pipe **and** the user. There is
no `CreateSteamPipe` before it, as the plan had. `SteamGameServer_RunCallbacks` asks
`Steam_BGetCallback` for the server's pipe and never calls `RunFrame`.
`SteamGameServer_Shutdown` logs off, releases the user, then the pipe.

The client numbers the users of each pipe from 1 (observed live: both users were 1), so a user's
number does not tell a server from the client. The pipe does.

## A pipe's objects go with it

The client keeps one adapter for each user, pipe and version, and `BReleaseSteamPipe` deletes
those of the pipe (observed in its code). The bridge kept them all: 256 places in the guest DLL
and 4096 numbers in the host. A game whose server starts and stops would have been given NULL
after some 40 times, and before that it could call an object the client had deleted.

- `BReleaseSteamPipe` has a conversion of its own, `release-pipe`, in all six SteamClient
  versions. The host forgets the pipe's objects and its current callback's bytes, then calls the
  client. The guest DLL claims the places before the call and frees them after it.
- An object counts for the pipe it was asked for on: the argument before the version string, in
  every method that has one. SteamClient itself, from `CreateInterface`, is on no pipe and stays.
- A call on an object whose pipe is gone answers 0 and does not reach the client. On Windows it
  would be a use of freed memory (inferred from the Linux client).
- `ReleaseUser` frees nothing here. The client deletes a user's adapters only when that was the
  user's last reference (observed), which the bridge cannot see.

`steam-check --bridge`'s `gs.pipes` makes 100 pipes with five objects each. With `release-pipe`
taken out of the description the line was `null`; with it, it is `objects-every-time`.

## Which thread runs the server browser's answers

The client calls a game's `ISteamMatchmaking*Response` objects from inside
`CSteamClient::RunFrame`, for every user of the process, on the thread that called it
(observed). `steam_api64.dll` reaches that function through `ISteamUtils::RunFrame` on the
client's pipe alone. The bridge ran the queued answers in `Steam_BGetCallback` too (D915, D1044),
so a server's thread, asking for its own callbacks, would have run the game's response objects.

- `Steam_BGetCallback` now runs every kind but these (`client_call::WITH_A_CALLBACK`).
- `ISteamUtils::RunFrame` runs them as before, and `ISteamClient::RunFrame`, which is the same
  function of the client, now does too.
- A frame runs at most 256 of them, the limit of one pump. The rest wait for the next frame.

The other client-to-guest calls stay as they are. The warning hook, the networking debug function
and the action events belong to the process in the client as well (observed), and a networking
callback runs on the thread it was raised on (D1052). Callbacks and their bytes were already kept
per pipe, and a call's result is asked for on the pipe, or the Utils object, that the game names.

## What a server opens on the network

Read in the Linux client's code, and watched in the probe's process with `ss` and `strace`:

- `InitGameServer` opens a UDP socket for server-list queries only when the query port is 1 to
  0xFFFE. With 0 or 0xFFFF there is none, and the game answers queries on its own socket. The game
  port is stored, never bound.
- `LogOnAnonymous` connects this process to Steam's connection managers: several TCP attempts,
  4-byte UDP pings from one unbound socket, and a TCP listener on 127.0.0.1. That UDP socket gets
  a port from the kernel with its first ping, on every address, and was there for about half a
  second.
- The entry in the server list and the request for a relay ping location come only after
  `SetAdvertiseServerActive(true)`.

## Checks

- Unit tests: every method with its arguments, and again with NULL for each pointer; the
  callbacks; two pipes with a callback out on each; the release of one with the other at work;
  5000 servers in a row.
- Live (Q11d, the user's yes): one anonymous, insecure, unadvertised server for app 480 with
  query port 0xFFFF, logged on, seen on its own pipe, and logged off. The relay network's status
  is still "not started" at the end of the full probe.
- **Not exercised live:** a secure server, a token, the server list, a clan, a connecting player,
  the stats of a player, 012 and 014 beyond their objects, and any callback of the 200s or 1800s.
  No game here is known to start a server.
