# D1058. M11: Steam Parties, Remote Play, game search and the server browser's friends query; a described struct by value; and what started the probe's relay access (amends D787, D915, D1045, D1046, D1053, D1057)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`SteamParties002`, `STEAMREMOTEPLAY_INTERFACE_VERSION001` to `004` and `SteamMatchGameSearch001`
are bridged, and `ServerFriends` of `SteamMatchMakingServers003` is forwarded. Every method
reaches the user's client. Two things were needed beyond a forward: a struct by value whose two
layouts differ, and a fifth kind of response object. This is slice S17 of
`docs/steam-bridge-plan.md`, the last that adds interfaces.

The entry also takes up what D1057 left open. The Steam client asks a program for relay access
when it calls a lobby method, and the probe called two of them.

"Observed" below means read in the code of the Windows and Linux clients on this machine, or
seen in a live run where it says so. "Reference" is Valve's public page for the interface.

## The interfaces

| interface | slots | forwarded | sources of the signatures |
|---|---:|---:|---|
| SteamParties002 | 12 | 12 | reference; `CancelReservation` is not on the page, its widths are observed |
| STEAMREMOTEPLAY_INTERFACE_VERSION001 | 7 | 7 | reference |
| STEAMREMOTEPLAY_INTERFACE_VERSION002 | 8 | 8 | reference |
| STEAMREMOTEPLAY_INTERFACE_VERSION003 | 15 | 15 | reference |
| STEAMREMOTEPLAY_INTERFACE_VERSION004 | 20 | 20 | reference |
| SteamMatchGameSearch001 | 14 | 14 | no page; see below |
| SteamMatchMakingServers003, slot 16 | 1 | 1 | no page; observed |

- Both clients have the same methods at the same slots (observed).
- **Social** (D1046, one log line at the first call, by name): `JoinParty`, `CreateBeacon`,
  `OnReservationCompleted`, `CancelReservation`, `ChangeNumOpenSlots`, `DestroyBeacon`,
  `BSendRemotePlayTogetherInvite`, and the eleven methods of the game search whose names say that
  they reach other people. The window of Remote Play Together is one the user acts in, so opening
  it is not marked.
- `RemotePlayInput_t` has 64 bytes and one layout, so `GetInput` writes the game's array.

**ISteamGameSearch does nothing in either client.** All 14 methods are `return 9` (observed):
they read no argument and reach nobody. No code of either client posts a callback from 5201 to
5213. The methods are forwarded all the same, so a client that does more one day is used. The
callbacks have no reference page and are not described: one that came would pass as the client
laid it out, with a log line.

**Callbacks** 5301 to 5306 and 5701 to 5704 are described. `JoinPartyCallback_t` (280 bytes on
Windows, 276 on Linux) and `CreateBeaconCallback_t` (16 and 12) are converted. Both clients post
all of them but 5303, `ReservationNotificationCallback_t`: its layout is the reference's alone.

## A described struct by value

`GetBeaconLocationData` takes a `SteamPartyBeaconLocation_t` by value.

| | bytes | the ID's offset | how it is passed |
|---|---:|---:|---|
| Windows | 16 | 8 | the address of the caller's copy |
| Linux | 12, packed by 4 | 4 | on the stack, as its ID is off its natural alignment |

The argument kind `mem:<Name>` reads the guest's copy, converts it as D1045's structs are, and
passes the Linux bytes as D915's `mem-<n>` does. The generator refuses the word for a struct that
would travel in registers on either side.

`GetAvailableBeaconLocations` fills an array. Every element is converted. Proton's `lsteamclient`
converts one (observed); that is not copied.

## The friends query

`ServerFriends(address, port, object)` asks a server for the user's friends who play there. Its
arguments and the three methods of its response object are observed in both clients:

| slot | method | arguments |
|---:|---|---|
| 0 | `AddFriendToList` | the friend's ID, a name, a bool |
| 1 | `FriendsFailedToRespond` | none |
| 2 | `FriendsRefreshComplete` | none |

The names are those of v165's flat exports. What the bool means is not documented, and is passed
as it is. The query lives as those for players and rules do (D915): until its last call, slot 1 or
2, or `CancelServerQuery`. The guest's object is called only by the `RunFrame` methods (D1054).

