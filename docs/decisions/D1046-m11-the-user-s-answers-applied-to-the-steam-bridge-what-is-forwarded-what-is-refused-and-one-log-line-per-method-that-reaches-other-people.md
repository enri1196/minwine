# D1046. M11: the user's answers applied to the Steam bridge: what is forwarded, what is refused, and one log line per method that reaches other people (amends D787, D790, D791, D808, D817, D1001, D1036, D1037, D1038, D1039, D1040)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1051, D1052, D1053, D1054, D1058
- **Superseded by:** —

No method of an interface that the Steam bridge describes waits for a decision
of the user's any more. The user answered the plan's questions on 2026-12-22
(`docs/steam-bridge-plan.md` §10), and this entry applies Q1 to Q9 and Q11a:
118 methods that did nothing are forwarded to the user's Linux client, and 13
are refused for good. The first call of a method that reaches other people is
logged, once per method and without its arguments. This is slice S8.

## The answers

| question | methods | in | answer |
|---|---|---|---|
| Q1 | rich presence, `SetPlayedWith`, voice speaking, the overlay calls | SteamFriends015, 017 | forward, as 018 does |
| Q2 | invites, clan chat rooms and messages, friend messages, Steam's chat windows | SteamFriends015, 017, 018 | forward |
| Q3 | `SetPersonaName` | SteamFriends015, 017 | **refuse** |
| Q4 | `StartVoiceRecording`, `StopVoiceRecording`, `GetAvailableVoice`, `GetVoice` | every SteamUser | forward |
| Q5 | `AdvertiseGame` | every SteamUser | forward |
| Q6 | `InstallDLC`, `UninstallDLC`, `RequestAppProofOfPurchaseKey`, `RequestAllProofOfPurchaseKeys` | Apps006, 008, 009 | forward |
| Q6 | `MarkContentCorrupt`, `SetActiveBeta` | Apps006, 008, 009 | **refuse** |
| Q7 | `FindOrCreateLeaderboard`, `UploadLeaderboardScore`, `AttachLeaderboardUGC` | UserStats011, 012, 013 | forward |
| Q7 | `ClearAchievement`, `ResetAllStats` | UserStats011, 012, 013 | **refuse** |
| Q8 | `ShowBindingPanel` | every SteamInput and SteamController | forward |
| Q9 | the overlay's state and position, the gamepad text input | every SteamUtils | forward the client's answers |
| Q11a | `InitiateGameConnection`, `TerminateGameConnection` | every SteamUser | forward |

- **Refused** methods are `refuse` with the tag `why=user-refused`. They are
  logged once each, never reach the client, and answer 0.
- **Still unbridged** in the described interfaces: `IsRunningUnderProton`, whose
  0 is the Windows client's answer, and `ServerFriends`, which waits for a
  conversion (S17). The ten interfaces described by their slot count alone
  (Screenshots, HTTP, UGC and others) keep unnamed slots until S9 to S17.
- **`TerminateGameConnection`** was refused as deprecated (D1040). The reference
  says that it must match the `InitiateGameConnection` call, and nothing was
  found against it. It goes with its pair.
- **Q11a also covers the secure flag of a game server's `InitGameServer`.** The
  answer is to forward it. S15 bridges that method. D1037 still calls the
  question open.
- `TrackAppUsageEvent` and the other deprecated methods stay refused.

## A refused SetPersonaName

It answers 0. For a method that returns a `SteamAPICall_t` that is
`k_uAPICallInvalid`, and Valve's reference documents it as the failure answer of
other methods.

- **Observed:** `IsAPICallCompleted(0)` answers true and reports a failure, in
  SteamUtils010 and 011. A game that polls the handle learns that the call
  failed.
- **Never delivered:** no callback or call result comes for 0. A game that waits
  for one without looking at the handle would wait for ever.

## Arguments

Every width was compared with what `lsteamclient` (Proton 11.0, read for behaviour
only) hands on, for all 131 methods.

