# D1052. M11: ISteamNetworkingUtils 004, and the functions a game sets as networking config values: one host function for each pair of a value and a guest function (amends D787, D788, D1044, D1046, D1051)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1053
- **Superseded by:** —

`SteamNetworkingUtils004` is bridged: 24 of its 25 methods reach the user's client.
`AllocateMessage` stays unbridged (`needs-c8`) until slice S14. A function that a game
sets as a networking config value goes to the client as a host function, which queues each
call for a guest thread. There is one host function for each pair of a config value and a
guest function, not one for each scope. This is slice S13 of `docs/steam-bridge-plan.md`.

## The interface

- **Slots.** The vtable has 25 methods and a destructor, in the same order on Windows and
  Linux. Every Windows table here since God of War 2018 agrees.
- **Names without a slot.** The flat exports have 41 names for these 25 slots.
  `InitRelayNetworkAccess` is `CheckPingDataUpToDate` with a very large age.
  `SetConfigValueStruct`, `SetGlobalConfigValue...`, `SetGlobalCallback_...` and
  `SetConnectionConfigValue...` are `SetConfigValue`. Bridging the slot bridges them.
- **How games ask for it.** A shipped `steam_api64.dll` calls
  `GetISteamGenericInterface` with user 0. That path was bridged already.
- **`InitRelayNetworkAccess` is forwarded** (Q10): a game's own call may start the relay
  network, as on Windows.
- **Structs behind pointers** pass as they are: the ping location (512 bytes), an address
  (18), an identity (136) and the relay network's status (272) are the same on both sides.

## The functions in config values

The new conversions `net-config-set` and `net-config-get` belong to `SetConfigValue` and
`GetConfigValue`; `net-debug` to `SetDebugOutputFunction`.

| value | callback | Windows | Linux |
|---|---|---:|---:|
| 201 connection status changed | 1221 | 712 | 704 |
| 202 authentication status | 1222 | 260 | 260 |
| 203 relay network status | 1281 | 272 | 272 |
| 204 messages session request | 1251 | 136 | 136 |
| 205 messages session failed | 1252 | 696 | 696 |
| 207 fake IP result | 1223 | 160 | 160 |

**Why not a table for each scope.** The plan kept the guest's pointer per scope: the
process, an interface, a listen socket, a connection. The client does that itself.

- **Observed in the Linux client's code:** it stores the pointer at the scope it was set
  at. When it raises a callback it works out which function applies, and it queues that
  function's address with the struct.
- So the address that the client calls already says which guest function it means. A
  second table would have to repeat the client's inheritance rules, and would have to
  learn when a connection closes.
- **No unbounded growth.** The same function set for every connection is one entry. The
  host has 256 functions for the life of the process. Past that the function is not set:
  the call answers false and is logged once.
- **Reading back.** `GetConfigValue` gives the game its own pointer, set at the scope or
  inherited. It never gives a host address: a function that is not the game's reads as
  NULL and is logged once.

**Clearing.** NULL as the data clears a scope, and a NULL pointer is a set value of NULL;
both go to the client as they are. A call that the client had already queued still reaches
the old function. Windows does the same (inferred: the client keeps the address with the
struct).

**When they run.**

- **Observed on Linux:** the client calls them inside
  `ISteamNetworkingSockets::RunCallbacks`, on the thread that calls it. That Windows does
  the same is inferred; Valve's page does not say.
- **Here:** the host function queues the struct for that thread (D1044), and a pump runs
  it. `pump=net-callbacks` is the new flag for `RunCallbacks`, whose thunk will run them
  before it returns. That method comes with S14, so nothing raises these callbacks yet.

**The debug function** may be called from any thread, says Valve's reference. The bridge
queues each message like a warning (D788), and the guest's function runs on the thread that
next asks for callbacks. This differs from Windows:

- a message comes later than the call that caused it;
- a game that never pumps gets none;
- a text is cut at 1023 bytes, and past 4096 waiting messages later ones are dropped and
  counted in the log;
- what waits goes to the function set last, and NULL drops it.

It also keeps guest code off the client's own threads, which have no guest state.

## What is not forwarded

Each of these is technical (D1051) and logged once.

- **Value 206, the function that creates a connection's signaling.** The client waits for
  its result (C9). Setting it answers false.
- **The sockets interface as the scope** (scope 2). Observed: the client takes the address
  for its own inner object's, and the interface that it hands out is an adapter around
  that one. Forwarding would write into the wrong memory. `SetConfigValue` answers false,
  `GetConfigValue` answers "bad scope object". A game that uses it can use the global
  scope or the connection's.
- **A function in a value that has none known.** The client would call guest code itself.

## The older workshop writes are social

D1051 marked ISteamUGC's writes as calls that reach other people, and left their older
counterparts in ISteamRemoteStorage 014 and 016 unmarked. They are marked now:
`PublishWorkshopFile`, `CommitPublishedFileUpdate`, `DeletePublishedFile`,
`UpdateUserPublishedItemVote`, `PublishVideo` and `SetUserPublishedFileAction`. The first
call of each is logged by its name.

**Their file names stay `str`.** `PublishWorkshopFile` and `UpdatePublishedFileFile` name
files in Steam's cloud storage, not on disk. Valve's page describes the interface so, but
says nothing about these parameters. `path-in` would make a cloud name absolute and break
it. `lsteamclient` (Proton 11.0, read for behaviour only) turns an absolute DOS name into a
host path and leaves a relative one but for its slashes; a game that passes an absolute
name here is not known.

## Left for S14

- **C6** (interface objects without a version string). `CreateFakeUDPPort` is its first
  user, and nothing in this slice can test it.
- **The option arrays** of the connect and listen methods. They need only the walk over
  the array: `Engine::net_function` swaps one function.

## Sources

- **Signatures and constants:** Valve's reference pages (`ISteamNetworkingUtils`,
  `steamnetworkingtypes`).
- **Slots:** the flat exports' tables in `docs/m11-evidence/steam-layer/`.
- **What was read in the client:** the README there, "ISteamNetworkingUtils".
- **Not on the page:** the members of the relay status and of a fake IP's addresses. The
  description gives them as bytes; they are the same on both sides.

## Checks

- **Host tests:** every forwarded method with its arguments, floats and return; the swap
  for each scope, a repeated function, a full pool, NULL, unreadable data, 206 and the
  sockets scope; reading back; delivery in the Windows layout; the debug function; the 256
  host functions as the client calls them; the social lines.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22): six new checks,
  `netutils.*`. They read the clock, convert addresses and identities, read options, set
  one number and put it back, and set, read and clear four functions. The relay network's
  status is all zeros before and after, so nothing started it.
- **Not exercised live:** a networking callback or a debug message that arrives, scopes 3
  and 4, the ping and data center methods, and every method that contacts a relay. The
  probe never calls those.

**Rules out.** A guest function that the client calls directly. A host address given to a
game as a config value. A probe that starts the relay network or measures a ping.