## What starts the relay access

D1057 records one full probe run of two that ended with the relay network's status no longer 0,
and says that the cause is not known. The probe's lobby search, `mm.lobby-list`, was the first
explanation tried here. A full run without it started the access again, so it was not the only
cause. The client's code shows a wider one: **every lobby method asks**, and the probe still had
one, `mm.lobby-data-count`.

Observed in the code. What asks was read in the library of the user's running client and in the
one a game loads, and is the same in both; the handler was read in the game's:

- The client keeps the user's ping location. When some work needs it and it is missing, or more
  than an hour old, the client posts callback 1200002 to the pipe that the work is for.
- The networking code in the program's own process handles that callback itself. Its handler is
  the function that starts relay access. The program's `Steam_BGetCallback` also sees the
  callback, but need not do anything for it.
- The 34 lobby methods of `SteamMatchMaking009` (all but the four for favourites) first look up
  the user's lobby state for the calling app, and that lookup asks for the location. The lobby's
  ID plays no part: `GetLobbyDataCount` asks for the ID 0 too. The methods of `ISteamFriends`
  that take a group ask as well when it is a lobby.
- Three other things ask: an internet or spectator server list; a game server's heartbeat, by a
  path of its own; and the start of an app whose settings have `matchmaking_pingonstart` at 1.
- **Attaching as an app does not ask by itself.** It depends on that setting, and no app in the
  user's cached settings has it, app 480 included.

Observed in runs:

- Callback 1200002 is in the log of both full runs of S16 and S17 that started the access. In both it
  came before the first `netutils.*` line, so before any game server.
- Three runs within four minutes that morning, all as app 480: the first and the third called both
  lobby methods and were asked. The second, the plain `steam-check`, attached, read the count of
  favourites and made a LAN list, and was not asked. As the third was asked, the location cannot have
  been fresh in the second.

Inferred: that `mm.lobby-data-count` is what asked in the second run. No other check of that run
is found to reach the code that asks. In the first run the lobby search came just before it and
asks in the same way. That the location was over an hour old in the runs that asked, and newer in
the full runs that did not, fits the times but was not seen: nothing reads its age.

- **`mm.lobby-list` and `mm.lobby-data-count` are no longer in the probe**, and no check there may
  call a lobby method. The four methods for favourites do not ask. No full run has been made since.
- `steam-check --bridge` fails when its log has callback 1200002, whatever the relay status says.
  The message names the callback and the kind of call that causes it.
- D1053 put a started relay status in an earlier run down to `SteamNetworkingMessages002`. That
  path is real in the code, but that run may have had this cause instead. The probe still does
  not ask for that interface.
- **For games nothing changes.** One that calls a lobby method can start its own relay access. That
  is the client's behaviour, and the calls stay forwarded.

## What is left

One described slot is unbridged: `SteamUtils011`'s `IsRunningUnderProton`, which answers 0
because that is Windows' answer. `ServerFriends` was the other. The refused slots are D1051's,
with D1053's custom signaling and D1057's destructors.

## Known limits

- When the queue of response calls is full (16384), a friends query can lose its last call, as the
  other kinds can. The drop is counted in the log.
- NULL for an array the client fills unchecked faults in the client, as on Windows.
- The text of a beacon's place, the names of a session's device and `m_szConnectURL` are the
  client's and pass as they are.

## Checks

- Unit tests: every method with its arguments; the struct by value and the array in both layouts,
  with an address that cannot be read; the friends object from each of its calls to the guest's
  frame, its release by the last call and by a cancel, and a full queue; every callback's layout;
  the generator's rule for `mem:`; the new rule for the probe's log.
- `steam-check --bridge` has two more lines: `parties.read` counts the beacons and the places
  for one, and `remoteplay.sessions` compares the count of sessions in the four versions. Both
  only read. Whether either starts anything was read in the client first.
- Live, in three runs: both lines passed, and the relay status was `not-started`.
- **Not exercised live:** the friends query, a beacon and its places, a join, an invite, Remote
  Play's input and cursors, every callback here, the struct by value and the array. The full probe
  ran once with this change, while `mm.lobby-data-count` was still in it: every check passed but
  the relay status. No game was launched.
