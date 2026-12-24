# D1045. M11: structs that Steam methods' arguments point to, leaderboard entries, the UserStats results, and action data of its exact size (amends D787, D788, D790, D817)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1049, D1058, D1180, D1182
- **Superseded by:** —

A struct that a Steam method's argument points to is converted between the
Windows and the Linux layout, by a `struct` line in `api/steam/interfaces.txt`
and an argument kind that names it. `GetDownloadedLeaderboardEntry` is bridged
with it in UserStats 011, 012 and 013. Callbacks 1102 to 1112 have their
layouts. `GetAnalogActionData` returns 13 bytes, not 16. This is slice S7 of
`docs/steam-bridge-plan.md` (its conversion C4). No method is tagged `needs-c4`
any more.

## Struct arguments

- **`struct <Name> <member>:<kind>...`** describes a struct. It uses the member
  kinds of a `callback` line, without `callback-id` and `callback-size`, and the
  generator computes both layouts by the same rule (D788). A member may be a
  struct described above it. The callback lines accept that too.
- **`out:<Name>`** is an argument the client writes, **`in:<Name>`** one it only
  reads. `*<n>` after the name makes it an array whose length is the `int`
  argument `n`.
- **Equal layouts:** the guest's pointer goes to the client as it is.
- **Different layouts:** the client gets a host copy in its own layout, filled
  from the guest's memory. After the call an `out` struct goes back.
- **`out` also carries values in.** The plan had a third kind, `inout`. It is not
  needed: what the client leaves unwritten comes back as the guest had it, and
  so does the padding.
- **A `bool` method that returned false writes nothing** to the guest. After any
  other return kind the struct is always written back, unchanged if the client
  did not touch it.
- **NULL stays NULL.** An array of length 0 keeps the guest's pointer.
- **Bad memory:** a struct the guest cannot read, or an array of more than 4096
  (a negative length included), is `STATUS_ACCESS_VIOLATION` before the client is
  called. A struct it can read but not write is the same status after the call.
  The thunk logs it and answers 0, as for every failed call (D787).

A pointer that needs no conversion is still handed on unread. A bad one faults
inside the client, which ends the process with a line that names the method. That
is D761's rule, the user's choice, and D837 took it over for Steam. The details
array of `GetDownloadedLeaderboardEntry` is such a pointer: it holds `int32`s,
the same on both sides, and `lsteamclient` passes it unconverted too.

## LeaderboardEntry_t

The members are from Valve's reference. The handle of the attached file
(`m_hUGC`) lies at 24 on Windows, where the struct has 32 bytes, and at 20 on
Linux, where it has 28. Proton 11.0's `lsteamclient.so` converts between the same
offsets (read for behaviour only).

## The UserStats callbacks

The members of all of 1102 to 1112 are on Valve's reference page. The ids are
not.

| id | struct | Windows | Linux | id and Linux size |
|---:|---|---:|---:|---|
| 1102 | UserStatsStored_t | 16 | 12 | observed |
| 1103 | UserAchievementStored_t | 152 | 148 | inferred |
| 1104 | LeaderboardFindResult_t | 16 | 12 | observed |
| 1105 | LeaderboardScoresDownloaded_t | 24 | 20 | observed |
| 1106 | LeaderboardScoreUploaded_t | 32 | 28 | inferred, agrees with lsteamclient |
| 1107 | NumberOfCurrentPlayers_t | 8 | 8 | observed |
| 1108 | UserStatsUnloaded_t | 8 | 8 | inferred |
| 1109 | UserAchievementIconFetched_t | 144 | 144 | observed |
| 1110 | GlobalAchievementPercentagesReady_t | 16 | 12 | observed |
| 1111 | LeaderboardUGCSet_t | 16 | 12 | inferred, agrees with lsteamclient |
| 1112 | GlobalStatsReceived_t | 16 | 12 | observed |

- **Observed** means that the running client sent that id with that size to a
  program that had just asked for it, as Spacewar (app 480).
- **Inferred** ids are the ones left between the observed ones. Seeing them takes
  an achievement, a score or a file on a leaderboard, or another user's stats
  dropped from the client's cache.
- `lsteamclient` has another struct for 1112, 24 and 20 bytes long. The client's
  12 bytes decide it for `GlobalStatsReceived_t`. That `lsteamclient`'s struct is
  an older one with the same id is inferred.
- The plan expected 1109 to differ between the two sides. It does not.

## Action data has its exact size

D817 described `GetAnalogActionData` as `sret-16`. The struct is an enum, two
floats and a bool, packed to one byte: 13 bytes. The bridge therefore wrote three
bytes past the game's struct. It is `sret-13` now in SteamInput005, 006 and 007
and in SteamController006 and 008.

- **Evidence, for each of the five:** `lsteamclient` writes 13 bytes, and the
  flat wrapper of a shipped `steam_api64.dll` copies 13 (8, 4 and 1).
- `GetDigitalActionData` (2) and `GetMotionData` (40) are right in all five.
- The host needed no change: a struct of 9 to 15 bytes comes back in `rax:rdx`
  like one of 16, and the host writes as many bytes as the description says.

## What a later slice still adds

- **Data lines only:** the UGC details (S11), connection info, relay and
  real-time status with its lanes (S13, S14), beacon locations (S17).
- **Code:**
  - an array of structs inside a struct;
  - a union whose arms have different alignments (Remote Play's input);
  - a struct by value whose two layouts differ (C10, `GetBeaconLocationData`);
  - a struct argument beside a file name or a response object, which the
    generator refuses;
  - the option arrays that hold callback pointers (C7) and the networking
    messages (C8).

No bridged method has an `in` struct or an array yet. Those rules are tested on
the host only.

## Checks

- **Host tests:** both layouts, a struct in a struct and in a callback, every
  refused description; the entry in the three versions, false, partial writes,
  NULL, unreadable and unwritable memory; arrays, their bounds; each callback;
  and all fifteen struct returns through real System V methods, with guard bytes
  behind the struct.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22): the
  leaderboard "Feet Traveled" is found and its first three entries asked for. The
  three versions read the same entries, with the ranks asked for and nothing
  written past the struct or by an answer of false. The number of players and
  the global stats arrive.
- **Before and after:** before this slice the same program answered
  `another-struct` for the leaderboard and the global stats, and
  `past-the-analog` for the action data.
- **Not seen live:** an entry with details or an attached file, and analog values
  of a real controller. Every live call was made without one.