- **One was wrong.** `ActivateGameOverlayToWebPage` of SteamFriends015 takes the
  page alone. The mode argument came later, as the reference tells and as
  `lsteamclient` passes them. D1001 had taken 017's arguments.
- **`GetVoice`** has nine arguments. The last four are on the stack on Linux, and
  its two `bool`s go by their low byte.
- **`InitiateGameConnection`**'s sixth argument, a `bool`, is on the stack. Its
  port is 16 bits.
- **`GetClanChatMessage`** and **`GetFriendMessage`** need no conversion: the text,
  the entry type (an enum) and the `CSteamID` have one layout, and the client
  writes them in place.

**A limit.** `lsteamclient` rewrites a `file://` address that names a DOS path
before it opens a web page in the overlay. minwine passes the address as it is,
in all three versions. Web addresses are not affected.

## Methods that reach other people

D1037 asked for one log line per method. There was no such line in the code. A
method's line in `api/steam/interfaces.txt` can now end with the word `social`:

- The first call logs `steam: <version>::<method> reaches other people; it is
  forwarded (D1046)`. No later call does. The line never holds an argument: a
  text, a name or an ID is the user's or a friend's.
- A call that is not made, for a bad pointer, is not logged as made.
- Only a forwarded method can have the word. The generator refuses it elsewhere.
- **Marked now, 82 methods:**
  - SteamFriends: invites, rich presence, "played with", the chat rooms and what
    is sent in them, Steam's chat window;
  - SteamUser: `AdvertiseGame` and the pair of `InitiateGameConnection`;
  - UserStats: the three leaderboard writes;
  - SteamMatchMaking and SteamNetworking, forwarded since D915: joining, leaving
    and changing a lobby, its invites and messages, and opening a P2P or socket
    connection and sending on it.
- **Not marked:** reads, voice recording (what is recorded is sent by another
  method), DLC, and overlay pages that the user alone sees.

A slice that bridges another interface marks its own.

## Callbacks

These complete the reference's ISteamFriends page. All have the same layout on
both sides.

| id | struct | size |
|---:|---|---:|
| 335 | ClanOfficerListResponse_t | 16 |
| 338 | GameConnectedClanChatMsg_t | 20 |
| 339 | GameConnectedChatJoin_t | 16 |
| 340 | GameConnectedChatLeave_t | 18 |
| 341 | DownloadClanActivityCountsResult_t | 1 |
| 342 | JoinClanChatRoomCompletionResult_t | 12 |
| 343 | GameConnectedFriendChatMsg_t | 12 |

- **Members:** Valve's reference.
- **Ids and sizes:** the user's `steamclient.so` pairs each of the seven ids with
  exactly that size where it posts the callback or answers the call.
- **342 and 343** have the same size. That 342 is the call result and 343 the
  posted message is inferred from the shape of the code: 343's is that of 338 to
  340, and 342's that of 335 and 341.
- No run has delivered one.

The other methods opened here answer with callbacks that already had a layout.

## Checks

- **Host tests:** every version of every method above, with junk in the upper bits
  of narrow arguments; the 13 refused methods, called twice, never reach the
  client; the log lines, their number and what they must not hold; the callbacks;
  the generator's new word and tag, and that no `q` tag is left.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22), reads and
  refusals only:
  - the overlay's state is the same in all four SteamUtils versions;
  - `GetAvailableVoice` answers "not recording" in all four SteamUser versions,
    which a method that is not bridged could not;
  - `MarkContentCorrupt` and `SetActiveBeta` answer false, and the active branch
    is what it was.
- **NieR Replicant** (one run, 2026-12-22): its `SetRichPresence` of SteamFriends015
  reaches the client, where it was "not bridged yet" before.
- **Not exercised live:** everything that records, invites, sends, joins,
  advertises, opens a window or changes an installation, a key or a leaderboard.

**Rules out.** An `unbridged` method that waits for a question the user has
answered. A log line that says what a player wrote, or to whom.
