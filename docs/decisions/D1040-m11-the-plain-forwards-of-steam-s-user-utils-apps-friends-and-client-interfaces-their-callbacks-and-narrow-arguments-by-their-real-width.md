# D1040. M11: the plain forwards of Steam's User, Utils, Apps, Friends and Client interfaces, their callbacks, and narrow arguments by their real width (amends D787, D788, D808, D915, D1001, D1028, D1036, D1038, D1039)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1041, D1043, D1046, D1182
- **Superseded by:** —

Every method of SteamUser, SteamUtils, SteamApps, SteamFriends and
SteamClient that needs no conversion and none of the user's answers is
forwarded, in all 20 versions the description has. Their remaining slots are
refused or wait with a tag. 35 callbacks of the same interfaces get their
layouts. A narrow argument or result is described by its real width in every
interface. This is slice S2 of `docs/steam-bridge-plan.md`.

**Why.** The Witcher 3 asked for `RequestEncryptedAppTicket` and
`GetSecondsSinceAppActive`, and got 0. The rest of these slots are reads or
calls to the user's own client, and only waited for somebody to check their
arguments.

**Sources.** Signatures and callback members are from Valve's public API
reference. The flat wrappers in the games' `steam_api64.dll` and the argument
loads in Proton 11.0's `lsteamclient.so` (read for number and width, not
copied) check each of them, and settle what no page has.

## The slots

| | D1039 | now |
|---|---:|---:|
| slots | 1607 | 1614 |
| `planned` or `unchecked-args` | 124 | 0 |
| refused | 0 | 21 |

- **Names.** Every slot of the 20 versions is named, but for the margins past
  the real vtable's end: SteamClient014 29 to 33, SteamUtils007 26 to 29,
  SteamUser019 29 to 31. The names are from lsteamclient's symbols, for the
  order only.
- **Still unbridged:** the `q` slots (voice, `AdvertiseGame`,
  `InitiateGameConnection`, `SetPersonaName`, text input, invites and chat,
  the overlay calls and rich presence of SteamFriends015 and 017, the Apps
  calls that change something), `GetUserDataFolder` and
  `GetAppInstallDir` (paths), `GetAPICallResult`, and
  `IsRunningUnderProton`, whose 0 is Windows' answer.
- **`SetLocalIPBinding`** takes `(u32, u16)` in SteamClient014, 015 and 017,
  and `(SteamIPAddress_t *, u16)` in 020, 021 and 023. The struct has the same
  20 bytes on both sides.
- **`SetGamePerformanceSetting(int)` and `SetGameRenderResolution(int, int)`**
  (Apps009) return nothing. No reference page has them; the arguments are
  observed in the flat wrapper and in lsteamclient. The names suggest hints
  for the client's own display (inferred).
- **`IsRunningOnSteamHardware` and `GetSteamHardwareDefaultConfig`** return 32
  bits, not a `bool`. D1028 had read only the low byte of the first.
- **`GetBetaInfo`** in Apps009 has an eighth argument, `punLastUpdated`. D1036
  took 008's seven, which hold for 008. So the client would have written the
  time through whatever the eighth place held. No run had called it.
- **SteamFriends017 has 80 slots.** 76 to 79 are the equipped-profile reads
  018 has. A game whose DLL knows 76 never calls them.

**Refused**, logged once and answered with 0:

- **`DestroyAllInterfaces`**, the last slot of SteamClient020, 021 and 023.
  It would free every object of the client, while the bridge still maps the
  game's objects to them by number, and a later call would use freed memory.
  Observed: the three `steam_api64.dll` files read (God of War Ragnarök, The
  Last of Us, Steamworks v165) do not call it when they shut down: they use
  `ReleaseUser`, `BReleaseSteamPipe` and `BShutdownIfAllPipesClosed`, which
  are forwarded. The tag `bridge-objects` is new, of class kept-out.
- **Deprecated** (`deprecated`): `TerminateGameConnection`, `TrackAppUsageEvent`,
  `GetISteamUnifiedMessages` in 017 and 020, and the
  `Set`/`Remove_SteamAPI_CPostAPIResultInProcess` pair, which would also hand
  the client a guest function.

## Narrow arguments

