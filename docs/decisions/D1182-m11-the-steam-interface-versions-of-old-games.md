# D1182. M11: the Steam interface versions of old games, described by the runs of methods they share with later ones (amends D787, D1038, D1040, D1045, D1049)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `api/steam/interfaces.txt` describes 120 more interface versions, back
to SteamClient006 of 2007, so that a game of any year finds the one its
`steam_api.dll` asks for. A line may say that a run of slots is another version's:

```
<first>[-<last>] same <version> <slot>
```

Slots `first` to `last` are then the methods that `version`, described above it,
has from `slot` on, with their arguments, conversions and Linux slots. The
generator refuses a run of a version that is not described yet, or that ends
before the run does.

**Context.** The description had 72 versions, those of the 64-bit games tested so
far. 32-bit games are mostly older. Batman: Arkham City's `steam_api.dll` (2012)
asks for eleven versions in `SteamAPI_Init`, and one that is missing fails it. An
old version is its successor with a few methods fewer or in another place, so 261
runs and 116 lines of their own describe all 120. Both widths get them: a 64-bit
game of 2012 asks for the same names.

**Where they come from** (D787's rules for sources):

- What a later version has too comes from that version's entry.
- The names, order and kinds of argument of the rest come from Valve's public
  reference of the methods that replaced them, and from the symbols and argument
  widths of Proton's `lsteamclient.so`, read for behaviour only.
- The bytes each method pops on x86 were read in Valve's 32-bit `steamclient.dll`:
  4248 of the 6048 slots gave a number, and the thunks agree with every one.
- 6034 Linux slots are the ones `lsteamclient.so` calls. For 33 it showed no call to
  compare.

**What is different in an old version.**

- `ISteamUserStats` up to 010 gives leaderboard entries without `m_hUGC`: 20 bytes,
  the same on both sides, so nothing is converted.
- `ISteamUGC` 001's details end before `m_unNumChildren`. They have a struct of
  their own (`SteamUGCDetailsV001_t`).
- `GetISteamUtils` of SteamClient006 and 007 gives another object than the later
  ones do (observed). The bridge passes on what the client gives.

**What stays unbridged** in them, each with its reason on its line:

| slots | reason |
|---|---|
| SteamClient006's `GetIVAC` | deprecated |
| STEAMREMOTESTORAGE 005's `UpdatePublishedFile` | takes a struct of pointers by value (`needs-c4`) |
| SteamMatchMakingServers001's six list requests | its list object's methods have no request argument (`needs-c9`) |
| SteamNetworkingSockets009's `DestructISteamNetworkingSockets` | refused like the other `Destruct` methods (`bridge-objects`, D1040): it would end objects of the bridge |

**What is not described,** though the Linux client knows the name: SteamUser004 and
005, SteamFriends001 and 002, SteamGameServer002 to 004, STEAMUSERSTATS 001 and 002,
SteamMatchMaking001, SteamBilling002, STEAMUNIFIEDMESSAGES001,
SteamNetworkingSockets 002, 004, 006 and 008, SteamNetworkingSocketsSerialized 002
and 003, SteamNetworkingUtils 001 and 002. Batman's DLL also names
SteamContentServer002, for which no source gives the methods; only
`SteamContentServer_Init` asks for it. A game that asks for one of these gets NULL,
and the log names the version.

**Consequences.**

- The bridge's object pool holds 512 objects instead of 256, and the DLL has room
  for 6400 vtable slots instead of 2560. The debug builds of the two DLLs grew by
  1.4 and 1.6 MB.
- The tests of the earlier decisions count the first 72 versions, which those
  decisions are about. New ones cover the rest.

**Checks.** `cargo xtask steam-check --bridge`, with and without `--x86`, asks for 179
versions. On 2026-12-24 both gave the same 248 lines against the running client: an
object for each version, and `versions.old`, which compares what a read answers
through an old version and through today's. `steam-check --x86` without `--bridge`
runs Batman's own `steam_api.dll` through `SteamAPI_Init`, a call result and
`SteamAPI_Shutdown`; it passed the same day
(`docs/m11-evidence/steam-layer/README.md`).

**Ruled out.** Writing every old version out in full: 3249 lines more to keep right,
and a correction to one method would have to be made in each.