D915 gave its new interfaces `bool`, `u8` and `u16` arguments and left the
older ones at `int`. MSVC leaves the rest of the register undefined, and a
System V callee may rely on the caller to have extended it to 32 bits. So a
`false` could arrive as true.

- **New kinds:** arguments `i8` and `i16`, sign-extended to 32 bits, and
  results `u8`, `u16` and `i16`, taken from the low bits of `rax`.
- **Every described line was compared** with the widths lsteamclient loads.
  The changed methods, in every version that has them:
  - SteamInput: `Init`, `RunFrame`, `BWaitForData`, `TriggerVibration`,
    `TriggerVibrationExtended`, `TriggerSimpleHapticEvent`, `SetLEDColor`,
    the two legacy haptic pulses, and
    `GetSessionInputConfigurationSettings`, a `uint16` result.
  - SteamController: the two haptic pulses, `TriggerVibration`,
    `SetLEDColor`.
  - SteamFriends: `RequestUserInformation`, and the group id, an `int16`, in
    `GetFriendsGroupIDByIndex`, `GetFriendsGroupName`,
    `GetFriendsGroupMembersCount` and `GetFriendsGroupMembersList`.
  - Not forwarded yet: `ResetAllStats`, `MarkContentCorrupt`,
    `SetListenForFriendsMessages`, `SetInGameVoiceSpeaking` (015, 017).

## The callbacks

Added: 101 to 103, 113, 117, 125, 143, 152, 154, 163, 164, 165, 167, 168
(User); 331 to 334, 337, 344, 345, 346, 350, 351 (Friends); 701, 702, 704, 714,
736, 738 (Utils); 1005, 1014, 1021, 1023, 1030 (Apps).

- **Only two change layout:** 152 `MicroTxnAuthorizationResponse_t` (24 bytes
  on Windows, 16 on Linux) and 1023 `FileDetailsResult_t` (40, 36).
  lsteamclient's converters have the same sizes and offsets for both, and no
  converter for the others.
- **Observed ids and sizes,** from the running client: 154, 163, 167, 168,
  344, 345, 346, 351 and 1023. The others are inferred from the reference's
  base numbers and members.
- **351** `EquippedProfileItems_t`: the reference's table gives a member a
  type that cannot be right. The layout here (a result, the id, five `bool`s,
  20 bytes) is inferred, and has the size the client sends.
- **Left out:** 166, 347, 348, 349 and 739. No reference page has their
  members. They pass as the client laid them out, logged once.

## The probe

Twelve more checks in `steam-check --bridge`, seventeen in all. They read
only, and print relations: the server's clock against the local one, an
avatar's pixels, the level through two versions, an encrypted ticket's call
result. That one passes for a refusal from Steam's servers too: it is about
the bridge, not the account. The check on seconds since the app was active
accepts 0, so it shows only that the value is no garbage. The lobby-data
check no longer fails when the search finds no lobby.

## Runs

- **`steam-check` and `steam-check --bridge`, 2026-12-22:** both pass, the
  second with all 46 versions and all seventeen checks.
- **The Witcher 3** under `--steam` (`s2-r1` in
  `target/witcher-steam/runs/`, not committed): its two "not bridged yet"
  lines are gone, no line is new, and the intro plays as in D1039's run.
- **God of War Ragnarök** under `--steam` (`s2-r1` in
  `target/gowr-work/runs/`, not committed): "callback 168 has no layout" is
  gone, and it shows the same first message, waiting for a key, as the run
  before this entry.
- **Not exercised:** the refused methods, `SetLocalIPBinding`, the two Apps009
  setters, haptics (no controller), 152, and every callback whose id is
  inferred. What the two games do with the answers was not looked at.

**Amends.** D787's interface set and refusals. D788's and D1039's callback
layouts. D808's SteamFriends017, now 80 slots. D915's point 1: the older
interfaces have their narrow arguments. D1001's anonymous slots. D1028's
result of `IsRunningOnSteamHardware` and its unbridged `GetInstalledDepots`.
D1036's `GetBetaInfo` and the two Apps009 setters. D1038's tags:
`bridge-objects`; `planned` and `unchecked-args` stay defined, and no line
uses them.

**Rules out.**
- Describing a `bool`, 8-bit or 16-bit argument or result as `int`.
- Forwarding `DestroyAllInterfaces` while the bridge holds client objects.
- A callback layout guessed from a size alone.
